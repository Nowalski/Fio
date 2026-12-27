//! Shell-independent local library and interaction rules.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use crate::media::file_name_is_media as is_media;
pub use crate::media::safe_resume;
pub use crate::review_notes::{Note, export_notes, stamp};
pub fn is_sub(path: &Path) -> bool {
    crate::media::extension(path, crate::media::CAPTIONS)
}
pub fn title(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub use crate::media::parse_time;

#[derive(Default)]
pub struct ScannedFiles {
    pub files: Vec<PathBuf>,
    // List positions are deliberate, even if a path is already in the queue.
    pub listed: std::collections::HashSet<usize>,
}

/// Scans only the folder selected by the user; never recursively follows links.
pub fn scan(
    inputs: Vec<PathBuf>,
    cancel: &std::sync::atomic::AtomicBool,
) -> (ScannedFiles, usize, Option<String>) {
    use crate::media;
    let cancelled = || cancel.load(std::sync::atomic::Ordering::Relaxed);
    let mut queue = ScannedFiles::default();
    let mut failed = 0;
    let mut reason = None;
    for p in inputs {
        if cancelled() {
            break;
        }
        let Some(p) = media::normalize(&p) else {
            failed += 1;
            continue;
        };
        if p.is_dir() {
            if let Ok(entries) = p.read_dir() {
                let mut batch = Vec::new();
                for entry in entries {
                    if cancelled() {
                        return (ScannedFiles::default(), 0, None);
                    }
                    let Ok(entry) = entry else {
                        failed += 1;
                        continue;
                    };
                    if !is_media(&entry.path()) || !entry.file_type().is_ok_and(|t| t.is_file()) {
                        continue;
                    }
                    batch.push((
                        entry.file_name().to_string_lossy().into_owned(),
                        entry.path(),
                    ));
                }
                batch.sort_by(|a, b| {
                    media::is_picture(&a.1)
                        .cmp(&media::is_picture(&b.1))
                        .then_with(|| media::natural_name_cmp(&a.0, &b.0))
                        .then_with(|| a.0.cmp(&b.0))
                });
                queue.files.extend(batch.into_iter().map(|(_, item)| item));
            } else {
                failed += 1;
            }
        } else if media::extension(&p, media::LISTS) || media::extension(&p, media::QUEUES) {
            let saved = media::extension(&p, media::QUEUES);
            let entries = if saved {
                media::saved_queue(&p, &cancelled)
            } else {
                p.metadata().and_then(|meta| media::playlist(&p, &meta))
            };
            match entries {
                Ok((paths, bad)) => {
                    failed += bad;
                    let start = queue.files.len();
                    queue.files.extend(paths);
                    queue.listed.extend(start..queue.files.len());
                    reason = Some(
                        if saved {
                            "No available local files in this saved queue."
                        } else {
                            "No playable local files in this playlist."
                        }
                        .to_owned(),
                    );
                }
                Err(e) => {
                    failed += 1;
                    reason = Some(e.to_string());
                }
            }
        } else if media::explicit_file(&p) {
            queue.files.push(p);
        } else {
            failed += 1;
        }
    }
    (queue, failed, reason)
}
pub fn seek_time(x: i32, left: i32, width: i32, duration: f64) -> f64 {
    if width <= 0 || !duration.is_finite() || duration <= 0. {
        0.
    } else {
        f64::from((x - left).clamp(0, width)) / f64::from(width) * duration
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub pos: f64,
    pub length: f64,
    #[serde(default)]
    pub identity: Option<Identity>,
    /// Audio and subtitle choices and timing the viewer made in this file.
    #[serde(default, skip_serializing_if = "crate::track_memory::Tracks::is_empty")]
    pub tracks: crate::track_memory::Tracks,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    bytes: u64,
    changed_ns: u64,
}
impl Identity {
    pub fn of(path: &Path) -> Option<Self> {
        Self::from_metadata(&path.metadata().ok()?)
    }
    pub fn from_metadata(m: &std::fs::Metadata) -> Option<Self> {
        let changed_ns = m
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        Some(Self {
            bytes: m.len(),
            changed_ns: u64::try_from(changed_ns).ok()?,
        })
    }
    /// This identity as saved before a daylight saving change on a FAT
    /// drive, both ways. See `resumes`.
    pub fn shifted(self) -> [Self; 2] {
        const HOUR: u64 = 3_600_000_000_000;
        [
            self.changed_ns.saturating_sub(HOUR),
            self.changed_ns.saturating_add(HOUR),
        ]
        .map(|changed_ns| Self { changed_ns, ..self })
    }
    /// The same bytes for a saved resume point. FAT drives store local
    /// time, so Windows shifts their times by an hour when daylight saving
    /// starts or ends; accept exactly that shift.
    pub fn resumes(&self, saved: &Self) -> bool {
        self.bytes == saved.bytes
            && matches!(
                self.changed_ns.abs_diff(saved.changed_ns),
                0 | 3_600_000_000_000
            )
    }
}
/// Paths name the same file; Windows file names ignore case.
pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || (cfg!(windows)
            && a.as_os_str().len() == b.as_os_str().len()
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Captions {
    pub size: u16,
    pub primary: u8,
    pub secondary: u8,
    pub color: crate::caption_style::Color,
}
impl Default for Captions {
    fn default() -> Self {
        Self {
            size: 100,
            primary: 100,
            secondary: 0,
            color: crate::caption_style::Color::White,
        }
    }
}
impl Captions {
    pub fn bounded(self) -> Self {
        Self {
            size: self.size.clamp(65, 175),
            primary: self.primary.min(100),
            secondary: self.secondary.min(100),
            color: self.color,
        }
    }
}

/// The windowed (restored) frame in workspace pixels, and whether it was
/// maximized, as `GetWindowPlacement` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}
impl Placement {
    /// A frame too small or absurdly large is not restored.
    fn sane(self) -> Option<Self> {
        let (w, h) = (
            i64::from(self.right) - i64::from(self.left),
            i64::from(self.bottom) - i64::from(self.top),
        );
        ((320..=32_768).contains(&w) && (200..=32_768).contains(&h)).then_some(self)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub volume: f64,
    pub history: bool,
    pub resume: bool,
    pub recent: Vec<Recent>,
    pub auto_next: bool,
    pub hardware: bool,
    pub compact_audio: bool,
    pub dark_menus: bool,
    pub timeline_previews: bool,
    pub automatic_intros: bool,
    pub dialogue_boost: bool,
    /// ReplayGain: even out the volume of tagged music.
    pub replay_gain: bool,
    /// Mix surround sound down for two speakers.
    pub stereo_mix: bool,
    /// Preferences › Advanced.
    pub skip_intros: bool,
    pub skip_credits: bool,
    pub pause_minimized: bool,
    pub long_seek: bool,
    pub audio_lang: crate::languages::Lang,
    pub sub_lang: crate::languages::Lang,
    /// mpv's name for the chosen sound output; empty follows the system.
    pub audio_device: String,
    pub captions: Captions,
    #[serde(deserialize_with = "crate::update::deserialize_channel")]
    pub update_channel: crate::update::Channel,
    pub window: Option<Placement>,
    history_epoch: u64,
    #[serde(skip)]
    baseline: Option<Preferences>,
    #[serde(skip)]
    device_baseline: String,
    #[serde(skip)]
    recent_changes: Vec<Recent>,
    #[serde(skip)]
    clear_on_save: bool,
    /// Files this window had open when another window cleared the history.
    #[serde(skip)]
    forgotten: Vec<PathBuf>,
}

#[derive(Clone, Copy)]
struct Preferences {
    volume: f64,
    history: bool,
    resume: bool,
    auto_next: bool,
    hardware: bool,
    compact_audio: bool,
    dark_menus: bool,
    timeline_previews: bool,
    automatic_intros: bool,
    dialogue_boost: bool,
    replay_gain: bool,
    stereo_mix: bool,
    skip_intros: bool,
    skip_credits: bool,
    pause_minimized: bool,
    long_seek: bool,
    audio_lang: crate::languages::Lang,
    sub_lang: crate::languages::Lang,
    captions: Captions,
    update_channel: crate::update::Channel,
    window: Option<Placement>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 75.,
            history: true,
            resume: true,
            recent: vec![],
            auto_next: true,
            hardware: true,
            compact_audio: true,
            dark_menus: true,
            timeline_previews: true,
            automatic_intros: true,
            dialogue_boost: false,
            replay_gain: false,
            stereo_mix: false,
            skip_intros: false,
            skip_credits: false,
            pause_minimized: false,
            long_seek: false,
            audio_lang: Default::default(),
            sub_lang: Default::default(),
            audio_device: String::new(),
            captions: Captions::default(),
            update_channel: crate::update::Channel::Stable,
            window: None,
            history_epoch: 0,
            baseline: None,
            device_baseline: String::new(),
            recent_changes: Vec::new(),
            clear_on_save: false,
            forgotten: Vec::new(),
        }
    }
}
// Only merge object fields. In particular, history arrays must be replaced
// whole so a cleared or pruned entry can never reappear from the old JSON.
fn merge_settings_document(old: &mut serde_json::Value, current: serde_json::Value) {
    match (old, current) {
        (serde_json::Value::Object(old), serde_json::Value::Object(current)) => {
            for (key, value) in current {
                merge_settings_document(old.entry(key).or_insert(serde_json::Value::Null), value);
            }
        }
        (old, current) => *old = current,
    }
}

impl Settings {
    pub fn file() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("FioPlayer").join("settings.json"))
    }
    fn saved_preferences(&self) -> Preferences {
        Preferences {
            volume: self.volume,
            history: self.history,
            resume: self.resume,
            auto_next: self.auto_next,
            hardware: self.hardware,
            compact_audio: self.compact_audio,
            dark_menus: self.dark_menus,
            timeline_previews: self.timeline_previews,
            automatic_intros: self.automatic_intros,
            dialogue_boost: self.dialogue_boost,
            replay_gain: self.replay_gain,
            stereo_mix: self.stereo_mix,
            skip_intros: self.skip_intros,
            skip_credits: self.skip_credits,
            pause_minimized: self.pause_minimized,
            long_seek: self.long_seek,
            audio_lang: self.audio_lang,
            sub_lang: self.sub_lang,
            captions: self.captions,
            update_channel: self.update_channel,
            window: self.window,
        }
    }
    fn from_file(p: &Path) -> std::io::Result<Self> {
        match std::fs::read(p) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(std::io::Error::from),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn load() -> Self {
        Self::load_from(Self::file().as_deref())
    }
    fn load_from(path: Option<&Path>) -> Self {
        let mut s = path
            .and_then(|p| Self::from_file(p).ok())
            .unwrap_or_default();
        s.volume = s.volume.clamp(0., 100.);
        s.captions = s.captions.bounded();
        s.window = s.window.and_then(Placement::sane);
        if !s.history {
            s.recent.clear();
        }
        s.recent.retain(|r| crate::media::path_in_scope(&r.path));
        for r in &mut s.recent {
            r.tracks = std::mem::take(&mut r.tracks).bounded();
        }
        // Keep resume points past the shown 50, as `remember` does.
        trim_recent(&mut s.recent);
        if s.audio_device.len() > 512 || s.audio_device.chars().any(char::is_control) {
            s.audio_device.clear();
        }
        s.baseline = Some(s.saved_preferences());
        s.device_baseline = s.audio_device.clone();
        s
    }
    /// A file is being opened on purpose: it may be remembered again.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn opened(&mut self) {
        self.forgotten.clear();
    }
    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.recent_changes.clear();
        self.clear_on_save = true;
    }
    pub fn write(&mut self) -> std::io::Result<()> {
        let Some(p) = Self::file() else {
            return Err(std::io::Error::other("Local app data is unavailable"));
        };
        self.write_to(&p)
    }
    fn write_to(&mut self, p: &Path) -> std::io::Result<()> {
        use std::{fs, io, thread, time::Duration};
        fs::create_dir_all(p.parent().expect("settings directory"))?;
        // A dedicated sidecar protects the entire read/merge/replace
        // transaction, rather than locking the JSON inode we replace.
        let guard = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(p.with_extension("lock"))?;
        // The other window holds the lock through a read, merge, sync and
        // rename, which can pass 100 ms on a busy disk: wait up to 1.5 s.
        let mut retries = 150;
        loop {
            match guard.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if retries > 0 => {
                    retries -= 1;
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e.into()),
            }
        }
        let damaged = p.with_extension("json.damaged");
        let (mut disk, mut original) = match fs::read(p) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                (Self::default(), serde_json::Value::Null)
            }
            Err(e) => return Err(e),
            Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                // Not JSON at all: empty, truncated or zero-filled after a
                // power loss. It must not block every later save. Keep the
                // bytes beside it and continue from defaults, which is also
                // what this window loaded at startup.
                Err(_) => {
                    let _ = fs::rename(p, &damaged);
                    (Self::default(), serde_json::Value::Null)
                }
                Ok(json) => match serde_json::from_value::<Self>(json.clone()) {
                    Ok(settings) => (settings, json),
                    // Valid JSON this build can't read, for example from a
                    // newer build: never discard it, except to honor an
                    // explicit history clear.
                    Err(_) if self.clear_on_save => (Self::default(), serde_json::Value::Null),
                    Err(e) => return Err(e.into()),
                },
            },
        };
        let baseline = self
            .baseline
            .unwrap_or_else(|| Self::default().saved_preferences());
        // Never write an untouched field from a window that may have been
        // open before a different window changed it.
        macro_rules! changed {
            ($($key:ident),+) => { $(if self.$key != baseline.$key { disk.$key = self.$key; })+ };
        }
        changed!(
            volume,
            history,
            resume,
            auto_next,
            hardware,
            compact_audio,
            dark_menus,
            timeline_previews,
            automatic_intros,
            dialogue_boost,
            replay_gain,
            stereo_mix,
            skip_intros,
            skip_credits,
            pause_minimized,
            long_seek,
            audio_lang,
            sub_lang,
            update_channel,
            window
        );
        if self.captions.size != baseline.captions.size {
            disk.captions.size = self.captions.size;
        }
        if self.captions.primary != baseline.captions.primary {
            disk.captions.primary = self.captions.primary;
        }
        if self.captions.secondary != baseline.captions.secondary {
            disk.captions.secondary = self.captions.secondary;
        }
        if self.captions.color != baseline.captions.color {
            disk.captions.color = self.captions.color;
        }
        if self.audio_device != self.device_baseline {
            disk.audio_device = self.audio_device.clone();
        }
        if self.clear_on_save {
            disk.history_epoch = disk
                .history_epoch
                .checked_add(1)
                .ok_or_else(|| io::Error::other("History revision exhausted"))?;
            disk.recent.clear();
        } else if disk.history && self.history_epoch == disk.history_epoch {
            // Apply only history recorded in this window, never its startup
            // copy. Sessions opened before a clear won't restore old items.
            for item in self.recent_changes.iter().rev() {
                disk.recent.retain(|old| !same_path(&old.path, &item.path));
                disk.recent.insert(0, item.clone());
            }
        }
        if !disk.history {
            disk.recent.clear();
        }
        disk.recent.retain(|r| crate::media::path_in_scope(&r.path));
        trim_recent(&mut disk.recent);
        let temp = p.with_extension(format!("{}.tmp", std::process::id()));
        merge_settings_document(&mut original, serde_json::to_value(&disk)?);
        let bytes = serde_json::to_vec_pretty(&original)?;
        let save = fs::File::create(&temp)
            .and_then(|mut file| {
                use std::io::Write;
                file.write_all(&bytes)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temp, p));
        if save.is_err() {
            let _ = fs::remove_file(&temp);
        }
        save?;
        // A set-aside copy can hold old history; clearing history clears it.
        if self.clear_on_save || !disk.history {
            let _ = fs::remove_file(&damaged);
        }
        if !self.clear_on_save && self.history_epoch != disk.history_epoch {
            // Another window cleared the history. What this window recorded
            // before is gone for good; files opened from now on count.
            self.forgotten = self
                .recent_changes
                .drain(..)
                .map(|item| item.path)
                .collect();
        }
        self.history_epoch = disk.history_epoch;
        for r in &mut disk.recent {
            r.tracks = std::mem::take(&mut r.tracks).bounded();
        }
        self.recent = disk.recent;
        self.recent_changes.clear();
        self.clear_on_save = false;
        self.baseline = Some(self.saved_preferences());
        self.device_baseline = self.audio_device.clone();
        Ok(())
    }
    /// The saved position and the file identity it belongs to, without
    /// touching the file system: a stat here would run on the UI thread and
    /// can stall for a network timeout. The playback worker, which already
    /// reads the file's metadata to open it, applies the time only if the
    /// identity still matches.
    pub fn resume_candidate(&self, path: &Path) -> Option<(f64, Identity)> {
        if !self.history || !self.resume || !crate::media::path_in_scope(path) {
            return None;
        }
        let r = self.recent.iter().find(|r| same_path(&r.path, path))?;
        Some((safe_resume(r.pos, r.length)?, r.identity?))
    }
    #[cfg(test)]
    pub fn initial_resume(&self, path: &Path) -> Option<f64> {
        let (at, marked) = self.resume_candidate(path)?;
        (Identity::of(path) == Some(marked)).then_some(at)
    }
    /// The welcome screen never probes or opens former paths in the background.
    /// A real open rechecks the recorded identity before applying the time.
    pub fn continue_item(&self) -> Option<&Recent> {
        if !self.history || !self.resume {
            return None;
        }
        self.recent.iter().find(|r| {
            r.identity.is_some()
                && crate::media::path_in_scope(&r.path)
                && safe_resume(r.pos, r.length).is_some()
        })
    }
    #[cfg(any(test, not(windows)))]
    pub fn remember(&mut self, path: &Path, pos: f64, length: f64) {
        self.remember_snapshot(path, pos, length, Identity::of(path));
    }
    #[cfg(windows)]
    pub fn remember_loaded(
        &mut self,
        path: &Path,
        pos: f64,
        length: f64,
        identity: Option<Identity>,
    ) {
        // The playback worker captured this identity when it opened the
        // file. Do not stat the source again on the UI thread: a missing
        // drive or stalled provider can block Close or switching files.
        // Resume still verifies the current file against the saved identity.
        if self.history && identity.is_some() && crate::media::path_in_scope(path) {
            self.remember_snapshot(path, pos, length, identity);
        }
    }
    fn remember_snapshot(
        &mut self,
        path: &Path,
        pos: f64,
        length: f64,
        identity: Option<Identity>,
    ) {
        if self.history && !self.forgotten.iter().any(|gone| same_path(gone, path)) {
            // A file can be admitted before its first timing snapshot arrives.
            // Keep an existing resume for this exact file if closing/switching
            // during that gap; a real zero position with known length still resets.
            if (!length.is_finite() || length <= 0. || !pos.is_finite() || pos < 0.)
                && identity.is_some()
                && self.recent.iter().any(|old| {
                    same_path(&old.path, path)
                        && old.identity == identity
                        && safe_resume(old.pos, old.length).is_some()
                })
            {
                return;
            }
            let length = if length.is_finite() {
                length.max(0.)
            } else {
                0.
            };
            // Track choices belong to these exact bytes, like the resume point.
            let tracks = self
                .recent
                .iter()
                .find(|old| {
                    same_path(&old.path, path)
                        && old
                            .identity
                            .zip(identity)
                            .is_some_and(|(old, now)| now.resumes(&old))
                })
                .map(|old| old.tracks.clone())
                .unwrap_or_default();
            let item = Recent {
                path: path.to_path_buf(),
                pos: safe_resume(pos, length).unwrap_or_default(),
                length,
                identity,
                tracks,
            };
            self.recent.retain(|r| !same_path(&r.path, path));
            self.recent.insert(0, item.clone());
            trim_recent(&mut self.recent);
            self.recent_changes.retain(|r| !same_path(&r.path, path));
            self.recent_changes.insert(0, item);
            trim_recent(&mut self.recent_changes);
        }
    }
}
impl Settings {
    /// Track choices saved for this file, if its bytes are unchanged.
    pub fn tracks_for(
        &self,
        path: &Path,
        identity: Option<Identity>,
    ) -> Option<crate::track_memory::Tracks> {
        let now = identity?;
        self.recent
            .iter()
            .find(|r| same_path(&r.path, path))
            .filter(|r| r.identity.is_some_and(|saved| now.resumes(&saved)))
            .map(|r| r.tracks.clone())
            .filter(|t| !t.is_empty())
    }
    /// Audio and subtitles picked in the episode of this season that was
    /// played last, for an episode without choices of its own.
    pub fn season_tracks(&self, path: &Path) -> Option<crate::track_memory::Tracks> {
        self.recent
            .iter()
            .filter(|r| !same_path(&r.path, path))
            .find(|r| crate::episode_folder::same_season(&r.path, path))?
            .tracks
            .picks()
    }
    /// Keep track choices on the Recent row `remember_loaded` just wrote.
    pub fn remember_tracks(&mut self, path: &Path, tracks: crate::track_memory::Tracks) {
        if !self.history {
            return;
        }
        let Some(row) = self.recent.iter_mut().find(|r| same_path(&r.path, path)) else {
            return;
        };
        row.tracks = tracks;
        let row = row.clone();
        match self
            .recent_changes
            .iter_mut()
            .find(|r| same_path(&r.path, path))
        {
            Some(change) => change.tracks = row.tracks,
            None => self.recent_changes.insert(0, row),
        }
    }
}
/// Recent files shown in menus.
pub const RECENT_SHOWN: usize = 50;
/// Past the 50 shown, older entries stay only while they hold a resume
/// point, so a queue of short clips can't push a half-watched film out.
fn trim_recent(list: &mut Vec<Recent>) {
    let mut kept = 0;
    let mut i = 0;
    list.retain(|r| {
        i += 1;
        let keep = i <= RECENT_SHOWN || (kept < 150 && safe_resume(r.pos, r.length).is_some());
        if keep && i > RECENT_SHOWN {
            kept += 1;
        }
        keep
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_points_outlive_a_run_of_short_clips() {
        let item = |n: usize, pos: f64| Recent {
            path: PathBuf::from(format!("C:\\v\\{n}.mkv")),
            pos,
            length: 3600.,
            identity: None,
            tracks: Default::default(),
        };
        let mut list: Vec<_> = (0..60).map(|n| item(n, 0.)).collect();
        list.push(item(99, 600.));
        trim_recent(&mut list);
        assert_eq!(list.len(), 51);
        assert_eq!(list[50].pos, 600.);
    }
    #[test]
    fn natural_order() {
        let mut a = ["ep10", "ep1", "Ep09", "EP2"];
        a.sort_by(|a, b| crate::media::natural_cmp(a, b));
        assert_eq!(a, ["ep1", "EP2", "Ep09", "ep10"]);
    }
    #[test]
    fn taking_unicode() {
        assert_eq!(title(Path::new("C:/é/作品 ¼.mkv")), "作品 ¼.mkv");
        assert!(is_media(Path::new("作品.MKV")));
        assert!(!is_media(Path::new("a.mp4.exe")));
    }
    #[test]
    fn rejects_playlists() {
        for s in [
            "list.m3u",
            "http://example.org",
            "test.url",
            "a.bat",
            "b.lnk",
        ] {
            assert!(!is_media(Path::new(s)));
        }
    }
    #[test]
    fn accepts_captions() {
        assert!(is_sub(Path::new("a.SrT")));
        assert!(!is_sub(Path::new("b.mp4")))
    }
    #[test]
    fn timeline_clamped() {
        assert_eq!(seek_time(20, 10, 40, 20.), 5.);
        assert_eq!(seek_time(-5, 10, 40, 20.), 0.);
        assert_eq!(seek_time(500, 10, 40, 20.), 20.);
        assert_eq!(seek_time(0, 4, 0, 10.), 0.);
    }
    #[test]
    fn clock() {
        assert_eq!(stamp(59.9998, true), "01:00.000");
        assert_eq!(stamp(3753.11, true), "1:02:33.110");
        assert_eq!(stamp(-1., false), "00:00");
    }
    #[test]
    fn parse() {
        assert_eq!(parse_time("1:02:03.125"), Some(3723.125));
        assert_eq!(parse_time("0.12"), Some(0.12));
        for t in ["nan", "-1", "2:60", "00::3", "1e12", "1:2:3:4", "5.3:12"] {
            assert_eq!(parse_time(t), None);
        }
    }
    #[test]
    fn avoid_tail_resume() {
        assert_eq!(safe_resume(16., 32.), Some(16.));
        assert_eq!(safe_resume(29., 32.), None);
        assert_eq!(safe_resume(20., 24.), None);
    }
    #[test]
    fn unknown_timing_never_erases_a_saved_resume_but_known_start_or_end_does() {
        let file = Path::new("Episode 1.mp4");
        let id = Some(Identity {
            bytes: 400,
            changed_ns: 31,
        });
        let mut s = Settings::default();
        s.remember_snapshot(file, 51., 60., id);
        for (pos, dur) in [(0., 0.), (55., f64::NAN), (f64::NAN, 60.), (-1., 60.)] {
            s.remember_snapshot(file, pos, dur, id);
            assert_eq!(s.recent[0].pos, 51.);
        }
        s.remember_snapshot(file, 56., 60., id);
        assert_eq!(s.recent[0].pos, 0.);
        s.remember_snapshot(file, 51., 60., id);
        s.remember_snapshot(file, 0., 60., id);
        assert_eq!(s.recent[0].pos, 0.);
    }
    #[test]
    fn resume_survives_fat_daylight_saving_and_path_case() {
        let saved = Identity {
            bytes: 9,
            changed_ns: 10_000_000_000_000,
        };
        let shifted = Identity {
            changed_ns: saved.changed_ns + 3_600_000_000_000,
            ..saved
        };
        assert!(shifted.resumes(&saved) && saved.resumes(&shifted));
        assert!(!Identity { bytes: 8, ..saved }.resumes(&saved));
        assert!(
            !Identity {
                changed_ns: saved.changed_ns + 1,
                ..saved
            }
            .resumes(&saved)
        );
        assert!(same_path(
            Path::new(r"D:\Films\Movie.mkv"),
            Path::new(r"d:\films\movie.MKV")
        ));
        let mut s = Settings::default();
        s.remember_snapshot(Path::new(r"D:\Films\Movie.mkv"), 600., 3600., Some(saved));
        s.remember_snapshot(Path::new(r"d:\films\movie.mkv"), 700., 3600., Some(saved));
        assert_eq!(s.recent.len(), 1);
    }
    #[test]
    fn recent_bounded() {
        let mut s = Settings::default();
        for i in 0..101 {
            s.remember(Path::new(&format!("{i}")), 0., 124.);
        }
        assert_eq!(s.recent.len(), RECENT_SHOWN);
        // Resume points stay longer, but the list is still bounded.
        for i in 0..300 {
            s.remember(Path::new(&format!("r{i}")), 56., 124.);
        }
        assert_eq!(s.recent.len(), RECENT_SHOWN + 150);
        s.remember(Path::new("r299"), 0., 124.);
        assert_eq!(s.recent.len(), RECENT_SHOWN + 150);
        assert_eq!(s.recent[0].pos, 0.);
    }
    #[test]
    fn settings_round_trip_preserves_unrecognized_object_fields_but_replaces_history() {
        let mut legacy = serde_json::json!({
            "volume": 42, "captions": {"size": 91, "future_position": 18},
            "experimental": {"skin": "future"}, "recent":[{"unrecognized":"do not retain"}]
        });
        merge_settings_document(
            &mut legacy,
            serde_json::json!({
                "volume": 43, "captions": {"size": 100}, "recent":[]
            }),
        );
        assert_eq!(legacy["volume"], 43);
        assert_eq!(legacy["captions"]["size"], 100);
        assert_eq!(legacy["captions"]["future_position"], 18);
        assert_eq!(legacy["experimental"]["skin"], "future");
        assert_eq!(legacy["recent"], serde_json::json!([]));
    }
    #[test]
    fn older_preferences_keep_values_and_get_new_defaults() {
        let s: Settings = serde_json::from_str(
            r#"{"volume":42,"history":false,"auto_next":false,"hardware":true}"#,
        )
        .unwrap();
        assert!(s.resume && s.compact_audio && s.dark_menus && !s.history && !s.auto_next);
        assert_eq!(s.volume, 42.);
        assert!(s.automatic_intros);
    }
    #[test]
    fn advanced_preferences_survive_saves_and_default_off() {
        let root = std::env::temp_dir().join(format!("fio-advanced-{}", std::process::id()));
        let path = root.join("settings.json");
        std::fs::create_dir_all(&root).unwrap();
        let mut s = Settings::load_from(Some(&path));
        assert!(!s.skip_intros && !s.pause_minimized && !s.long_seek);
        assert!(!s.skip_credits);
        s.skip_intros = true;
        s.skip_credits = true;
        s.long_seek = true;
        s.write_to(&path).unwrap();
        let again = Settings::load_from(Some(&path));
        assert!(
            again.skip_credits && again.skip_intros && again.long_seek && !again.pause_minimized
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn the_last_episode_played_decides_the_next_ones_tracks() {
        let root = std::env::temp_dir().join(format!("fio-season-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let episode = |n: u8| root.join(format!("Show.S01E0{n}.mkv"));
        let mut s = Settings::default();
        for n in 1..=3 {
            std::fs::write(episode(n), [n]).unwrap();
        }
        s.remember(&episode(1), 0., 60.);
        assert_eq!(s.season_tracks(&episode(2)), None);
        let off = crate::track_memory::Tracks {
            subtitles: crate::track_memory::Pick::of(&[(1, "en")], None),
            sub_delay: 0.5,
            ..Default::default()
        };
        s.remember_tracks(&episode(1), off.clone());
        let next = s.season_tracks(&episode(2)).unwrap();
        assert_eq!((next.subtitles, next.sub_delay), (off.subtitles, 0.));
        // Its own choices are never "another episode's".
        assert_eq!(s.season_tracks(&episode(1)), None);
        // Episode 2 went back to the file's own tracks: so does 3.
        s.remember(&episode(2), 0., 60.);
        assert_eq!(s.season_tracks(&episode(3)), None);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn sound_output_and_track_memory_survive_saves() {
        let root = std::env::temp_dir().join(format!("fio-device-{}", std::process::id()));
        let path = root.join("settings.json");
        let film = root.join("film.mkv");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&film, b"x").unwrap();
        let mut s = Settings::load_from(Some(&path));
        s.audio_device = "wasapi/{x}".into();
        s.write_to(&path).unwrap();
        // Back to the system default must be saved too.
        s.audio_device.clear();
        s.write_to(&path).unwrap();
        assert_eq!(Settings::load_from(Some(&path)).audio_device, "");

        let tracks = crate::track_memory::Tracks {
            sub_delay: 0.5,
            ..Default::default()
        };
        s.remember(&film, 0., 60.);
        s.remember_tracks(&film, tracks.clone());
        s.write_to(&path).unwrap();
        let again = Settings::load_from(Some(&path));
        assert_eq!(
            again.tracks_for(&film, Identity::of(&film)),
            Some(tracks.clone())
        );
        // A later save from a resume update keeps the choice.
        let mut again = again;
        again.remember(&film, 30., 60.);
        again.write_to(&path).unwrap();
        assert_eq!(
            Settings::load_from(Some(&path)).tracks_for(&film, Identity::of(&film)),
            Some(tracks)
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn older_window_does_not_restore_history_or_override_other_preferences() {
        let root = std::env::temp_dir().join(format!("fio-settings-{}", std::process::id()));
        let path = root.join("settings.json");
        let old = root.join("a.mp4");
        let other = root.join("b.mp4");
        let fresh = root.join("c.mp4");
        let mut initial = Settings::load_from(Some(&path));
        initial.remember(&old, 12., 60.);
        initial.write_to(&path).unwrap();

        let mut a = Settings::load_from(Some(&path));
        let mut b = Settings::load_from(Some(&path));
        b.remember(&other, 15., 60.);
        a.timeline_previews = false;
        assert!(a.automatic_intros);
        a.automatic_intros = false;
        a.clear_recent();
        a.write_to(&path).unwrap();
        b.dark_menus = false;
        b.write_to(&path).unwrap();
        b.remember(&other, 16., 60.);
        b.write_to(&path).unwrap();
        assert!(Settings::load_from(Some(&path)).recent.is_empty());
        // A film opened after the clear is history again, in this window too.
        b.opened();
        b.remember(&fresh, 20., 60.);
        b.write_to(&path).unwrap();
        let kept = Settings::load_from(Some(&path)).recent;
        assert!(kept.len() == 1 && kept[0].path == fresh);
        b.clear_recent();
        b.write_to(&path).unwrap();

        let mut merged = Settings::load_from(Some(&path));
        assert!(merged.recent.is_empty() && merged.history);
        assert!(!merged.dark_menus && !merged.timeline_previews);
        assert!(!merged.automatic_intros);
        merged.remember(&fresh, 30., 60.);
        merged.write_to(&path).unwrap();
        assert_eq!(Settings::load_from(Some(&path)).recent[0].path, fresh);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(path.with_extension("lock")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn truncated_settings_are_set_aside_instead_of_blocking_every_save() {
        let root = std::env::temp_dir().join(format!("fio-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.json");
        for damaged in [&b""[..], b"{\"volume\": 4", &[0u8; 64][..]] {
            std::fs::write(&path, damaged).unwrap();
            let mut s = Settings::load_from(Some(&path));
            assert_eq!(s.volume, 75.);
            s.dark_menus = false;
            s.write_to(&path).unwrap();
            assert!(!Settings::load_from(Some(&path)).dark_menus);
            assert_eq!(
                std::fs::read(path.with_extension("json.damaged")).unwrap(),
                damaged
            );
        }
        // Readable JSON this build can't parse (a newer build's file) is
        // never replaced by an ordinary preference change.
        let newer = br#"{"volume": "loud", "future": {"keep": true}}"#;
        std::fs::write(&path, newer).unwrap();
        let mut s = Settings::load_from(Some(&path));
        s.dark_menus = false;
        assert!(s.write_to(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), newer);
        // Clearing history also removes a set-aside copy that may hold it.
        assert!(path.with_extension("json.damaged").exists());
        std::fs::write(&path, b"{}").unwrap();
        let mut s = Settings::load_from(Some(&path));
        s.clear_recent();
        s.write_to(&path).unwrap();
        assert!(!path.with_extension("json.damaged").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn stale_file_identity_does_not_resume() {
        let file = std::env::temp_dir().join(format!("fio-resume-{}.wav", std::process::id()));
        std::fs::write(&file, b"a").unwrap();
        let mut s = Settings::default();
        s.remember(&file, 12., 40.);
        assert_eq!(s.initial_resume(&file), Some(12.));
        assert_eq!(s.continue_item().map(|r| r.pos), Some(12.));
        s.resume = false;
        assert_eq!(s.initial_resume(&file), None);
        assert!(s.continue_item().is_none());
        assert_eq!(s.recent.len(), 1);
        s.resume = true;
        s.remember(&file.with_extension("png"), 0., 0.);
        assert_eq!(s.recent[0].path, file.with_extension("png"));
        assert_eq!(s.continue_item().map(|r| r.pos), Some(12.));
        s.recent[1].identity = None;
        assert_eq!(s.initial_resume(&file), None);
        assert!(s.continue_item().is_none());
        s.remember(&file, 12., 40.);
        #[cfg(windows)]
        let original = Identity::of(&file);
        std::fs::write(&file, b"replaced with a new audio file").unwrap();
        assert_eq!(s.initial_resume(&file), None);
        #[cfg(windows)]
        {
            // Closing the old stream must not save its position under the new bytes.
            s.remember_loaded(&file, 23., 60., original);
            assert_eq!(s.recent[0].identity, original);
            assert_eq!(s.recent[0].pos, 23.);
            assert_eq!(s.initial_resume(&file), None);
            s.remember_loaded(&file, 9., 60., Identity::of(&file));
            assert_eq!(s.initial_resume(&file), Some(9.));
        }
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn resume_candidate_needs_no_file_access_and_carries_its_identity() {
        // An unreachable drive must not be touched on the UI thread.
        let offline = Path::new(r"Z:\Unplugged share\Episode 2.mkv");
        let saved = Identity {
            bytes: 9,
            changed_ns: 7,
        };
        let mut s = Settings::default();
        s.remember_snapshot(offline, 40., 120., Some(saved));
        assert_eq!(s.resume_candidate(offline), Some((40., saved)));
        assert_eq!(s.initial_resume(offline), None);
        s.resume = false;
        assert_eq!(s.resume_candidate(offline), None);
        s.resume = true;
        s.remember_snapshot(offline, 40., 120., None);
        assert_eq!(s.resume_candidate(offline), None);
    }
    #[test]
    fn private_history() {
        let mut s = Settings {
            history: false,
            ..Default::default()
        };
        s.remember(Path::new("safe"), 44., 100.);
        assert!(s.recent.is_empty());
    }
    #[test]
    fn notes_sorted() {
        let out = export_notes(
            "",
            &[
                Note {
                    at: 6.,
                    text: "hi\nhi".into(),
                },
                Note {
                    at: 1.,
                    text: "first".into(),
                },
            ],
        );
        assert!(out.find("first") < out.find("hi hi"));
    }
}
