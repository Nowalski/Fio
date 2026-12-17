//! Local background intro discovery. A match is an unsaved suggestion, never
//! playback authority. The worker owns the only decoder it opens at a time.
use super::*;
use crate::{
    episode_folder,
    intro_match::{self, Config, Episode},
    intro_pcm::{DecodedEpisode, decode_episode_pcm},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

pub(super) const READY: u32 = WM_APP + 49;

#[derive(Clone, Copy)]
struct Guess {
    start: f64,
    end: f64,
    agreement: u8,
    count: usize,
    checked: usize,
}
struct Worker {
    source: u64,
    automatic: bool,
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<Result<Option<Guess>, &'static str>>,
}

#[derive(Default)]
pub(super) struct IntroScan {
    attempted: Option<u64>,
    worker: Option<Worker>,
    result: Option<Guess>,
    note: Option<&'static str>,
}

impl App {
    fn intro_context(&self) -> bool {
        self.local_viewing() && !self.private && self.source_identity.is_some()
    }

    pub(super) fn intro_chapter_actions(&self) -> Vec<popup::Item> {
        if !self.local_viewing() {
            return Vec::new();
        }
        let ongoing = self
            .intro_scan
            .worker
            .as_ref()
            .is_some_and(|w| !w.cancel.load(Ordering::Acquire));
        let named = self
            .queue
            .playing()
            .is_some_and(episode_folder::has_episode_name);
        let available = self.intro_context()
            && named
            && self.intro_scan.worker.is_none()
            && !self.explicit_intro();
        let mut rows = vec![
            (INTRO_MARK, "Mark intro manually…".into(), true, false),
            (
                SCENE_IMPORT,
                "Import Fio scene markers…".into(),
                true,
                false,
            ),
        ];
        if self.chapter_intro_range().is_some() {
            rows.push((
                INTRO_FROM_CHAPTER,
                "Use current chapter as intro…".into(),
                true,
                false,
            ));
        }
        if !self.info.chapter_boundaries_reliable && !self.info.chapters.is_empty() {
            rows.push((
                0,
                "Chapter times conflict or are incomplete. No intro guessed.".into(),
                false,
                false,
            ));
        }
        if let Some(guess) = self
            .intro_scan
            .result
            .filter(|_| self.intro_context() && !self.explicit_intro())
        {
            rows.push((
                INTRO_REVIEW,
                format!("Review suggested intro ({})…", stamp(guess.start, false)),
                true,
                false,
            ));
        }
        if ongoing {
            rows.push((
                INTRO_CANCEL,
                "Cancel background intro scan".into(),
                true,
                false,
            ));
        } else if !self.private {
            rows.push((
                INTRO_FIND,
                "Find intro using episodes in this folder…".into(),
                available,
                false,
            ));
            if !named && !self.explicit_intro() {
                rows.push((
                    0,
                    "Looks for season/episode filenames, e.g. Show S01E09".into(),
                    false,
                    false,
                ));
            }
        }
        if let Some(note) = self.intro_scan.note {
            rows.push((0, note.into(), false, false));
        }
        rows
    }

    pub(super) fn chapter_intro_range(&self) -> Option<(f64, f64)> {
        crate::chapter_meta::current_range(
            &self.info.chapters,
            self.state.position,
            self.state.duration,
            self.info.chapter_boundaries_reliable,
        )
    }

    pub(super) fn cancel_intro_scan(&mut self, notify: bool) {
        self.intro_scan.result = None;
        self.intro_scan.note = notify.then_some("Intro scan cancelled.");
        if let Some(work) = &self.intro_scan.worker {
            work.cancel.store(true, Ordering::Release);
        }
        if notify {
            self.notify("Intro scan cancelled.");
        }
    }

    pub(super) fn toggle_automatic_intro(&mut self) {
        self.settings.automatic_intros = !self.settings.automatic_intros;
        if self.settings.automatic_intros {
            self.intro_scan.attempted = None;
            self.maybe_find_intro();
        } else {
            self.cancel_intro_scan(false);
        }
    }

    pub(super) fn maybe_find_intro(&mut self) {
        // READY normally consumes the result. This also recovers from a
        // lost/re-entrant notification when normal playback state arrives.
        self.intro_ready();
        if !self.settings.automatic_intros
            || self.intro_scan.attempted == Some(self.source_generation)
            || self.intro_scan.worker.is_some()
            || !self.intro_context()
            || self.state.seeking
            || !self.state.duration.is_finite()
            || self.state.duration * 1000. < intro_match::MIN_RUNTIME_MS as f64
        {
            return;
        }
        // Attempt at most once per open, including non-matching files and
        // explicit markers. No repeated folder or marker checks on state ticks.
        self.intro_scan.attempted = Some(self.source_generation);
        if self
            .queue
            .playing()
            .is_some_and(episode_folder::has_episode_name)
        {
            self.start_intro_scan(true);
        }
    }

    pub(super) fn find_intro(&mut self) {
        self.start_intro_scan(false);
    }

    fn start_intro_scan(&mut self, automatic: bool) {
        if !self.intro_context() || self.intro_scan.worker.is_some() || self.explicit_intro() {
            return;
        }
        let (Some(path), Some(identity)) = (
            self.queue.playing().map(Path::to_owned),
            self.source_identity,
        ) else {
            return;
        };
        if !episode_folder::has_episode_name(&path) {
            self.notify("Intro scans need episode filenames such as Show S01E09.");
            return;
        }
        let duration = self.state.duration;
        let source = self.source_generation;
        self.intro_scan.attempted = Some(source);
        let owner = self.hwnd as usize;
        let cancel = Arc::new(AtomicBool::new(false));
        let aborted = cancel.clone();
        let (send, done) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("fio-episode-intro".into())
            .spawn(move || {
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let result = scan_episode_intro(&path, identity, duration, &aborted, !automatic);
                let _ = send.try_send(result);
                unsafe {
                    PostMessageW(owner as HWND, READY, 0, 0);
                }
            });
        if worker.is_ok() {
            self.intro_scan.result = None;
            self.intro_scan.note = Some("Comparing the beginning of nearby episodes locally…");
            self.intro_scan.worker = Some(Worker {
                source,
                automatic,
                cancel,
                done,
            });
            if !automatic {
                self.notify(
                    "Comparing audio from this folder. Other episodes won't play or enter the queue.",
                );
            }
        } else {
            self.intro_scan.note = Some("Couldn't start an intro scan.");
            if !automatic {
                self.notify("Couldn't start an intro scan.");
            }
        }
    }

    pub(super) fn intro_ready(&mut self) {
        let Some(worker) = &self.intro_scan.worker else {
            return;
        };
        let result = match worker.done.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("The intro scan didn't finish."),
        };
        let valid =
            worker.source == self.source_generation && !worker.cancel.load(Ordering::Acquire);
        let automatic = worker.automatic;
        self.intro_scan.worker = None;
        if !valid {
            return;
        }
        if !self.intro_context() || self.explicit_intro() {
            self.intro_scan.note = None;
            return;
        }
        match result {
            Ok(Some(guess)) => {
                self.intro_scan.note = None;
                self.intro_scan.result = Some(guess);
                self.notify(format!(
                    "Possible intro: {} to {}. Review it under Chapters.",
                    stamp(guess.start, false),
                    stamp(guess.end, false),
                ));
            }
            Ok(None) => {
                self.intro_scan.note = Some("No clear repeating intro found.");
                if !automatic {
                    self.notify("No clear repeating intro found. You can still mark one manually.");
                }
            }
            Err(message) => {
                self.intro_scan.note = Some(message);
                if !automatic {
                    self.notify(message);
                }
            }
        }
    }

    pub(super) fn review_intro_guess(&mut self) {
        let Some(guess) = self.intro_scan.result else {
            return;
        };
        if !self.intro_context() || self.explicit_intro() {
            self.intro_scan.result = None;
            return;
        }
        if self.viewing_media().is_none() {
            self.intro_scan.result = None;
            self.intro_scan.note = Some("The episode changed. Reopen it before scanning.");
            self.notify("The episode changed. Reopen it before scanning.");
            return;
        }
        if self.is_intro_review_open(guess.start, guess.end) {
            self.open_tool(Drawer::Scenes);
            return;
        }
        if self.set_intro_draft(Some((guess.start, guess.end))) {
            // Percentage is agreement in explicitly compared audio, not the
            // probability that a scene is an intro.
            self.notify(if guess.count == guess.checked {
                format!(
                    "Audio matched across {} episodes ({}% agreement). Review before saving.",
                    guess.count, guess.agreement
                )
            } else {
                format!(
                    "Audio matched {} of {} episodes ({}% agreement). Review before saving.",
                    guess.count, guess.checked, guess.agreement
                )
            });
        }
    }
}

fn scan_episode_intro(
    path: &Path,
    identity: core::Identity,
    duration: f64,
    cancel: &AtomicBool,
    allow_mapped: bool,
) -> Result<Option<Guess>, &'static str> {
    let deadline = Instant::now() + Duration::from_secs(120);
    let active = || !cancel.load(Ordering::Acquire) && Instant::now() < deadline;
    let interruption = || {
        if cancel.load(Ordering::Acquire) {
            "Intro scan cancelled."
        } else {
            "Intro scan took too long. You can mark an intro manually."
        }
    };
    let candidates = episode_folder::discover(path, allow_mapped, active)
        .map_err(|message| if active() { message } else { interruption() })?;
    if candidates[0].identity() != identity {
        return Err("The current episode changed on disk. Reopen it before scanning.");
    }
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
                return Err("Couldn't read bounded intro audio from the current episode.");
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
    if !active() {
        return Err(interruption());
    }
    Ok(candidate.map(|found| Guess {
        start: found.primary.start_ms as f64 * 0.001,
        end: found.primary.end_ms as f64 * 0.001,
        agreement: found.agreement_percent,
        count: found.used,
        checked: episodes.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "run with the exact app-local runtime and original synthetic episodes generated by bench/intro-episodes-qa.py"]
    fn actual_runtime_finds_a_preview_only_intro_and_rejects_unrelated_episode_audio() {
        let corpus = std::env::var_os("FIO_INTRO_QA_ROOT")
            .map(PathBuf::from)
            .expect("set the synthetic test-corpus folder");
        let positive = corpus.join("match/Fio Synthetic S01E09.mkv");
        let negative = corpus.join("no-match/Unrelated S01E09.mkv");
        let normal = AtomicBool::new(false);
        let inspect = |p: &Path| {
            scan_episode_intro(
                p,
                core::Identity::of(p).expect("fixture"),
                120.,
                &normal,
                false,
            )
        };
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
        assert!(
            scan_episode_intro(
                &positive,
                core::Identity::of(&positive).unwrap(),
                120.,
                &AtomicBool::new(true),
                false,
            )
            .is_err()
        );
        println!(
            "Native positive candidate {:.3}–{:.3} s, minimum agreement {}%; unrelated episodes and cancel rejected.",
            picked.start, picked.end, picked.agreement
        );
    }
}
