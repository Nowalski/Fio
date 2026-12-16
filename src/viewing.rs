//! Local viewing markers. An annotation is not a content detector or parental control.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_JSON: u64 = 96 * 1024;
pub const MAX_BOOKMARKS: usize = 48;
const MAX_RANGES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Intro,
    Warning,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Warnings {
    #[default]
    Off,
    Ask,
    Skip,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub kind: Kind,
    pub start: f64,
    pub end: f64,
    pub label: String,
}

#[derive(Deserialize)]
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
    if !duration.is_finite() || duration <= 0. {
        return Err("Open a video with a known length first.");
    }
    let mut parsed: Source =
        serde_json::from_slice(bytes).map_err(|_| "This isn't a Fio scene marker file.")?;
    if parsed.version != 1 || parsed.ranges.is_empty() || parsed.ranges.len() > MAX_RANGES {
        return Err("Use marker format version 1 with 1 to 128 ranges.");
    }
    for r in &mut parsed.ranges {
        r.label = scrub_text(&r.label);
        if !r.start.is_finite()
            || !r.end.is_finite()
            || r.start < 0.
            || r.end - r.start < 0.25
            || r.end > duration - 0.1
            || r.label.is_empty()
        {
            return Err("Each marker needs a label and a valid range inside this video.");
        }
    }
    parsed.ranges.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut last_warning = -1.;
    for r in &parsed.ranges {
        if r.kind == Kind::Warning {
            if r.start < last_warning + 0.1 {
                return Err("Combine overlapping or adjacent warning ranges.");
            }
            last_warning = r.end;
        }
    }
    Ok(parsed.ranges)
}

/// A deliberately small allowlist. Arbitrary chapter names and the word
/// "intro" inside dialogue are never treated as credits.
pub fn chapter_intro(chapters: &[(f64, String)], duration: f64) -> Option<Range> {
    chapters.windows(2).find_map(|pair| {
        let (start, label) = &pair[0];
        let end = pair[1].0;
        let name = label.trim().to_ascii_lowercase();
        (matches!(
            name.as_str(),
            "intro" | "opening credits" | "opening titles" | "opening theme" | "title sequence"
        ) && start.is_finite()
            && end.is_finite()
            && duration.is_finite()
            && *start >= 0.
            && end < (duration * 0.5 + 0.001).min(300.)
            && (2. ..=120.).contains(&(end - start)))
        .then(|| Range {
            kind: Kind::Intro,
            start: *start,
            end,
            label: label.to_owned(),
        })
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bookmark {
    pub millis: u64,
    pub label: String,
}
impl Bookmark {
    pub fn at(&self) -> f64 {
        self.millis as f64 / 1000.
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BookFile(PathBuf);

impl BookFile {
    pub fn for_media(path: &Path) -> Option<Self> {
        let root = crate::core::Settings::file()?
            .parent()?
            .join("bookmarks-v1");
        let identity = serde_json::to_vec(&crate::core::Identity::of(path)?).ok()?;
        let mut key = ring::digest::Context::new(&ring::digest::SHA256);
        key.update(b"Fio local bookmarks v1\0");
        key.update(path.as_os_str().as_encoded_bytes());
        key.update(b"\0");
        key.update(&identity);
        let token: String = key
            .finish()
            .as_ref()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect();
        Some(Self(root.join(format!("{token}.json"))))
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
    fn title_is_not_an_inferred_scene_rating() {
        assert!(parse_ranges(br#"{"version":1,"rating":"FSK18","ranges":[]}"#, 60.).is_err());
        let unknown = [(0., "Introducing the cast".into()), (8., "Act I".into())];
        assert!(chapter_intro(&unknown, 60.).is_none());
        let intro = [
            (0., "Cold open".into()),
            (3., "Opening credits".into()),
            (9., "Act I".into()),
        ];
        assert_eq!(
            chapter_intro(&intro, 60.).map(|r| (r.start, r.end)),
            Some((3., 9.))
        );
        assert!(chapter_intro(&intro, 12.).is_none());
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
}
