//! Searchable text from local subtitle files and embedded tracks. Data only: cue text is
//! never interpreted as markup, a command or a link, and nothing is uploaded.
use crate::languages::Lang;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
mod embedded;
pub use embedded::Embedded;

pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CUES: usize = 60_000;
const MAX_TEXT: usize = 320;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Srt,
    WebVtt,
    /// ASS and the older SSA: styled lines, of which only the text is read.
    Ass,
}

impl Format {
    pub fn of(path: &Path) -> Option<Self> {
        if crate::media::extension(path, &["srt"]) {
            Some(Self::Srt)
        } else if crate::media::extension(path, &["vtt", "webvtt"]) {
            Some(Self::WebVtt)
        } else if crate::media::extension(path, &["ass", "ssa"]) {
            Some(Self::Ass)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    folded: String,
}

impl Cue {
    fn new(start: f64, end: f64, text: String) -> Self {
        let folded = fold(&text);
        Self {
            start,
            end,
            text,
            folded,
        }
    }
}

/// `lang` is the preferred subtitle language, for files in an old encoding.
pub fn read(path: &Path, lang: Lang, cancel: &AtomicBool) -> Result<Vec<Cue>, &'static str> {
    let format = Format::of(path).ok_or("Only SRT, WebVTT and ASS files can be searched.")?;
    let file = std::fs::File::open(path).map_err(|_| "Couldn't read this subtitle file.")?;
    let mut raw = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "Couldn't read this subtitle file.")?;
    if raw.len() as u64 > MAX_BYTES {
        return Err("This subtitle file is too large to search.");
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.");
    }
    let cues = parse(&decode(&raw, lang), format, cancel);
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.");
    }
    if cues.is_empty() {
        return Err("No timed text lines were found in this subtitle file.");
    }
    Ok(cues)
}

/// UTF-8 (with or without BOM) and UTF-16 with BOM. Anything else that is
/// not valid UTF-8 is read in the old Windows encoding of `lang`.
pub fn decode(bytes: &[u8], lang: Lang) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |rest: &[u8], little: bool| {
        let units = rest.as_chunks::<2>().0.iter().map(|pair| {
            if little {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        });
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return utf16(rest, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => mostly_utf8(bytes).unwrap_or_else(|| legacy(bytes, lang)),
    }
}

/// UTF-8 with a few stray bytes (merged or hand-edited files) keeps its
/// other accents. Legacy text has hardly any valid multi-byte sequences.
fn mostly_utf8(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let (mut good, mut bad) = (0usize, 0usize);
    for c in text.chars().filter(|c| !c.is_ascii()) {
        if c == char::REPLACEMENT_CHARACTER {
            bad += 1;
        } else {
            good += 1;
        }
    }
    (good > bad * 8).then(|| text.into_owned())
}

/// Windows code pages 1250, 1251, 1254, 1253, 1255 and 874, from byte 0x80 up.
const CENTRAL: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const CYRILLIC: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя";
const TURKISH: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰Š‹Œ\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—˜™š›œ\u{fffd}\u{fffd}Ÿ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ";
const GREEK: &str = "€\u{fffd}‚ƒ„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}΅Ά£¤¥¦§¨©\u{fffd}«¬\u{ad}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{fffd}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{fffd}";
const HEBREW: &str = "€\u{fffd}‚ƒ„…†‡ˆ‰\u{fffd}‹\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—˜™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}¡¢£₪¥¦§¨©×«¬\u{ad}®¯°±²³´µ¶·¸¹÷»¼½¾¿\u{5b0}\u{5b1}\u{5b2}\u{5b3}\u{5b4}\u{5b5}\u{5b6}\u{5b7}\u{5b8}\u{5b9}\u{fffd}\u{5bb}\u{5bc}\u{5bd}\u{5be}\u{5bf}\u{5c0}\u{5c1}\u{5c2}\u{5c3}װױײ׳״\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}אבגדהוזחטיךכלםמןנסעףפץצקרשת\u{fffd}\u{fffd}\u{200e}\u{200f}\u{fffd}";
const THAI: &str = "€\u{fffd}\u{fffd}\u{fffd}\u{fffd}…\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}กขฃคฅฆงจฉชซฌญฎฏฐฑฒณดตถทธนบปผฝพฟภมยรฤลฦวศษสหฬอฮฯะ\u{e31}าำ\u{e34}\u{e35}\u{e36}\u{e37}\u{e38}\u{e39}\u{e3a}\u{fffd}\u{fffd}\u{fffd}\u{fffd}฿เแโใไๅๆ\u{e47}\u{e48}\u{e49}\u{e4a}\u{e4b}\u{e4c}\u{e4d}\u{e4e}๏๐๑๒๓๔๕๖๗๘๙๚๛\u{fffd}\u{fffd}\u{fffd}\u{fffd}";

/// Text in the old Windows encoding of the preferred subtitle language;
/// Western European when nothing else is known.
fn legacy(bytes: &[u8], lang: Lang) -> String {
    let page = match lang.code() {
        "pl" | "hr" | "cs" | "sk" | "hu" | "ro" => CENTRAL,
        "ru" | "uk" | "bg" => CYRILLIC,
        "el" => GREEK,
        "he" => HEBREW,
        "th" => THAI,
        // Serbian is written both ways: Cyrillic text is nearly all high
        // bytes, Latin text only has a few.
        "sr" => {
            let high = bytes.iter().filter(|b| **b >= 0xc0).count();
            let latin = bytes.iter().filter(|b| b.is_ascii_alphabetic()).count();
            if high > latin { CYRILLIC } else { CENTRAL }
        }
        "tr" => TURKISH,
        _ => return bytes.iter().map(|&b| windows_1252(b)).collect(),
    };
    let page: Vec<char> = page.chars().collect();
    bytes
        .iter()
        .map(|&b| match b {
            0x80.. => page[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect()
}

pub(crate) fn windows_1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20ac, 0xfffd, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160,
        0x2039, 0x0152, 0xfffd, 0x017d, 0xfffd, 0xfffd, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022,
        0x2013, 0x2014, 0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0xfffd, 0x017e, 0x0178,
    ];
    match b {
        0x80..=0x9f => char::from_u32(u32::from(HIGH[usize::from(b - 0x80)])).unwrap_or('\u{fffd}'),
        _ => char::from(b),
    }
}

/// Accepts `hh:mm:ss,mmm`, `hh:mm:ss.mmm` and WebVTT's `mm:ss.mmm`.
fn timestamp(text: &str) -> Option<f64> {
    let text = text.trim();
    let (clock, fraction) = match text.rfind([',', '.']) {
        Some(i) => (&text[..i], &text[i + 1..]),
        None => (text, ""),
    };
    let parts: Vec<_> = clock.split(':').collect();
    if !(2..=3).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 6 || !p.bytes().all(|b| b.is_ascii_digit()))
        || fraction.len() > 9
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut seconds = 0f64;
    for (i, part) in parts.iter().enumerate() {
        let value: f64 = part.parse().ok()?;
        if i > 0 && value >= 60. {
            return None;
        }
        seconds = seconds * 60. + value;
    }
    if !fraction.is_empty() {
        seconds += fraction.parse::<f64>().ok()? / 10f64.powi(fraction.len() as i32);
    }
    seconds.is_finite().then_some(seconds)
}

fn timing(line: &str) -> Option<(f64, f64)> {
    let (start, rest) = line.split_once("-->")?;
    // WebVTT settings ("align:start position:10%") follow the end time.
    let end = rest.split_whitespace().next()?;
    let start = timestamp(start)?;
    let end = timestamp(end)?;
    Some((start, end.max(start)))
}

/// `None` keeps unknown text literally; `Some(None)` drops an invisible mark.
fn entity(name: &str) -> Option<Option<char>> {
    Some(Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "lrm" | "rlm" => return Some(None),
        _ => {
            let digits = name.strip_prefix('#')?;
            let value = if let Some(hex) = digits.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                digits.parse().ok()?
            };
            char::from_u32(value).filter(|c| !c.is_control())?
        }
    }))
}

/// Remove HTML-like tags, ASS override blocks and invisible controls. The
/// result is plain display text only.
pub fn clean(raw: &str) -> String {
    // Only the first MAX_TEXT characters are kept anyway; don't scan a
    // hostile multi-megabyte cue body for tags.
    let raw = match raw.char_indices().nth(MAX_TEXT * 16) {
        Some((end, _)) => &raw[..end],
        None => raw,
    };
    let mut out = String::with_capacity(raw.len().min(MAX_TEXT * 4));
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                // Tags start with a name, "/" or a WebVTT timestamp; a lone
                // or spaced "<" (as in "1 < 2") stays text.
                let rest: String = chars.clone().take(200).collect();
                let tag = rest.find('>').filter(|&end| {
                    let inner = &rest[..end];
                    !inner.contains('<')
                        && match inner.chars().next() {
                            Some(c) if c.is_ascii_alphabetic() || c == '/' => true,
                            Some(c) if c.is_ascii_digit() => inner
                                .chars()
                                .all(|c| c.is_ascii_digit() || matches!(c, ':' | '.')),
                            _ => false,
                        }
                });
                if let Some(end) = tag {
                    for _ in 0..=rest[..end].chars().count() {
                        chars.next();
                    }
                    // Only a line break separates words: `<b>W</b>ow` is one.
                    let name = rest[..end].trim_end_matches('/').trim();
                    if name.eq_ignore_ascii_case("br") {
                        out.push(' ');
                    }
                } else {
                    out.push('<');
                }
            }
            // An ASS override tag; an unclosed one is text, not the rest of the cue.
            '{' if chars.peek() == Some(&'\\') && chars.clone().take(400).any(|c| c == '}') => {
                for next in chars.by_ref() {
                    if next == '}' {
                        break;
                    }
                }
            }
            '&' => {
                let rest: String = chars.clone().take(12).collect();
                match rest
                    .find(';')
                    .and_then(|end| entity(&rest[..end]).map(|value| (end, value)))
                {
                    Some((end, decoded)) => {
                        for _ in 0..=rest[..end].chars().count() {
                            chars.next();
                        }
                        if let Some(decoded) = decoded {
                            out.push(decoded);
                        }
                    }
                    None => out.push('&'),
                }
            }
            '\\' if matches!(chars.peek(), Some('N' | 'n' | 'h')) => {
                chars.next();
                out.push(' ');
            }
            c if c.is_control()
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') =>
            {
                out.push(' ')
            }
            c => out.push(c),
        }
    }
    let mut text = String::with_capacity(out.len());
    for word in out.split_whitespace() {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
    }
    if text.chars().count() > MAX_TEXT {
        text = text.chars().take(MAX_TEXT - 1).collect();
        text.push('…');
    }
    text
}

/// Whether the blank line `lines` starts at is followed by another cue (its
/// timing line, or a number right above one) or by nothing at all.
fn srt_cue_ends<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    let mut lines = lines.skip_while(|l| l.trim().is_empty());
    let Some(first) = lines.next() else {
        return true;
    };
    first.contains("-->")
        || first.trim().bytes().all(|b| b.is_ascii_digit())
            && lines.next().is_some_and(|l| l.contains("-->"))
}

/// `Dialogue:` lines of the `[Events]` section. Its `Format:` line names the
/// columns; the text is always last, as it may contain commas.
fn parse_ass(text: &str, cancel: &AtomicBool) -> Vec<Cue> {
    // ASS v4+ and SSA v4 both put start and end second and third.
    let (mut start_at, mut end_at, mut columns) = (1, 2, 10);
    let mut cues = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if cues.len() >= MAX_CUES || (i % 1024 == 0 && cancel.load(Ordering::Acquire)) {
            break;
        }
        let Some((kind, rest)) = line.split_once(':') else {
            continue;
        };
        if kind.trim() == "Format" {
            let names: Vec<_> = rest.split(',').map(str::trim).collect();
            let at = |name| names.iter().position(|n| *n == name);
            // The styles section has a Format line too, without times.
            if let (Some(s), Some(e), Some("Text")) =
                (at("Start"), at("End"), names.last().copied())
            {
                (start_at, end_at, columns) = (s, e, names.len());
            }
            continue;
        }
        if kind.trim() != "Dialogue" {
            continue;
        }
        let fields: Vec<_> = rest.splitn(columns, ',').collect();
        let time = |at: usize| fields.get(at).and_then(|t| timestamp(t));
        let (Some(start), Some(end), true) =
            (time(start_at), time(end_at), fields.len() == columns)
        else {
            continue;
        };
        let text = ass_text(fields[columns - 1]);
        if !text.is_empty() {
            cues.push(Cue::new(start, end.max(start), text));
        }
    }
    cues
}

/// An ASS line can mix dialogue and vector drawings. Ignore comments and
/// drawing coordinates, keeping words on both sides of an inline shape.
fn ass_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut drawing = false;
    let mut rest = raw;
    while let Some((shown, tail)) = rest.split_once('{') {
        let Some((tags, after)) = tail.split_once('}') else {
            // An unclosed brace is text.
            break;
        };
        if !drawing {
            out.push_str(shown);
        }
        for tag in tags.split('\\').skip(1) {
            // Only a numeric \p tag changes mode; \pos and \pbo do not.
            if let Some(scale) = tag
                .strip_prefix('p')
                .and_then(|n| n.trim().parse::<u32>().ok())
            {
                if scale > 0 && !drawing {
                    out.push(' ');
                }
                drawing = scale > 0;
            }
        }
        rest = after;
    }
    if !drawing {
        out.push_str(rest);
    }
    clean(&out)
}

fn in_order(mut cues: Vec<Cue>) -> Vec<Cue> {
    cues.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    // A sign can have several layers, interleaved with other dialogue.
    // Keep its longest duration without reordering the other lines.
    for group in cues
        .chunk_by_mut(|a, b| a.start == b.start)
        .filter(|g| g.len() > 1)
    {
        let mut seen = std::collections::HashSet::new();
        for cue in group.iter_mut().rev() {
            if !seen.insert(cue.text.clone()) {
                cue.text.clear();
            }
        }
    }
    cues.retain(|cue| !cue.text.is_empty());
    cues
}

pub fn parse(text: &str, format: Format, cancel: &AtomicBool) -> Vec<Cue> {
    let normalized;
    let text = if text.contains('\r') {
        // A CRLF file converted twice ends its lines with `\r\r\n`.
        normalized = text
            .replace("\r\r\n", "\n")
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        normalized.as_str()
    } else {
        text
    };
    if format == Format::Ass {
        return in_order(parse_ass(text, cancel));
    }
    let mut cues = Vec::new();
    let mut lines = text.lines().peekable();
    let mut first = true;
    while let Some(line) = lines.next() {
        if cues.len() >= MAX_CUES || (cues.len() % 1024 == 0 && cancel.load(Ordering::Acquire)) {
            break;
        }
        let line = line.trim_start_matches('\u{feff}');
        if first && format == Format::WebVtt && line.starts_with("WEBVTT") {
            // Skip the header block; it may carry metadata lines, but a
            // timing line means the first cue follows without a blank line.
            while lines
                .peek()
                .is_some_and(|l| !l.trim().is_empty() && !l.contains("-->"))
            {
                lines.next();
            }
            first = false;
            continue;
        }
        first = false;
        if format == Format::WebVtt
            && ["NOTE", "STYLE", "REGION"].iter().any(|k| {
                line.strip_prefix(k)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
            })
        {
            while lines.peek().is_some_and(|l| !l.trim().is_empty()) {
                lines.next();
            }
            continue;
        }
        let Some((start, end)) = timing(line) else {
            continue;
        };
        let mut body = String::new();
        let mut next_timing = false;
        while let Some(next) = lines.peek() {
            if next.trim().is_empty() {
                // Players show SRT text after a blank line inside a cue, so
                // only a blank line before the next cue ends this one.
                if format != Format::Srt || srt_cue_ends(lines.clone()) {
                    break;
                }
                lines.next();
                continue;
            }
            if timing(next).is_some() {
                next_timing = true;
                break;
            }
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(next);
            lines.next();
        }
        // Without a blank separator, the next cue's number sits directly
        // above its timing line. It belongs to that cue, not this text.
        if format == Format::Srt && next_timing {
            let cut = body.rfind('\n');
            let last = &body[cut.map_or(0, |i| i + 1)..];
            if last.trim().bytes().all(|b| b.is_ascii_digit()) {
                body.truncate(cut.unwrap_or(0));
            }
        }
        let text = clean(&body);
        if !text.is_empty() {
            cues.push(Cue::new(start, end, text));
        }
    }
    in_order(cues)
}

/// What a player shell knows about one subtitle track.
pub struct TrackRef<'a> {
    pub selected: bool,
    pub text: bool,
    pub external: Option<&'a Path>,
    pub embedded: Option<Embedded>,
}

/// File and track together identify a search, even when switching languages
/// within one video while a previous request is still in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    path: PathBuf,
    track: Option<Embedded>,
    spare: Option<PathBuf>,
    pub label: String,
}

fn file_label(path: &Path, fallback: bool) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if fallback {
        format!("{name}  (not the subtitles on screen)")
    } else {
        name.into_owned()
    }
}

impl Source {
    fn sidecar(path: PathBuf, fallback: bool) -> Self {
        Self {
            label: file_label(&path, fallback),
            path,
            track: None,
            spare: None,
        }
    }

    /// Called on the reader thread. If a container uses unsupported features
    /// keep the previous, clearly labelled sidecar fallback.
    pub fn load(
        &self,
        lang: Lang,
        cancel: &AtomicBool,
    ) -> Result<(Vec<Cue>, String), &'static str> {
        let lines = if let Some(track) = self.track {
            match (embedded::read(&self.path, track, cancel), &self.spare) {
                (Err(_), Some(path)) if !cancel.load(Ordering::Acquire) => {
                    return Ok((read(path, lang, cancel)?, file_label(path, true)));
                }
                (result, _) => result?,
            }
        } else {
            read(&self.path, lang, cancel)?
        };
        Ok((lines, self.label.clone()))
    }
}

/// Always prefer the selected subtitle. Only local videos may be reopened.
pub fn pick_source(subs: &[TrackRef<'_>], video: Option<&Path>) -> Result<Source, &'static str> {
    let readable = |t: &TrackRef<'_>| {
        t.external
            .filter(|p| p.is_absolute() && Format::of(p).is_some())
            .map(Path::to_path_buf)
    };
    let fallback = || subs.iter().find_map(readable);
    if let Some(t) = subs.iter().find(|t| t.selected) {
        if let Some(path) = readable(t) {
            return Ok(Source::sidecar(path, false));
        }
        if t.external.is_none()
            && t.text
            && let Some(track) = t.embedded
            && let Some(path) = video.filter(|p| crate::media::path_in_scope(p))
        {
            return Ok(Source {
                path: path.to_owned(),
                track: Some(track),
                spare: fallback(),
                label: format!("Embedded subtitles · track {}", track.id),
            });
        }
        // Offer a loaded readable file, but never pass it off as the
        // subtitles currently shown.
        if let Some(path) = fallback() {
            return Ok(Source::sidecar(path, true));
        }
        return Err(if t.external.is_some() {
            "Search can't read this subtitle format. It reads SRT, WebVTT and ASS files."
        } else if !t.text {
            "These subtitles are images without searchable text. Load an SRT, WebVTT or ASS file."
        } else {
            "Embedded search needs a supported local track. Load an SRT, WebVTT or ASS file."
        });
    }
    fallback()
        .map(|p| Source::sidecar(p, false))
        .ok_or(if subs.is_empty() {
            "This video has no subtitles. Load an SRT, WebVTT or ASS file."
        } else {
            "Select a text track or load an SRT, WebVTT or ASS file."
        })
}

/// Codecs mpv exposes as text subtitles.
pub fn is_text_codec(codec: &str) -> bool {
    matches!(
        codec,
        "subrip" | "srt" | "ass" | "ssa" | "webvtt" | "mov_text" | "text" | "sami" | "ttml"
    )
}

/// Lowercase and drop common Latin diacritics so "cafe" finds "Café".
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        // Accents stored as separate marks, and the dot of a lowercased `İ`.
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        out.push(match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => 'c',
            'ď' | 'đ' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
            'ğ' | 'ģ' => 'g',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
            'ł' | 'ľ' | 'ĺ' | 'ļ' => 'l',
            'ñ' | 'ń' | 'ň' | 'ņ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ŕ' | 'ř' => 'r',
            'ś' | 'š' | 'ş' | 'ș' => 's',
            'ť' | 'ţ' | 'ț' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            '’' | '‘' | '`' => '\'',
            '“' | '”' => '"',
            c => c,
        });
    }
    out
}

/// Every whitespace-separated term must occur in the cue. An empty query
/// lists every cue.
pub fn search(cues: &[Cue], query: &str) -> Vec<usize> {
    let folded = fold(query);
    let terms: Vec<_> = folded.split_whitespace().collect();
    cues.iter()
        .enumerate()
        .filter(|(_, cue)| terms.iter().all(|t| cue.folded.contains(t)))
        .map(|(i, _)| i)
        .collect()
}

/// The latest-starting cue that is on screen at `at` (cue time, before any
/// subtitle delay is applied by the caller).
pub fn active(cues: &[Cue], at: f64) -> Option<usize> {
    if !at.is_finite() {
        return None;
    }
    let after = cues.partition_point(|c| c.start <= at);
    // Look back far enough for a long cue under many short ones.
    (after.saturating_sub(256)..after)
        .rev()
        .find(|&i| at < cues[i].end)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(text: &str, format: Format) -> Vec<Cue> {
        parse(text, format, &AtomicBool::new(false))
    }

    #[test]
    fn reads_srt_with_numbers_tags_entities_and_crlf() {
        let cues = run(
            "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hello</i> &amp; welcome\r\n\r\n2\r\n00:00:03,2 --> 00:00:04,000\r\n{\\an8}Second\r\nline\r\n",
            Format::Srt,
        );
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "Hello & welcome");
        assert_eq!((cues[0].start, cues[0].end), (1., 2.5));
        assert_eq!(cues[1].text, "Second line");
        assert!((cues[1].start - 3.2).abs() < 1e-9);
    }

    #[test]
    fn reads_the_words_of_ass_and_ssa_lines() {
        let cues = run(
            "[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\n\
             Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
             Dialogue: 0,0:00:05.50,0:00:07.00,Default,,0,0,0,,{\\i1}Well, hello{\\i0}\\Nthere\n\
             Dialogue: 1,0:00:05.50,0:00:07.00,Default,,0,0,0,,{\\blur3}Well, hello\\Nthere\n\
             Comment: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,hidden note\n\
             Dialogue: 0,0:00:01.00,0:00:02.00,Sign,,0,0,0,,{\\pos(5,5)\\p1}m 0 0 l 10 0\n\
             Dialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\pos(5,5)}First\n",
            Format::Ass,
        );
        let got: Vec<_> = cues.iter().map(|c| (c.start, c.text.as_str())).collect();
        assert_eq!(got, [(3., "First"), (5.5, "Well, hello there")]);
        // SSA without a Format line, and a cut-off last line.
        let ssa = "Dialogue: Marked=0,0:00:01.00,0:00:02.00,D,,0,0,0,,Hi\nDialogue: 0,0:00";
        let cues = run(ssa, Format::Ass);
        assert_eq!((cues.len(), cues[0].text.as_str()), (1, "Hi"));
    }

    #[test]
    fn ass_keeps_dialogue_around_inline_drawings_and_longest_layer() {
        let cues = run(
            "[Events]\n\
             Dialogue: 0,0:00:01.00,0:00:02.00,D,,0,0,0,,{\\pos(2,8)}Go{\\p1}m 0 0 l 5 5{\\p0}now\n\
             Dialogue: 1,0:00:01.00,0:00:03.00,D,,0,0,0,,Hello\n\
             Dialogue: 2,0:00:01.00,0:00:04.00,D,,0,0,0,,Go{note} now\n",
            Format::Ass,
        );
        assert_eq!(cues.len(), 2);
        assert_eq!(search(&cues, "go now"), [1]);
        assert_eq!(cues[1].text, "Go now");
        assert_eq!(active(&cues, 3.5), Some(1));
        assert_eq!(ass_text(r"{\p1}m 0 0{\i1}l 10 0"), "");
        assert_eq!(ass_text(r"Hi{\pbo2}de {unfinished"), "Hide {unfinished");
    }

    #[test]
    fn srt_without_blank_separator_does_not_glue_the_next_number() {
        let cues = run(
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n2\n00:00:03,000 --> 00:00:04,000\nTwo\n",
            Format::Srt,
        );
        assert_eq!(
            cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
            ["One", "Two"]
        );
        // A numeric line of dialogue before a blank line is kept.
        let cues = run(
            "1\n00:00:01,000 --> 00:00:02,000\nThe answer is\n42\n\n2\n00:00:03,000 --> 00:00:04,000\nTwo\n",
            Format::Srt,
        );
        assert_eq!(cues[0].text, "The answer is 42");
        // An empty cue doesn't show the next cue's number.
        let cues = run(
            "1\n00:00:01,000 --> 00:00:02,000\n2\n00:00:03,000 --> 00:00:04,000\nTwo\n",
            Format::Srt,
        );
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "Two");
    }

    #[test]
    fn srt_keeps_text_after_a_blank_line_and_reads_double_converted_files() {
        let text =
            "1\n00:00:01,000 --> 00:00:02,000\nA\n\nB\n\n2\n00:00:03,000 --> 00:00:04,000\nTwo\n\n";
        for text in [text.to_owned(), text.replace('\n', "\r\r\n")] {
            let cues = run(&text, Format::Srt);
            assert_eq!(
                cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
                ["A B", "Two"]
            );
        }
    }

    #[test]
    fn reads_webvtt_short_times_settings_and_skips_notes() {
        let cues = run(
            "WEBVTT - title\nKind: captions\n\nNOTE this --> is ignored\nstill note\n\nSTYLE\n::cue { color: red }\n\nintro\n00:05.000 --> 00:07.250 align:start position:10%\n<v Ana>Olá <c.loud>mundo</c>\n\n01:00:00.000 --> 01:00:01.000\nLate\n",
            Format::WebVtt,
        );
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "Olá mundo");
        assert_eq!((cues[0].start, cues[0].end), (5., 7.25));
        assert_eq!(cues[1].start, 3600.);
    }

    #[test]
    fn rejects_malformed_times_and_never_inverts_a_range() {
        for bad in [
            "00:61:00,000",
            "aa:00:01,000",
            "1:2:3:4,000",
            "00:00:01,1234567890",
        ] {
            assert!(timestamp(bad).is_none(), "{bad}");
        }
        let cues = run("00:00:05,000 --> 00:00:04,000\nBackwards\n", Format::Srt);
        assert_eq!(cues[0].end, 5.);
    }

    #[test]
    fn decodes_bom_utf16_and_legacy_codepage() {
        assert_eq!(decode(b"\xef\xbb\xbfcaf\xc3\xa9", Lang::default()), "café");
        let le: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain("Hé".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode(&le, Lang::default()), "Hé");
        let be: Vec<u8> = [0xfe, 0xff]
            .into_iter()
            .chain("Hé".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(decode(&be, Lang::default()), "Hé");
        assert_eq!(decode(b"caf\xe9 \x93hi\x94", Lang::default()), "café “hi”");
    }

    #[test]
    fn a_stray_byte_does_not_garble_a_utf8_file() {
        let mut bytes = "Où est le café près de l’hôtel ? Là-bas, à côté."
            .as_bytes()
            .to_vec();
        bytes.push(0xe9);
        let text = decode(&bytes, Lang::default());
        assert!(text.starts_with("Où est le café près"), "{text}");
    }

    #[test]
    fn old_encodings_follow_the_preferred_subtitle_language() {
        let lang = Lang::from_code;
        assert_eq!(decode(b"\xbf\xf3\xb3w", lang("pl")), "żółw");
        assert_eq!(decode(b"\xcf\xf0\xe8\xe2\xe5\xf2", lang("ru")), "Привет");
        assert_eq!(decode(b"\xcf\xf0\xe8\xe2\xe5\xf2", lang("sr")), "Привет");
        assert_eq!(decode(b"Ka\x9ae, \x9eivot", lang("sr")), "Kaše, život");
        assert_eq!(decode(b"\xfe\xfd\xf0", lang("tr")), "şığ");
        assert_eq!(decode(b"caf\xe9", lang("de")), "café");
        assert_eq!(decode(b"\xc3\xe5\xe9\xdc", lang("el")), "Γειά");
        assert_eq!(decode(b"\xf9\xec\xe5\xed", lang("he")), "שלום");
        assert_eq!(decode(b"\xe4\xb7\xc2", lang("th")), "ไทย");
        for page in [CENTRAL, CYRILLIC, TURKISH, GREEK, HEBREW, THAI] {
            assert_eq!(page.chars().count(), 128);
        }
    }

    #[test]
    fn cleaning_removes_invisible_and_bidi_controls() {
        assert_eq!(clean("a\u{202e}b\u{200f}c\u{7}d"), "a b c d");
        assert_eq!(clean("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(clean("a<00:00:01.500>b </i>c<font color=\"x\">d"), "ab cd");
        assert_eq!(
            clean("<i>Hello</i>, <b>W</b>ow<br/>x<BR>y"),
            "Hello, Wow x y"
        );
        assert_eq!(clean("R&D &unknown; &#65;&#x42;"), "R&D &unknown; AB");
        assert_eq!(clean(&"x".repeat(1000)).chars().count(), MAX_TEXT);
    }

    #[test]
    fn search_folds_case_and_accents_and_requires_every_term() {
        let cues = run(
            "00:00:01,000 --> 00:00:02,000\nMeet me at the Café\n\n00:00:03,000 --> 00:00:04,000\nThe cafe is closed\n\n00:00:05,000 --> 00:00:06,000\nNothing here\n",
            Format::Srt,
        );
        assert_eq!(search(&cues, "CAFE"), [0, 1]);
        assert_eq!(search(&cues, "cafe closed"), [1]);
        assert_eq!(search(&cues, "  "), [0, 1, 2]);
        assert!(search(&cues, "missing").is_empty());
        assert_eq!(fold("İstanbul"), "istanbul");
        assert_eq!(fold("Noe\u{308}l"), fold("Noël"));
    }

    #[test]
    fn active_cue_handles_gaps_and_overlaps() {
        let cues = run(
            "00:00:01,000 --> 00:00:05,000\nLong\n\n00:00:02,000 --> 00:00:03,000\nShort\n\n00:00:07,000 --> 00:00:08,000\nLater\n",
            Format::Srt,
        );
        assert_eq!(active(&cues, 0.5), None);
        assert_eq!(active(&cues, 2.5), Some(1));
        assert_eq!(active(&cues, 4.0), Some(0));
        assert_eq!(active(&cues, 6.0), None);
        assert_eq!(active(&cues, 7.0), Some(2));
        assert_eq!(active(&cues, f64::NAN), None);
    }

    #[test]
    fn picks_selected_sidecar_or_explains_why_not() {
        let pick_source = |tracks: &[TrackRef<'_>]| pick_source(tracks, None);
        let t = |selected, text, external: Option<&'static str>| TrackRef {
            selected,
            text,
            external: external.map(Path::new),
            embedded: None,
        };
        let srt = if cfg!(windows) {
            r"C:\Films\a.en.srt"
        } else {
            "/films/a.en.srt"
        };
        assert_eq!(
            pick_source(&[t(true, true, Some(srt))]).unwrap().label,
            "a.en.srt"
        );
        assert!(
            pick_source(&[t(true, true, Some("/a.smi"))])
                .unwrap_err()
                .contains("can't read")
        );
        assert!(
            pick_source(&[t(true, false, None)])
                .unwrap_err()
                .contains("images")
        );
        assert!(
            pick_source(&[t(true, true, None)])
                .unwrap_err()
                .contains("Embedded")
        );
        let spare = if cfg!(windows) {
            r"C:\Films\a.vtt"
        } else {
            "/films/a.vtt"
        };
        let Source { path, label, .. } =
            pick_source(&[t(true, false, None), t(false, true, Some(spare))]).unwrap();
        assert_eq!(path, Path::new(spare));
        assert!(label.ends_with("(not the subtitles on screen)"), "{label}");
        assert_eq!(
            pick_source(&[t(false, true, Some(spare))]).unwrap().label,
            "a.vtt"
        );
        assert!(pick_source(&[]).unwrap_err().contains("no subtitles"));
        assert!(pick_source(&[t(true, true, Some("a.srt"))]).is_err());
        assert!(is_text_codec("subrip") && !is_text_codec("hdmv_pgs_subtitle"));
    }

    #[test]
    fn cancelled_or_oversized_reads_stop() {
        let root = std::env::temp_dir().join(format!("fio-cues-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.srt");
        std::fs::write(&file, "00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();
        assert_eq!(
            read(&file, Lang::default(), &AtomicBool::new(false))
                .unwrap()
                .len(),
            1
        );
        assert!(read(&file, Lang::default(), &AtomicBool::new(true)).is_err());
        assert!(
            read(
                &root.join("a.ass"),
                Lang::default(),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn webvtt_without_blank_after_header_and_unclosed_override() {
        let cues = run("WEBVTT\n00:01.000 --> 00:02.000\nfirst\n", Format::WebVtt);
        assert_eq!(cues.len(), 1);
        assert_eq!(clean("{\\an8 Hello world"), "{\\an8 Hello world");
        assert_eq!(clean("{\\an8}Hello"), "Hello");
        // Braces hide a comment in ASS, but are plain text in SRT.
        assert_eq!(ass_text("{TL: keep}Hello{ fx } {x"), "Hello {x");
        assert_eq!(clean("{sic} Hello"), "{sic} Hello");
    }
}
