//! Local viewing markers. An annotation is not a content detector or parental control.
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::path::PathBuf;
use std::{fs, io, io::Read, path::Path};

const MAX_JSON: u64 = 96 * 1024;
#[cfg_attr(not(windows), allow(dead_code))]
pub const MAX_BOOKMARKS: usize = 48;
pub const MAX_RANGES: usize = 128;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Intro,
    #[default]
    Warning,
    Action,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Warning => "Warning",
            Self::Action => "Manual jump",
        }
    }
}
/// Data only: an annotation can never name a URL, method or command.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum MarkerAction {
    Jump { to: f64 },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Warnings {
    #[default]
    Off,
    Ask,
    Skip,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub kind: Kind,
    pub start: f64,
    pub end: f64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<MarkerAction>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    version: u32,
    ranges: Vec<Range>,
}

pub fn scrub_text(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(80)
        .collect()
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let input = fs::File::open(path)?;
    let mut raw = vec![];
    input.take(MAX_JSON + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX_JSON {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File exceeds annotation limit",
        ));
    }
    Ok(raw)
}

pub fn read_ranges(path: &Path, duration: f64) -> Result<Vec<Range>, &'static str> {
    let bytes = read_bounded(path).map_err(|_| "Couldn't read the local scene markers.")?;
    parse_ranges(&bytes, duration)
}

fn parse_ranges(bytes: &[u8], duration: f64) -> Result<Vec<Range>, &'static str> {
    let parsed: Source = serde_json::from_slice(bytes)
        .map_err(|_| "This isn't a supported Fio scene marker file.")?;
    if !matches!(parsed.version, 1 | 2)
        || (parsed.version == 1
            && parsed
                .ranges
                .iter()
                .any(|r| r.action.is_some() || r.kind == Kind::Action))
    {
        return Err("Use Fio marker format version 1 or 2. Manual jumps require version 2.");
    }
    validate_ranges(parsed.ranges, duration)
}

pub fn validate_ranges(mut ranges: Vec<Range>, duration: f64) -> Result<Vec<Range>, &'static str> {
    if !duration.is_finite() || duration <= 0. {
        return Err("Open a video with a known length first.");
    }
    if ranges.len() > MAX_RANGES {
        return Err("Each video can have up to 128 scene markers.");
    }
    for r in &mut ranges {
        r.label = scrub_text(&r.label);
        if !r.start.is_finite()
            || !r.end.is_finite()
            || r.start < 0.
            || r.end - r.start < 0.25
            || r.end > duration - 0.1
            || r.label.is_empty()
        {
            return Err("Add a label and a range of at least 0.25s inside this video.");
        }
        match (r.kind, r.action) {
            (Kind::Action, Some(MarkerAction::Jump { to }))
                if to.is_finite()
                    && (0.0..duration - 0.1).contains(&to)
                    && (to < r.start || to >= r.end) => {}
            (Kind::Action, _) => {
                return Err("Choose a jump destination inside the video and outside this marker.");
            }
            (_, Some(_)) => return Err("Only manual-jump markers can have a custom action."),
            _ => {}
        }
    }
    ranges.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    let (mut last_warning, mut last_action) = (-1., -1.);
    for r in &ranges {
        let last = match r.kind {
            Kind::Warning => &mut last_warning,
            Kind::Action => &mut last_action,
            Kind::Intro => continue,
        };
        if r.start < *last + 0.1 {
            return Err("Leave a short gap between markers of the same type.");
        }
        *last = r.end;
    }
    Ok(ranges)
}

pub fn encode_ranges(ranges: &[Range], duration: f64) -> Result<Vec<u8>, &'static str> {
    let ranges = validate_ranges(ranges.to_vec(), duration)?;
    let json = serde_json::to_vec_pretty(&Source { version: 2, ranges })
        .map_err(|_| "Couldn't encode scene markers.")?;
    if json.len() as u64 > MAX_JSON {
        return Err("The marker file exceeds its allowed size.");
    }
    Ok(json)
}

/// The name an annotation is saved under for this path and identity.
#[cfg(windows)]
fn store_key(path: &[u8], identity: crate::core::Identity) -> Option<String> {
    let identity = serde_json::to_vec(&identity).ok()?;
    let mut key = ring::digest::Context::new(&ring::digest::SHA256);
    key.update(b"Fio local bookmarks v1\0");
    key.update(path);
    key.update(b"\0");
    key.update(&identity);
    let token: String = key
        .finish()
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    Some(format!("{token}.json"))
}

/// Names to look for, best first. Windows paths ignore letter case, so new
/// files use the lowercase path; Fio 0.1.15 and older used it as typed. FAT
/// drives also shift a file's time by an hour with daylight saving.
#[cfg(windows)]
fn store_keys(path: &Path, identity: crate::core::Identity) -> Vec<String> {
    let lower = path.to_str().map(str::to_lowercase);
    let typed = path.as_os_str().as_encoded_bytes();
    let [before, after] = identity.shifted();
    [identity, before, after]
        .into_iter()
        .flat_map(|id| {
            [
                lower.as_ref().and_then(|p| store_key(p.as_bytes(), id)),
                store_key(typed, id),
            ]
        })
        .flatten()
        .collect()
}

/// The saved file for this media, or where a new one goes.
#[cfg(windows)]
fn store_file(kind: &str, path: &Path, identity: crate::core::Identity) -> Option<PathBuf> {
    let root = crate::core::Settings::file()?.parent()?.join(kind);
    let mut files = store_keys(path, identity)
        .into_iter()
        .map(|key| root.join(key));
    let new = files.next()?;
    if new.exists() {
        return Some(new);
    }
    Some(files.find(|f| f.exists()).unwrap_or(new))
}

#[cfg(windows)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SceneFile(PathBuf);
#[cfg(windows)]
impl SceneFile {
    pub fn for_identity(path: &Path, identity: crate::core::Identity) -> Option<Self> {
        store_file("scene-markers-v2", path, identity).map(Self)
    }
    pub fn read(&self, duration: f64) -> io::Result<Vec<Range>> {
        let raw = match read_bounded(&self.0) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        parse_ranges(&raw, duration).map_err(io::Error::other)
    }
    pub fn replace(&self, expected: &[Range], next: &[Range], duration: f64) -> io::Result<()> {
        use std::io::Write;
        let bytes = encode_ranges(next, duration).map_err(io::Error::other)?;
        fs::create_dir_all(
            self.0
                .parent()
                .ok_or_else(|| io::Error::other("Invalid marker store."))?,
        )?;
        let guard = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.with_extension("lock"))?;
        guard.try_lock().map_err(io::Error::from)?;
        if self.read(duration)? != expected {
            return Err(io::Error::other(
                "Markers changed in another player window.",
            ));
        }
        let path = self
            .0
            .with_extension(format!("{}.part", std::process::id()));
        // A crash can leave one behind, and process ids come back.
        let _ = fs::remove_file(&path);
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| fs::rename(&path, &self.0));
        if result.is_err() {
            let _ = fs::remove_file(&path);
        }
        result
    }
}

/// Embedded markers are offered only when the decoder exposed an intact,
/// ordered chapter table. An authored marker takes precedence in the shell.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn chapter_intro(chapters: &[(f64, String)], duration: f64, reliable: bool) -> Option<Range> {
    let (start, end, title) = crate::chapter_meta::opening(chapters, duration, reliable)?;
    Some(Range {
        kind: Kind::Intro,
        start,
        end,
        label: title.to_owned(),
        action: None,
    })
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bookmark {
    pub millis: u64,
    pub label: String,
}
#[cfg_attr(not(windows), allow(dead_code))]
impl Bookmark {
    pub fn at(&self) -> f64 {
        self.millis as f64 / 1000.
    }
}

#[cfg(windows)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BookFile(PathBuf);

#[cfg(windows)]
impl BookFile {
    pub fn for_identity(path: &Path, identity: crate::core::Identity) -> Option<Self> {
        store_file("bookmarks-v1", path, identity).map(Self)
    }
    pub fn read(&self) -> io::Result<Vec<Bookmark>> {
        let raw = match read_bounded(&self.0) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let entries: Vec<Bookmark> = serde_json::from_slice(&raw)?;
        if entries.len() > MAX_BOOKMARKS
            || entries.windows(2).any(|w| w[0].millis >= w[1].millis)
            || entries
                .iter()
                .any(|b| scrub_text(&b.label) != b.label || b.label.is_empty())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid saved bookmarks",
            ));
        }
        Ok(entries)
    }
    pub fn change(&self, change: impl FnOnce(&mut Vec<Bookmark>)) -> io::Result<Vec<Bookmark>> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SEQ: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(self.0.parent().unwrap())?;
        let guard = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.with_extension("lock"))?;
        guard.try_lock().map_err(io::Error::from)?;
        let mut list = self.read()?;
        change(&mut list);
        let path = self.0.with_extension(format!(
            "tmp-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        {
            use std::io::Write;
            let mut tmp = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)?;
            if let Err(e) = tmp
                .write_all(&serde_json::to_vec_pretty(&list)?)
                .and_then(|_| tmp.sync_all())
            {
                drop(tmp);
                let _ = fs::remove_file(&path);
                return Err(e);
            }
        }
        if let Err(e) = fs::rename(&path, &self.0) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_only_or_unnamed_chapter_never_invents_an_intro() {
        assert!(chapter_intro(&[], 120., true).is_none());
        assert!(chapter_intro(&[(101., "End Credits".into())], 120., true).is_none());
        assert!(
            chapter_intro(
                &[(0., "Chapter 1".into()), (101., "End Credits".into())],
                120.,
                true
            )
            .is_none()
        );
        assert!(chapter_intro(&[(3., "Opening Titles".into())], 120., true).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn saved_names_ignore_case_and_daylight_saving_and_include_the_old_one() {
        let id = crate::core::Identity::of(&std::env::current_exe().unwrap()).unwrap();
        let [_, later] = id.shifted();
        let keys = |p: &str, id| store_keys(Path::new(p), id);
        let new = &keys(r"D:\Films\A.mkv", id)[0];
        assert_eq!(new, &keys(r"d:\films\a.MKV", id)[0]);
        assert!(keys(r"D:\Films\A.mkv", later).contains(new));
        let old = store_key(br"D:\Films\A.mkv", id).unwrap();
        assert!(keys(r"D:\Films\A.mkv", id).contains(&old));
        assert!(!keys(r"D:\Films\B.mkv", id).contains(new));
    }

    #[test]
    fn title_is_not_an_inferred_scene_rating() {
        assert!(parse_ranges(br#"{"version":1,"rating":"FSK18","ranges":[]}"#, 60.).is_err());
        let unknown = [(0., "Introducing the cast".into()), (8., "Act I".into())];
        assert!(chapter_intro(&unknown, 60., true).is_none());
        let intro = [
            (0., "Cold open".into()),
            (3., "Opening credits".into()),
            (9., "Act I".into()),
        ];
        assert_eq!(
            chapter_intro(&intro, 60., true).map(|r| (r.start, r.end)),
            Some((3., 9.))
        );
        assert!(chapter_intro(&intro, 12., true).is_none());
    }

    #[test]
    fn ranges_require_bounded_nonambiguous_timestamps_and_treat_labels_as_text() {
        let one = br#"{"version":1,"ranges":[{"kind":"warning","start":3.0,"end":5.0,"label":" Spiders "}]}"#;
        assert_eq!(parse_ranges(one, 20.).unwrap()[0].label, "Spiders");
        assert!(parse_ranges(one, 5.).is_err());
        let pair=br#"{"version":1,"ranges":[{"kind":"warning","start":1,"end":4,"label":"A"},{"kind":"warning","start":3,"end":5,"label":"B"}]}"#;
        assert!(parse_ranges(pair, 10.).is_err());
        assert!(parse_ranges(one, f64::NAN).is_err());
    }
    #[test]
    fn version_two_roundtrips_inert_jump_data_and_rejects_unknown_fields() {
        let marker = Range {
            kind: Kind::Action,
            start: 2.0,
            end: 5.0,
            label: " Next chapter ".into(),
            action: Some(MarkerAction::Jump { to: 7.2 }),
        };
        let bytes = encode_ranges(std::slice::from_ref(&marker), 20.).unwrap();
        let decoded = parse_ranges(&bytes, 20.).unwrap();
        assert_eq!(
            decoded[0],
            Range {
                label: "Next chapter".into(),
                ..marker.clone()
            }
        );
        let mut invalid = marker.clone();
        for to in [f64::NAN, -1., 4., 20.] {
            invalid.action = Some(MarkerAction::Jump { to });
            assert!(encode_ranges(&[invalid.clone()], 20.).is_err(), "{to}");
        }
        let invalid_shapes = [
            br#"{"version":2,"ranges":[{"kind":"action","start":2,"end":5,"label":"Next","action":{"type":"url"}}]}"#.as_slice(),
            br#"{"version":2,"ranges":[{"kind":"action","start":2,"end":5,"label":"Next","action":{"type":"jump","to":7,"automatic":true}}]}"#.as_slice(),
            br#"{"version":2,"ranges":[{"kind":"warning","start":2,"end":5,"label":"Next","action":{"type":"jump","to":7}}]}"#.as_slice(),
            br#"{"version":1,"ranges":[{"kind":"action","start":2,"end":5,"label":"Next","action":{"type":"jump","to":7}}]}"#.as_slice(),
        ];
        for raw in invalid_shapes {
            assert!(parse_ranges(raw, 20.).is_err());
        }
        assert_eq!(
            parse_ranges(&encode_ranges(&[], 20.).unwrap(), 20.).unwrap(),
            []
        );
    }
}
