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
    job: Option<(u64, Job, Option<PathBuf>)>,
}

fn tools_file() -> Option<PathBuf> {
    Some(
        crate::core::Settings::file()?
            .parent()?
            .join("whisper.json"),
    )
}

impl Autosub {
    fn choices(&mut self, private: bool, settings: impl FnOnce() -> Option<PathBuf>) -> &mut Tools {
        self.tools.get_or_insert_with(|| {
            if private {
                Tools::default()
            } else {
                settings().map(|f| Tools::load(&f)).unwrap_or_default()
            }
        })
    }
}

#[test]
fn private_choices_never_consult_saved_whisper_settings() {
    let mut session = Autosub::default();
    let forbidden = || panic!("private session looked up saved settings");
    assert_eq!(*session.choices(true, forbidden), Tools::default());
    let model = PathBuf::from("chosen.bin");
    session.choices(true, forbidden).model = Some(model.clone());
    assert_eq!(session.choices(true, forbidden).model, Some(model));
}

impl App {
    pub(super) fn autosub_label(&self) -> String {
        match &self.autosub.job {
            Some((source, job, None)) if *source == self.source_generation => {
                format!("Stop transcribing ({}%)", job.percent())
            }
            _ => "Generate subtitles with whisper.cpp…".into(),
        }
    }

    fn whisper(&mut self) -> &mut Tools {
        self.autosub.choices(self.private, tools_file)
    }

    pub(super) fn autosub_forget(&mut self) {
        self.autosub.job = None;
    }

    pub(super) fn generated_srt(&self) -> Option<&Path> {
        let (source, _, output) = self.autosub.job.as_ref()?;
        if *source != self.source_generation {
            return None;
        }
        output.as_deref()
    }

    pub(super) fn autosub_export(&mut self, dest: &Path) {
        let result = self
            .generated_srt()
            .ok_or("Generate subtitles first.")
            .and_then(|source| crate::autosub::save_srt(source, dest));
        self.notify(result.err().unwrap_or("Subtitles saved."));
    }

    pub(super) fn autosub_click(&mut self) {
        if let Some((source, _, None)) = &self.autosub.job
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
                self.autosub.job = Some((self.source_generation, job, None));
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
        if finished.is_some() {
            return;
        }
        let Some(result) = job.poll() else {
            return;
        };
        match result {
            Ok(srt) => {
                *finished = Some(srt.clone());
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
