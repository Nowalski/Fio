//! "Generate subtitles" with the viewer's own whisper.cpp program and model.
//! See `crate::autosub` for the private decode and the external process.
use super::*;
use crate::autosub::{Job, TRACK, Tools, Voice};

pub(super) const READY: u32 = WM_APP + 51;

/// One job per opened file. A finished job is kept so its SRT stays on
/// disk while that file plays; dropping it deletes the private folder.
#[derive(Default)]
pub(super) struct Autosub {
    tools: Option<Tools>,
    job: Option<(u64, Job, bool)>,
}

fn tools_file() -> Option<PathBuf> {
    Some(
        crate::core::Settings::file()?
            .parent()?
            .join("whisper.json"),
    )
}

impl App {
    pub(super) fn autosub_label(&self) -> String {
        match &self.autosub.job {
            Some((source, job, false)) if *source == self.source_generation => {
                format!("Stop transcribing ({}%)", job.percent())
            }
            _ => "Generate subtitles with whisper.cpp…".into(),
        }
    }

    fn whisper(&mut self) -> &mut Tools {
        self.autosub
            .tools
            .get_or_insert_with(|| tools_file().map(|f| Tools::load(&f)).unwrap_or_default())
    }

    pub(super) fn autosub_click(&mut self) {
        if let Some((source, _, false)) = &self.autosub.job
            && *source == self.source_generation
        {
            self.autosub.job = None;
            self.notify("Transcription stopped.");
            return;
        }
        let Some(path) = self
            .queue
            .playing()
            .map(Path::to_owned)
            .filter(|_| self.loaded && self.stream.is_none())
        else {
            self.notify("Open a local file to generate subtitles.");
            return;
        };
        let Some(cli) = self.whisper().cli() else {
            self.notify("Choose whisper-cli.exe from your whisper.cpp folder.");
            unsafe { PostMessageW(self.hwnd, PICK, AUTOSUB_CLI, 0) };
            return;
        };
        let Some(model) = self.whisper().model() else {
            self.notify("Choose a whisper.cpp model file, like ggml-base.bin.");
            unsafe { PostMessageW(self.hwnd, PICK, AUTOSUB_MODEL, 0) };
            return;
        };
        let api = match crate::mpv::Api::load() {
            Ok(api) => api,
            Err(e) => return self.notify(e),
        };
        let owner = self.hwnd as usize;
        let wake = Box::new(move || unsafe {
            PostMessageW(owner as HWND, READY, 0, 0);
        });
        let tracks = self.info.audio_tracks.iter();
        let voice = Voice::heard(
            path,
            tracks.map(|t| (t.id, t.selected, t.external.as_deref())),
        );
        match Job::start(api, voice, cli, model, true, wake) {
            Ok(job) => {
                self.autosub.job = Some((self.source_generation, job, false));
                self.notify("Transcribing on this PC. Playback continues.");
            }
            Err(e) => self.notify(e),
        }
    }

    /// The picker chose the program or the model; continue from there.
    pub(super) fn autosub_chose(&mut self, id: usize, file: &Path) {
        if id == AUTOSUB_CLI {
            self.whisper().cli = Some(file.to_owned());
        } else {
            self.whisper().model = Some(file.to_owned());
        }
        if !self.private {
            let tools = self.whisper().clone();
            if tools_file().is_none_or(|f| tools.save(&f).is_err()) {
                self.notify("Couldn't save the choice. It lasts for this session.");
            }
        }
        self.autosub_click();
    }

    pub(super) fn autosub_ready(&mut self) {
        let Some((source, job, finished)) = &mut self.autosub.job else {
            return;
        };
        if *source != self.source_generation {
            self.autosub.job = None;
            return;
        }
        if *finished {
            return;
        }
        let Some(result) = job.poll() else {
            return;
        };
        *finished = true;
        match result {
            Ok(srt) => {
                if let Some(srt) = srt.to_str() {
                    let srt = srt.to_owned();
                    self.cmd(&["sub-add", &srt, "select", TRACK]);
                    self.set_captions_hidden(false);
                    self.notify("Subtitles from speech are ready.");
                }
            }
            Err(why) => {
                self.autosub.job = None;
                self.notify(why);
            }
        }
    }
}
