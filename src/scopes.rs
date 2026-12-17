//! Scope measurements are from libmpv's in-memory scaled-picture screenshot (no OSD or separate captions),
//! not the desktop, native YUV samples or a calibrated display. Margins
//! come from the same VO; decoded HDR metadata is a separate data source.

use crate::mpv::Player;
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

#[cfg(windows)]
pub const READY: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 46;

/// Exactly one job can be in flight per active inspector. The playback
/// owner copies the frame; this private worker builds plots without holding
/// up the playback command queue, cursor handler, or painting thread.
pub struct Worker {
    active: Arc<AtomicBool>,
    jobs: SyncSender<Option<Capture>>,
    spare: Arc<Spare>,
    pub results: Receiver<Option<Frame>>,
}
pub struct Request {
    active: Arc<AtomicBool>,
    jobs: SyncSender<Option<Capture>>,
    spare: Arc<Spare>,
}
/// Buffers of the frame the inspector just replaced. The playback owner
/// refills the pixels and the plot worker redraws the charts in place, so
/// a steady stream of samples does not allocate a new frame each time.
#[derive(Default)]
struct Spare {
    pixels: Mutex<Option<Vec<u8>>>,
    plots: Mutex<Option<[Vec<u32>; 4]>>,
}
impl Worker {
    /// `wake` runs on the plot worker after each result, to nudge the UI
    /// thread (a window message on Windows, a GLib wakeup on Linux).
    pub fn start(wake: impl Fn() + Send + 'static) -> Option<Self> {
        let (jobs, queue) = mpsc::sync_channel::<Option<Capture>>(1);
        let (ready, results) = mpsc::sync_channel(1);
        let active = Arc::new(AtomicBool::new(true));
        let alive = active.clone();
        let spare = Arc::new(Spare::default());
        let plots = spare.clone();
        std::thread::Builder::new()
            .name("fio-scopes".into())
            .spawn(move || {
                while let Ok(capture) = queue.recv() {
                    if !alive.load(Ordering::Acquire) {
                        break;
                    }
                    let reuse = plots.plots.lock().ok().and_then(|mut p| p.take());
                    let frame = capture.and_then(|c| c.render(reuse));
                    if !alive.load(Ordering::Acquire) || ready.try_send(frame).is_err() {
                        break;
                    }
                    // No pointers in this message. A closed/reopened tool can
                    // only read results from its own current worker.
                    wake();
                }
            })
            .ok()?;
        Some(Self {
            jobs,
            results,
            active,
            spare,
        })
    }
    pub fn request(&self) -> Request {
        Request {
            jobs: self.jobs.clone(),
            active: self.active.clone(),
            spare: self.spare.clone(),
        }
    }
    /// Hand back a frame the inspector no longer shows.
    pub fn recycle(&self, frame: Frame) {
        if let Ok(mut pixels) = self.spare.pixels.lock() {
            *pixels = Some(frame.bytes);
        }
        if let Ok(mut plots) = self.spare.plots.lock() {
            *plots = Some(frame.plots);
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}
impl Request {
    pub fn submit(self, p: Option<&Player>) {
        let spare = self.spare.clone();
        self.deliver(|| {
            let buffer = spare
                .pixels
                .lock()
                .ok()
                .and_then(|mut v| v.take())
                .unwrap_or_default();
            p.and_then(|p| capture(p, buffer))
        });
    }
    fn deliver(self, readback: impl FnOnce() -> Option<Capture>) {
        // A command queued before the inspector closed must not read back a
        // large frame afterward. A native call already underway is allowed to
        // finish, but the unused copy won't reach the plot worker.
        if self.active.load(Ordering::Acquire) {
            let frame = readback();
            if self.active.load(Ordering::Acquire) {
                let _ = self.jobs.try_send(frame);
            }
        }
    }
}
struct Capture {
    bytes: Vec<u8>,
    bounds: Bounds,
    at: f64,
    started: Instant,
    cost: Duration,
    decoded_format: String,
    levels: [Option<u32>; 3],
}
impl Capture {
    fn render(self, reuse: Option<[Vec<u32>; 4]>) -> Option<Frame> {
        let mut frame = Frame::analyse_into(self.bytes, self.bounds, self.at, reuse)?;
        frame.capture_cost = self.cost;
        frame.started = self.started;
        frame.decoded_format = self.decoded_format;
        [frame.max_cll, frame.max_fall, frame.mastering_peak] = self.levels;
        Some(frame)
    }
}

pub const MAX_VIEW_PIXELS: usize = 9_000_000; // Includes 3440x1440 and DCI 4K.
pub const SIDE: usize = 256;
const SIZE: usize = SIDE * SIDE;
pub const OFF: u32 = 0x0a1019;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct Bounds {
    pub width: usize,
    pub height: usize,
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Bounds {
    fn read(p: &Player) -> Option<Self> {
        p.read_node("osd-dimensions", |node| {
            let n = |field| node.item(field)?.integer();
            let (w, h) = (n("w")?, n("h")?);
            if !(2..=8192).contains(&w)
                || !(2..=8192).contains(&h)
                || w * h > MAX_VIEW_PIXELS as i64
            {
                return None;
            }
            // Negative margins denote a zoomed/panned picture. Only analyse
            // its visible intersection with the output, never the hidden area.
            let margin = |field, v| Some(n(field)?.clamp(0, v) as usize);
            let (width, height) = (w as usize, h as usize);
            let b = Self {
                width,
                height,
                left: margin("ml", w)?,
                top: margin("mt", h)?,
                right: width - margin("mr", w)?,
                bottom: height - margin("mb", h)?,
            };
            (b.left < b.right && b.top < b.bottom).then_some(b)
        })?
    }
    fn picture_size(self) -> Option<(usize, usize)> {
        (self.left < self.right
            && self.top < self.bottom
            && self.right <= self.width
            && self.bottom <= self.height)
            .then(|| (self.right - self.left, self.bottom - self.top))
    }

    /// Strip the renderer margins from the retained capture without
    /// resampling. Keep Bounds in viewport coordinates for cursor hit tests.
    #[cfg(test)]
    pub fn picture_rows(self, bytes: &[u8], stride: usize) -> Option<Vec<u8>> {
        let mut tight = Vec::new();
        self.picture_rows_into(bytes, stride, &mut tight)?;
        Some(tight)
    }

    /// As `picture_rows`, refilling `tight` (whose allocation is reused).
    pub fn picture_rows_into(self, bytes: &[u8], stride: usize, tight: &mut Vec<u8>) -> Option<()> {
        let (w, h) = self.picture_size()?;
        let full_row = self.width.checked_mul(4)?;
        if stride < full_row || bytes.len() != self.height.checked_mul(stride)? {
            return None;
        }
        let start = self.top.checked_mul(stride)?;
        let bottom = self.bottom.checked_mul(stride)?;
        let rows = bytes.get(start..bottom)?;
        let a = self.left.checked_mul(4)?;
        let b = self.right.checked_mul(4)?;
        tight.clear();
        if a == 0 && b == stride {
            tight.extend_from_slice(rows);
            return Some(());
        }
        tight.reserve(w.checked_mul(h)?.checked_mul(4)?);
        for row in rows.chunks_exact(stride) {
            tight.extend_from_slice(row.get(a..b)?);
        }
        Some(())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn fits(&self, w: i32, h: i32) -> bool {
        self.width as i32 == w && self.height as i32 == h
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.left as i32..self.right as i32).contains(&x)
            && (self.top as i32..self.bottom as i32).contains(&y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn color(self) -> u32 {
        (u32::from(self.0) << 16) | (u32::from(self.1) << 8) | u32::from(self.2)
    }
    pub fn luma(self) -> u8 {
        // Rounded Rec.709 code luma, not linear light or IRE.
        ((2126 * u32::from(self.0) + 7152 * u32::from(self.1) + 722 * u32::from(self.2) + 5000)
            / 10_000) as u8
    }
    fn vector(self) -> (usize, usize) {
        let y = f32::from(self.luma());
        let cb = (f32::from(self.2) - y) / 1.8556;
        let cr = (f32::from(self.0) - y) / 1.5748;
        (
            (128. + 0.8 * cb).round() as usize,
            (128. - 0.8 * cr).round() as usize,
        )
    }
}

pub struct Frame {
    pub started: Instant,
    pub capture_cost: Duration,
    pub at: f64,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub bounds: Bounds,
    bytes: Vec<u8>,
    pub plots: [Vec<u32>; 4],
    pub mean: u8,
    pub peak: u8,
    pub decoded_format: String,
    pub max_cll: Option<u32>,
    pub max_fall: Option<u32>,
    pub mastering_peak: Option<u32>,
}

const CHANNELS: [u32; 3] = [0xff5e73, 0x55efb6, 0x549aff];
fn light(px: &mut u32, ink: u32, amount: u32) {
    let mut out = 0;
    for shift in [0, 8, 16] {
        let channel = (ink >> shift) & 255;
        let previous = (*px >> shift) & 255;
        out |= (previous + channel * amount / 255).min(255) << shift;
    }
    *px = out;
}

fn charts() -> [Vec<u32>; 4] {
    let mut plots = std::array::from_fn(|_| vec![OFF; SIZE]);
    for i in 0..256 {
        for j in [0, 64, 128, 192, 255] {
            for k in [0, 1, 3] {
                plots[k][j * 256 + i] = 0x1d2c3c;
                plots[k][i * 256 + j] = 0x152130;
            }
        }
        plots[2][i * 256 + 128] = 0x203341;
        plots[2][128 * 256 + i] = 0x203341;
        for x in [85, 170] {
            plots[0][i * 256 + x] = 0x314151;
        }
    }
    for point in 0..1440 {
        let radians = std::f32::consts::TAU * point as f32 / 1440.;
        for distance in [60., 119.] {
            let x = (128. + radians.cos() * distance).round() as usize;
            let y = (128. + radians.sin() * distance).round() as usize;
            plots[2][y * 256 + x] = 0x263647;
        }
    }
    for c in [
        Rgb(255, 0, 0),
        Rgb(0, 255, 0),
        Rgb(0, 0, 255),
        Rgb(255, 255, 0),
        Rgb(255, 0, 255),
        Rgb(0, 255, 255),
    ] {
        let (x, y) = c.vector();
        for i in 0..=6 {
            for edge in [0, 6] {
                plots[2][(y - 3 + edge) * 256 + x - 3 + i] = c.color();
                plots[2][(y - 3 + i) * 256 + x - 3 + edge] = c.color();
            }
        }
    }
    plots
}

impl Frame {
    #[cfg(all(test, target_os = "linux"))]
    pub fn for_test(plots: [Vec<u32>; 4]) -> Self {
        Self {
            started: Instant::now(),
            capture_cost: Duration::ZERO,
            at: 0.,
            bounds: Bounds {
                width: 2,
                height: 2,
                left: 0,
                top: 0,
                right: 2,
                bottom: 2,
            },
            bytes: Vec::new(),
            plots,
            mean: 0,
            peak: 0,
            decoded_format: String::new(),
            max_cll: None,
            max_fall: None,
            mastering_peak: None,
        }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn rgb(&self, x: i32, y: i32) -> Option<Rgb> {
        if !self.bounds.contains(x, y) {
            return None;
        }
        let (w, _) = self.bounds.picture_size()?;
        let offset = ((y as usize - self.bounds.top) * w + x as usize - self.bounds.left) * 4;
        Some(Rgb(
            self.bytes[offset + 2],
            self.bytes[offset + 1],
            self.bytes[offset],
        ))
    }
    #[cfg(test)]
    fn analyse(bytes: Vec<u8>, bounds: Bounds, at: f64) -> Option<Self> {
        Self::analyse_into(bytes, bounds, at, None)
    }
    fn analyse_into(
        bytes: Vec<u8>,
        bounds: Bounds,
        at: f64,
        reuse: Option<[Vec<u32>; 4]>,
    ) -> Option<Self> {
        let (w, h) = bounds.picture_size()?;
        if w.checked_mul(h)?.checked_mul(4)? != bytes.len() {
            return None;
        }
        // The color references and graticules do not change per frame.
        // Redraw them into recycled plot buffers rather than allocating.
        static GRID: OnceLock<[Vec<u32>; 4]> = OnceLock::new();
        let grid = GRID.get_or_init(charts);
        let mut plots = match reuse {
            Some(mut old) if old.iter().all(|p| p.len() == SIZE) => {
                for (plot, clean) in old.iter_mut().zip(grid) {
                    plot.copy_from_slice(clean);
                }
                old
            }
            _ => grid.clone(),
        };
        let mut counts = [[0u32; 256]; 3];
        let mut sum = 0u32;
        let mut peak = 0;
        // A stratified grid keeps per-sample work bounded at 36,864 pixels,
        // independent of video resolution; the cursor still sees the exact pixel.
        let (cols, rows) = (w.min(256), h.min(144));
        for j in 0..rows {
            let y = (2 * j + 1) * h / (2 * rows);
            for i in 0..cols {
                let x = (2 * i + 1) * w / (2 * cols);
                let k = (y * w + x) * 4;
                let c = Rgb(bytes[k + 2], bytes[k + 1], bytes[k]);
                let luma = c.luma();
                sum += u32::from(luma);
                peak = peak.max(luma);
                let col = i * 256 / cols;
                for (ch, n) in [c.0, c.1, c.2].into_iter().enumerate() {
                    let x = (col + ch * 256) / 3;
                    light(
                        &mut plots[0][(255 - n as usize) * 256 + x],
                        CHANNELS[ch],
                        54,
                    );
                    counts[ch][n as usize] += 1;
                }
                light(
                    &mut plots[1][(255 - luma as usize) * 256 + col],
                    0x9affec,
                    88,
                );
                let (u, v) = c.vector();
                light(&mut plots[2][v * 256 + u], c.color() | 0x303030, 80);
            }
        }
        // Retain shadow detail alongside very tall bins with a log density scale.
        let largest = *counts.iter().flatten().max()?;
        let scale = 255. / (largest as f32).ln_1p();
        for (ch, channel) in counts.iter().enumerate() {
            for (x, &count) in channel.iter().enumerate().filter(|&(_, n)| *n != 0) {
                let level = ((count as f32).ln_1p() * scale).round() as usize;
                for i in 0..=level.min(255) {
                    light(
                        &mut plots[3][(255 - i) * 256 + x],
                        CHANNELS[ch],
                        if i == level { 221 } else { 79 },
                    );
                }
            }
        }
        Some(Self {
            started: Instant::now(),
            capture_cost: Duration::ZERO,
            at,
            bounds,
            bytes,
            plots,
            peak,
            mean: (sum / (cols * rows) as u32) as u8,
            decoded_format: String::new(),
            max_cll: None,
            max_fall: None,
            mastering_peak: None,
        })
    }
}

fn capture(p: &Player, mut bytes: Vec<u8>) -> Option<Capture> {
    let started = Instant::now();
    let b = Bounds::read(p)?;
    // Some libmpv builds omit video-pts. The tool displays the playback
    // position at capture, never a guaranteed frame-accurate source PTS.
    let at = p.number("video-pts").or_else(|| p.number("time-pos"))?;
    if p.flag("seeking") {
        return None;
    }
    p.scope_picture(b, &mut bytes)?;
    if Bounds::read(p)? != b || p.flag("seeking") {
        return None;
    }
    // Optional signal descriptors. Never substitute the 8-bit sample peak
    // for absent HDR10 metadata or the physical brightness of the display.
    // The decoder's raw tagged params do not substitute libmpv's inferred
    // PQ default (10000 cd/m²) for absent authored mastering metadata.
    // Keep a single property call rather than a round trip per field.
    let (decoded_format, levels) = p
        .read_node("video-dec-params", |node| {
            let metadata = |field| {
                node.item(field)
                    .and_then(|v| v.real())
                    .filter(|n| *n > 0. && *n <= 10_000.)
                    .map(|n| n.round() as u32)
            };
            let text = |field| node.item(field).and_then(|v| v.as_str());
            let decoded = text("hw-pixelformat")
                .filter(|s| !s.is_empty() && *s != "unknown")
                .or_else(|| text("pixelformat"))
                .unwrap_or_default()
                .to_owned();
            (decoded, ["max-cll", "max-fall", "max-luma"].map(metadata))
        })
        .unwrap_or_default();
    Some(Capture {
        bytes,
        bounds: b,
        at,
        started,
        cost: started.elapsed(),
        decoded_format,
        levels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_inspector_before_a_queued_readback_prevents_the_copy() {
        let worker = Worker::start(|| {}).unwrap();
        let request = worker.request();
        drop(worker);
        request.deliver(|| panic!("an abandoned request tried to read the GPU"));
    }

    #[test]
    fn rendered_pixel_domain_is_distinct_and_cursor_obeys_letterbox() {
        let viewport = Bounds {
            width: 200,
            height: 160,
            left: 20,
            right: 180,
            top: 35,
            bottom: 125,
        };
        let mut pixels = vec![0; 200 * 160 * 4];
        for y in 35..125 {
            for x in 20..180 {
                pixels[(y * 200 + x) * 4 + 2] = 255;
            }
        }
        let active = viewport.picture_rows(&pixels, 200 * 4).unwrap();
        assert_eq!(active.len(), 160 * 90 * 4);
        let mut f = Frame::analyse(active, viewport, 2.5).unwrap();
        for (x, y) in [(19, 35), (180, 124), (20, 34), (20, 125), (-1, 40)] {
            assert_eq!(f.rgb(x, y), None);
        }
        for (x, y) in [(20, 35), (179, 124)] {
            assert_eq!(f.rgb(x, y), Some(Rgb(255, 0, 0)));
        }
        assert_eq!((f.mean, f.peak, f.max_cll), (54, 54, None));
        assert_eq!(f.plots[0].len(), SIZE);
        assert_ne!(f.plots[0][42], f.plots[0][122]);
        assert!(f.plots[3][255] >> 16 > 180);
        let offset = ((79 - 35) * 160 + 98 - 20) * 4;
        f.bytes[offset..offset + 4].copy_from_slice(&[225, 140, 67, 0]);
        assert_eq!(f.rgb(98, 79).unwrap().color(), 0x438ce1);
        assert!(!viewport.fits(199, 160));
        assert!(Frame::analyse(vec![0; 4], viewport, 2.5).is_none());
    }

    #[test]
    fn odd_picture_margins_and_padding_keep_exact_pixel_addresses() {
        let bounds = Bounds {
            width: 9,
            height: 6,
            left: 1,
            right: 8,
            top: 2,
            bottom: 5,
        };
        let stride = 9 * 4 + 12;
        let mut raw = vec![237; stride * 6];
        for y in 0..6 {
            for x in 0..9 {
                raw[y * stride + x * 4..y * stride + x * 4 + 4]
                    .copy_from_slice(&[x as u8, 0, y as u8, 0]);
            }
        }
        let packed = bounds.picture_rows(&raw, stride).unwrap();
        assert_eq!(packed.len(), 7 * 3 * 4);
        assert!(bounds.picture_rows(&raw[..raw.len() - 1], stride).is_none());
        let f = Frame::analyse(packed, bounds, 0.).unwrap();
        for x in 1..8 {
            for y in 2..5 {
                assert_eq!(f.rgb(x, y), Some(Rgb(y as u8, 0, x as u8)));
            }
        }
        let full = Bounds {
            left: 0,
            right: 9,
            top: 2,
            bottom: 5,
            ..bounds
        };
        // No margins to trim horizontally, and no padding: one copy.
        let raw = vec![32; 9 * 4 * 6];
        assert_eq!(full.picture_rows(&raw, 9 * 4).unwrap(), vec![32; 9 * 4 * 3]);
    }

    #[test]
    fn code_luma_and_vectors_have_known_endpoints() {
        assert_eq!(Rgb(255, 255, 255).luma(), 255);
        assert_eq!(Rgb(0, 0, 0).luma(), 0);
        assert_eq!(Rgb(0, 255, 0).luma(), 182);
        assert_eq!(Rgb(12, 12, 12).vector(), (128, 128));
        assert_eq!(Rgb(255, 0, 0).vector(), (105, 26));
        for r in [0, 255] {
            for g in [0, 255] {
                for b in [0, 255] {
                    let (x, y) = Rgb(r, g, b).vector();
                    assert!(x < 256 && y < 256);
                }
            }
        }
    }
}
