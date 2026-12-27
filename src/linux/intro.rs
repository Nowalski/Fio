//! Intro detection for the GTK shell: the viewer asks Fio to compare this
//! episode with its neighbors in the same folder, or to use the current
//! chapter. Either way the result is a draft shown for review; **Skip intro**
//! appears only after the viewer chooses **Use as intro**, for this file only.
//! Matching rules and limits are shared with the Windows player.
use super::{Desktop, Source, model::clock};
use crate::{
    episode_folder,
    intro_match::{self, Config, Episode},
    intro_pcm::{DecodedEpisode, decode_episode_pcm},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guess {
    pub start: f64,
    pub end: f64,
    pub count: usize,
    pub checked: usize,
}

type Outcome = Result<Option<Guess>, &'static str>;
type Job = (mpsc::Receiver<(PathBuf, Outcome)>, Arc<AtomicBool>);

#[derive(Default)]
pub(super) struct IntroState {
    job: Option<Job>,
    draft: Option<(f64, f64)>,
    accepted: Option<(f64, f64)>,
    note: String,
}

impl Drop for IntroState {
    fn drop(&mut self) {
        if let Some((_, cancel)) = &self.job {
            cancel.store(true, Ordering::Release);
        }
    }
}

/// Skip target for an accepted range: from its start until a second before
/// its end, like a named intro chapter.
pub(super) fn skip_to(range: Option<(f64, f64)>, at: f64) -> Option<f64> {
    let (start, end) = range?;
    (at >= start && at < end - 1.).then_some(end)
}

impl Desktop {
    pub(super) fn file_path(&self) -> Option<&Path> {
        match &self.source {
            Some(Source::File(path)) => Some(path),
            _ => None,
        }
    }

    pub(super) fn intro_skip_target(&self) -> Option<f64> {
        skip_to(self.introscan.accepted, self.position)
    }

    /// During a named end-credits chapter: skip past it when a scene
    /// follows, else offer the next file in the queue (`None` target).
    pub(super) fn credits_cue(&self) -> Option<(String, Option<f64>)> {
        let (start, end, _) = crate::chapter_meta::closing(
            &self.tracks.chapters,
            self.duration,
            self.tracks.chapter_boundaries_reliable,
        )?;
        if !(start..end).contains(&self.position) {
            return None;
        }
        if end < self.duration - 1. {
            return Some((format!("Skip credits    {}", clock(end)), Some(end)));
        }
        // Follows Next: wraps with Repeat queue, nothing for a stream.
        self.current
            .and(self.neighbor(true))
            .map(|_| ("Next episode".to_string(), None))
    }

    /// Preferences: playback just ran into the closing credits and may go
    /// past them by itself, once per file.
    pub(super) fn credits_reached(&self) -> bool {
        self.prefs.skip_credits
            && !self.credits_skipped
            && !self.paused
            && !self.repeat
            && !self.tools.sleep_at_end
            && self.lab.is_none()
            && self.lab_pending.is_none()
            && (self.pending.is_none() || self.pending_append)
            && crate::chapter_meta::closing(
                &self.tracks.chapters,
                self.duration,
                self.tracks.chapter_boundaries_reliable,
            )
            .is_some_and(|(start, _, _)| (start..start + 2.).contains(&self.position))
    }

    /// A new file starts with no intro, no draft and no running scan.
    pub(super) fn intro_forget(&mut self) {
        if let Some((_, cancel)) = self.introscan.job.take() {
            cancel.store(true, Ordering::Release);
        }
        self.introscan.draft = None;
        self.introscan.accepted = None;
        self.intro_auto_skipped = None;
        self.credits_skipped = false;
        self.introscan.note.clear();
        self.intro_ui();
        self.scenes_forget();
    }

    fn chapter_range(&self) -> Option<(f64, f64)> {
        crate::chapter_meta::current_range(
            &self.tracks.chapters,
            self.position,
            self.duration,
            self.tracks.chapter_boundaries_reliable,
        )
    }

    pub(super) fn intro_ui(&self) {
        let scanning = self.introscan.job.is_some();
        let file = self.loaded && self.can_seek() && self.file_path().is_some();
        self.ui
            .enable("intro_find", file && !scanning && !self.private);
        self.ui.enable(
            "intro_chapter",
            file && !scanning && self.chapter_range().is_some(),
        );
        self.ui.show("intro_cancel", scanning);
        self.ui.show("intro_use", self.introscan.draft.is_some());
        self.ui.show(
            "intro_clear",
            self.introscan.accepted.is_some() && self.introscan.draft.is_none(),
        );
        let note = if self.private && self.introscan.note.is_empty() {
            "Private playback does not scan neighboring files."
        } else {
            &self.introscan.note
        };
        self.ui.label("intro_note", note);
        self.ui.show("intro_note", !note.is_empty());
    }

    fn intro_draft(&mut self, range: (f64, f64), why: String) {
        self.introscan.draft = Some(range);
        self.introscan.note = why;
        self.intro_ui();
    }

    pub(super) fn intro_from_chapter(&mut self) {
        if let Some((start, end)) = self.chapter_range() {
            self.intro_draft(
                (start, end),
                format!(
                    "Current chapter: {} to {}. Nothing is skipped until you choose Use as intro.",
                    clock(start),
                    clock(end)
                ),
            );
        }
    }

    /// Saved or imported Intro marker for this file; None forgets it.
    pub(super) fn intro_restore(&mut self, range: Option<(f64, f64)>) {
        self.introscan.accepted = range;
        self.introscan.draft = None;
        self.introscan.note = match range {
            Some((start, end)) => format!(
                "Saved intro: Skip intro shows from {} to {}.",
                clock(start),
                clock(end)
            ),
            None => String::new(),
        };
        self.intro_ui();
    }

    pub(super) fn intro_use(&mut self) {
        if let Some((start, end)) = self.introscan.draft.take() {
            self.introscan.accepted = Some((start, end));
            self.scenes_set_intro(Some((start, end)));
            self.introscan.note = format!(
                "Skip intro shows from {} to {} in this file.",
                clock(start),
                clock(end)
            );
            self.intro_ui();
        }
    }

    pub(super) fn intro_clear(&mut self) {
        self.introscan.accepted = None;
        self.scenes_set_intro(None);
        self.introscan.note.clear();
        self.intro_ui();
    }

    pub(super) fn intro_cancel(&mut self) {
        if let Some((_, cancel)) = self.introscan.job.take() {
            cancel.store(true, Ordering::Release);
            self.introscan.note = "Intro scan cancelled.".into();
        }
        self.intro_ui();
    }

    /// Only on request, never automatically. Network and FUSE folders are
    /// allowed because the viewer asked for this folder to be read.
    pub(super) fn intro_find(&mut self) {
        if self.private || self.introscan.job.is_some() {
            return;
        }
        let Some(path) = self.file_path().map(Path::to_path_buf) else {
            return;
        };
        if !episode_folder::has_episode_name(&path) {
            self.introscan.note =
                "Intro scans need episode file names with a season and episode, like S01E09."
                    .into();
            self.intro_ui();
            return;
        }
        let duration = self.duration;
        let (send, done) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let file = path.clone();
        std::thread::spawn(move || {
            let result = scan_episode_intro(&file, duration, &stop, true);
            if send.send((file, result)).is_ok() {
                unsafe { super::ffi::g_main_context_wakeup(std::ptr::null_mut()) }
            }
        });
        self.introscan.job = Some((done, cancel));
        self.introscan.draft = None;
        self.introscan.note = "Comparing the start of nearby episodes…".into();
        self.intro_ui();
    }

    /// Polled by the main loop; the scan thread wakes GLib when done.
    pub(super) fn intro_poll(&mut self) {
        let Some((done, _)) = &self.introscan.job else {
            return;
        };
        let (path, result) = match done.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                (PathBuf::new(), Err("The intro scan stopped unexpectedly."))
            }
        };
        self.introscan.job = None;
        if self.file_path() != Some(path.as_path()) {
            self.intro_ui();
            return;
        }
        match result {
            Ok(Some(g)) => self.intro_draft(
                (g.start, g.end),
                format!(
                    "Possible intro: {} to {}, found in {} of {} episodes. \
                     Check it, then choose Use as intro.",
                    clock(g.start),
                    clock(g.end),
                    g.count,
                    g.checked
                ),
            ),
            Ok(None) => {
                self.introscan.note =
                    "No shared intro found. You can still use a chapter as the intro.".into();
                self.intro_ui();
            }
            Err(why) => {
                self.introscan.note = why.into();
                self.intro_ui();
            }
        }
    }
}

/// Same steps and limits as the Windows scan: at most five episodes,
/// 30 seconds overall, the playing file checked again at the end.
fn scan_episode_intro(
    path: &Path,
    duration: f64,
    cancel: &AtomicBool,
    allow_mapped: bool,
) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(120);
    let active = || !cancel.load(Ordering::Acquire) && Instant::now() < deadline;
    let interruption = || {
        if cancel.load(Ordering::Acquire) {
            "Intro scan cancelled."
        } else {
            "Intro scan took too long. You can use a chapter as the intro instead."
        }
    };
    let candidates = episode_folder::discover(path, allow_mapped, active)
        .map_err(|message| if active() { message } else { interruption() })?;
    let api = crate::mpv::Api::load()
        .map_err(|_| "The playback engine isn't available for intro analysis.")?;
    let config = Config::default();
    let mut decoded: Vec<DecodedEpisode> = Vec::with_capacity(candidates.len());
    for (i, file) in candidates.iter().enumerate() {
        if !active() {
            return Err(interruption());
        }
        let Some(_read_guard) = file.pin() else {
            if i == 0 {
                return Err("The current episode changed. Reopen it before scanning.");
            }
            continue;
        };
        match decode_episode_pcm(api.clone(), &file.path, cancel, deadline, allow_mapped) {
            Ok(episode) if episode.duration_ms >= intro_match::MIN_RUNTIME_MS => {
                if !decoded
                    .iter()
                    .any(|other| intro_match::identical_sample_prefix(&other.pcm, &episode.pcm))
                {
                    decoded.push(episode);
                }
            }
            Ok(_) if i == 0 => {
                return Err("Intro analysis needs an episode at least 90 seconds long.");
            }
            Ok(_) => continue,
            Err(_) if !active() => return Err(interruption()),
            Err(_) if i == 0 => {
                return Err("Couldn't read intro audio from the current episode.");
            }
            Err(_) => continue,
        }
    }
    if decoded.len() < 3 {
        return Err("Couldn't read audio from three distinct episodes in this season.");
    }
    if (decoded[0].duration_ms as f64 * 0.001 - duration).abs() > 0.5 {
        return Err("Intro analysis opened a different timeline. Reopen the current episode.");
    }
    let episodes: Vec<_> = decoded
        .iter()
        .map(|d| Episode {
            pcm: &d.pcm,
            duration_ms: d.duration_ms,
        })
        .collect();
    let candidate = intro_match::suggest_from_folder(&episodes, &config, active).map_err(|_| {
        if active() {
            "Couldn't compare the selected episodes."
        } else {
            interruption()
        }
    })?;
    if !active() {
        return Err(interruption());
    }
    if candidates[0].pin().is_none() {
        return Err("The current episode changed before the scan ended.");
    }
    Ok(candidate.map(|found| Guess {
        start: found.primary.start_ms as f64 * 0.001,
        end: found.primary.end_ms as f64 * 0.001,
        count: found.used,
        checked: episodes.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_range_offers_skip_only_inside_it() {
        let range = Some((180.1, 239.4));
        assert_eq!(skip_to(range, 180.0), None);
        assert_eq!(skip_to(range, 180.1), Some(239.4));
        assert_eq!(skip_to(range, 238.0), Some(239.4));
        assert_eq!(skip_to(range, 238.5), None);
        assert_eq!(skip_to(None, 200.), None);
    }

    #[test]
    #[ignore = "needs system libmpv and original synthetic episodes generated by bench/intro-episodes-qa.py"]
    fn actual_runtime_finds_a_preview_only_intro_and_rejects_unrelated_episode_audio() {
        let corpus = std::env::var_os("FIO_INTRO_QA_ROOT")
            .map(PathBuf::from)
            .expect("set the synthetic test-corpus folder");
        let positive = corpus.join("match/Fio Synthetic S01E09.mkv");
        let negative = corpus.join("no-match/Unrelated S01E09.mkv");
        let normal = AtomicBool::new(false);
        let inspect = |p: &Path| scan_episode_intro(p, 120., &normal, false);
        let picked = inspect(&positive)
            .expect("native positive scan")
            .expect("intro candidate");
        assert_eq!(picked.count, 3);
        assert!(
            (picked.start - 7.063).abs() < 0.380,
            "start={}",
            picked.start
        );
        assert!((picked.end - 23.863).abs() < 0.380, "end={}", picked.end);
        assert!(inspect(&negative).expect("native negative scan").is_none());
        assert!(scan_episode_intro(&positive, 120., &AtomicBool::new(true), false).is_err());
    }
}
