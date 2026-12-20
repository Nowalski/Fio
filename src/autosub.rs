//! Local subtitles from speech, using a whisper.cpp program and model the
//! viewer installed and chose. Fio ships no speech model and sends nothing
//! anywhere: the audio is decoded to a private temporary WAV, whisper.cpp
//! writes an SRT beside it, and both are deleted when the job is dropped.
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::Duration,
};

#[cfg(windows)]
const CLI: &str = "whisper-cli.exe";
#[cfg(not(windows))]
const CLI: &str = "whisper-cli";

/// The track title shown in subtitle menus.
pub const TRACK: &str = "Whisper (local)";

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Tools {
    pub cli: Option<PathBuf>,
    pub model: Option<PathBuf>,
}

impl Tools {
    #[cfg(windows)]
    pub fn load(file: &Path) -> Self {
        fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default()
    }
    #[cfg(windows)]
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        // Write beside, then replace: a cut-off write keeps the old file.
        let temp = file.with_extension("json.part");
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&temp, file).inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
    }
    /// The chosen program if it still exists, else `whisper-cli` on PATH.
    pub fn cli(&self) -> Option<PathBuf> {
        self.cli
            .clone()
            .filter(|p| p.is_file())
            .or_else(|| on_path(CLI))
            .or_else(|| {
                // Apps opened from Finder don't get Homebrew on PATH.
                if !cfg!(target_os = "macos") {
                    return None;
                }
                ["/opt/homebrew/bin", "/usr/local/bin"]
                    .iter()
                    .map(|d| Path::new(d).join(CLI))
                    .find(|p| p.is_file())
            })
    }
    pub fn model(&self) -> Option<PathBuf> {
        self.model.clone().filter(|p| p.is_file())
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// whisper.cpp prints `... progress =  42%` with `-pp`.
pub fn progress(line: &str) -> Option<u8> {
    let rest = line.split("progress =").nth(1)?.trim_start();
    let digits = rest.split('%').next()?.trim();
    digits.parse::<u8>().ok().filter(|n| *n <= 100)
}

pub struct Job {
    cancel: Arc<AtomicBool>,
    percent: Arc<AtomicU8>,
    done: Receiver<Result<PathBuf, String>>,
    dir: PathBuf,
}

impl Job {
    /// Decode and transcribe on one background thread. `api` is a fresh
    /// handle; the playing player is never touched.
    pub fn start(
        api: Arc<crate::mpv::Api>,
        media: PathBuf,
        cli: PathBuf,
        model: PathBuf,
        allow_mapped: bool,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let dir = private_dir().map_err(|_| "Could not create a private temporary folder.")?;
        let cancel = Arc::new(AtomicBool::new(false));
        let percent = Arc::new(AtomicU8::new(0));
        let (tx, done) = channel();
        let (c, p, d) = (cancel.clone(), percent.clone(), dir.clone());
        thread::Builder::new()
            .name("fio-whisper".into())
            .spawn(move || {
                let result = run(api, &media, &cli, &model, &d, allow_mapped, &c, &p, &*wake);
                if tx.send(result).is_ok() {
                    wake();
                }
            })
            .map_err(|_| "Could not start transcription.")?;
        Ok(Self {
            cancel,
            percent,
            done,
            dir,
        })
    }
    /// 0..=100 across decoding (first 10%) and transcription.
    pub fn percent(&self) -> u8 {
        self.percent.load(Ordering::Relaxed)
    }
    /// `None` while running; the SRT path or a reason once finished.
    pub fn poll(&self) -> Option<Result<PathBuf, String>> {
        match self.done.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Transcription stopped.".into())),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let dir = self.dir.clone();
        // The worker may still hold the WAV for a moment after cancelling.
        thread::spawn(move || {
            for _ in 0..50 {
                if fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                    return;
                }
                thread::sleep(Duration::from_millis(200));
            }
        });
    }
}

fn private_dir() -> std::io::Result<PathBuf> {
    sweep_stale();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fio-whisper-{}-{nonce:x}", std::process::id()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    Ok(dir)
}

/// A crash or forced quit can leave a job folder behind. Remove ones a
/// day old; a running Fio never keeps one that long without touching it.
fn sweep_stale() {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        let ours = entry
            .file_name()
            .to_string_lossy()
            .starts_with("fio-whisper-");
        if ours && old && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    api: Arc<crate::mpv::Api>,
    media: &Path,
    cli: &Path,
    model: &Path,
    dir: &Path,
    allow_mapped: bool,
    cancel: &AtomicBool,
    percent: &AtomicU8,
    wake: &(dyn Fn() + Sync),
) -> Result<PathBuf, String> {
    let wav = dir.join("audio.wav");
    crate::intro_pcm::whisper_wav(api, media, &wav, cancel, allow_mapped)
        .map_err(|e| e.to_string())?;
    percent.store(10, Ordering::Relaxed);
    wake();
    let base = dir.join("subtitles");
    let threads = thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let mut command = Command::new(cli);
    command
        .arg("-m")
        .arg(model)
        .arg("-f")
        .arg(&wav)
        .args([
            "-l",
            "auto",
            "-osrt",
            "-pp",
            "-t",
            &threads.to_string(),
            "-of",
        ])
        .arg(&base)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let mut child = command
        .spawn()
        .map_err(|_| "Could not run whisper-cli. Choose the program again.".to_string())?;
    let stderr = child.stderr.take();
    let status = thread::scope(|scope| {
        if let Some(err) = stderr {
            scope.spawn(move || {
                // Read raw bytes: whisper may print paths in the ANSI code
                // page, and stopping at a non-UTF-8 line would close the pipe.
                let mut reader = BufReader::new(err);
                let mut buf = Vec::new();
                // A line is read at most 4 KiB at a time, so a tool that
                // never prints a newline can't grow memory without end.
                while (&mut reader)
                    .take(4096)
                    .read_until(b'\n', &mut buf)
                    .is_ok_and(|n| n > 0)
                {
                    if let Some(n) = progress(String::from_utf8_lossy(&buf).trim_end()) {
                        let shown = 10 + (u16::from(n) * 9 / 10) as u8;
                        if percent.swap(shown, Ordering::Relaxed) != shown {
                            wake();
                        }
                    }
                    buf.clear();
                }
            });
        }
        loop {
            if cancel.load(Ordering::Relaxed) {
                // Killing closes stderr, which ends the reader.
                let _ = child.kill();
                let _ = child.wait();
                return Err("Transcription cancelled.".to_string());
            }
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => thread::sleep(Duration::from_millis(250)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("whisper-cli stopped unexpectedly.".to_string());
                }
            }
        }
    })?;
    let _ = fs::remove_file(&wav);
    let srt = base.with_extension("srt");
    if !status.success() || !srt.is_file() {
        return Err("whisper-cli could not transcribe this file. Check the model.".into());
    }
    percent.store(100, Ordering::Relaxed);
    Ok(srt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whisper_progress_lines() {
        assert_eq!(
            progress("whisper_print_progress_callback: progress =  42%"),
            Some(42)
        );
        assert_eq!(progress("progress = 100%"), Some(100));
        assert_eq!(progress("progress = 140%"), None);
        assert_eq!(progress("whisper_init_from_file"), None);
    }

    #[test]
    fn tools_round_trip_and_ignore_missing_files() {
        let tools = Tools {
            cli: Some("/nonexistent/whisper-cli".into()),
            model: Some("/nonexistent/ggml-base.bin".into()),
        };
        assert_eq!(tools.model(), None);
        let text = serde_json::to_string(&tools).unwrap();
        assert_eq!(serde_json::from_str::<Tools>(&text).unwrap(), tools);
    }
}
