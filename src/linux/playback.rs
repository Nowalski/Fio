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
    /// When the resume time was last written while playing.
    saved_at: Option<std::time::Instant>,
    /// Track memory: waiting for the first track list, the file's own
    /// choice as it opened, and what is saved for it now.
    pub(super) tracks_pending: bool,
    tracks_auto: Option<crate::track_memory::Tracks>,
    tracks_saved: std::cell::RefCell<crate::track_memory::Tracks>,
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
        match model::edit_recent(self.private, &edit) {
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

    // ----- Resume ------------------------------------------------------

    /// Remember where this file stopped, or forget it near the start or end.
    pub(super) fn resume_save(&self) {
        // Turning recent files off keeps nothing about a file, as on Windows.
        if !self.loaded || self.live || !self.prefs.history {
            return;
        }
        self.tracks_save();
        if !self.prefs.resume {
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
                let _ = self.recent_edit(|list| {
                    if let Some(r) = list.iter_mut().find(|r| r.path == *p) {
                        r.pos = pos;
                        r.length = length;
                    }
                });
            }
        }
        match media::safe_resume(self.position, self.duration) {
            Some(position) => {
                let saved = Saved {
                    position,
                    duration: self.duration,
                };
                if let Ok(bytes) = serde_json::to_vec(&saved) {
                    let _ = model::write_private(&path, &bytes);
                }
            }
            None => {
                let _ = std::fs::remove_file(path);
            }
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
        self.resume_save();
        self.levels_save();
    }

    /// Ask for a resume check once this file reports its duration.
    pub(super) fn resume_arm(&mut self) {
        self.ab.resume = true;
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
        }
        .bounded()
    }

    /// Keep what the viewer changed from the file's own choice; going back
    /// to it removes the entry.
    fn tracks_save(&self) {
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
        let done = if keep.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(&keep)
                .map_err(std::io::Error::other)
                .and_then(|bytes| model::write_private(&path, &bytes))
        };
        if done.is_ok() {
            self.ab.tracks_saved.replace(keep);
        }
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
        self.ab.tracks_auto = Some(crate::track_memory::Tracks {
            audio_delay: 0.,
            sub_delay: 0.,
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
        ] {
            if value != 0. {
                let _ = self.player.set(name, &format!("{value:.3}"));
            }
        }
        self.ab.tracks_saved.replace(saved);
        self.offsets_ui();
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
