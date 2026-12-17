//! Opt-in hardware decoding. The default software renderer needs decoded
//! frames in memory, so it uses mpv's copy-back modes; the experimental
//! OpenGL renderer may keep frames on the GPU. mpv falls back to software
//! decoding when the GPU or driver can't handle a stream.
use super::{Desktop, model};

/// The mpv `hwdec` value for this renderer and preference.
pub(super) fn mode(on: bool, gl: bool) -> &'static str {
    match (on, gl) {
        (false, _) => "no",
        (true, false) => "auto-copy-safe",
        (true, true) => "auto-safe",
    }
}

/// A short status for the menu, from mpv's `hwdec-current`.
pub(super) fn label(on: bool, current: &str) -> String {
    match (on, current) {
        (false, _) => "Hardware decoding: off".into(),
        (true, "" | "no") => "Hardware decoding: on (software for this file)".into(),
        (true, api) => format!("Hardware decoding: on ({api})"),
    }
}

impl Desktop {
    pub(super) fn hwdec_apply(&mut self) -> Result<(), String> {
        self.player
            .set("hwdec", mode(self.hwdec, self.surface.gl()))?;
        self.hwdec_label();
        Ok(())
    }

    pub(super) fn hwdec_label(&self) {
        let current = if self.loaded {
            self.player.get("hwdec-current")
        } else {
            String::new()
        };
        let text = if self.hwdec && !self.loaded {
            "Hardware decoding: on".into()
        } else {
            label(self.hwdec, &current)
        };
        self.ui.button_label("hwdec", &text);
    }

    pub(super) fn hwdec_toggle(&mut self) -> Result<(), String> {
        self.hwdec = !self.hwdec;
        self.hwdec_apply()?;
        if model::save_hardware_decoding(self.private, self.hwdec).is_err() {
            self.toast("Changed for this session. Could not save the preference.");
        } else if self.hwdec {
            self.toast("Hardware decoding on. Fio uses software decoding when the GPU can't.");
        } else {
            self.toast("Hardware decoding off.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_back_for_the_software_renderer() {
        assert_eq!(mode(false, false), "no");
        assert_eq!(mode(false, true), "no");
        assert_eq!(mode(true, false), "auto-copy-safe");
        assert_eq!(mode(true, true), "auto-safe");
        assert_eq!(label(false, "vaapi-copy"), "Hardware decoding: off");
        assert_eq!(
            label(true, "vaapi-copy"),
            "Hardware decoding: on (vaapi-copy)"
        );
        assert!(label(true, "no").contains("software for this file"));
    }
}
