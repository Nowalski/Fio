//! Compact audio window ("mini player"), as on Windows: while an audio-only
//! file plays, the window shrinks to a small now-playing card with the same
//! controls. It is a presentation change only; the queue, position and
//! settings stay as they are, and the previous size comes back for video.
use super::{Desktop, ffi::*, model};

/// Windows uses 512 × 264 logical pixels; GTK's header and transport rows
/// are a little taller, so allow for them.
const MINI: (i32, i32) = (520, 300);

fn music(tracks: &model::Info) -> bool {
    (!tracks.video || tracks.cover) && !tracks.audio.is_empty()
}

#[derive(Default)]
pub(super) struct Mini {
    /// The window is compact now.
    pub active: bool,
    /// The size to restore when video comes back.
    saved: Option<(i32, i32)>,
    /// The size to go back to after fullscreen, compact or not.
    windowed: Option<(i32, i32)>,
    /// The size for a video that started while the window was fullscreen or
    /// maximized, once it is a plain window again.
    restore: Option<(i32, i32)>,
    /// A preference could not be written; keep this session's choices
    /// instead of reading the old ones back with the next file.
    pub prefs_unsaved: bool,
}

impl Desktop {
    fn maximized(&self) -> bool {
        unsafe { gtk_window_is_maximized(self.ui.w("window")) != 0 }
    }

    fn window_size(&self) -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        unsafe { gtk_window_get_size(self.ui.w("window"), &mut w, &mut h) };
        (w, h)
    }

    /// Called just before fullscreen, whose size must not be restored later.
    pub(super) fn mini_before_fullscreen(&mut self) {
        let size = self
            .mini
            .saved
            .or(self.mini.restore)
            .unwrap_or_else(|| self.window_size());
        self.mini.windowed = Some(size);
    }

    /// Compact for audio-only playback, expanded otherwise. Never shrinks a
    /// window the person maximized.
    pub(super) fn mini_sync(&mut self) {
        let audio = self.loaded && music(&self.tracks);
        // Fullscreen covers the compact size and gives it back on exit, so
        // it does not need to expand first.
        let want = self.compact_audio && audio && (self.mini.active || !self.maximized());
        if want == self.mini.active {
            return;
        }
        let window = self.ui.w("window");
        unsafe {
            let style = gtk_widget_get_style_context(window);
            if want {
                self.mini.saved = self
                    .mini
                    .restore
                    .take()
                    .or(self.mini.windowed.filter(|_| self.fullscreen))
                    .or_else(|| Some(self.window_size()));
                gtk_style_context_add_class(style, c"mini".as_ptr());
                gtk_window_resize(window, MINI.0, MINI.1);
            } else {
                gtk_style_context_remove_class(style, c"mini".as_ptr());
                // The desktop puts the compact size back when fullscreen or
                // maximized ends, so the video's size has to wait for that.
                self.mini.restore = self.mini.saved.take();
            }
        }
        self.mini.active = want;
        self.mini_follow();
    }

    /// Gives a video its window size back as soon as the window can take it.
    pub(super) fn mini_follow(&mut self) {
        if self.mini.restore.is_none()
            || self.fullscreen
            || self.ui.window_fullscreen()
            || self.maximized()
        {
            return;
        }
        if let Some((w, h)) = self.mini.restore.take() {
            unsafe { gtk_window_resize(self.ui.w("window"), w, h) };
        }
    }

    fn compact_label(&self) {
        self.ui.button_label(
            "compact",
            if self.compact_audio {
                "Compact audio window: on"
            } else {
                "Compact audio window: off"
            },
        );
    }

    pub(super) fn compact_init(&self) {
        self.compact_label();
    }

    /// Play next, recent files and resume, as in Windows Preferences.
    pub(super) fn prefs_ui(&self) {
        let p = self.prefs;
        let on = |b: bool| if b { "on" } else { "off" };
        self.ui.button_label(
            "pref_next",
            &format!("Play next automatically: {}", on(p.auto_next)),
        );
        self.ui.button_label(
            "pref_history",
            &format!("Remember recent files: {}", on(p.history)),
        );
        self.ui.button_label(
            "pref_resume",
            &format!("Resume from saved time: {}", on(p.resume && p.history)),
        );
        self.ui.button_label(
            "pref_skip_intros",
            &format!("Skip intros automatically: {}", on(p.skip_intros)),
        );
        self.ui.button_label(
            "pref_skip_credits",
            &format!("Skip end credits automatically: {}", on(p.skip_credits)),
        );
        self.ui.button_label(
            "pref_long_seek",
            &format!("Longer arrow-key seeks: {}", on(p.long_seek)),
        );
        let seconds = self.seek_step();
        self.ui
            .label("help_seek", &format!("Seek {seconds} seconds"));
        self.ui
            .name("back", &format!("Seek back {seconds} seconds  ·  Left"));
        self.ui.name(
            "forward",
            &format!("Seek forward {seconds} seconds  ·  Right"),
        );
        // Private windows keep no history, and resume needs history.
        self.ui.enable("pref_history", !self.private);
        self.ui.enable("pref_resume", !self.private && p.history);
    }

    pub(super) fn prefs_toggle(&mut self, which: &str) {
        let mut p = self.prefs;
        match which {
            "pref_next" => p.auto_next = !p.auto_next,
            "pref_skip_intros" => p.skip_intros = !p.skip_intros,
            "pref_skip_credits" => p.skip_credits = !p.skip_credits,
            "pref_long_seek" => p.long_seek = !p.long_seek,
            "pref_history" if !self.private => p.history = !p.history,
            "pref_resume" if !self.private && p.history => p.resume = !p.resume,
            _ => return,
        }
        let before = std::mem::replace(&mut self.prefs, p);
        self.prefs_ui();
        // Persist disabling history before retiring open files, so another
        // window opening a new file sees the preference before the clear.
        let saved = model::save_prefs(self.private, before, p);
        if before.history && !p.history {
            let cleared = self.history_clear();
            self.toast(if cleared {
                "Recent files cleared. Fio won't keep new ones."
            } else {
                "Fio won't keep new recent files, but couldn't clear the saved list."
            });
        }
        if before.history != p.history || before.resume != p.resume {
            self.recent_ui();
        }
        self.mini.prefs_unsaved = saved.is_err();
        if saved.is_err() {
            self.toast("Changed for this session. Could not save the preference.");
        }
    }

    pub(super) fn seek_step(&self) -> f64 {
        if self.prefs.long_seek { 10. } else { 5. }
    }

    pub(super) fn compact_toggle(&mut self) {
        self.compact_audio = !self.compact_audio;
        self.compact_label();
        if model::save_compact_audio(self.private, self.compact_audio).is_err() {
            self.toast("Changed for this session. Could not save the preference.");
        }
        self.mini_sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_art_does_not_expand_the_music_player() {
        let mut tracks = model::Info::default();
        assert!(!music(&tracks));
        tracks.audio.push(model::Track::default());
        assert!(music(&tracks));
        tracks.video = true;
        tracks.cover = true;
        assert!(music(&tracks));
        tracks.cover = false;
        assert!(!music(&tracks));
    }
}
