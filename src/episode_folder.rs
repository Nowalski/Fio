//! Conservative, opt-in discovery for a same-season intro scan.
//! Name matching and selection are shared; file-system checks are per OS.
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT,
};

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub(crate) use win::EpisodeFile;
#[cfg(windows)]
use win::*;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::EpisodeFile;
#[cfg(unix)]
pub(crate) use unix::O_NOFOLLOW;
#[cfg(target_os = "linux")]
pub(crate) use unix::mount_type_in;
#[cfg(unix)]
pub(crate) use unix::on_remote_mount;
#[cfg(unix)]
use unix::*;

const MAX_ENTRIES: usize = 2048;
const MAX_FILES: usize = 5;
const MIN_FILES: usize = 3;
const CONTAINERS: &[&str] = &[
    "mkv", "webm", "mp4", "m4v", "mov", "avi", "ts", "mts", "m2ts",
];
// A recall placeholder can fetch bytes even when it lacks OFFLINE.
#[cfg(windows)]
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
    found.or_else(|| cross_name(stem))
}

/// The older `Show 1x02` style, for names without an SxxEyy marker.
fn cross_name(stem: &str) -> Option<EpisodeName> {
    let mut found = None;
    let mut at = 0;
    for token in stem.split(split) {
        let start = at;
        at += token.len()
            + stem[at + token.len()..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        let Some((season, episode)) = token.split_once(['x', 'X']) else {
            continue;
        };
        // 1x02 to 99x999, so not 1920x1080 or x264.
        let digits = |s: &str, sizes: std::ops::RangeInclusive<usize>| {
            sizes.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
        };
        if !digits(season, 1..=2) || !digits(episode, 2..=3) {
            continue;
        }
        // 1x02-03 and 1x02-1x03 hold two episodes.
        let range = stem[start + token.len()..]
            .strip_prefix(['-', '–', '—'])
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        let show = stem[..start]
            .split(split)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let episode = episode.parse().ok()?;
        if range || found.is_some() || episode == 0 || show.is_empty() || show.len() > 240 {
            return None;
        }
        found = Some(EpisodeName {
            show,
            season: season.parse().ok()?,
            episode,
        });
    }
    found
}

pub(crate) fn has_episode_name(path: &Path) -> bool {
    episode_name(path).is_some()
}

/// Two episodes of one season in one folder, by name alone.
pub(crate) fn same_season(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent()
        && episode_name(a)
            .zip(episode_name(b))
            .is_some_and(|(a, b)| a.show == b.show && a.season == b.season)
}

pub(crate) fn discover(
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
        if !meta.is_file() || skipped(&meta) {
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
    fn a_season_shares_its_folder_show_and_number() {
        let is = |a: &str, b: &str| same_season(Path::new(a), Path::new(b));
        assert!(is("tv/Show.S01E01.mkv", "tv/show s01e02 Title.mkv"));
        assert!(!is("tv/Show.S01E01.mkv", "tv/Show.S02E01.mkv"));
        assert!(!is("tv/Show.S01E01.mkv", "tv/Other.S01E02.mkv"));
        assert!(!is("tv/Show.S01E01.mkv", "old/Show.S01E02.mkv"));
        assert!(!is("tv/film.mkv", "tv/film 2.mkv"));
    }
    #[cfg(windows)]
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

    #[cfg(windows)]
    #[test]
    fn mapped_drive_requires_a_manual_request() {
        assert!(drive_allowed(FIXED, false));
        assert!(!drive_allowed(REMOTE, false));
        assert!(drive_allowed(REMOTE, true));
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
    fn reads_the_older_cross_style() {
        for name in ["The Show - 1x02 - Pilot.mkv", "the.show.1X02.720p.x264.mkv"] {
            assert_eq!(
                episode_name(Path::new(name)),
                episode_name(Path::new("The Show S01E02.mkv")),
                "{name}"
            );
        }
        for name in [
            "Film 1920x1080.mkv",
            "1x02.mkv",
            "Show 1x02-03.mkv",
            "Show 1x02-1x03.mkv",
            "Show 1x00.mkv",
            "Show 1x02x03.mkv",
            "Show S01E02E03 1x02.mkv",
        ] {
            assert!(!has_episode_name(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn cancellation_precedes_episode_discovery() {
        assert!(matches!(
            discover(Path::new("not-media"), false, || false),
            Err("Intro scan cancelled.")
        ));
        #[cfg(windows)]
        {
            assert_ne!(SKIP_ATTRS & FILE_ATTRIBUTE_RECALL_ON_OPEN, 0);
            assert_ne!(SKIP_ATTRS & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, 0);
        }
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
        #[cfg(windows)]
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
