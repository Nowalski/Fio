//! "Generate subtitles" with the viewer's own whisper.cpp. See
//! `crate::autosub` for the private decode and the external program.
use super::{Desktop, model};
use crate::autosub::{Job, TRACK, Voice};
use std::path::{Path, PathBuf};

/// One job per file. A finished job is kept so its SRT stays on disk
/// while the file plays; dropping it deletes the private folder.
#[derive(Default)]
pub(super) struct Autosub {
    job: Option<(PathBuf, Job, Option<PathBuf>)>,
}

const IDLE: &str = "Generate subtitles with whisper.cpp…";

fn wake() {
    unsafe { super::ffi::g_main_context_wakeup(std::ptr::null_mut()) }
}

impl Desktop {
    pub(super) fn autosub_click(&mut self) -> Result<(), String> {
        if let Some((_, _, None)) = &self.autosub.job {
            self.autosub.job = None;
            self.autosub_label();
            self.toast("Transcription stopped.");
            return Ok(());
        }
        let Some(path) = self.file_path().map(Path::to_path_buf) else {
            return Err("Generate subtitles works on local files.".into());
        };
        let Some(cli) = self.whisper.cli() else {
            self.toast("Choose your whisper-cli program from whisper.cpp.");
            self.dialog_for = self.opened;
            self.ui.file_dialog("whisper_cli");
            return Ok(());
        };
        let Some(model) = self.whisper.model() else {
            self.toast("Choose a whisper.cpp model file, like ggml-base.bin.");
            self.dialog_for = self.opened;
            self.ui.file_dialog("whisper_model");
            return Ok(());
        };
        let api = crate::mpv::Api::load()?;
        let tracks = self.tracks.audio.iter();
        let voice = Voice::heard(
            path.clone(),
            tracks.map(|t| (t.id, t.selected, t.external.as_deref())),
        );
        let job = Job::start(api, voice, cli, model, true, Box::new(wake))?;
        self.autosub.job = Some((path, job, None));
        self.autosub_label();
        self.toast("Transcribing on this computer. Playback continues.");
        Ok(())
    }

    /// The file chooser picked the program or model; continue from there.
    pub(super) fn autosub_chose(&mut self, op: &str, path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Err("Choose a file.".into());
        }
        if op == "whisper_cli" {
            self.whisper.cli = Some(path.to_path_buf());
        } else {
            self.whisper.model = Some(path.to_path_buf());
        }
        if model::save_whisper_tools(self.private, &self.whisper).is_err() {
            self.toast("Could not save the choice. It lasts for this session.");
        }
        // Playback moved on behind the dialog: don't transcribe that file.
        if self.dialog_for != self.opened {
            self.toast("A different file started. Generate subtitles again for this one.");
            return Ok(());
        }
        self.autosub_click()
    }

    /// A new file cancels a running job and forgets the last result.
    pub(super) fn autosub_forget(&mut self) {
        self.autosub.job = None;
        self.autosub_label();
    }

    pub(super) fn autosub_poll(&mut self) {
        let Some((media, job, finished)) = &self.autosub.job else {
            return;
        };
        if finished.is_some() {
            return;
        }
        let Some(result) = job.poll() else {
            let text = format!("Transcribing… {}%  ·  click to stop", job.percent());
            self.ui.button_label("autosub", &text);
            return;
        };
        let same = self.file_path() == Some(media.as_path());
        match result {
            Ok(srt) if same => {
                if let Some((_, _, output)) = &mut self.autosub.job {
                    *output = Some(srt.clone());
                }
                let added = srt
                    .to_str()
                    .map(|srt| self.player.command(&["sub-add", srt, "select", TRACK]));
                match added {
                    Some(Ok(())) => {
                        self.captions_show();
                        self.toast("Subtitles from speech are ready.");
                    }
                    _ => self.toast("whisper.cpp finished, but the subtitles could not be loaded."),
                }
            }
            Ok(_) => self.autosub.job = None,
            Err(why) => {
                self.autosub.job = None;
                self.toast(&why);
            }
        }
        self.autosub_label();
    }

    fn autosub_label(&self) {
        self.ui.button_label("autosub", IDLE);
        self.ui.show("export_srt", self.generated_srt().is_some());
    }

    fn generated_srt(&self) -> Option<&Path> {
        let (path, _, output) = self.autosub.job.as_ref()?;
        if self.file_path() != Some(path.as_path()) {
            return None;
        }
        output.as_deref()
    }

    pub(super) fn autosub_export(&mut self, dest: &Path) -> Result<(), String> {
        let source = self.generated_srt().ok_or("Generate subtitles first.")?;
        let path = model::save_name(dest, "srt")?;
        crate::autosub::save_srt(source, &path)?;
        self.toast("Subtitles saved.");
        Ok(())
    }
}
