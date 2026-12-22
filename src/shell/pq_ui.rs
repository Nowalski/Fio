//! Explicit source-domain snapshot, separate from the fast rendered scopes.
use super::*;
use crate::source_pq::{Frame, MeasureError, Progress};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

pub(super) const READY: u32 = WM_APP + 37;
pub(super) const FOOTER: i32 = 112;
fn units(v: f64) -> String {
    if v < 1. {
        format!("{v:.4}")
    } else {
        format!("{v:.1}")
    }
}

type Key = (u64, u64);
struct Job {
    key: Key,
    wanted: Arc<AtomicBool>,
    progress: Arc<AtomicU8>,
    result: Receiver<Result<Frame, MeasureError>>,
}
impl Job {
    fn wanted(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }
    fn cancel(&self) {
        self.wanted.store(false, Ordering::Release);
    }
    fn stage(&self) -> Progress {
        Progress::from_byte(self.progress.load(Ordering::Acquire))
    }
    fn poll(&self) -> Option<Result<Frame, MeasureError>> {
        match self.result.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(MeasureError::Retry("The analysis worker stopped.")))
            }
        }
    }
}
fn accepts(wanted: bool, job: Key, now: Option<Key>) -> bool {
    wanted && now == Some(job)
}

#[derive(Default)]
pub(super) struct HdrView {
    key: Option<Key>,
    frame: Option<Frame>,
    pending: Option<Job>,
    problem: Option<MeasureError>,
    phase: Progress,
    // A transport request precedes the next engine state. Never accept or
    // recapture the displayed old frame in that short interval.
    settling: Option<(Key, Instant)>,
}
impl Drop for HdrView {
    fn drop(&mut self) {
        if let Some(job) = &self.pending {
            job.cancel();
        }
    }
}
impl App {
    fn hdr_raw_key(&self) -> Option<Key> {
        if self.drawer != Drawer::Scopes || self.hdr_source_block().is_some() {
            return None;
        }
        let at = self.state.pts.unwrap_or(self.state.position);
        (self.state.paused
            && !self.state.seeking
            && !self.moving
            && self.drag.is_none()
            && !self.state.eof
            && at.is_finite()
            && at >= 0.
            && self.warned_position(at).is_none()
            && self.scope_windows_visible())
        .then_some((self.source_generation, at.to_bits()))
    }
    fn hdr_key(&self) -> Option<Key> {
        let key = self.hdr_raw_key()?;
        (!self
            .hdr
            .settling
            .is_some_and(|(old, at)| old == key && at.elapsed() < Duration::from_millis(300)))
        .then_some(key)
    }

    fn hdr_source_block(&self) -> Option<(&'static str, &'static str)> {
        if !self.scope_available() {
            return Some(("Open a local video to measure source nits.", ""));
        }
        match (self.info.transfer.as_str(), self.info.primaries.as_str()) {
            ("pq", "bt.2020") => {}
            ("pq", _) => {
                return Some((
                    "This PQ signal isn’t supported.",
                    "Source nits require tagged BT.2020 PQ.",
                ));
            }
            ("hlg", _) => {
                return Some((
                    "No absolute source nits for HLG.",
                    "The rendered scopes are still available.",
                ));
            }
            ("", _) | ("unknown", _) => {
                return Some((
                    "Source transfer is unknown.",
                    "Rendered levels are not measurements in nits.",
                ));
            }
            _ => {
                return Some((
                    "No absolute source nits for SDR.",
                    "The rendered scopes show 8-bit codes, not brightness.",
                ));
            }
        }
        if !usize::try_from(self.info.width)
            .ok()
            .zip(usize::try_from(self.info.height).ok())
            .is_some_and(|(w, h)| crate::source_pq::supported_size(w, h))
        {
            return Some((
                "This source is too large to measure.",
                "Requires a decoded picture up to 4096 × 2160.",
            ));
        }
        if self.source_identity.is_none() {
            return Some((
                "This source can’t be pinned for analysis.",
                "Open an ordinary local file before measuring.",
            ));
        }
        None
    }

    pub(super) fn hdr_measure_button(&self) -> Option<(&'static str, bool)> {
        let key = self.hdr_key()?;
        if let Some(pending) = &self.hdr.pending {
            return Some(if pending.key == key && pending.wanted() {
                ("Cancel", true)
            } else {
                ("Stopping…", false)
            });
        }
        if (self.hdr.key == Some(key) && self.hdr.frame.is_some())
            || matches!(self.hdr.problem, Some(MeasureError::Unsupported(_)))
        {
            return None;
        }
        Some((
            if matches!(self.hdr.problem, Some(MeasureError::Retry(_))) {
                "Try again"
            } else {
                "Measure paused frame"
            },
            true,
        ))
    }

    fn hdr_busy(&self) -> Option<(&'static str, &'static str, u8)> {
        let work = self.hdr.pending.as_ref()?;
        if !work.wanted() || Some(work.key) != self.hdr_key() {
            return self.hdr_key().map(|_| {
                (
                    "Stopping analysis…",
                    "Waiting for the source sampler to close.",
                    0,
                )
            });
        }
        Some(match work.stage() {
            Progress::Opening => (
                "Opening local source…",
                "Using a separate decoder. Playback is unchanged.",
                1,
            ),
            Progress::Decoding => (
                "Decoding paused frame…",
                "Matching the decoded frame to the paused time.",
                2,
            ),
            Progress::Measuring => (
                "Measuring source pixels…",
                "Calculating linear luminance before tone mapping.",
                3,
            ),
        })
    }

    fn hdr_title(&self) {
        if self.drawer != Drawer::Scopes {
            return;
        }
        let title = if let Some(f) = self.hdr_frame() {
            format!(
                "Video scopes · Source avg {}, peak {}, min {} cd/m² · Fio",
                units(f.avg),
                units(f.peak),
                units(f.min)
            )
        } else if let Some((stage, _, _)) = self.hdr_busy() {
            format!("Video scopes · {stage} · Fio")
        } else if let Some(problem) = self.hdr.problem {
            let next = match problem {
                MeasureError::Cancelled => "Measurement canceled",
                MeasureError::Unsupported(_) => "Source not supported",
                MeasureError::Retry(_) => "Frame measurement unavailable",
            };
            format!("Video scopes · {next} · Fio")
        } else {
            "Video scopes · Fio".into()
        };
        unsafe {
            SetWindowTextW(self.tool.hwnd, wide(&title).as_ptr());
        }
    }

    pub(super) fn hdr_cancel(&mut self) {
        let had_status = self.hdr.frame.is_some()
            || self.hdr.problem.is_some()
            || self.hdr.pending.as_ref().is_some_and(Job::wanted);
        if let Some(job) = &self.hdr.pending {
            job.cancel();
        }
        self.hdr.key = None;
        self.hdr.frame = None;
        self.hdr.problem = None;
        self.hdr.settling = None;
        if had_status && self.drawer == Drawer::Scopes {
            self.hdr_title();
            self.invalidate_scope_readout();
            self.repaint_tool();
        }
    }

    pub(super) fn hdr_transport_changed(&mut self) {
        if self.drawer != Drawer::Scopes
            || self.info.transfer != "pq"
            || (self.hdr.pending.as_ref().is_none_or(|p| !p.wanted())
                && self.hdr.frame.is_none()
                && self.hdr.problem.is_none())
        {
            return;
        }
        let key = self.hdr_raw_key();
        self.hdr_cancel();
        self.hdr.settling = key.map(|k| (k, Instant::now()));
        self.layout_tool();
    }

    pub(super) fn hdr_tick(&mut self) {
        // Posted wakeups are only a latency hint. A reentrant message (or
        // worker disconnect before a wakeup) must not leave the button stuck.
        self.hdr_ready();
        if self.info.transfer != "pq" && self.hdr.key.is_none() && self.hdr.pending.is_none() {
            return;
        }
        if self.hdr.settling.is_some_and(|(old, started)| {
            self.hdr_raw_key() != Some(old) || started.elapsed() >= Duration::from_millis(300)
        }) {
            self.hdr.settling = None;
        }
        let key = self.hdr_key();
        if self.hdr.key != key
            || self
                .hdr
                .pending
                .as_ref()
                .is_some_and(|p| p.wanted() && Some(p.key) != key)
        {
            let settling = self.hdr.settling;
            self.hdr_cancel();
            self.hdr.settling = settling;
            self.hdr.key = key;
            if self.drawer == Drawer::Scopes {
                self.hdr_title();
                self.layout_tool();
            }
        }
        if let Some(job) = &self.hdr.pending
            && job.wanted()
            && job.stage() != self.hdr.phase
        {
            self.hdr.phase = job.stage();
            self.hdr_title();
            self.repaint_tool();
        }
    }

    pub(super) fn measure_hdr(&mut self) {
        if let Some(job) = &self.hdr.pending {
            if job.wanted() && Some(job.key) == self.hdr_key() {
                job.cancel();
                self.hdr.problem = Some(MeasureError::Cancelled);
                self.hdr_title();
                self.layout_tool();
            }
            return;
        }
        let Some(key) = self
            .hdr_key()
            .filter(|_| self.hdr_measure_button().is_some())
        else {
            return;
        };
        let (Some(path), Some(identity)) = (
            self.queue.playing().map(Path::to_owned),
            self.source_identity,
        ) else {
            return;
        };
        self.hdr_cancel();
        self.hdr.key = Some(key);
        self.hdr.phase = Progress::Opening;
        let (send, result) = mpsc::sync_channel(1);
        let wanted = Arc::new(AtomicBool::new(true));
        let active = wanted.clone();
        let progress = Arc::new(AtomicU8::new(Progress::Opening as u8));
        let stage = progress.clone();
        let owner = self.hwnd as usize;
        let launched = std::thread::Builder::new()
            .name("fio-hdr-source".into())
            .spawn(move || {
                use windows_sys::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
                };
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let wanted = || active.load(Ordering::Acquire);
                let measurement = (|| {
                    use MeasureError::{Cancelled, Unsupported};
                    if !wanted() {
                        return Err(Cancelled);
                    }
                    if !preview::local_file(&path) {
                        return Err(Unsupported(
                            "Source nits are only available on ordinary local files.",
                        ));
                    }
                    if core::Identity::of(&path) != Some(identity) {
                        return Err(Unsupported(
                            "The file changed on disk. Reopen it before measuring.",
                        ));
                    }
                    let frame =
                        crate::source_pq::measure(&path, f64::from_bits(key.1), wanted, |s| {
                            stage.store(s as u8, Ordering::Release);
                        })?;
                    if !wanted() {
                        return Err(Cancelled);
                    }
                    if core::Identity::of(&path) != Some(identity) {
                        return Err(Unsupported("The file changed while measuring. Reopen it."));
                    }
                    Ok(frame)
                })();
                let _ = send.try_send(measurement);
                unsafe {
                    PostMessageW(owner as HWND, READY, 0, 0);
                }
            });
        if launched.is_ok() {
            self.hdr.pending = Some(Job {
                key,
                wanted,
                progress,
                result,
            });
        } else {
            self.hdr.problem = Some(MeasureError::Retry("Could not start analysis."));
        }
        self.hdr_title();
        self.layout_tool();
    }

    pub(super) fn hdr_ready(&mut self) {
        let Some(pending) = &self.hdr.pending else {
            return;
        };
        let Some(result) = pending.poll() else {
            return;
        };
        let valid = accepts(pending.wanted(), pending.key, self.hdr_key());
        self.hdr.pending = None;
        if valid {
            match result {
                Ok(frame) => self.hdr.frame = Some(frame),
                Err(problem) => self.hdr.problem = Some(problem),
            }
        }
        if self.drawer == Drawer::Scopes {
            self.hdr_title();
            self.layout_tool();
            self.invalidate_scope_readout();
        }
    }

    pub(super) fn hdr_frame(&self) -> Option<&Frame> {
        let frame = self.hdr.frame.as_ref()?;
        (self.hdr_key().is_some_and(|x| Some(x) == self.hdr.key)).then_some(frame)
    }

    pub(super) fn paint_hdr_source(&self, p: &Canvas, x: i32, y: i32, w: i32) {
        p.fill(x, y, w, 1, LINE);
        let transfer = self.info.transfer.as_str();
        let pq = transfer == "pq" && self.info.primaries == "bt.2020";
        let frame = self.hdr_frame();
        let title = if frame.is_some() {
            "Measured decoded PQ frame"
        } else if pq {
            "Measure source nits (PQ)"
        } else {
            match transfer {
                "hlg" => "Source luminance (HLG)",
                "pq" => "Source luminance (PQ)",
                "" | "unknown" => "Source luminance",
                _ => "Source luminance (SDR)",
            }
        };
        p.eyebrow(
            [x, y + 7, w, 20],
            title,
            if pq { ACCENT } else { MUTED },
            LEFT,
        );
        if let Some(f) = frame {
            let wide = w / 3;
            for (i, (label, level)) in [
                ("Minimum", f.min),
                ("Linear average", f.avg),
                ("Peak", f.peak),
            ]
            .into_iter()
            .enumerate()
            {
                let lx = x + i as i32 * wide;
                p.label([lx, y + 29, wide - 6, 15], label, 12, 400, MUTED, LEFT);
                p.label(
                    [lx, y + 44, wide - 6, 26],
                    &format!("{} nits", units(level)),
                    16,
                    650,
                    TEXT,
                    LEFT,
                );
            }
            p.mono(
                [x, y + 79, w, 18],
                &format!(
                    "{} × {}  ·  {}  ·  not display brightness",
                    f.dims.0,
                    f.dims.1,
                    stamp(f.at, true)
                ),
                10,
                MUTED,
                LEFT,
            );
            return;
        }
        let busy = self.hdr_busy();
        let (headline, detail, steps) = if let Some((head, detail, phase)) = busy {
            (head, detail, phase)
        } else if let Some((head, detail)) = self.hdr_source_block() {
            (head, detail, 0)
        } else if !self.state.paused {
            (
                "Pause on a frame to measure it.",
                "Live scopes show rendered levels separately.",
                0,
            )
        } else if let Some(error) = self.hdr.problem {
            match error {
                MeasureError::Retry(reason) => ("Couldn’t measure frame.", reason, 0),
                MeasureError::Unsupported(reason) => ("This source isn’t supported.", reason, 0),
                MeasureError::Cancelled => {
                    ("Measurement canceled.", "No source values were kept.", 0)
                }
            }
        } else if self.hdr_measure_button().is_some() {
            (
                "Paused frame ready",
                "Uses decoded PQ before tone mapping, not your display.",
                0,
            )
        } else {
            (
                "Waiting for a stable frame",
                "Let the frame settle, then measure.",
                0,
            )
        };
        let available = if self.hdr_measure_button().is_some() {
            w - 169
        } else {
            w
        };
        p.label([x, y + 30, available, 21], headline, 14, 550, TEXT, LEFT);
        p.label([x, y + 57, w, 19], detail, 12, 400, MUTED, LEFT);
        if steps > 0 {
            let cell = (w - 12) / 3;
            for i in 0..3 {
                p.fill(
                    x + i * (cell + 6),
                    y + 87,
                    cell,
                    3,
                    if i < i32::from(steps) { ACCENT } else { LINE },
                );
            }
        }
    }

    pub(super) fn hdr_point(&self, b: crate::scopes::Bounds, x: i32, y: i32) -> Option<f32> {
        if self.state.rotation != 0
            || self.state.zoom != 0.
            || self.pan != (0., 0.)
            || self.effective_shape() != presentation::Shape::Original
            || self.aspect_sent != presentation::Shape::Original
            || !b.contains(x, y)
        {
            return None;
        }
        let u = (f64::from(x) + 0.5 - b.left as f64) / (b.right - b.left) as f64;
        let v = (f64::from(y) + 0.5 - b.top as f64) / (b.bottom - b.top) as f64;
        self.hdr_frame()?.point_in_picture(u, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_completion_without_a_window_message_is_still_drained() {
        let (send, result) = mpsc::sync_channel(1);
        let job = Job {
            key: (7, 1.0f64.to_bits()),
            wanted: Arc::new(AtomicBool::new(true)),
            progress: Arc::new(AtomicU8::new(Progress::Opening as u8)),
            result,
        };
        assert!(job.poll().is_none());
        job.progress.store(2, Ordering::Release);
        assert_eq!(job.stage(), Progress::Measuring);
        assert!(
            send.try_send(Err(MeasureError::Unsupported("Fixture only")))
                .is_ok()
        );
        assert!(matches!(
            job.poll(),
            Some(Err(MeasureError::Unsupported("Fixture only")))
        ));
        drop(send);
        assert!(matches!(job.poll(), Some(Err(MeasureError::Retry(_)))));
    }

    #[test]
    fn completion_requires_current_time_generation_and_an_uncanceled_request() {
        let key = (7, 1.0f64.to_bits());
        assert!(accepts(true, key, Some(key)));
        assert!(!accepts(false, key, Some(key)));
        assert!(!accepts(true, key, None));
        assert!(!accepts(true, key, Some((8, key.1))));
        assert!(!accepts(true, key, Some((7, 1.125f64.to_bits()))));
    }
}
