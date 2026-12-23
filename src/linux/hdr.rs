//! HDR inspector for Linux: measures absolute source nits (min, linear
//! average, peak) of a paused BT.2020 PQ frame, before any tone mapping,
//! with the Windows probe in `crate::source_pq`. A separate headless decoder
//! does the work; the playing picture, the display and the file never change.
use super::{Desktop, ffi::*, model::clock};
use crate::source_pq::{Frame, MeasureError, Progress};
use std::{
    path::PathBuf,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    time::SystemTime,
};

/// A measurement belongs to one file and one time. The file's size and
/// date are checked once, around the measurement itself, not on every poll:
/// a stat on a slow network drive would stall the window.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    path: PathBuf,
    at: u64,
}

fn stamp(path: &std::path::Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

struct Job {
    key: Key,
    wanted: Arc<AtomicBool>,
    progress: Arc<AtomicU8>,
    result: mpsc::Receiver<Result<Frame, MeasureError>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct HdrState {
    job: Option<Job>,
    done: Option<(Key, Result<Frame, MeasureError>)>,
    shown: String,
}

fn units(v: f64) -> String {
    if v >= 100. {
        format!("{v:.0}")
    } else if v >= 1. {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

/// Why this source has no absolute nits, mirroring the Windows inspector.
pub(super) fn source_block(
    gamma: &str,
    primaries: &str,
    width: usize,
    height: usize,
) -> Option<&'static str> {
    match (gamma, primaries) {
        ("pq", "bt.2020") => {}
        ("pq", _) => {
            return Some("This PQ signal isn't supported. Source nits need tagged BT.2020 PQ.");
        }
        ("hlg", _) => return Some("No absolute source nits for HLG."),
        ("", _) | ("unknown", _) => return Some("Source transfer is unknown."),
        _ => return Some("No absolute source nits for SDR video."),
    }
    if !crate::source_pq::supported_size(width, height) {
        return Some("This source is too large to measure (up to 4096 × 2160).");
    }
    None
}

impl Desktop {
    fn hdr_key(&self) -> Option<Key> {
        let path = self.local()?.to_path_buf();
        Some(Key {
            path,
            at: self.position.to_bits(),
        })
    }

    fn hdr_block(&self) -> Option<&'static str> {
        if !self.loaded || !self.tracks.video || self.tracks.still || self.local().is_none() {
            return Some("Open a local video to measure source nits.");
        }
        // The decoder's values, before any tone mapping filter.
        let width = self.player.number("video-dec-params/w").unwrap_or_default() as usize;
        let height = self.player.number("video-dec-params/h").unwrap_or_default() as usize;
        source_block(
            &self.player.get("video-dec-params/gamma"),
            &self.player.get("video-dec-params/primaries"),
            width,
            height,
        )
        .or_else(|| (!self.paused).then_some("Pause on a frame to measure its source nits."))
    }

    /// The measurement of exactly what is paused on screen, if any.
    pub(super) fn hdr_current(&self) -> Option<&Frame> {
        let key = self.hdr_key()?;
        match &self.hdr.done {
            Some((k, Ok(f))) if *k == key && self.paused => Some(f),
            _ => None,
        }
    }

    /// Polled with the scopes window: collect a result and refresh the row.
    pub(super) fn hdr_poll(&mut self, due: bool) {
        let mut due = due;
        if let Some(job) = &self.hdr.job {
            match job.result.try_recv() {
                Ok(result) => {
                    due = true;
                    let key = job.key.clone();
                    self.hdr.job = None;
                    self.hdr.done = Some((key, result));
                    self.scopes_refresh();
                }
                Err(mpsc::TryRecvError::Disconnected) => self.hdr.job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !due {
            return;
        }
        // A seek, play or other file makes a running job pointless.
        if self
            .hdr
            .job
            .as_ref()
            .is_some_and(|j| Some(&j.key) != self.hdr_key().as_ref() || !self.paused)
        {
            self.hdr.job = None;
        }
        self.hdr_ui();
    }

    fn hdr_ui(&mut self) {
        let key = self.hdr_key();
        let block = self.hdr_block();
        let (text, button, enabled) = if let Some(job) = &self.hdr.job {
            let step = match Progress::from_byte(job.progress.load(Ordering::Acquire)) {
                Progress::Opening => "Opening the source…",
                Progress::Decoding => "Decoding this frame…",
                Progress::Measuring => "Measuring…",
            };
            (step.to_owned(), "Cancel", true)
        } else {
            let done = self
                .hdr
                .done
                .as_ref()
                .filter(|(k, _)| Some(k) == key.as_ref() && self.paused);
            match (done, block) {
                (Some((_, Ok(f))), _) => (
                    format!(
                        "Source nits at {}:  min {}  ·  linear average {}  ·  peak {}\n{} × {} decoded PQ, before tone mapping; not your display's brightness.",
                        clock(f.at),
                        units(f.min),
                        units(f.avg),
                        units(f.peak),
                        f.dims.0,
                        f.dims.1
                    ),
                    "Measure again",
                    true,
                ),
                (Some((_, Err(e))), None) => (
                    match e {
                        MeasureError::Retry(why) => format!("Couldn't measure this frame. {why}"),
                        MeasureError::Unsupported(why) => {
                            format!("This source isn't supported. {why}")
                        }
                        MeasureError::Cancelled => "Measurement cancelled.".to_owned(),
                    },
                    "Measure source nits",
                    true,
                ),
                (_, Some(why)) => (why.to_owned(), "Measure source nits", false),
                (_, None) => (
                    "Paused PQ frame ready. Measures the decoded source, before tone mapping."
                        .to_owned(),
                    "Measure source nits",
                    true,
                ),
            }
        };
        if text != self.hdr.shown {
            self.ui.label("hdr_state", &text);
            self.hdr.shown = text;
        }
        self.ui.button_label("hdr_measure", button);
        self.ui.enable("hdr_measure", enabled);
    }

    pub(super) fn hdr_click(&mut self) {
        if self.hdr.job.take().is_some() {
            self.hdr.done = None;
            return self.hdr_ui();
        }
        let (Some(key), None) = (self.hdr_key(), self.hdr_block()) else {
            return;
        };
        let (send, result) = mpsc::sync_channel(1);
        let wanted = Arc::new(AtomicBool::new(true));
        let progress = Arc::new(AtomicU8::new(Progress::Opening as u8));
        let (active, stage, job_key) = (wanted.clone(), progress.clone(), key.clone());
        let launched = std::thread::Builder::new()
            .name("fio-hdr-source".into())
            .spawn(move || {
                let wanted = || active.load(Ordering::Acquire);
                let before = stamp(&job_key.path);
                let measured = crate::source_pq::measure(
                    &job_key.path,
                    f64::from_bits(job_key.at),
                    wanted,
                    |s| stage.store(s as u8, Ordering::Release),
                )
                .and_then(|f| {
                    if before.is_some() && stamp(&job_key.path) == before {
                        Ok(f)
                    } else {
                        Err(MeasureError::Unsupported(
                            "The file changed while measuring. Reopen it.",
                        ))
                    }
                });
                let _ = send.try_send(measured);
                unsafe { g_main_context_wakeup(null_mut()) };
            });
        self.hdr.done = None;
        match launched {
            Ok(_) => {
                self.hdr.job = Some(Job {
                    key,
                    wanted,
                    progress,
                    result,
                })
            }
            Err(_) => {
                self.hdr.done = Some((key, Err(MeasureError::Retry("Could not start analysis."))))
            }
        }
        self.hdr_ui();
    }

    pub(super) fn hdr_stop(&mut self) {
        self.hdr = HdrState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tagged_bt2020_pq_within_limits_is_measured() {
        assert_eq!(source_block("pq", "bt.2020", 3840, 2160), None);
        assert!(source_block("pq", "bt.709", 1920, 1080).is_some());
        assert!(source_block("hlg", "bt.2020", 1920, 1080).is_some());
        assert!(source_block("bt.1886", "bt.709", 1920, 1080).is_some());
        assert!(source_block("", "", 1920, 1080).is_some());
        assert!(source_block("pq", "bt.2020", 7680, 4320).is_some());
    }

    #[test]
    fn nits_keep_useful_precision() {
        assert_eq!(units(1000.4), "1000");
        assert_eq!(units(12.34), "12.3");
        assert_eq!(units(0.0123), "0.012");
    }
}
