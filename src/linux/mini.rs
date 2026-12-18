//! Compact audio window ("mini player"), as on Windows: while an audio-only
//! file plays, the window shrinks to a small now-playing card with the same
//! controls. It is a presentation change only; the queue, position and
//! settings stay as they are, and the previous size comes back for video.
use super::{Desktop, ffi::*, model};

/// Windows uses 512 × 264 logical pixels; GTK's header and transport rows
/// are a little taller, so allow for them.
const MINI: (i32, i32) = (520, 300);

#[derive(Default)]
pub(super) struct Mini {
    /// The window is compact now.
    pub active: bool,
    /// The size to restore when video comes back.
    saved: Option<(i32, i32)>,
}

impl Desktop {
    fn maximized(&self) -> bool {
        unsafe { gtk_window_is_maximized(self.ui.w("window")) != 0 }
    }

    /// Compact for audio-only playback, expanded otherwise. Never shrinks a
    /// window the person maximized.
    pub(super) fn mini_sync(&mut self) {
        let audio = self.loaded && !self.tracks.video && !self.tracks.audio.is_empty();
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
                let (mut w, mut h) = (0, 0);
                gtk_window_get_size(window, &mut w, &mut h);
                self.mini.saved = Some((w, h));
                gtk_style_context_add_class(style, c"mini".as_ptr());
                gtk_window_resize(window, MINI.0, MINI.1);
            } else {
                gtk_style_context_remove_class(style, c"mini".as_ptr());
                if let Some((w, h)) = self.mini.saved.take() {
                    gtk_window_resize(window, w, h);
                }
            }
        }
        self.mini.active = want;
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

    pub(super) fn compact_toggle(&mut self) {
        self.compact_audio = !self.compact_audio;
        self.compact_label();
        if model::save_compact_audio(self.private, self.compact_audio).is_err() {
            self.toast("Changed for this session. Could not save the preference.");
        }
        self.mini_sync();
    }
}
