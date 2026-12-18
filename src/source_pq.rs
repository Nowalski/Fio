//! Bounded source-domain HDR10 probe. It never reads monitor RGB, changes
//! playback, or retains decoded pixels beyond the open inspector.
use crate::mpv::{Api, EndFile, Player, StartFile};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub const EDGE: usize = 256;
pub fn supported_size(w: usize, h: usize) -> bool {
    (2..=4096).contains(&w) && (2..=2160).contains(&h) && w * h <= 9_000_000
}
// Pack raw 10-bit Y'CbCr planes into GBR without a matrix or level conversion.
// The temporary RGB labels are a transport mechanism solely for screenshot-raw
// in this headless analysis instance. There is no visible video output.
// The checked inverse packing recovers each integer code before the real matrix.
pub const FILTER: &str = concat!(
    "lavfi=[setparams=range=full,",
    "scale=iw:ih:flags=neighbor:in_range=full:out_range=full,setsar=1,",
    "format=pix_fmts=yuv444p10le,",
    "mergeplanes=format=gbrp10le:map0s=0:map0p=0:map1s=0:map1p=1:map2s=0:map2p=2,",
    "setparams=range=full:color_primaries=bt709:color_trc=iec61966-2-1:colorspace=gbr]"
);
#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    Limited,
    Full,
}
const KR: f64 = 0.2627;
const KB: f64 = 0.0593;
const KG: f64 = 1.0 - KR - KB;

// ITU-R BT.2100-3 Table 4, SMPTE ST 2084 EOTF (absolute cd/m²).
fn pq(v: f64) -> f64 {
    let a = v.clamp(0., 1.).powf(32. / 2523.);
    let m = (a - 3424. / 4096.).max(0.) / (2413. / 128. - 2392. / 128. * a);
    10_000. * m.powf(16384. / 2610.)
}
fn luminance(y: u16, cb: u16, cr: u16, range: Range) -> f64 {
    let (lo, span, chroma) = match range {
        Range::Limited => (64., 876., 896.),
        Range::Full => (0., 1023., 1023.),
    };
    let y = (f64::from(y) - lo) / span;
    let cb = (f64::from(cb) - 512.) / chroma;
    let cr = (f64::from(cr) - 512.) / chroma;
    let r = y + 2. * (1. - KR) * cr;
    let b = y + 2. * (1. - KB) * cb;
    let g = (y - KR * r - KB * b) / KG;
    KR * pq_lut(r) + KG * pq_lut(g) + KB * pq_lut(b)
}
fn pq_lut(v: f64) -> f64 {
    use std::sync::OnceLock;
    const DIVISIONS: usize = 65536;
    static TABLE: OnceLock<Vec<f64>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..=DIVISIONS)
            .map(|i| pq(i as f64 / DIVISIONS as f64))
            .collect()
    });
    let pos = v.clamp(0., 1.) * DIVISIONS as f64;
    let i = (pos as usize).min(DIVISIONS - 1);
    table[i] + (pos - i as f64) * (table[i + 1] - table[i])
}
fn unpack(sample: &[u8]) -> Option<(u16, u16, u16)> {
    let code = |i: usize| {
        let q = u32::from(u16::from_le_bytes([sample[i], sample[i + 1]]));
        let expanded = ((q * 1023 + 32767) / 65535) as u16;
        let reference = (u32::from(expanded) * 65535 + 511) / 1023;
        (q.abs_diff(reference) <= 1).then_some(expanded)
    };
    // Reject conversions that did not preserve the packed 10-bit code lattice.
    Some((code(2)?, code(4)?, code(0)?))
}
pub struct Frame {
    pub at: f64,
    pub avg: f64,
    pub peak: f64,
    pub min: f64,
    pub dims: (usize, usize),
    pub waveform: Vec<u32>,
    pub histogram: Vec<u32>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pixels: Vec<f32>,
    display_rotation: Option<i64>,
}
impl Frame {
    fn analyse(
        raw: &[u8],
        stride: usize,
        w: usize,
        h: usize,
        range: Range,
        at: f64,
        wanted: impl Fn() -> bool,
    ) -> Option<Self> {
        if !supported_size(w, h) || stride < w * 8 || stride.checked_mul(h)? != raw.len() {
            return None;
        }
        // A small fixed-cost sample only chooses the arithmetic path; all
        // pixels still contribute exactly to either result.
        let neutral = (0..4)
            .flat_map(|j| (0..32).map(move |i| (i, j)))
            .filter(|&(i, j)| {
                let offset = j * (h - 1) / 3 * stride + i * (w - 1) / 31 * 8;
                let p = &raw[offset..offset + 8];
                unpack(p).is_some_and(|(_, cb, cr)| cb == 512 && cr == 512)
            })
            .count()
            >= 64;
        if neutral {
            Self::analyse_packed::<true>(raw, stride, w, h, range, at, wanted)
        } else {
            Self::analyse_packed::<false>(raw, stride, w, h, range, at, wanted)
        }
    }

    fn analyse_packed<const NEUTRAL: bool>(
        raw: &[u8],
        stride: usize,
        w: usize,
        h: usize,
        range: Range,
        at: f64,
        wanted: impl Fn() -> bool,
    ) -> Option<Self> {
        let mut pixels = Vec::with_capacity(w * h);
        let mut sum = 0.;
        let mut peak: f64 = 0.;
        let mut min: f64 = 10_000.;
        let stops: [f64; EDGE] = std::array::from_fn(|j| pq(j as f64 / (EDGE - 1) as f64));
        let mut wave = vec![0u32; EDGE * EDGE];
        let mut hist = [0u32; EDGE];
        let columns: Vec<_> = if NEUTRAL {
            (0..w).map(|x| x * EDGE / w).collect()
        } else {
            Vec::new()
        };
        let level_of = |n| stops.partition_point(|&stop| stop <= n).saturating_sub(1);
        // Neutral chroma has only 1024 possible luminance results. Compute
        // them with the same matrix and LUT as the general path.
        let neutral: [(f64, usize); 1024] = if NEUTRAL {
            std::array::from_fn(|y| {
                let n = luminance(y as u16, 512, 512, range);
                (n, level_of(n))
            })
        } else {
            [(0., 0); 1024]
        };
        for row in raw.chunks_exact(stride) {
            if !wanted() {
                return None;
            }
            let packed = row[..w * 8].as_chunks::<8>().0;
            for (x, pixel) in packed.iter().enumerate() {
                let (y, cb, cr) = unpack(pixel)?;
                let (n, level) = if NEUTRAL && cb == 512 && cr == 512 {
                    neutral[usize::from(y)]
                } else {
                    let n = luminance(y, cb, cr, range);
                    (n, level_of(n))
                };
                sum += n;
                peak = peak.max(n);
                min = min.min(n);
                pixels.push(n as f32);
                let column = if NEUTRAL { columns[x] } else { x * EDGE / w };
                wave[(EDGE - 1 - level) * EDGE + column] += 1;
                hist[level] += 1;
            }
        }
        let background = if cfg!(test) {
            0x0a1019
        } else {
            crate::scopes::OFF
        };
        let signal = |density: u32, high: f64| {
            if density == 0 {
                return background;
            }
            let v = (f64::from(density).ln_1p() * 207. / high.max(1.))
                .round()
                .min(207.) as u32;
            ((28 + v / 3) << 16) | ((56 + v * 93 / 100) << 8) | (63 + v * 9 / 10)
        };
        let whigh = f64::from(wave.iter().copied().max()?).ln_1p();
        let waveform = wave
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                if d == 0 && (i % EDGE).is_multiple_of(64) {
                    0x192531
                } else {
                    signal(d, whigh)
                }
            })
            .collect();
        let hhigh = f64::from(hist.iter().copied().max()?).ln_1p();
        let mut histogram = vec![background; EDGE * EDGE];
        for (x, d) in hist.into_iter().enumerate().filter(|(_, d)| *d != 0) {
            let rows = (f64::from(d).ln_1p() * (EDGE - 1) as f64 / hhigh).round() as usize;
            for y in 0..=rows.min(EDGE - 1) {
                histogram[(EDGE - 1 - y) * EDGE + x] = signal(d, hhigh);
            }
        }
        Some(Self {
            at,
            avg: sum / (w * h) as f64,
            peak,
            min,
            dims: (w, h),
            pixels,
            waveform,
            histogram,
            display_rotation: None,
        })
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn point_in_picture(&self, u: f64, v: f64) -> Option<f32> {
        // The normal player applies the container's display rotation. The
        // packed source decoder keeps original raster coordinates.
        let (u, v) = match self.display_rotation?.rem_euclid(360) {
            0 => (u, v),
            90 => (v, 1. - u),
            180 => (1. - u, 1. - v),
            270 => (1. - v, u),
            _ => return None,
        };
        self.point(u, v)
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    fn point(&self, u: f64, v: f64) -> Option<f32> {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        let (w, h) = self.dims;
        let x = (u * w as f64) as usize;
        let y = (v * h as f64) as usize;
        self.pixels.get(y * w + x).copied()
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Progress {
    #[default]
    Opening = 0,
    Decoding = 1,
    Measuring = 2,
}
impl Progress {
    pub fn from_byte(value: u8) -> Self {
        match value {
            1 => Self::Decoding,
            2 => Self::Measuring,
            _ => Self::Opening,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureError {
    Cancelled,
    Unsupported(&'static str),
    Retry(&'static str),
}

pub fn measure(
    path: &Path,
    at: f64,
    wanted: impl Fn() -> bool,
    stage: impl Fn(Progress),
) -> Result<Frame, MeasureError> {
    use MeasureError::{Cancelled, Retry, Unsupported};
    if !wanted() {
        return Err(Cancelled);
    }
    if !at.is_finite() || at < 0. {
        return Err(Retry("Choose a stable paused frame, then try again."));
    }
    let p = Player::new_pq_probe(Api::load().map_err(|_| Retry("Media engine unavailable."))?)
        .map_err(|_| Retry("The source analysis backend is unavailable."))?;
    if !wanted() {
        return Err(Cancelled);
    }
    stage(Progress::Decoding);
    let expected = p
        .open_preview(path, at)
        .map_err(|_| Retry("Could not open the local source for analysis."))?;
    let mut started = false;
    let mut loaded = false;
    let mut rendered = false;
    // Wait is bounded. Native init, an in-flight readback and shutdown can
    // take longer; they are confined to this single background worker.
    let deadline = Instant::now() + Duration::from_millis(2200);
    while wanted() && Instant::now() < deadline {
        let Some(event) = (unsafe { (p.api.mpv_wait_event)(p.raw, 0.016).as_ref() }) else {
            return Err(Retry("The source decoder did not respond."));
        };
        match event.id {
            6 if !event.data.is_null() => {
                started = unsafe { (*event.data.cast::<StartFile>()).entry } == expected;
            }
            7 if !event.data.is_null() => {
                let end = unsafe { &*event.data.cast::<EndFile>() };
                if end.entry == expected && matches!(end.reason, 4 | 5) {
                    return Err(Retry("The source decoder could not reach that frame."));
                }
            }
            8 if started => loaded = true,
            21 if loaded => {
                rendered = true;
                break;
            }
            1 => return Err(Retry("The source decoder stopped.")),
            _ => {}
        }
    }
    if !wanted() {
        return Err(Cancelled);
    }
    if !rendered || p.flag("seeking") || Instant::now() >= deadline {
        return Err(Retry("Source frame not ready. Try a nearby paused frame."));
    }
    if p.get("video-dec-params/gamma") != "pq" || p.get("video-dec-params/primaries") != "bt.2020" {
        return Err(Unsupported("This source is not tagged BT.2020 PQ."));
    }
    if p.get("video-dec-params/colormatrix") != "bt.2020-ncl" {
        return Err(Unsupported(
            "Requires the BT.2020 non-constant-luminance matrix.",
        ));
    }
    if p.get("video-dec-params/pixelformat") != "yuv420p10" {
        return Err(Unsupported("Requires decoded 10-bit 4:2:0 video."));
    }
    let range = match p.get("video-dec-params/colorlevels").as_str() {
        "limited" => Range::Limited,
        "full" => Range::Full,
        _ => return Err(Unsupported("The source signal levels are unknown.")),
    };
    if p.read_node("track-list", |tracks| {
        tracks
            .array()
            .iter()
            .filter(|t| {
                t.item("type").and_then(|n| n.as_str()) == Some("video")
                    && !t.item("albumart").is_some_and(|n| n.flag())
            })
            .count()
    }) != Some(1)
    {
        return Err(Unsupported("Requires exactly one video track."));
    }
    if p.get("video-out-params/pixelformat") != "gbrp10" {
        return Err(Unsupported("Could not verify the packed source format."));
    }
    let pos = p
        .number("video-pts")
        .or_else(|| p.number("time-pos"))
        .filter(|v| (*v - at).abs() <= 0.0005)
        .ok_or(Retry(
            "The sampled time did not match. Step to a frame and try again.",
        ))?;
    let (w, h, rotation) = p
        .read_node("video-dec-params", |node| {
            let n = |k| usize::try_from(node.item(k)?.integer()?).ok();
            Some((
                n("w")?,
                n("h")?,
                node.item("rotate").and_then(|val| val.integer()),
            ))
        })
        .flatten()
        .filter(|(w, h, _)| supported_size(*w, *h))
        .ok_or(Unsupported(
            "Source analysis requires a picture up to 4096 × 2160.",
        ))?;
    if !wanted() {
        return Err(Cancelled);
    }
    stage(Progress::Measuring);
    // Analyse this bounded software frame without copying a 4K RGBA16 buffer.
    // The headless decoder and renderer are not shared with playback.
    let result = p.with_pq_picture(w, h, |stride, data| {
        let mut frame = Frame::analyse(data, stride, w, h, range, pos, &wanted)?;
        frame.display_rotation = rotation;
        Some(frame)
    });
    if !wanted() {
        Err(Cancelled)
    } else {
        result.ok_or(Retry("Could not verify decoded source pixels."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn st2084_reference_levels() {
        for (cv, expected) in [
            (0., 0.),
            (0.5080784215, 100.),
            (0.7518270962, 1000.),
            (1., 10000.),
        ] {
            assert!((pq(cv) - expected).abs() < 0.00001);
        }
        assert!((luminance(509, 512, 512, Range::Limited) - 100.).abs() < 1.);
        assert!((luminance(520, 512, 512, Range::Full) - 100.).abs() < 1.);
    }
    #[test]
    fn packs_every_code_and_preserves_distinct_chroma() {
        for c in 0..=1023u16 {
            let x = ((u32::from(c) * 65535 + 511) / 1023) as u16;
            let [lo, hi] = x.to_le_bytes();
            assert_eq!(unpack(&[lo, hi, lo, hi, lo, hi, 255, 255]), Some((c, c, c)));
        }
        assert!(unpack(&[0, 0, 12, 0, 0, 0, 255, 255]).is_none());
        let a = luminance(509, 512, 512, Range::Limited);
        assert!((luminance(509, 407, 634, Range::Limited) - a).abs() > 5.);
    }
    #[test]
    fn full_frame_picks_a_one_pixel_highlight_between_grid_points() {
        let (w, h) = (320, 180);
        let mut raw = Vec::new();
        for i in 0..w * h {
            let y = if i == w + 1 {
                855
            } else if i % w < w / 2 {
                64
            } else {
                509
            };
            for c in [512u32, y, 512, 1023] {
                raw.extend_from_slice(&(((c * 65535 + 511) / 1023) as u16).to_le_bytes());
            }
        }
        let f = Frame::analyse(&raw, w * 8, w, h, Range::Limited, 0.5, || true).unwrap();
        assert_eq!(f.min, 0.);
        assert!((f.peak - luminance(855, 512, 512, Range::Limited)).abs() < 1e-7);
        assert!(
            (f64::from(f.point(1.5 / w as f64, 1.5 / h as f64).unwrap()) - f.peak).abs() < 0.001
        );
        assert_eq!(f.point(1., 0.), None);
        assert_eq!(f.point(f64::NAN, 0.), None);
        assert_ne!(f.waveform, f.histogram);
        assert!(Frame::analyse(&raw, w * 8, w, h, Range::Limited, 0.5, || false).is_none());
    }
    #[test]
    fn cancels_after_starting_rows_and_never_returns_partial_luminance() {
        use std::cell::Cell;
        const W: usize = 128;
        const H: usize = 80;
        let mut raw = Vec::with_capacity(W * H * 8);
        for _ in 0..W * H {
            // Valid expanded 512 for all three packed 10-bit channels.
            raw.extend_from_slice(&[32, 128, 32, 128, 32, 128, 255, 255]);
        }
        let checked = Cell::new(0);
        let result = Frame::analyse(&raw, W * 8, W, H, Range::Limited, 0., || {
            checked.set(checked.get() + 1);
            checked.get() < 12
        });
        assert!(result.is_none());
        assert_eq!(checked.get(), 12);
    }

    #[test]
    fn container_rotation_maps_each_display_orientation_to_the_same_source_pixel() {
        let (w, h) = (4usize, 3usize);
        let mut f = Frame {
            at: 0.,
            avg: 0.,
            peak: 4000.,
            min: 0.,
            dims: (w, h),
            waveform: vec![],
            histogram: vec![],
            pixels: vec![0.; w * h],
            display_rotation: None,
        };
        f.pixels[w + 1] = 4000.;
        let (u, v) = (1.5 / w as f64, 1.5 / h as f64);
        assert_eq!(f.point_in_picture(u, v), None);
        for (r, x, y) in [
            (0, u, v),
            (90, 1. - v, u),
            (180, 1. - u, 1. - v),
            (270, v, 1. - u),
        ] {
            f.display_rotation = Some(r);
            assert_eq!(f.point_in_picture(x, y), Some(4000.));
        }
        f.display_rotation = Some(45);
        assert_eq!(f.point_in_picture(u, v), None);
    }
    #[test]
    fn interpolated_color_conversion_resolves_dark_and_bright_signals() {
        for c in [
            0.00273, 0.01453, 0.05027, 0.508011, 0.751822, 0.91207, 0.999953,
        ] {
            assert!(
                (pq_lut(c) - pq(c)).abs() < 0.0001,
                "{:?}",
                (c, pq_lut(c), pq(c))
            );
        }
    }
}
