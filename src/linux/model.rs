//! Local media admission, metadata and per-cut bookmarks for the Linux shell.
use crate::{media, mpv::Player};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

/// "1 file", "3 files".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
pub fn clock(secs: f64) -> String {
    let s = secs.clamp(0., 359_999_999.) as u64;
    if s > 3599 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
pub fn label(s: &str) -> String {
    s.chars()
        .filter(|v| !v.is_control() && !matches!(v,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(100)
        .collect()
}
/// How long a toast stays: 3 s, plus 1 s for every 30 characters past 50,
/// up to 6 s.
pub fn toast_time(message: &str) -> std::time::Duration {
    let extra = message
        .chars()
        .count()
        .saturating_sub(50)
        .div_ceil(30)
        .min(3);
    std::time::Duration::from_secs(3 + extra as u64)
}

pub fn file_title(p: &Path) -> String {
    label(&p.file_name().unwrap_or_default().to_string_lossy())
}

pub fn files(paths: Vec<PathBuf>) -> (Vec<PathBuf>, usize) {
    let mut out = vec![];
    let mut skipped = 0;
    for path in paths {
        let Some(p) = media::normalize(&path) else {
            skipped += 1;
            continue;
        };
        let r = if p.is_dir() {
            fs::read_dir(p).map(|items| {
                let mut files = items
                    .filter_map(Result::ok)
                    .filter(|item| {
                        item.file_type().is_ok_and(|t| t.is_file())
                            && media::file_name_is_media(&item.path())
                    })
                    .take(20_001)
                    .map(|item| item.path())
                    .collect::<Vec<_>>();
                // As on Windows: videos before pictures, numbers in
                // natural order ("Episode 2" before "Episode 10").
                files.sort_by(|a, b| {
                    let name = |p: &PathBuf| {
                        p.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    };
                    media::is_picture(a)
                        .cmp(&media::is_picture(b))
                        .then_with(|| media::natural_name_cmp(&name(a), &name(b)))
                        .then_with(|| name(a).cmp(&name(b)))
                });
                (files, 0)
            })
        } else if media::extension(&p, media::LISTS) {
            fs::metadata(&p).and_then(|m| media::playlist(&p, &m))
        } else if media::extension(&p, media::QUEUES) {
            media::saved_queue(&p, &|| false)
        } else if media::explicit_file(&p) {
            Ok((vec![p], 0))
        } else {
            skipped += 1;
            continue;
        };
        if let Ok((mut items, bad)) = r {
            skipped += bad;
            out.append(&mut items)
        } else {
            skipped += 1;
        }
        if out.len() > 20_000 {
            skipped += out.len() - 20_000;
            out.truncate(20_000);
            break;
        }
    }
    // mpv commands take UTF-8 text; count the rest so the user is told.
    let before = out.len();
    out.retain(|p| p.to_str().is_some());
    skipped += before - out.len();
    (out, skipped)
}
#[derive(Default, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub label: String,
    pub selected: bool,
    /// Subtitles only: text (not picture) codec.
    pub text: bool,
    pub embedded: Option<crate::subtitle_cues::Embedded>,
    /// A separate file added to the video.
    pub external: Option<PathBuf>,
}
#[derive(Default, Debug, PartialEq)]
pub struct Info {
    pub audio: Vec<Track>,
    pub subs: Vec<Track>,
    pub chapters: Vec<(f64, String)>,
    pub chapter_boundaries_reliable: bool,
    pub video: bool,
    pub cover: bool,
    pub still: bool,
}
pub fn info(p: &Player) -> Info {
    let mut result = Info::default();
    p.read_node("track-list", |list| {
        for row in list.array().iter().take(256) {
            let Some(id) = row.item("id").and_then(|n| n.integer()) else {
                continue;
            };
            let text = |key| row.item(key).and_then(|n| n.as_str()).unwrap_or_default();
            let flag = |key| row.item(key).is_some_and(|n| n.flag());
            let kind = text("type");
            let bucket = match kind {
                "video" => {
                    if flag("selected") {
                        result.cover = flag("albumart");
                        result.still = flag("image") && !result.cover;
                        result.video = true;
                    }
                    continue;
                }
                "audio" => &mut result.audio,
                "sub" => &mut result.subs,
                _ => continue,
            };
            let description = ["lang", "title", "codec"]
                .iter()
                .map(|k| label(text(k)))
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            bucket.push(Track {
                id,
                label: if description.is_empty() {
                    format!("Track {id}")
                } else {
                    description
                },
                // mpv marks the second subtitle (secondary-sid) as selected
                // too; only main-selection 0 is the main track.
                selected: flag("selected")
                    && row.item("main-selection").and_then(|n| n.integer()) != Some(1),
                text: kind == "sub" && crate::subtitle_cues::is_text_codec(text("codec")),
                embedded: crate::subtitle_cues::Embedded::selected(row, p),
                external: flag("external")
                    .then(|| text("external-filename"))
                    .filter(|f| !f.is_empty())
                    .map(PathBuf::from),
            });
        }
    });
    let mut chapters_complete = true;
    p.read_node("chapter-list", |list| {
        chapters_complete = list.array().len() <= 1024;
        for (i, row) in list.array().iter().take(1024).enumerate() {
            let Some(at) = row
                .item("time")
                .and_then(|n| n.real())
                .filter(|s| s.is_finite() && *s >= 0.)
            else {
                chapters_complete = false;
                continue;
            };
            let name = label(
                row.item("title")
                    .and_then(|n| n.as_str())
                    .unwrap_or_default(),
            );
            result.chapters.push((
                at,
                if name.is_empty() {
                    format!("Chapter {}", i + 1)
                } else {
                    name
                },
            ));
        }
    });
    result.chapter_boundaries_reliable =
        crate::chapter_meta::prepare(&mut result.chapters, chapters_complete);
    result
}
/// Use the same conservative embedded-opening policy as the Windows shell.
pub fn intro(chapters: &[(f64, String)], at: f64, duration: f64, reliable: bool) -> Option<f64> {
    let (start, end, _) = crate::chapter_meta::opening(chapters, duration, reliable)?;
    (at >= start && at + 0.25 < end).then_some(end)
}
fn state_root(private: bool) -> Option<PathBuf> {
    if private {
        return None;
    }
    #[cfg(target_os = "macos")]
    let dir = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("Library/Application Support/Fio"))?;
    #[cfg(target_os = "linux")]
    let dir = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })?;
    Some(dir.join("fio-player"))
}
pub fn caption_color(private: bool) -> crate::caption_style::Color {
    let Some(path) = state_root(private).map(|d| d.join("caption-color.json")) else {
        return Default::default();
    };
    let mut data = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(129).read_to_end(&mut data))
        .is_ok()
        && data.len() < 129
    {
        serde_json::from_slice(&data).unwrap_or_default()
    } else {
        Default::default()
    }
}
pub fn save_caption_color(private: bool, color: crate::caption_style::Color) -> io::Result<()> {
    save_state(private, "caption-color.json", &serde_json::to_vec(&color)?)
}
/// Preferred audio and subtitle languages, as on Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Languages {
    pub audio: crate::languages::Lang,
    pub subtitles: crate::languages::Lang,
}
pub fn languages(private: bool) -> Languages {
    let Some(path) = state_root(private).map(|d| d.join("languages.json")) else {
        return Default::default();
    };
    let mut data = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(257).read_to_end(&mut data))
        .is_ok()
        && data.len() < 257
    {
        serde_json::from_slice(&data).unwrap_or_default()
    } else {
        Default::default()
    }
}
pub fn save_languages(private: bool, langs: Languages) -> io::Result<()> {
    save_state(private, "languages.json", &serde_json::to_vec(&langs)?)
}
/// Recent local files, newest first, as on Windows. Never in a private
/// window.
pub const RECENT: usize = 50;
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RecentItem {
    pub path: PathBuf,
    /// Where it stopped, for the start screen's Continue. The resume
    /// file still decides where it really starts.
    pub pos: f64,
    pub length: f64,
}
pub fn recent(private: bool) -> Vec<RecentItem> {
    let Some(path) = state_root(private).map(|d| d.join("recent.json")) else {
        return Vec::new();
    };
    let mut data = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(262_145).read_to_end(&mut data))
        .is_err()
        || data.len() > 262_144
    {
        return Vec::new();
    }
    let mut list: Vec<RecentItem> = serde_json::from_slice(&data).unwrap_or_default();
    list.retain(|r| r.path.is_absolute() && crate::media::path_in_scope(&r.path));
    list.truncate(RECENT);
    list
}
fn state_writer(dir: &Path, name: &str) -> io::Result<File> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join(name))
}

fn history_lock(dir: &Path) -> io::Result<File> {
    let lock = state_writer(dir, ".recent-writer")?;
    // Another window holds this only for one small write.
    let mut tries = 0;
    while let Err(e) = lock.try_lock() {
        tries += 1;
        if tries > 20 {
            return Err(e.into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(lock)
}

/// A clear retires every file that was open at that moment. Check again
/// under the same lock when an asynchronous save actually runs.
#[derive(Clone)]
pub struct History {
    dir: PathBuf,
    generation: u64,
}

impl History {
    fn generation(dir: &Path) -> io::Result<u64> {
        match File::open(dir.join(".history-generation")) {
            Ok(mut file) => {
                let mut bytes = [0; 8];
                match file.read_exact(&mut bytes) {
                    Ok(()) => Ok(u64::from_le_bytes(bytes)),
                    // Cut short by a crash or a full disk. Saving and
                    // clearing must go on.
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
                    Err(e) => Err(e),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(e),
        }
    }

    pub fn open(private: bool) -> Option<Self> {
        let dir = state_root(private)?;
        let generation = Self::generation(&dir).ok()?;
        Some(Self { dir, generation })
    }

    pub fn update(&self, write: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let _lock = history_lock(&self.dir)?;
        if Self::generation(&self.dir)? == self.generation {
            write()?;
        }
        Ok(())
    }

    fn clear_at(dir: &Path) -> io::Result<()> {
        let _lock = history_lock(dir)?;
        let file = dir.join(".history-generation");
        let next = match Self::generation(dir)? {
            // Damaged: the count is lost, so take a number no open window
            // can hold.
            0 if file.exists() => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(u64::MAX / 2, |t| t.as_nanos() as u64),
            last => last.wrapping_add(1),
        };
        write_private(&file, &next.to_le_bytes())?;
        write_private(&dir.join("recent.json"), b"[]")?;
        for kind in ["resume-v1", "tracks-v1"] {
            match fs::remove_dir_all(dir.join(kind)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => (),
            }
        }
        Ok(())
    }

    pub fn clear(private: bool) -> io::Result<()> {
        state_root(private).map_or(Ok(()), |dir| Self::clear_at(&dir))
    }
}

/// Applies one change to the saved list, under a lock shared by all Fio
/// windows, and returns the new list. An old window sees the cleared list.
pub fn edit_recent(
    private: bool,
    history: Option<&History>,
    edit: impl Fn(&mut Vec<RecentItem>),
) -> io::Result<Vec<RecentItem>> {
    let dir = state_root(private).ok_or_else(|| io::Error::other("Private window."))?;
    let _lock = history_lock(&dir)?;
    let mut list = recent(private);
    if let Some(history) = history
        && history.generation != History::generation(&dir)?
    {
        return Ok(list);
    }
    let before = list.clone();
    edit(&mut list);
    list.truncate(RECENT);
    if list != before {
        save_state(private, "recent.json", &serde_json::to_vec(&list)?)?;
    }
    Ok(list)
}
/// Moves a file to the front, keeping where it stopped.
pub fn recent_first(list: &mut Vec<RecentItem>, path: &Path) {
    let item = list
        .iter()
        .position(|r| r.path == path)
        .map(|i| list.remove(i))
        .unwrap_or_else(|| RecentItem {
            path: path.to_path_buf(),
            ..Default::default()
        });
    list.insert(0, item);
}
/// mpv's name for the chosen sound output; empty follows the system.
pub fn audio_device(private: bool) -> String {
    let Some(path) = state_root(private).map(|d| d.join("audio-device.json")) else {
        return String::new();
    };
    let mut data = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(1025).read_to_end(&mut data))
        .is_ok()
        && data.len() < 1025
    {
        serde_json::from_slice::<String>(&data)
            .ok()
            .filter(|s| s.len() <= 512 && !s.chars().any(char::is_control))
            .unwrap_or_default()
    } else {
        String::new()
    }
}
pub fn save_audio_device(private: bool, name: &str) -> io::Result<()> {
    save_state(private, "audio-device.json", &serde_json::to_vec(name)?)
}
/// Volume and caption size the viewer left Fio with, as on Windows.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Levels {
    pub volume: f64,
    pub caption_size: f64,
}
impl Default for Levels {
    fn default() -> Self {
        Self {
            volume: 75.,
            caption_size: 100.,
        }
    }
}
impl Levels {
    /// Out-of-range or non-finite values fall back to the defaults.
    fn clean(self) -> Self {
        let d = Self::default();
        let fit = |v: f64, lo: f64, hi: f64, or: f64| {
            if v.is_finite() {
                v.round().clamp(lo, hi)
            } else {
                or
            }
        };
        Self {
            // Up to 150% while playing, but never start louder than 100%.
            volume: fit(self.volume, 0., 100., d.volume),
            caption_size: fit(self.caption_size, 50., 220., d.caption_size),
        }
    }
}
pub fn levels(private: bool) -> Levels {
    let Some(path) = state_root(private).map(|d| d.join("levels.json")) else {
        return Levels::default();
    };
    let mut data = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(257).read_to_end(&mut data))
        .is_ok()
        && data.len() < 257
    {
        serde_json::from_slice::<Levels>(&data)
            .unwrap_or_default()
            .clean()
    } else {
        Levels::default()
    }
}
pub fn save_levels(private: bool, levels: Levels) -> io::Result<()> {
    save_state(
        private,
        "levels.json",
        &serde_json::to_vec(&levels.clean())?,
    )
}
/// Atomically replace a small preference file in the private state folder.
/// Private mode keeps preferences for the session only.
fn save_state(private: bool, name: &str, data: &[u8]) -> io::Result<()> {
    let Some(dir) = state_root(private) else {
        return Ok(());
    };
    save_state_in(&dir, name, data)
}

fn save_state_in(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    let temp = dir.join(format!("{name}-{}.part", std::process::id()));
    // A crash can leave one behind, and process ids come back.
    let _ = fs::remove_file(&temp);
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
/// Review notes still in memory at quit, as Markdown (Windows writes a
/// recovery file too).
pub fn save_notes_recovery(private: bool, text: &str) -> io::Result<()> {
    let Some(dir) = state_root(private) else {
        return Ok(());
    };
    append_recovery(&dir, text)
}

fn recovery_lock(dir: &Path) -> io::Result<File> {
    // A concurrent quit can spend longer than the preference timeout in
    // sync_all. Wait for it rather than dropping the second window's notes.
    let lock = state_writer(dir, ".notes-writer")?;
    lock.lock()?;
    Ok(lock)
}

fn append_recovery(dir: &Path, text: &str) -> io::Result<()> {
    // Atomic replacement alone cannot protect two windows appending at quit.
    let _lock = recovery_lock(dir)?;
    let mut body = match fs::read_to_string(dir.join("notes-recovery.md")) {
        Ok(s) => s + "\n",
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    body.push_str(text);
    save_state_in(dir, "notes-recovery.md", body.as_bytes())
}
/// Moves last session's recovered notes aside so they are mentioned once,
/// and returns where they are now.
pub fn take_notes_recovery(private: bool) -> Option<PathBuf> {
    let dir = state_root(private)?;
    let from = dir.join("notes-recovery.md");
    if !from.is_file() {
        return None;
    }
    let _lock = recovery_lock(&dir).ok()?;
    // Never replace notes recovered earlier that are still there.
    let kept = (0..100)
        .map(|n| match n {
            0 => dir.join("notes-recovered.md"),
            n => dir.join(format!("notes-recovered-{n}.md")),
        })
        .find(|p| !p.exists())?;
    fs::rename(from, &kept).ok()?;
    Some(kept)
}
/// An opt-in switch stored as "on" or "off"; off when missing.
fn state_flag(private: bool, name: &str) -> bool {
    let Some(path) = state_root(private).map(|d| d.join(name)) else {
        return false;
    };
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(8).read_to_end(&mut data))
        .is_ok()
        && data == b"on"
}
fn save_state_flag(private: bool, name: &str, on: bool) -> io::Result<()> {
    save_state(private, name, if on { b"on" } else { b"off" })
}
/// Opt-in GPU decoding; off unless the viewer turned it on.
pub fn hardware_decoding(private: bool) -> bool {
    state_flag(private, "hardware-decoding")
}
pub fn save_hardware_decoding(private: bool, on: bool) -> io::Result<()> {
    save_state_flag(private, "hardware-decoding", on)
}
/// The whisper.cpp program and model the viewer chose.
pub fn whisper_tools(private: bool) -> crate::autosub::Tools {
    let Some(path) = state_root(private).map(|d| d.join("whisper.json")) else {
        return Default::default();
    };
    let mut data = Vec::new();
    if File::open(path)
        .and_then(|f| f.take(16_385).read_to_end(&mut data))
        .is_ok()
        && data.len() <= 16_384
    {
        serde_json::from_slice(&data).unwrap_or_default()
    } else {
        Default::default()
    }
}
pub fn save_whisper_tools(private: bool, tools: &crate::autosub::Tools) -> io::Result<()> {
    save_state(private, "whisper.json", &serde_json::to_vec(tools)?)
}
/// The compact audio window is on unless the viewer turned it off.
pub fn compact_audio(private: bool) -> bool {
    !state_flag(private, "compact-audio-off")
}
pub fn save_compact_audio(private: bool, on: bool) -> io::Result<()> {
    save_state_flag(private, "compact-audio-off", !on)
}
/// Preferences shared with Windows: on unless the viewer turned them off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub auto_next: bool,
    pub history: bool,
    pub resume: bool,
    /// Off unless turned on, as on Windows.
    pub skip_intros: bool,
    pub skip_credits: bool,
    pub long_seek: bool,
}
impl Prefs {
    /// Both the welcome button and its activation use this same decision.
    pub fn continuation(self, list: &[RecentItem]) -> Option<(usize, f64)> {
        if !self.history || !self.resume {
            return None;
        }
        list.iter()
            .enumerate()
            .find_map(|(i, r)| media::safe_resume(r.pos, r.length).map(|at| (i, at)))
    }
}
pub fn prefs(private: bool) -> Prefs {
    Prefs {
        auto_next: !state_flag(private, "auto-next-off"),
        history: !private && !state_flag(private, "history-off"),
        resume: !private && !state_flag(private, "resume-off"),
        skip_intros: state_flag(private, "skip-intros"),
        skip_credits: state_flag(private, "skip-credits"),
        long_seek: state_flag(private, "long-seek"),
    }
}
/// Saves only what changed: another window may have changed the others.
pub fn save_prefs(private: bool, before: Prefs, p: Prefs) -> io::Result<()> {
    for (name, old, new) in [
        ("auto-next-off", !before.auto_next, !p.auto_next),
        ("skip-intros", before.skip_intros, p.skip_intros),
        ("skip-credits", before.skip_credits, p.skip_credits),
        ("long-seek", before.long_seek, p.long_seek),
        ("history-off", !before.history, !p.history),
        ("resume-off", !before.resume, !p.resume),
    ] {
        if old != new {
            save_state_flag(private, name, new)?;
        }
    }
    Ok(())
}
/// Dialogue boost; off unless the viewer turned it on.
pub fn dialogue_boost(private: bool) -> bool {
    state_flag(private, "dialogue-boost")
}
pub fn save_dialogue_boost(private: bool, on: bool) -> io::Result<()> {
    save_state_flag(private, "dialogue-boost", on)
}
/// Off unless chosen, as mpv itself has it.
pub fn replay_gain(private: bool) -> bool {
    state_flag(private, "replaygain")
}
pub fn save_replay_gain(private: bool, on: bool) -> io::Result<()> {
    save_state_flag(private, "replaygain", on)
}
/// Mix surround down to two speakers; off unless chosen.
pub fn stereo(private: bool) -> bool {
    state_flag(private, "stereo")
}
pub fn save_stereo(private: bool, on: bool) -> io::Result<()> {
    save_state_flag(private, "stereo", on)
}
pub fn marks_path(p: &Path, private: bool) -> Option<PathBuf> {
    let dir = state_root(private)?;
    let m = p.metadata().ok()?;
    let own = identity_name(m.ino(), m.size(), m.mtime(), m.mtime_nsec());
    // FAT and exFAT have no inode numbers: Linux makes them up each time a
    // stick is plugged in. The file's name stands in for them.
    let name = if numbers_change(p) {
        name_identity(p, m.size(), m.mtime(), m.mtime_nsec())?
    } else {
        own.clone()
    };
    // Older keys also held the device number, which changes when a network
    // share is mounted again or USB drives come up in another order. Carry
    // a file's bookmarks, scene markers and resume point over once.
    let old = format!("{:x}-{own}", m.dev());
    for kind in ["bookmarks", "scene-markers-v2", "resume-v1", "tracks-v1"] {
        let to = dir.join(kind).join(&name);
        for from in [&own, &old] {
            let from = dir.join(kind).join(from);
            if from != to && !to.exists() && from.exists() {
                let _ = fs::rename(from, &to);
            }
        }
    }
    Some(dir.join("bookmarks").join(name))
}
fn numbers_change(p: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        File::open("/proc/self/mountinfo")
            .ok()
            .and_then(|f| crate::episode_folder::mount_type_in(io::BufReader::new(f), p))
            .is_some_and(|kind| matches!(kind.as_str(), "vfat" | "msdos" | "exfat"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = p;
        false
    }
}
/// FNV-1a of the file name, which must stay the same between versions.
fn name_identity(p: &Path, size: u64, mtime: i64, nsec: i64) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let hash = p
        .file_name()?
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        });
    Some(format!("n{}", identity_name(hash, size, mtime, nsec)))
}
fn identity_name(ino: u64, size: u64, mtime: i64, nsec: i64) -> String {
    format!("{ino:x}-{size:x}-{mtime:x}-{nsec:x}.json")
}
/// Scene markers live beside bookmarks, keyed by the same file identity.
pub fn scenes_path(p: &Path, private: bool) -> Option<PathBuf> {
    let marks = marks_path(p, private)?;
    Some(
        marks
            .parent()?
            .with_file_name("scene-markers-v2")
            .join(marks.file_name()?),
    )
}
/// The last position in a file, keyed like bookmarks.
pub fn resume_for(marks: &Path) -> Option<PathBuf> {
    Some(
        marks
            .parent()?
            .with_file_name("resume-v1")
            .join(marks.file_name()?),
    )
}
/// Audio and subtitle choices and timing for a file, keyed like bookmarks.
pub fn tracks_for(marks: &Path) -> Option<PathBuf> {
    Some(
        marks
            .parent()?
            .with_file_name("tracks-v1")
            .join(marks.file_name()?),
    )
}
/// Atomic replace with a private directory and file, like bookmarks.
pub fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("No state directory."))?;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    let temp = path.with_extension(format!("{}.part", std::process::id()));
    // A crash can leave one behind, and process ids come back.
    let _ = fs::remove_file(&temp);
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
pub fn scene_warnings(private: bool) -> u8 {
    let Some(path) = state_root(private).map(|d| d.join("scene-warnings")) else {
        return 0;
    };
    let mut data = Vec::new();
    let _ = File::open(path).and_then(|f| f.take(8).read_to_end(&mut data));
    match data.as_slice() {
        b"ask" => 1,
        b"skip" => 2,
        _ => 0,
    }
}
pub fn save_scene_warnings(private: bool, mode: u8) -> io::Result<()> {
    let value: &[u8] = match mode {
        1 => b"ask",
        2 => b"skip",
        _ => b"off",
    };
    save_state(private, "scene-warnings", value)
}
pub fn read_marks(path: &Path) -> io::Result<Vec<u64>> {
    let mut data = Vec::new();
    match File::open(path) {
        Ok(f) => {
            if !f.metadata()?.is_file() {
                return Err(io::Error::other("Invalid bookmark store."));
            }
            f.take(65_537).read_to_end(&mut data)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut v: Vec<u64> = serde_json::from_slice(&data)?;
    if data.len() > 65_536 || v.len() > 1024 {
        return Err(io::Error::other("Invalid bookmarks."));
    }
    v.sort_unstable();
    v.dedup();
    Ok(v)
}
pub fn edit_marks(path: &Path, at: u64, add: bool) -> io::Result<Vec<u64>> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("No state directory."))?;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join(".writer"))?;
    lock.try_lock()
        .map_err(|_| io::Error::other("Bookmarks are busy."))?;
    let mut v = match read_marks(path) {
        // Nothing here can be read back. Keep the file for whoever wants to
        // look, and start a new one.
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ) =>
        {
            fs::rename(path, path.with_extension("unreadable"))?;
            Vec::new()
        }
        marks => marks?,
    };
    if add {
        if v.len() >= 1024 {
            return Err(io::Error::other("Too many bookmarks."));
        }
        if !v.iter().any(|t| t.abs_diff(at) < 250) {
            v.push(at);
            v.sort_unstable();
        }
    } else {
        v.retain(|&t| t != at);
    }
    let temp = path.with_extension(format!("{}.part", std::process::id()));
    // A crash can leave one behind, and process ids come back.
    let _ = fs::remove_file(&temp);
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        f.write_all(&serde_json::to_vec(&v)?)?;
        f.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    Ok(v)
}
/// The name offered for what is saved from `file`; `None` keeps the plain one.
pub fn export_name(op: &str, file: &Path, at: f64) -> Option<String> {
    let stem: String = file.file_stem()?.to_str()?.chars().take(120).collect();
    Some(match op {
        "screenshot" => format!("{stem} {}.png", media::exact_time(at).replace(':', "-")),
        "scene_export" => format!("{stem} scene markers.json"),
        "export_notes" => format!("{stem} notes.md"),
        "export_srt" => format!("{stem}.srt"),
        _ => return None,
    })
}
/// A save dialog's answer with `ext` added when it has none. The dialog asked
/// about replacing the name as typed, so a longer one must not exist yet.
pub fn save_name(path: &Path, ext: &str) -> Result<PathBuf, String> {
    if crate::media::extension(path, &[ext]) {
        return Ok(path.to_path_buf());
    }
    use crate::media;
    // ".1080p" in "Show.S01E01.1080p" is part of the name, not a type.
    const OTHER: &[&str] = &["json", "md", "txt", "srt", "png", "jpg", "jpeg"];
    if [
        OTHER,
        media::VIDEO,
        media::AUDIO,
        media::PICTURES,
        media::LISTS,
        media::QUEUES,
        media::CAPTIONS,
    ]
    .iter()
    .any(|kind| media::extension(path, kind))
    {
        return Err(format!("Save with the .{ext} extension."));
    }
    let mut full = path.as_os_str().to_owned();
    full.push(format!(".{ext}"));
    let full = PathBuf::from(full);
    if full.exists() {
        return Err(format!(
            "{} already exists. Choose it, or type another name.",
            full.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    Ok(full)
}
/// Where the playing file is after row `gone` leaves the queue. The playing
/// file itself stays.
pub fn queue_without(current: Option<usize>, gone: usize) -> Option<usize> {
    current.map(|c| if gone < c { c - 1 } else { c })
}
/// Queue rows whose title contains `query`, ignoring case. An empty query
/// keeps every row.
pub fn queue_matches(titles: &[String], query: &str) -> Vec<usize> {
    let key = query.trim().to_lowercase();
    titles
        .iter()
        .enumerate()
        .filter_map(|(i, t)| t.to_lowercase().contains(&key).then_some(i))
        .collect()
}

/// Shuffles the items after `keep` (or all items when nothing is playing),
/// so the current file stays where it is.
pub fn shuffle_after<T>(items: &mut [T], keep: Option<usize>, mut seed: u64) {
    let from = keep.map_or(0, |i| i + 1).min(items.len());
    let rest = &mut items[from..];
    seed |= 1;
    for i in (1..rest.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        rest.swap(i, (seed % (i as u64 + 1)) as usize);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn concurrent_windows_keep_both_recoveries_and_preserve_unreadable_data() {
        use std::{fs, sync::Barrier, thread};
        let dir = std::env::temp_dir().join(format!("fio-recovery-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("notes-recovery.md");
        let start = Barrier::new(2);
        thread::scope(|scope| {
            for note in ["from A", "from B"] {
                let (dir, start) = (&dir, &start);
                scope.spawn(move || {
                    start.wait();
                    super::append_recovery(dir, note).unwrap();
                });
            }
        });
        let body = fs::read_to_string(&path).unwrap();
        assert!(matches!(body.as_str(), "from A\nfrom B" | "from B\nfrom A"));
        fs::write(&path, [0xff]).unwrap();
        assert!(super::append_recovery(&dir, "new").is_err());
        assert_eq!(fs::read(&path).unwrap(), [0xff]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn long_toasts_stay_longer_up_to_six_seconds() {
        use std::time::Duration;
        assert_eq!(super::toast_time("Speed 2×"), Duration::from_secs(3));
        assert_eq!(super::toast_time(&"x".repeat(50)), Duration::from_secs(3));
        assert_eq!(super::toast_time(&"x".repeat(51)), Duration::from_secs(4));
        assert_eq!(super::toast_time(&"x".repeat(110)), Duration::from_secs(5));
        assert_eq!(super::toast_time(&"x".repeat(500)), Duration::from_secs(6));
    }

    #[test]
    fn folders_open_in_natural_order_with_pictures_last() {
        let dir = std::env::temp_dir().join(format!("fio-order-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["Ep 10.mkv", "cover.jpg", "Ep 2.mkv", "ep 1.mp4"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let (files, skipped) = super::files(vec![dir.clone()]);
        let names: Vec<_> = files.iter().map(|p| super::file_title(p)).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(names.len(), 4);
        assert!(names[0].starts_with("ep 1"), "{names:?}");
        assert!(names[1].starts_with("Ep 2"), "{names:?}");
        assert!(names[2].starts_with("Ep 10"), "{names:?}");
        assert!(names[3].starts_with("cover"), "{names:?}");
    }

    #[test]
    fn toggling_resume_changes_continue_without_clearing_recent() {
        let mut settings = prefs(true);
        settings.history = true;
        let list = [RecentItem {
            path: "/a.mkv".into(),
            pos: 17.,
            length: 60.,
        }];
        assert_eq!(settings.continuation(&list), None);
        settings.resume = true;
        assert_eq!(settings.continuation(&list), Some((0, 17.)));
        settings.resume = false;
        assert_eq!(settings.continuation(&list), None);
        settings.resume = true;
        settings.history = false;
        assert_eq!(settings.continuation(&list), None);
    }

    #[test]
    fn clearing_history_blocks_another_windows_delayed_saves() {
        let dir = env::temp_dir().join(format!(
            "fio-history-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&dir).unwrap();
        let old = History {
            dir: dir.clone(),
            generation: 0,
        };
        let resume = dir.join("resume-v1/clip");
        let tracks = dir.join("tracks-v1/clip");
        let save = || {
            write_private(&resume, b"30")?;
            write_private(&tracks, b"2")
        };
        old.update(save).unwrap();
        assert!(resume.exists() && tracks.exists());
        History::clear_at(&dir).unwrap();
        old.update(save).unwrap();
        assert!(!resume.exists() && !tracks.exists());
        let fresh = History {
            dir: dir.clone(),
            generation: History::generation(&dir).unwrap(),
        };
        fresh.update(save).unwrap();
        old.update(|| fs::remove_file(&resume)).unwrap();
        assert!(resume.exists() && tracks.exists());
        fs::remove_dir_all(dir).unwrap();
        assert!(History::open(true).is_none());
    }
    #[test]
    fn recent_list_moves_a_file_first_and_keeps_its_place() {
        let item = |p: &str, pos| RecentItem {
            path: p.into(),
            pos,
            length: 100.,
        };
        let mut list = vec![item("/c.mkv", 1.), item("/a.mkv", 40.)];
        recent_first(&mut list, Path::new("/a.mkv"));
        assert_eq!(list, [item("/a.mkv", 40.), item("/c.mkv", 1.)]);
        recent_first(&mut list, Path::new("/b.mkv"));
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].path, Path::new("/b.mkv"));
    }

    #[test]
    fn saved_names_get_an_extension_but_never_replace_unasked() {
        let dir = env::temp_dir().join(format!("fio-save-name-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            save_name(&dir.join("Frame"), "png"),
            Ok(dir.join("Frame.png"))
        );
        assert_eq!(save_name(&dir.join("a.PNG"), "png"), Ok(dir.join("a.PNG")));
        assert!(save_name(&dir.join("a.jpg"), "png").is_err());
        // A dot in a title is not a file type.
        assert_eq!(
            save_name(&dir.join("Show.S01E01.1080p"), "md"),
            Ok(dir.join("Show.S01E01.1080p.md"))
        );
        assert_eq!(
            export_name("screenshot", Path::new("/v/Dr. Who.mkv"), 754.5).as_deref(),
            Some("Dr. Who 0-12-34.500.png")
        );
        assert_eq!(export_name("save", Path::new("/v/a.mkv"), 0.), None);
        fs::write(dir.join("Frame.png"), b"x").unwrap();
        assert!(save_name(&dir.join("Frame"), "png").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_history_count_still_saves_and_clears() {
        let dir = env::temp_dir().join(format!("fio-history-cut-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".history-generation"), b"abc").unwrap();
        fs::write(dir.join("recent.json"), b"[1]").unwrap();
        let open = |dir: &Path| History {
            dir: dir.to_owned(),
            generation: History::generation(dir).unwrap(),
        };
        let before = open(&dir);
        let mut wrote = false;
        before
            .update(|| {
                wrote = true;
                Ok(())
            })
            .unwrap();
        assert!(wrote);
        History::clear_at(&dir).unwrap();
        assert_eq!(fs::read(dir.join("recent.json")).unwrap(), b"[]");
        // The window from before the clear must not write again.
        before.update(|| panic!("stale")).unwrap();
        assert!(open(&dir).generation > 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn names_stand_in_for_changing_file_numbers() {
        let id = |p: &str| name_identity(Path::new(p), 5, 6, 7).unwrap();
        assert_eq!(id("/media/a/film.mkv"), id("/media/b/film.mkv"));
        assert_ne!(id("/media/a/film.mkv"), id("/media/a/film2.mkv"));
        assert!(id("/film.mkv").ends_with("-5-6-7.json"));
    }
    #[test]
    fn removing_a_row_keeps_the_playing_file() {
        assert_eq!(queue_without(Some(3), 1), Some(2));
        assert_eq!(queue_without(Some(1), 3), Some(1));
        assert_eq!(queue_without(None, 0), None);
    }

    #[test]
    fn queue_search_and_shuffle() {
        let titles = ["Pilot".to_string(), "Fall".into(), "pilot B".into()];
        assert_eq!(super::queue_matches(&titles, " PIL"), [0, 2]);
        assert_eq!(super::queue_matches(&titles, ""), [0, 1, 2]);
        let mut v: Vec<u32> = (0..50).collect();
        super::shuffle_after(&mut v, Some(9), 42);
        assert_eq!(v[..10], (0..10).collect::<Vec<_>>()[..]);
        assert_ne!(v, (0..50).collect::<Vec<_>>());
        v.sort_unstable();
        assert_eq!(v, (0..50).collect::<Vec<_>>());
        let mut one = [7];
        super::shuffle_after(&mut one, None, 1);
        super::shuffle_after(&mut one, Some(3), 1);
        assert_eq!(one, [7]);
    }
    use super::*;
    #[test]
    fn intros_need_both_a_name_and_a_bounded_end() {
        let mut v = vec![(3., "Opening Credits".into()), (15., "Start".into())];
        assert_eq!(intro(&v, 4., 60., true), Some(15.));
        assert_eq!(intro(&v, 2.99, 60., true), None);
        assert_eq!(intro(&v, 15., 60., true), None);
        assert_eq!(intro(&v, 4., 10., true), None);
        assert_eq!(intro(&v[..1], 4., 60., true), None);
        v[0].1 = "Opening speech".into();
        assert_eq!(intro(&v, 4., 60., true), None);
        v[0].1 = "Intro".into();
        v[1].0 = 680.;
        assert_eq!(intro(&v, 4., 1600., true), None);
    }
    #[test]
    fn marks_roundtrip_is_sorted_bounded_and_private() {
        let dir = env::temp_dir().join(format!("fio-marks-{}", std::process::id()));
        let p = dir.join("movie.json");
        assert_eq!(marks_path(&p, true), None);
        edit_marks(&p, 9900, true).unwrap();
        edit_marks(&p, 800, true).unwrap();
        edit_marks(&p, 850, true).unwrap();
        assert_eq!(read_marks(&p).unwrap(), [800, 9900]);
        edit_marks(&p, 800, false).unwrap();
        assert_eq!(read_marks(&p).unwrap(), [9900]);
        fs::write(&p, "rubbish").unwrap();
        assert!(read_marks(&p).is_err());
        // A new bookmark can be saved; the damaged file is set aside.
        assert_eq!(edit_marks(&p, 123, true).unwrap(), [123]);
        assert_eq!(read_marks(&p).unwrap(), [123]);
        assert_eq!(
            fs::read_to_string(p.with_extension("unreadable")).unwrap(),
            "rubbish"
        );
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn levels_read_back_clamped_and_skip_private() {
        let parse = |s: &str| {
            serde_json::from_str::<Levels>(s)
                .unwrap_or_default()
                .clean()
        };
        assert_eq!(
            parse(r#"{"volume":42.4,"caption_size":130}"#),
            Levels {
                volume: 42.,
                caption_size: 130.
            }
        );
        assert_eq!(
            parse(r#"{"volume":900}"#),
            Levels {
                volume: 100.,
                caption_size: 100.
            }
        );
        assert_eq!(parse(r#"{"caption_size":1}"#).caption_size, 50.);
        assert_eq!(parse("not json"), Levels::default());
        assert_eq!(levels(true), Levels::default());
        assert!(
            save_levels(
                true,
                Levels {
                    volume: 10.,
                    caption_size: 60.
                }
            )
            .is_ok()
        );
    }
    #[test]
    fn clocks_and_metadata_are_plain() {
        assert_eq!(clock(61.98), "01:01");
        assert_eq!(clock(3723.), "1:02:03");
        assert_eq!(label("A\n\u{202e}B"), "AB");
    }
}
