//! Dialogue boost and ReplayGain menu switches. What they do in mpv lives in
//! `crate::dialogue`.
use super::{Desktop, model};

impl Desktop {
    pub(super) fn dialogue_apply(&mut self) -> Result<(), String> {
        if self.dialogue {
            let args = crate::dialogue::command(true);
            self.player
                .command(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
        }
        self.dialogue_label();
        Ok(())
    }

    fn dialogue_label(&self) {
        self.ui.button_label(
            "dialogue",
            if self.dialogue {
                "Dialogue boost: on"
            } else {
                "Dialogue boost: off"
            },
        );
    }

    pub(super) fn dialogue_toggle(&mut self) -> Result<(), String> {
        let on = !self.dialogue;
        let args = crate::dialogue::command(on);
        self.player
            .command(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
        self.dialogue = on;
        self.dialogue_label();
        if model::save_dialogue_boost(self.private, on).is_err() {
            self.toast("Changed for this session. Could not save the preference.");
        } else {
            self.toast(crate::dialogue::label(on));
        }
        Ok(())
    }

    pub(super) fn replay_gain_apply(&mut self) -> Result<(), String> {
        let value = crate::dialogue::replay_gain(self.replay_gain);
        self.player.set("replaygain", value)?;
        self.ui.button_label(
            "replay_gain",
            if self.replay_gain {
                "ReplayGain: on"
            } else {
                "ReplayGain: off"
            },
        );
        Ok(())
    }

    pub(super) fn replay_gain_toggle(&mut self) -> Result<(), String> {
        self.replay_gain = !self.replay_gain;
        self.replay_gain_apply()?;
        if model::save_replay_gain(self.private, self.replay_gain).is_err() {
            self.toast("Changed for this session. Could not save the preference.");
        } else {
            self.toast(crate::dialogue::replay_gain_label(self.replay_gain));
        }
        Ok(())
    }
}
