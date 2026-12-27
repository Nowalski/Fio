//! Timeline hover previews, as on Windows. A separate, silent, headless
//! decoder on its own thread shows a small frame for the time under the
//! pointer. Local SDR video only; nothing is saved, and the decoder closes
//! after a few idle seconds.
use super::{Desktop, model};
use crate::mpv::{Api, EndFile, Player};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

/// Pointer rest before a frame is decoded.
const DWELL: Duration = Duration::from_millis(120);
/// Longest wait for one frame, enough for a network mount.
const BUDGET: Duration = Duration::from_millis(2500);
const IDLE: Duration = Duration::from_secs(6);
const CACHE: usize = 12;
/// Previews snap to this step, so nearby hovers reuse a frame.
const STEP_MS: u64 = 1000;

pub(super) struct Frame {
    w: i32,
    h: i32,
    bytes: Vec<u8>,
}

struct Request {
    generation: u64,
    file: PathBuf,
    ms: u64,
}

enum Outcome {
    Frame(Frame),
    /// Not this time (slow read, seek landed elsewhere).
    Miss,
    /// This file can't be previewed (HDR, no video, unreadable).
    Never,
}

struct Lane {
    ask: mpsc::Sender<Request>,
    reply: mpsc::Receiver<(u64, u64, Outcome)>,
}

#[derive(Default)]
pub(super) struct Preview {
    lane: Option<Lane>,
    /// Bumped for each opened file; stale replies are dropped.
    generation: u64,
    /// Hovered time in ms, pointer x, and when it started.
    hover: Option<(u64, i32, Instant)>,
    asked: Option<u64>,
    /// The last time that could not be decoded; not asked again while hovered.
    missed: Option<u64>,
    shown: Option<u64>,
    cache: VecDeque<(u64, Arc<Frame>)>,
    never: bool,
}

fn sdr(gamma: &str) -> bool {
    matches!(
        gamma,
        "bt.1886" | "bt.709" | "srgb" | "gamma2.2" | "gamma2.4" | "bt.470m" | "bt.470bg"
    )
}

fn worker(ask: mpsc::Receiver<Request>, reply: mpsc::Sender<(u64, u64, Outcome)>) {
    let mut decoder: Option<(Player, u64)> = None;
    loop {
        let wait = if decoder.is_some() {
            ask.recv_timeout(IDLE)
        } else {
            ask.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };
        let mut request = match wait {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                decoder = None;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        // Only the newest hover matters.
        while let Ok(newer) = ask.try_recv() {
            request = newer;
        }
        let outcome = decode(&mut decoder, &request);
        if matches!(outcome, Outcome::Never | Outcome::Miss) {
            decoder = None;
        }
        if reply
            .send((request.generation, request.ms, outcome))
            .is_err()
        {
            return;
        }
        unsafe { super::ffi::g_main_context_wakeup(std::ptr::null_mut()) }
    }
}

fn decode(decoder: &mut Option<(Player, u64)>, request: &Request) -> Outcome {
    let at = request.ms as f64 / 1000.;
    let same = decoder
        .as_ref()
        .is_some_and(|(_, g)| *g == request.generation);
    if !same {
        *decoder = None;
        let Ok(player) = Api::load().and_then(Player::new_preview) else {
            return Outcome::Never;
        };
        *decoder = Some((player, request.generation));
    }
    let Some((p, _)) = decoder.as_ref() else {
        return Outcome::Never;
    };
    // Don't take the previous operation's queued events for this one.
    for _ in 0..128 {
        if unsafe { (*(p.api.mpv_wait_event)(p.raw, 0.)).id } == 0 {
            break;
        }
    }
    let started = if same {
        p.command(&["seek", &format!("{at:.3}"), "absolute+exact"])
    } else {
        p.open_preview(&request.file, at).map(|_| ())
    };
    if started.is_err() {
        return if same { Outcome::Miss } else { Outcome::Never };
    }
    let limit = Instant::now() + BUDGET;
    let mut loaded = same;
    let mut rendered = false;
    while Instant::now() < limit {
        let event = unsafe { &*(p.api.mpv_wait_event)(p.raw, 0.05) };
        match event.id {
            // END_FILE with an error: unreadable or unsupported.
            7 if !event.data.is_null() => {
                if unsafe { (*event.data.cast::<EndFile>()).reason } == 4 {
                    return Outcome::Never;
                }
            }
            8 => loaded = true,
            21 if loaded => {
                rendered = true;
                break;
            }
            _ => {}
        }
    }
    if !rendered || p.flag("seeking") {
        return Outcome::Miss;
    }
    if !sdr(&p.get("video-params/gamma")) {
        return Outcome::Never;
    }
    if p.number("time-pos").is_none_or(|t| (t - at).abs() > 1.5) {
        return Outcome::Miss;
    }
    match p.preview_picture() {
        Ok((w, h, bytes)) => Outcome::Frame(Frame { w, h, bytes }),
        Err(_) => Outcome::Miss,
    }
}

impl Desktop {
    fn preview_file(&self) -> Option<PathBuf> {
        (self.loaded && self.can_seek() && self.tracks.video && !self.preview.never)
            .then(|| self.local().map(PathBuf::from))
            .flatten()
    }

    /// Pointer moved over the seek bar (`None` when it leaves).
    pub(super) fn preview_hover(&mut self, at: Option<(f64, i32)>) {
        match at.filter(|_| self.can_seek()) {
            Some((fraction, _)) => {
                let time = self.view_time(fraction).max(0.);
                self.ui.seek_tip(&self.hover_caption(time));
            }
            None => self.ui.seek_tip("Seek through video"),
        }
        let Some((fraction, x)) = at.filter(|_| self.preview_file().is_some()) else {
            self.preview.hover = None;
            self.preview.shown = None;
            self.ui.preview_hide();
            return;
        };
        let ms = (self.view_time(fraction) * 1000.).max(0.) as u64;
        let ms = (ms / STEP_MS) * STEP_MS;
        if self
            .preview
            .hover
            .is_some_and(|(m, hx, _)| m == ms && hx == x)
        {
            return;
        }
        let since = match self.preview.hover {
            Some((m, _, t)) if m == ms => t,
            _ => {
                // Wake the loop when the dwell ends, not on the next tick.
                unsafe {
                    super::ffi::g_timeout_add(
                        DWELL.as_millis() as u32 + 1,
                        dwell_over,
                        std::ptr::null_mut(),
                    );
                }
                Instant::now()
            }
        };
        self.preview.hover = Some((ms, x, since));
        if let Some(frame) = self.preview_cached(ms) {
            self.preview_present(ms, x, &frame);
        } else if self.preview.shown.is_some() {
            // Keep the last frame while the new one decodes, but at the
            // pointer and with the time under it.
            let caption = self.hover_caption(ms as f64 / 1000.);
            self.ui.preview_move(x, &caption);
        }
    }

    fn preview_cached(&self, ms: u64) -> Option<Arc<Frame>> {
        self.preview
            .cache
            .iter()
            .find(|(m, _)| *m == ms)
            .map(|(_, f)| f.clone())
    }

    /// "1:02:03 · Chapter name", or just the time without a named chapter.
    fn hover_caption(&self, time: f64) -> String {
        let clock = model::clock(time);
        self.tracks
            .chapters
            .iter()
            .rev()
            .find(|(start, name)| *start <= time && !name.trim().is_empty())
            .map_or(clock.clone(), |(_, name)| {
                format!("{clock}  ·  {}", name.trim())
            })
    }

    fn preview_present(&mut self, ms: u64, x: i32, frame: &Frame) {
        self.preview.shown = Some(ms);
        let time = self.hover_caption(ms as f64 / 1000.);
        self.ui
            .preview_show(frame.w, frame.h, &frame.bytes, &time, x);
    }

    /// Called from the tick: collect frames and ask for the hovered one.
    pub(super) fn preview_poll(&mut self) {
        if let Some(lane) = &self.preview.lane {
            let replies: Vec<_> = lane.reply.try_iter().collect();
            for (generation, ms, outcome) in replies {
                if self.preview.asked == Some(ms) {
                    self.preview.asked = None;
                }
                if generation != self.preview.generation {
                    continue;
                }
                match outcome {
                    Outcome::Frame(frame) => {
                        let frame = Arc::new(frame);
                        self.preview.cache.push_front((ms, frame.clone()));
                        self.preview.cache.truncate(CACHE);
                        if let Some((hover, x, _)) = self.preview.hover
                            && hover == ms
                        {
                            self.preview_present(ms, x, &frame);
                        }
                    }
                    Outcome::Never => {
                        self.preview.never = true;
                        // Only the picture goes; the time stays as a tooltip.
                        self.preview.hover = None;
                        self.preview.shown = None;
                        self.ui.preview_hide();
                    }
                    Outcome::Miss => {
                        self.preview.missed = Some(ms);
                        // Don't leave another time's frame up.
                        if self.preview.hover.is_some_and(|(m, _, _)| m == ms) {
                            self.preview.shown = None;
                            self.ui.preview_hide();
                        }
                    }
                }
            }
        }
        let Some((ms, _, since)) = self.preview.hover else {
            return;
        };
        if since.elapsed() < DWELL
            || self.preview.asked.is_some()
            || self.preview.missed == Some(ms)
            || self.preview_cached(ms).is_some()
        {
            return;
        }
        let Some(file) = self.preview_file() else {
            return;
        };
        if self.preview.lane.is_none() {
            let (ask, asked) = mpsc::channel();
            let (answer, reply) = mpsc::channel();
            if std::thread::Builder::new()
                .name("fio-preview".into())
                .spawn(move || worker(asked, answer))
                .is_err()
            {
                self.preview.never = true;
                return;
            }
            self.preview.lane = Some(Lane { ask, reply });
        }
        let request = Request {
            generation: self.preview.generation,
            file,
            ms,
        };
        if self
            .preview
            .lane
            .as_ref()
            .is_some_and(|lane| lane.ask.send(request).is_ok())
        {
            self.preview.asked = Some(ms);
        } else {
            self.preview.lane = None;
        }
    }

    /// A new file: drop cached frames and stale requests.
    pub(super) fn preview_reset(&mut self) {
        self.preview.generation += 1;
        self.preview.cache.clear();
        self.preview.never = false;
        self.preview.asked = None;
        self.preview.missed = None;
        self.preview_hover(None);
    }
}

/// A one-shot timer: returning 0 removes it; the main loop then polls.
unsafe extern "C" fn dwell_over(_: super::ffi::Ptr) -> i32 {
    0
}
