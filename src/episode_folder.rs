//! Conservative, opt-in Windows discovery for a same-season intro scan.
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, Metadata, OpenOptions},
    mem::{size_of, zeroed},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_ID_INFO, FILE_SHARE_READ, FileIdInfo, GetDriveTypeW, GetFileInformationByHandle,
        GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    },
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE},
};

const MAX_ENTRIES: usize = 2048;
const MAX_FILES: usize = 5;
const MIN_FILES: usize = 3;
const CONTAINERS: &[&str] = &[
    "mkv", "webm", "mp4", "m4v", "mov", "avi", "ts", "mts", "m2ts",
];
// A recall placeholder can fetch bytes even when it lacks OFFLINE.
pub(crate) const SKIP_ATTRS: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;

#[derive(Debug, PartialEq, Eq)]
struct EpisodeName {
    show: String,
    season: u16,
    episode: u16,
}

fn split(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | '_' | '-' | '–' | '—' | '[' | ']' | '(' | ')')
}

fn token_gap(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .take(4)
        .take_while(|b| matches!(b, b' ' | b'.' | b'_' | b'-'))
        .count()
}

fn number(bytes: &[u8]) -> Option<(u16, usize)> {
    let count = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    (1..=3).contains(&count).then(|| {
        (
            bytes[..count]
                .iter()
                .fold(0, |v, b| v * 10 + u16::from(*b - b'0')),
            count,
        )
    })
}

fn episode_name(path: &Path) -> Option<EpisodeName> {
    if !crate::media::extension(path, CONTAINERS) {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let b = stem.as_bytes();
    let mut found = None;
    for (start, ch) in stem.char_indices() {
        if !matches!(ch, 's' | 'S') || !stem[..start].chars().next_back().is_some_and(split) {
            continue;
        }
        let season_at = start + 1 + token_gap(&b[start + 1..]);
        let Some((season, ns)) = number(&b[season_at..]) else {
            continue;
        };
        let after_season = season_at + ns;
        let e = after_season + token_gap(&b[after_season..]);
        if !matches!(b.get(e), Some(b'e' | b'E')) {
            continue;
        }
        let episode_at = e + 1 + token_gap(&b[e + 1..]);
        let Some((episode, ne)) = number(&b[episode_at..]) else {
            continue;
        };
        let end = episode_at + ne;
        let suffix = &stem[end..];
        // Do not infer an identity from multi-episode ranges or glued tags.
        if suffix.chars().next().is_some_and(|c| !split(c)) || found.is_some() || episode == 0 {
            return None;
        }
        let episode_tail = suffix.trim_start_matches(|c| split(c) || c == '+');
        let tail_bytes = episode_tail.as_bytes();
        if tail_bytes.first().is_some_and(|c| matches!(c, b'e' | b'E')) {
            let start = 1 + token_gap(&tail_bytes[1..]);
            if number(&tail_bytes[start..])
                .is_some_and(|(_, n)| episode_tail[start + n..].chars().next().is_none_or(split))
            {
                return None;
            }
        }
        let after = suffix.trim_start_matches(|c: char| c.is_whitespace());
        if let Some(rest) = after.strip_prefix(['-', '–', '—']) {
            let token = rest.trim_start();
            if let Some((_, n)) = number(token.as_bytes()) {
                let follows = token[n..].trim_start();
                // Plain dash range is ambiguous. A spaced dash, decimal
                // number, and a descriptive title is a conventional label.
                let labelled = suffix.starts_with(char::is_whitespace)
                    && rest.starts_with(char::is_whitespace)
                    && token[n..].starts_with(char::is_whitespace)
                    && follows.chars().next().is_some_and(char::is_alphabetic);
                if token[n..].chars().next().is_none_or(split) && !labelled {
                    return None;
                }
            }
        }
        let show = stem[..start]
            .split(split)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if show.is_empty() || show.len() > 240 {
            return None;
        }
        found = Some(EpisodeName {
            show,
            season,
            episode,
        });
    }
    found
}

pub(super) fn has_episode_name(path: &Path) -> bool {
    episode_name(path).is_some()
}

fn drive_allowed(kind: u32, allow_mapped: bool) -> bool {
    kind == DRIVE_FIXED || (allow_mapped && kind == DRIVE_REMOTE)
}

/// Inspect the drive and directory chain on the worker, never the UI.
fn episode_folder(path: &Path, allow_mapped: bool) -> Option<(PathBuf, PathBuf)> {
    if !crate::media::path_in_scope(path) {
        return None;
    }
    let folder = path.parent()?;
    let mut components = folder.components();
    let Component::Prefix(prefix) = components.next()? else {
        return None;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return None,
    };
    if components.next()? != Component::RootDir {
        return None;
    }
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    if !drive_allowed(unsafe { GetDriveTypeW(root.as_ptr()) }, allow_mapped) {
        return None;
    }
    let mut checked = PathBuf::from(format!("{}:\\", char::from(drive)));
    for part in components {
        let Component::Normal(part) = part else {
            return None;
        };
        checked.push(part);
        let meta = fs::symlink_metadata(&checked).ok()?;
        if !meta.is_dir() || meta.file_attributes() & SKIP_ATTRS != 0 {
            return None;
        }
    }
    let target = fs::canonicalize(&checked).ok()?;
    Some((checked, target))
}

pub(super) struct EpisodeFile {
    pub path: PathBuf,
    meta: Metadata,
    expected: PathBuf,
    id: (u64, [u8; 16]),
}
impl EpisodeFile {
    fn for_path(path: PathBuf, target_folder: &Path) -> Option<Self> {
        let expected = target_folder.join(path.file_name()?);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.file_attributes() & SKIP_ATTRS != 0 || meta.len() == 0 {
            return None;
        }
        // Briefly pin read-only to validate physical identity, then only
        // reacquire one such lock at a time when reading audio.
        let file = open_read(&path)?;
        let actual = file.metadata().ok()?;
        if actual.file_attributes() & SKIP_ATTRS != 0
            || !same_handle_path(&file, &expected)
            || crate::core::Identity::from_metadata(&actual)
                != crate::core::Identity::from_metadata(&meta)
            || crate::core::Identity::from_metadata(&actual).is_none()
        {
            return None;
        }
        Some(Self {
            path,
            id: file_id(&file)?,
            meta,
            expected,
        })
    }
    pub fn identity(&self) -> crate::core::Identity {
        // Creation requires a comparable file timestamp.
        crate::core::Identity::from_metadata(&self.meta).expect("episode identity")
    }
    pub fn pin(&self) -> Option<File> {
        let file = open_read(&self.path)?;
        let meta = file.metadata().ok()?;
        (meta.file_attributes() & SKIP_ATTRS == 0
            && same_handle_path(&file, &self.expected)
            && file_id(&file) == Some(self.id)
            && crate::core::Identity::from_metadata(&meta) == Some(self.identity()))
        .then_some(file)
    }
}

fn open_read(path: &Path) -> Option<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()
}

fn same_handle_path(file: &File, checked: &Path) -> bool {
    let mut out = vec![0u16; 32_768];
    let len = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), out.as_mut_ptr(), out.len() as u32, 0)
    } as usize;
    if len == 0 || len >= out.len() {
        return false;
    }
    let Ok(actual) = String::from_utf16(&out[..len]) else {
        return false;
    };
    checked
        .to_str()
        .is_some_and(|known| same_windows_path(&actual, known))
}

fn same_windows_path(actual: &str, expected: &str) -> bool {
    // Rust may remove the verbatim prefix from canonicalized UNC paths.
    fn comparable(s: &str) -> (bool, &str) {
        if let Some(tail) = s.strip_prefix(r"\\?\UNC\") {
            (true, tail)
        } else if let Some(tail) = s.strip_prefix(r"\\?\") {
            (false, tail)
        } else if let Some(tail) = s.strip_prefix(r"\\") {
            (true, tail)
        } else {
            (false, s)
        }
    }
    let (a_unc, a_path) = comparable(actual);
    let (b_unc, b_path) = comparable(expected);
    a_unc == b_unc && a_path.eq_ignore_ascii_case(b_path)
}

fn file_id(file: &File) -> Option<(u64, [u8; 16])> {
    let mut condition: FILE_ID_INFO = unsafe { zeroed() };
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut condition as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } != 0
        && condition.FileId.Identifier != [0; 16]
    {
        return Some((condition.VolumeSerialNumber, condition.FileId.Identifier));
    }

    // Some SMB implementations support only Win32's legacy 64-bit index.
    let mut old: BY_HANDLE_FILE_INFORMATION = unsafe { zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut old) } == 0 {
        return None;
    }
    let index = (u64::from(old.nFileIndexHigh) << 32) | u64::from(old.nFileIndexLow);
    if index == 0 {
        return None;
    }
    let mut id = [0xff; 16];
    id[..8].copy_from_slice(&index.to_le_bytes());
    Some((u64::from(old.dwVolumeSerialNumber), id))
}

pub(super) fn discover(
    path: &Path,
    allow_mapped: bool,
    wanted: impl Fn() -> bool,
) -> Result<Vec<EpisodeFile>, &'static str> {
    if !wanted() {
        return Err("Intro scan cancelled.");
    }
    let current =
        episode_name(path).ok_or("Episode filename needs a season and episode (S01E09).")?;
    let (folder, target) = episode_folder(path, allow_mapped).ok_or(if allow_mapped {
        "Intro scans need a reachable regular folder on a local or mapped drive."
    } else {
        "Automatic intro scans run on fixed local drives. Use Chapters to scan a mapped drive."
    })?;
    let active_path = folder.join(path.file_name().ok_or("No current episode.")?);
    if !wanted() {
        return Err("Intro scan cancelled.");
    }
    let anchor =
        EpisodeFile::for_path(active_path, &target).ok_or("Current episode is unavailable.")?;
    let mut listings: BTreeMap<u16, Option<PathBuf>> = BTreeMap::new();
    for (n, dir) in fs::read_dir(&folder)
        .map_err(|_| "Couldn't read this episode folder.")?
        .enumerate()
    {
        if !wanted() {
            return Err("Intro scan cancelled.");
        }
        if n >= MAX_ENTRIES {
            return Err("Too many files in this folder for a bounded intro scan.");
        }
        let Ok(entry) = dir else { continue };
        let entry_path = entry.path();
        let Some(marker) = episode_name(&entry_path) else {
            continue;
        };
        if marker.show != current.show
            || marker.season != current.season
            || marker.episode == current.episode
            || !entry
                .file_type()
                .is_ok_and(|t| t.is_file() && !t.is_symlink())
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&entry_path) else {
            continue;
        };
        if !meta.is_file() || meta.file_attributes() & SKIP_ATTRS != 0 {
            continue;
        }
        // Ambiguous duplicate encodes: don't guess which file is the episode.
        listings
            .entry(marker.episode)
            .and_modify(|v| *v = None)
            .or_insert(Some(entry_path));
    }
    let mut near: Vec<_> = listings
        .into_iter()
        .filter_map(|(i, p)| p.map(|p| (i, p)))
        .collect();
    near.sort_by_key(|(i, _)| (i.abs_diff(current.episode), *i));
    let mut seen = HashSet::from([anchor.id]);
    let mut episodes = vec![anchor];
    for (_, p) in near {
        if !wanted() {
            return Err("Intro scan cancelled.");
        }
        if let Some(file) = EpisodeFile::for_path(p, &target)
            && file.id.0 == episodes[0].id.0
            && seen.insert(file.id)
        {
            episodes.push(file);
        }
        if episodes.len() == MAX_FILES {
            break;
        }
    }
    if episodes.len() < MIN_FILES {
        return Err("Put at least three distinct episodes of this season in the same folder.");
    }
    Ok(episodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_target_allows_the_windows_unc_prefix_but_not_a_share_change() {
        assert!(same_windows_path(
            r"\\?\UNC\SERVER\Share\Show\file.mkv",
            r"\\server\share\show\file.mkv"
        ));
        assert!(!same_windows_path(
            r"\\?\UNC\SERVER\Share\Show\file.mkv",
            r"\\server\other\show\file.mkv"
        ));
        assert!(same_windows_path(
            r"\\?\C:\Show\file.mkv",
            r"c:\show\file.mkv"
        ));
    }

    #[test]
    fn mapped_drive_requires_a_manual_request() {
        assert!(drive_allowed(DRIVE_FIXED, false));
        assert!(!drive_allowed(DRIVE_REMOTE, false));
        assert!(drive_allowed(DRIVE_REMOTE, true));
        assert!(!drive_allowed(0, true));
    }

    #[test]
    fn same_season_name_is_exact_and_delimiter_tolerant() {
        let a = episode_name(Path::new("The Day Of The Jackal S01E09 1080p.mkv")).unwrap();
        let b = episode_name(Path::new("the.day_of-the.Jackal.s01e08.mp4")).unwrap();
        assert_eq!(a.show, b.show);
        assert_eq!(a.season, b.season);
        assert_eq!((a.episode, b.episode), (9, 8));
        assert!(has_episode_name(Path::new("Series S01E09 - 10 Days.mkv")));
        let extra = episode_name(Path::new("The Day Of The Jackal Special S01E09.mkv")).unwrap();
        assert_ne!(a.show, extra.show);
    }

    #[test]
    fn accepts_bounded_separator_variants_with_the_same_identity() {
        let compact = episode_name(Path::new("The Day Of The Jackal S01E09.mkv")).unwrap();
        for name in [
            "the.day.of.the.JACKAL.S01_E09.1080p.WEB-DL.mp4",
            "The-Day-Of-The-Jackal S01 E09 – 10 Days.webm",
            "The Day Of The Jackal.S.01-E.09 (2160p).mkv",
            "The Day Of The Jackal S01-E09 — Finale.mkv",
        ] {
            assert_eq!(
                episode_name(Path::new(name)),
                Some(EpisodeName {
                    show: compact.show.clone(),
                    season: 1,
                    episode: 9
                }),
                "{name}"
            );
        }
        assert_ne!(
            compact.season,
            episode_name(Path::new("The Day Of The Jackal S02 E09.mkv"))
                .unwrap()
                .season
        );
        assert!(!has_episode_name(Path::new(
            "The Day Of The Jackal S01 E09 – E 10.mkv"
        )));
        assert!(!has_episode_name(Path::new(
            "The Day Of The Jackal S01E09–10.mkv"
        )));
        assert!(!has_episode_name(Path::new(
            "The Day Of The Jackal S01_E09 E 10.mkv"
        )));
    }

    #[test]
    fn cancellation_precedes_episode_discovery() {
        assert!(matches!(
            discover(Path::new("not-media"), false, || false),
            Err("Intro scan cancelled.")
        ));
        assert_ne!(SKIP_ATTRS & FILE_ATTRIBUTE_RECALL_ON_OPEN, 0);
        assert_ne!(SKIP_ATTRS & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, 0);
    }

    #[test]
    fn rejects_unsafe_or_ambiguous_names() {
        for s in [
            "Show S01E09E10.mkv",
            "Show.S01E09-E10.mkv",
            "Show.S01E09.E10.mkv",
            "Show S01E09 + E10.mkv",
            "Show S01E09 E10.mkv",
            "Show S01E09-10.mkv",
            "Show S01E09 S01E10.mkv",
            "Show S01E0000.mkv",
            "S01E09.mkv",
            "ShowS01E09.mkv",
            "Show S01E00.mkv",
            "Show S01E09.m3u",
            "Show S01E09.srt",
            "Show S01E09.mkv.exe",
            "Show S01E0909.mp4",
        ] {
            assert!(!has_episode_name(Path::new(s)), "{s}");
        }
        for s in [
            r"\\server\dir\show.mkv",
            r"Z:dir\show.mkv",
            r"C:\show.mkv:another",
            "https://some.where/show.mkv",
        ] {
            assert!(episode_folder(Path::new(s), true).is_none(), "{s}");
        }
    }
}
