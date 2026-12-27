//! Windows playback helpers that Linux lacked: resume where you stopped,
//! an A-B loop, a second (top) subtitle, and a separate audio file.
use super::{Desktop, Source, model};
use crate::{media, review_notes::stamp};
use std::path::Path;

/// Loop points for the current file. mpv keeps `ab-loop-*` across files,
/// so a new file always clears them.
#[derive(Default)]
pub(super) struct Loop {
    start: Option<f64>,
    end: Option<f64>,
    /// Set on load; the saved time is applied once the duration is known.
    pub(super) resume: bool,
    /// Cleared locally on Forget, invalidated on disk by any other window.
    history: Option<model::History>,
    /// When the resume time was last written while playing.
    saved_at: Option<std::time::Instant>,
    /// Track memory: waiting for the first track list, the file's own
    /// choice as it opened, and what is saved for it now.
    pub(super) tracks_pending: bool,
    tracks_auto: Option<crate::track_memory::Tracks>,
    tracks_saved: std::cell::RefCell<crate::track_memory::Tracks>,
}

type Job = Box<dyn FnOnce() + Send>;

/// One background writer. The resume point is saved every 30 seconds with
/// an fsync, which on a busy disk would hold up the thread that paints the
/// picture. Jobs run in order, and `flush` waits for all of them.
#[derive(Default)]
pub(super) struct Saver(std::cell::RefCell<Option<Running>>);

struct Running {
    jobs: std::sync::mpsc::Sender<Job>,
    thread: std::thread::JoinHandle<()>,
}

impl Saver {
    pub(super) fn later(&self, job: Job) {
        let mut slot = self.0.borrow_mut();
        if slot.is_none() {
            let (jobs, queue) = std::sync::mpsc::channel::<Job>();
            *slot = std::thread::Builder::new()
                .name("fio-save".into())
                .spawn(move || {
                    for job in queue {
                        job();
                    }
                })
                .ok()
                .map(|thread| Running { jobs, thread });
        }
        match slot.as_ref() {
            Some(running) => {
                if let Err(unsent) = running.jobs.send(job) {
                    (unsent.0)();
                }
            }
            None => job(),
        }
    }

    /// Waits until everything handed over is on disk.
    pub(super) fn flush(&self) {
        if let Some(running) = self.0.take() {
            drop(running.jobs);
            let _ = running.thread.join();
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.flush();
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    position: f64,
    duration: f64,
}

impl Desktop {
    pub(super) fn local(&self) -> Option<&Path> {
        match &self.source {
            Some(Source::File(p)) => Some(p),
            _ => None,
        }
    }

    /// Change the Recent list on disk, where another Fio window may have
    /// added files meanwhile, and take over the result.
    pub(super) fn recent_edit(
        &self,
        edit: impl Fn(&mut Vec<model::RecentItem>),
    ) -> std::io::Result<()> {
        // An older save still being written must not land after this.
        self.saver.flush();
        match model::edit_recent(self.private, self.ab.history.as_ref(), &edit) {
            Ok(list) => {
                self.recent.replace(list);
                Ok(())
            }
            Err(e) => {
                edit(&mut self.recent.borrow_mut());
                Err(e)
            }
        }
    }

    /// Forget recent files and what was kept for each: where it stopped and
    /// its tracks and timing. Bookmarks and markers stay. False if the disk
    /// refused.
    pub(super) fn history_clear(&mut self) -> bool {
        self.ab.history = None;
        self.recent.borrow_mut().clear();
        self.saver.flush();
        model::History::clear(self.private).is_ok()
    }

    // ----- Resume ------------------------------------------------------

    /// Remember where this file stopped, or forget it near the start or end.
    pub(super) fn resume_save(&self) {
        // Older saves first, so they can't replace this one.
        self.saver.flush();
        self.resume_write(false);
    }

    fn resume_write(&self, later: bool) {
        // Turning recent files off keeps nothing about a file, as on Windows.
        if !self.loaded || self.live || !self.prefs.history {
            return;
        }
        let Some(history) = &self.ab.history else {
            return;
        };
        self.tracks_save(later, history);
        // Before the saved place was applied there is no newer one to keep.
        if !self.prefs.resume || self.ab.resume {
            return;
        }
        // Keyed from the identity read once at load: no file check here,
        // which could hang on a stalled network share.
        let Some(path) = self.mark_file.as_deref().and_then(model::resume_for) else {
            return;
        };
        // The start screen's Continue reads this from the Recent list.
        if let Some(Source::File(p)) = &self.source {
            let pos = media::safe_resume(self.position, self.duration).unwrap_or_default();
            let length = self.duration;
            let stale = self
                .recent
                .borrow()
                .iter()
                .any(|r| r.path == *p && ((r.pos - pos).abs() > 0.5 || r.length != length));
            if stale {
                let p = p.clone();
                let edit = move |list: &mut Vec<model::RecentItem>| {
                    if let Some(r) = list.iter_mut().find(|r| r.path == p) {
                        r.pos = pos;
                        r.length = length;
                    }
                };
                if later {
                    edit(&mut self.recent.borrow_mut());
                    let private = self.private;
                    let history = history.clone();
                    self.saver.later(Box::new(move || {
                        let _ = model::edit_recent(private, Some(&history), &edit);
                    }));
                } else {
                    let _ = self.recent_edit(edit);
                }
            }
        }
        let bytes = media::safe_resume(self.position, self.duration)
            .map(|position| Saved {
                position,
                duration: self.duration,
            })
            .map(|saved| serde_json::to_vec(&saved));
        let history = history.clone();
        let write = move || {
            let _ = history.update(|| match bytes {
                Some(Ok(bytes)) => model::write_private(&path, &bytes),
                Some(Err(e)) => Err(std::io::Error::other(e)),
                None => std::fs::remove_file(path),
            });
        };
        if later {
            self.saver.later(Box::new(write));
        } else {
            write();
        }
    }

    /// While playing, write the resume time every 30 seconds, so a crash,
    /// a killed session or a power cut still continues near where it was.
    pub(super) fn resume_tick(&mut self) {
        if self.ab.resume || self.paused || !self.loaded || self.live {
            return;
        }
        if self
            .ab
            .saved_at
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(30))
        {
            return;
        }
        self.ab.saved_at = Some(std::time::Instant::now());
        self.resume_write(true);
        self.levels_later();
    }

    /// Ask for a resume check once this file reports its duration.
    pub(super) fn resume_arm(&mut self) {
        self.ab.resume = true;
        self.ab.history = self
            .local()
            .and_then(|_| model::History::open(self.private));
        self.ab.tracks_pending = true;
        self.ab.tracks_auto = None;
        self.ab.tracks_saved.take();
    }

    // ----- Per-file tracks and timing ---------------------------------

    /// The audio and subtitle choice and timing in use now.
    fn tracks_now(&self) -> crate::track_memory::Tracks {
        use crate::track_memory::Pick;
        let pick = |list: &[model::Track]| {
            let rows: Vec<(i64, &str)> = list.iter().map(|t| (t.id, t.label.as_str())).collect();
            if rows.is_empty() {
                None
            } else {
                Pick::of(&rows, list.iter().find(|t| t.selected).map(|t| t.id))
            }
        };
        crate::track_memory::Tracks {
            audio: pick(&self.tracks.audio).filter(|p| !p.off),
            subtitles: pick(&self.tracks.subs),
            audio_delay: self.player.number("audio-delay").unwrap_or_default(),
            sub_delay: self.player.number("sub-delay").unwrap_or_default(),
            sub_speed: self.player.number("sub-speed").unwrap_or_default(),
        }
        .bounded()
    }

    /// Keep what the viewer changed from the file's own choice; going back
    /// to it removes the entry.
    fn tracks_save(&self, later: bool, history: &model::History) {
        let Some(auto) = &self.ab.tracks_auto else {
            return;
        };
        let Some(path) = self.mark_file.as_deref().and_then(model::tracks_for) else {
            return;
        };
        let keep = self.tracks_now().changes_from(auto);
        if keep == *self.ab.tracks_saved.borrow() {
            return;
        }
        let kept = keep.clone();
        let write = move || {
            if kept.is_empty() {
                match std::fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                }
            } else {
                serde_json::to_vec(&kept)
                    .map_err(std::io::Error::other)
                    .and_then(|bytes| model::write_private(&path, &bytes))
            }
        };
        if later {
            let history = history.clone();
            self.saver.later(Box::new(move || {
                let _ = history.update(write);
            }));
        } else if history.update(write).is_err() {
            return;
        }
        self.ab.tracks_saved.replace(keep);
    }

    /// Put back this file's saved tracks and timing, once per open.
    pub(super) fn tracks_restore(&mut self) {
        self.ab.tracks_pending = false;
        let saved = self
            .mark_file
            .as_deref()
            .filter(|_| self.prefs.history)
            .and_then(model::tracks_for)
            .and_then(|path| std::fs::read(path).ok())
            .filter(|b| b.len() < 4096)
            .and_then(|b| serde_json::from_slice::<crate::track_memory::Tracks>(&b).ok())
            .map(crate::track_memory::Tracks::bounded)
            .filter(|t| !t.is_empty());
        let own = saved.is_some();
        let saved = saved.or_else(|| self.season_tracks());
        self.ab.tracks_auto = Some(crate::track_memory::Tracks {
            audio_delay: 0.,
            sub_delay: 0.,
            sub_speed: 0.,
            ..self.tracks_now()
        });
        let Some(saved) = saved else {
            return;
        };
        let find = |pick: &Option<crate::track_memory::Pick>, list: &[model::Track]| {
            let rows: Vec<(i64, &str)> = list.iter().map(|t| (t.id, t.label.as_str())).collect();
            pick.as_ref().and_then(|p| p.find(&rows))
        };
        if let Some(Some(id)) = find(&saved.audio, &self.tracks.audio) {
            let _ = self.player.set("aid", &id.to_string());
        }
        match find(&saved.subtitles, &self.tracks.subs) {
            Some(Some(id)) => {
                let _ = self.player.set("sid", &id.to_string());
            }
            Some(None) => {
                let _ = self.player.set("sid", "no");
            }
            None => {}
        }
        for (name, value) in [
            ("audio-delay", saved.audio_delay),
            ("sub-delay", saved.sub_delay),
            ("sub-speed", saved.sub_speed),
        ] {
            if value != 0. {
                let _ = self.player.set(name, &format!("{value:.6}"));
            }
        }
        // Another episode's picks count as this file's own when it closes.
        if own {
            self.ab.tracks_saved.replace(saved);
        }
        self.offsets_ui();
    }

    /// Audio and subtitles picked in the episode of this season that was
    /// played last.
    fn season_tracks(&self) -> Option<crate::track_memory::Tracks> {
        let path = self.file_path().filter(|_| self.prefs.history)?;
        let last = self
            .recent
            .borrow()
            .iter()
            .map(|r| &r.path)
            .find(|p| *p != path && crate::episode_folder::same_season(p, path))
            .cloned()?;
        let marks = model::marks_path(&last, self.private)?;
        std::fs::read(model::tracks_for(&marks)?)
            .ok()
            .filter(|b| b.len() < 4096)
            .and_then(|b| serde_json::from_slice::<crate::track_memory::Tracks>(&b).ok())?
            .bounded()
            .picks()
    }

    /// Continue from the saved time when it still fits this exact file.
    pub(super) fn resume_restore(&mut self) {
        if !self.ab.resume || !self.loaded || self.duration <= 0. {
            return;
        }
        if !self.prefs.resume || !self.prefs.history {
            self.ab.resume = false;
            return;
        }
        // A Frame Lab swap seeks to its own point.
        if self.lab_pending.is_some() {
            self.ab.resume = false;
            return;
        }
        self.ab.resume = false;
        // The first periodic save waits, so a seek still on its way can't
        // overwrite the saved time with the start of the file.
        self.ab.saved_at = Some(std::time::Instant::now());
        // Keyed from the identity read once at load: no file check here,
        // which could hang on a stalled network share.
        let Some(path) = self.mark_file.as_deref().and_then(model::resume_for) else {
            return;
        };
        let Some(saved) = std::fs::read(&path)
            .ok()
            .filter(|b| b.len() < 256)
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        else {
            return;
        };
        let duration = self.duration;
        if (saved.duration - duration).abs() > 1. {
            return;
        }
        if let Some(at) = media::safe_resume(saved.position, duration)
            && self.seek(at).is_ok()
        {
            // The rest of this tick must not act on the start of the file,
            // such as skipping an intro there and replacing this seek.
            self.position = at;
            self.toast(&format!(
                "Resumed at {}. Press Home to start over.",
                stamp(at, false)
            ));
        }
    }

    // ----- A-B loop ----------------------------------------------------

    pub(super) fn loop_forget(&mut self) {
        self.ab.start = None;
        self.ab.end = None;
        let _ = self.player.set("ab-loop-a", "no");
        let _ = self.player.set("ab-loop-b", "no");
        self.loop_ui();
    }

    pub(super) fn loop_start(&mut self) -> Result<(), String> {
        let at = self.position.clamp(0., self.duration.max(0.));
        self.player.set("ab-loop-b", "no")?;
        self.player.set("ab-loop-a", &format!("{at:.7}"))?;
        self.ab.start = Some(at);
        self.ab.end = None;
        self.toast(&format!(
            "Loop start set at {}. Now set the end.",
            stamp(at, true)
        ));
        self.loop_ui();
        Ok(())
    }

    pub(super) fn loop_end(&mut self) -> Result<(), String> {
        let at = self.position.clamp(0., self.duration.max(0.));
        let Some(start) = self.ab.start.filter(|s| at - s >= 0.02) else {
            return Err("Set an end after the loop start.".into());
        };
        self.player.set("ab-loop-b", &format!("{at:.7}"))?;
        self.ab.end = Some(at);
        if crate::hold::loop_missed(at, self.position, self.paused) {
            self.seek(start)?;
        }
        self.toast(&format!(
            "Looping {} to {}.",
            stamp(start, true),
            stamp(at, true)
        ));
        self.loop_ui();
        Ok(())
    }

    pub(super) fn loop_ui(&self) {
        let ready = self.loaded && !self.live && self.duration > 0.;
        self.ui.enable("loop_a", ready);
        self.ui.enable("loop_b", ready && self.ab.start.is_some());
        self.ui.enable("loop_clear", self.ab.start.is_some());
        let text = match (self.ab.start, self.ab.end) {
            (Some(a), Some(b)) => {
                format!("A-B loop  ·  {} to {}", stamp(a, false), stamp(b, false))
            }
            (Some(a), None) => format!("A-B loop  ·  from {}", stamp(a, false)),
            _ => "A-B loop".into(),
        };
        self.ui.label("loop_text", &text);
    }

    // ----- Second subtitle and separate audio ----------------------------

    /// Text tracks that can show on top, excluding the main subtitle.
    fn second_choices(&self) -> Vec<(i64, String)> {
        self.tracks
            .subs
            .iter()
            .filter(|t| t.text && !t.selected)
            .map(|t| (t.id, t.label.clone()))
            .collect()
    }

    pub(super) fn second_ui(&self) {
        let choices = self.second_choices();
        let current = self.player.number("secondary-sid").map(|v| v as i64);
        let rows: Vec<String> = std::iter::once("Off".to_owned())
            .chain(choices.iter().map(|(_, l)| l.clone()))
            .collect();
        let active = choices
            .iter()
            .position(|(id, _)| Some(*id) == current)
            .map_or(0, |i| i + 1);
        self.ui.choices("subs2", &rows, Some(active));
        self.ui.enable("subs2", !choices.is_empty());
    }

    pub(super) fn second_select(&mut self, i: usize) -> Result<(), String> {
        if i == 0 {
            return self.player.set("secondary-sid", "no");
        }
        if let Some((id, _)) = self.second_choices().get(i - 1) {
            self.player.set("secondary-sid", &id.to_string())?;
            self.captions_show();
        }
        Ok(())
    }

    pub(super) fn audio_add(&mut self, path: &Path) -> Result<(), String> {
        if !self.loaded || !self.tracks.video {
            return Err("Open a video before adding an audio track.".into());
        }
        if !media::is_local_audio(path) {
            return Err("Choose a local audio file.".into());
        }
        let path = path.to_str().ok_or("Invalid audio filename.")?;
        self.player.command(&["audio-add", path, "select"])?;
        self.toast("Audio track added.");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Saver;
    use std::sync::{Arc, Mutex};

    #[test]
    fn saves_run_in_order_and_flush_waits_for_them() {
        let saver = Saver::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        for round in 0..2 {
            for i in 0..20 {
                let seen = seen.clone();
                saver.later(Box::new(move || seen.lock().unwrap().push(round * 20 + i)));
            }
            saver.flush();
            assert_eq!(seen.lock().unwrap().len(), (round + 1) * 20);
        }
        assert!(seen.lock().unwrap().is_sorted());
    }
}
