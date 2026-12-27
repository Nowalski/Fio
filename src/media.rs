//! Playback accepts explicit filesystem files rather than guessing from a suffix.
//! Folder browsing stays cheap: no content is read until an item is selected.
#![cfg_attr(any(target_os = "linux", target_os = "macos"), allow(dead_code))]
#[cfg(windows)]
use std::path::Prefix;
use std::{
    fs::{File, Metadata},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

/// A network location can only be created by the explicit Open Stream UI.
#[derive(Clone, PartialEq, Eq)]
pub struct StreamUrl(url::Url);
impl std::fmt::Debug for StreamUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StreamUrl([redacted])")
    }
}
impl StreamUrl {
    pub fn parse(input: &str) -> Result<Self, &'static str> {
        let input = input.trim();
        let Some((scheme, rest)) = input.split_once("://") else {
            return Err("Enter a full http:// or https:// address.");
        };
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return Err("This preview opens direct HTTP or HTTPS streams only.");
        }
        if input.len() > 4096
            || input
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        {
            return Err("Enter a single valid stream address.");
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() {
            return Err("Enter a server name in the address.");
        }
        if authority.contains('@') {
            return Err("Addresses with embedded usernames or passwords are not supported.");
        }
        let parsed = url::Url::parse(input).map_err(|_| "That stream address is not valid.")?;
        if parsed.host().is_none() || parsed.fragment().is_some() {
            return Err("Enter a server address without a # fragment.");
        }
        if extension(Path::new(parsed.path()), &["m3u8", "m3u", "mpd", "pls"]) {
            return Err("This preview opens direct media, not HLS, DASH or playlists.");
        }
        Ok(Self(parsed))
    }
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Source {
    File(PathBuf),
    Stream(StreamUrl),
}

pub const PICTURES: &[&str] = &[
    "jpg", "jpeg", "jpe", "png", "webp", "bmp", "dib", "avif", "tif", "tiff", "gif", "jxl", "apng",
    "tga", "ico", "ppm", "pgm", "pbm", "qoi", "exr", "dpx", "jp2", "j2k",
];
pub const AUDIO: &[&str] = &[
    "mp1", "mp2", "mp3", "flac", "m4a", "m4b", "ogg", "oga", "wav", "rf64", "opus", "aac", "wma",
    "aif", "aiff", "aifc", "ape", "ac3", "eac3", "ec3", "dts", "dtshd", "alac", "mka", "weba",
    "caf", "au", "snd", "wv", "tta", "tak", "amr", "m4r", "dsf", "dff", "spx",
];
pub const VIDEO: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "m4v", "qt", "avi", "divx", "ts", "mts", "m2ts", "m2t", "mpg",
    "mpeg", "mpe", "m2v", "m1v", "flv", "f4v", "wmv", "asf", "mxf", "ogv", "vob", "3gp", "3g2",
    "av1", "hevc", "h265", "h264", "avc", "264", "265", "rm", "rmvb", "wtv", "dvr-ms", "nut",
    "ivf", "obu",
];
pub const LISTS: &[&str] = &["m3u", "m3u8", "pls"];
pub const QUEUES: &[&str] = &["fioqueue"];
pub const CAPTIONS: &[&str] = &[
    "srt", "ass", "ssa", "vtt", "sup", "idx", "smi", "sami", "scc", "ttml",
];
/// Orders names as people count: "Episode 2" before "Episode 10".
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    // Zero padding only separates names that are otherwise the same, so
    // "S1E03" sorts between "S01E02" and "S01E04".
    let mut padding = std::cmp::Ordering::Equal;
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let la = a.iter().take_while(|x| x.is_ascii_digit()).count();
            let lb = b.iter().take_while(|x| x.is_ascii_digit()).count();
            let (mut da, mut db) = (&a[..la], &b[..lb]);
            while da.starts_with(b"0") {
                da = &da[1..];
            }
            while db.starts_with(b"0") {
                db = &db[1..];
            }
            let c = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
            if c != std::cmp::Ordering::Equal {
                return c;
            }
            padding = padding.then(la.cmp(&lb));
            a = &a[la..];
            b = &b[lb..];
        } else {
            let c = a[0].to_ascii_lowercase().cmp(&b[0].to_ascii_lowercase());
            if c != std::cmp::Ordering::Equal {
                return c;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len()).then(padding)
}

/// Orders file names by their stem first, so "Toy Story.mkv" comes before
/// "Toy Story 2.mkv" (a space sorts before the dot of the extension).
pub fn natural_name_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let stem = |s: &str| s.rfind('.').filter(|&i| i > 0).unwrap_or(s.len());
    natural_cmp(&a[..stem(a)], &b[..stem(b)]).then_with(|| natural_cmp(a, b))
}

pub fn extension(path: &Path, valid: &[&str]) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| valid.iter().any(|e| s.eq_ignore_ascii_case(e)))
}
/// From a sorted folder listing, the files after `current` of its own kind
/// (video, audio or picture), so cover art doesn't join a run of episodes.
pub fn following(files: Vec<PathBuf>, current: &Path) -> Vec<PathBuf> {
    let kind = |p: &Path| {
        [VIDEO, AUDIO, PICTURES]
            .iter()
            .position(|list| extension(p, list))
    };
    let name = |p: &Path| p.file_name().unwrap_or_default().to_os_string();
    let here = name(current);
    let Some(at) = files.iter().position(|p| name(p) == here).or_else(|| {
        files
            .iter()
            .position(|p| name(p).eq_ignore_ascii_case(&here))
    }) else {
        return Vec::new();
    };
    files
        .into_iter()
        .skip(at + 1)
        .filter(|p| kind(p) == kind(current))
        .collect()
}
pub fn is_picture(path: &Path) -> bool {
    extension(path, PICTURES)
}
pub fn file_name_is_media(path: &Path) -> bool {
    [VIDEO, AUDIO, PICTURES]
        .iter()
        .any(|list| extension(path, list))
}
#[cfg(windows)]
pub fn path_in_scope(path: &Path) -> bool {
    // Only direct, absolute Windows drive paths. Not UNC, device namespace,
    // an FFmpeg protocol, NTFS alternate stream, or an indeterminate path.
    let p = path.to_str().unwrap_or_default();
    if !path.is_absolute() || p.as_bytes().contains(&0) || p.matches(':').count() != 1 {
        return false;
    }
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    )
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn path_in_scope(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    path.is_absolute()
        && !path.as_os_str().as_bytes().contains(&0)
        && path.components().any(|c| matches!(c, Component::Normal(_)))
}
pub fn normalize(path: &Path) -> Option<PathBuf> {
    let full = std::path::absolute(path).ok()?;
    path_in_scope(&full).then_some(full)
}
fn front(path: &Path) -> io::Result<Vec<u8>> {
    let mut f = File::open(path)?.take(64);
    let mut bytes = Vec::with_capacity(64);
    f.read_to_end(&mut bytes)?;
    Ok(bytes)
}
fn signature(b: &[u8]) -> bool {
    // Small, conservative positive list for files the user explicitly chose.
    // Do not treat every unknown extension as a playlist or script.
    if b.starts_with(b"\x1a\x45\xdf\xa3")
        || b.starts_with(b"OggS")
        || b.starts_with(b"fLaC")
        || b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(b"\xff\xd8\xff")
        || b.starts_with(b"GIF87a")
        || b.starts_with(b"GIF89a")
        || b.starts_with(b"II*\0")
        || b.starts_with(b"MM\0*")
        || b.starts_with(b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c")
        || b.starts_with(b"\x00\x00\x01\xba")
        || b.starts_with(b"ID3")
        || b.starts_with(b"FLV\x01")
        || b.starts_with(b"caff")
        || b.starts_with(b"DKIF")
        || b.starts_with(b"wvpk")
        || b.starts_with(b"\x00\x00\x00\x0cJXL \r\n\x87\n")
        || b.starts_with(b"\x00\x00\x00\x0cjP  \r\n\x87\n")
        || b.starts_with(b"\x76\x2f\x31\x01")
        || b.starts_with(b"qoif")
            && b.get(4..14).is_some_and(|h| {
                matches!(h[8], 3 | 4) && h[9] <= 1 && h[..4] != [0; 4] && h[4..8] != [0; 4]
            })
    {
        return true;
    }
    if b.len() >= 16 {
        if matches!(b.get(4..8), Some(b"ftyp" | b"moov")) {
            return true;
        }
        if ((b.starts_with(b"RIFF") || b.starts_with(b"RF64"))
            && matches!(b.get(8..12), Some(b"WAVE" | b"AVI " | b"WEBP")))
            || (b.starts_with(b"FORM") && matches!(b.get(8..12), Some(b"AIFF" | b"AIFC")))
        {
            return true;
        }
    }
    false
}
pub fn explicit_file(path: &Path) -> bool {
    explicit_metadata(path).is_some()
}
pub fn explicit_metadata(path: &Path) -> Option<std::fs::Metadata> {
    if !path_in_scope(path) {
        return None;
    }
    let meta = path.metadata().ok().filter(|m| m.is_file())?;
    if file_name_is_media(path) {
        return Some(meta);
    }
    if extension(
        path,
        &[
            "exe", "dll", "lnk", "url", "bat", "cmd", "ps1", "vbs", "js", "msi", "m3u", "m3u8",
            "pls", "cue", "edl", "fioqueue", "txt", "ini", "html",
        ],
    ) || extension(path, CAPTIONS)
    {
        return None;
    }
    front(path).is_ok_and(|b| signature(&b)).then_some(meta)
}
pub fn is_local_caption(path: &Path) -> bool {
    path_in_scope(path) && extension(path, CAPTIONS) && path.is_file()
}
pub fn is_local_audio(path: &Path) -> bool {
    path_in_scope(path) && extension(path, AUDIO) && path.is_file()
}
const QUEUE_BYTES: u64 = 4 * 1024 * 1024;
const QUEUE_ITEMS: usize = 20_000;

/// A saved position worth resuming: not in the first or last five seconds
/// of something at least 30 seconds long.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn safe_resume(at: f64, duration: f64) -> Option<f64> {
    (at.is_finite() && duration.is_finite() && duration >= 30. && at >= 5. && at < duration - 5.)
        .then_some(at)
}

/// Seconds of real time until the file ends at this playback speed.
pub fn time_to_end(position: f64, duration: f64, speed: f64) -> Option<f64> {
    let left = (duration - position) / speed;
    (duration > 0. && speed > 0. && left.is_finite() && left < 86_400.).then(|| left.max(0.))
}

/// "h:mm:ss", "m:ss" or seconds, with an optional fraction at the end.
pub fn parse_time(text: &str) -> Option<f64> {
    let p: Vec<_> = text.trim().split(':').collect();
    if p.is_empty() || p.len() > 3 {
        return None;
    }
    let mut secs = 0.;
    for (i, x) in p.iter().enumerate() {
        let last = i == p.len() - 1;
        if x.is_empty()
            || (!x
                .bytes()
                .all(|b| b.is_ascii_digit() || (matches!(b, b'.' | b',') && last)))
        {
            return None;
        }
        // "00:00:05,250" as copied from an SRT file.
        let part = x.replace(',', ".").parse::<f64>().ok()?;
        if !part.is_finite() || part < 0. || (i > 0 && part >= 60.) {
            return None;
        }
        secs = secs * 60. + part;
    }
    secs.is_finite().then_some(secs)
}
/// A position to paste into notes or Go to time: `1:02:03.250`.
pub fn exact_time(seconds: f64) -> String {
    let ms = (seconds.max(0.) * 1000.).round() as u64;
    let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    format!("{h}:{m:02}:{s:02}.{:03}", ms % 1000)
}
#[cfg(test)]
#[test]
fn exact_times_can_be_typed_back() {
    assert_eq!(exact_time(3723.25), "1:02:03.250");
    assert_eq!(exact_time(59.9996), "0:01:00.000");
    assert_eq!(exact_time(-1.), "0:00:00.000");
    for t in [0., 7.042, 3599.999, 40_000.5] {
        assert!((parse_time(&exact_time(t)).unwrap() - t).abs() < 0.0006);
    }
}
/// How many times slower subtitles made for one frame rate must run to
/// follow a video in another (mpv's `sub-speed`).
pub const SUBTITLE_SPEEDS: [(&str, f64); 5] = [
    ("Normal speed", 1.),
    ("25 → 23.976 fps", 25. * 1001. / 24000.),
    ("23.976 → 25 fps", 24000. / 1001. / 25.),
    ("24 → 23.976 fps", 1.001),
    ("23.976 → 24 fps", 1. / 1.001),
];
/// The row of [`SUBTITLE_SPEEDS`] in use.
pub fn subtitle_speed(now: f64) -> usize {
    SUBTITLE_SPEEDS
        .iter()
        .position(|(_, v)| (v - now).abs() < 1e-5)
        .unwrap_or(0)
}
/// A short hint for why libmpv could not play a file (`mpv_end_file.error`).
/// These are mpv 0.42 client.h error families. They are not granular enough
/// to diagnose corruption or an exact codec without independent evidence.
pub fn file_failure_hint(error: i32) -> &'static str {
    match error {
        -14 => "Audio output unavailable. Check the device and reopen the file.",
        -15 => "Video output unavailable. Reopen the file or try software decoding.",
        -16 => "No playable tracks found. Try another copy or format.",
        -17 => "Format unrecognized. Check that the file downloaded completely.",
        -18 => "Playback is unsupported. Try a copy in another format.",
        _ => "File could not be read. Check access or try a complete copy.",
    }
}

#[cfg(test)]
#[test]
fn queue_export_shares_its_import_limits() {
    let n = PathBuf::from("C:/synthetic.mp4");
    assert!(encode_queue(&vec![n.clone(); QUEUE_ITEMS]).is_ok());
    assert!(encode_queue(&vec![n; QUEUE_ITEMS + 1]).is_err());
    let long = PathBuf::from("a".repeat(240));
    assert!(encode_queue(&vec![long; QUEUE_ITEMS]).is_err());
}

pub fn encode_queue(paths: &[PathBuf]) -> io::Result<Vec<u8>> {
    validate_queue_count(paths.len())?;
    let bytes = serde_json::to_vec(paths)
        .map_err(|_| io::Error::other("A filename could not be saved in this queue."))?;
    if bytes.len() as u64 > QUEUE_BYTES {
        return Err(io::Error::other(
            "This queue exceeds 4 MiB. Save a smaller queue.",
        ));
    }
    Ok(bytes)
}

/// The queue as an M3U8 playlist, which other players read too.
pub fn encode_playlist(paths: &[PathBuf]) -> io::Result<Vec<u8>> {
    validate_queue_count(paths.len())?;
    let mut text = String::from("#EXTM3U\n");
    for path in paths {
        // Explicit open accepts recognized file signatures. Playlists only
        // admit known extensions, so this entry would disappear on reopen.
        if !file_name_is_media(path) {
            return Err(io::Error::other(
                "A file lacks a recognized media extension. Save as .fioqueue instead.",
            ));
        }
        let line = path
            .to_str()
            .filter(|p| !p.contains(['\n', '\r']))
            .ok_or_else(|| io::Error::other("A filename could not be saved in this playlist."))?;
        text.push_str(line);
        text.push('\n');
    }
    // The limit `playlist` reads back.
    if text.len() > 1024 * 1024 {
        return Err(io::Error::other(
            "This playlist exceeds 1 MiB. Save it as a Fio queue instead.",
        ));
    }
    Ok(text.into_bytes())
}

fn validate_queue_count(count: usize) -> io::Result<()> {
    if count > QUEUE_ITEMS {
        return Err(io::Error::other(
            "A saved Fio queue may contain up to 20,000 files.",
        ));
    }
    Ok(())
}

/// Fio exports a JSON array of absolute local media paths. Resolve it on
/// the scan worker and keep the valid members instead of rejecting the queue
/// because one of its files went away. A queue can never import another list.
pub fn saved_queue(
    path: &Path,
    cancelled: &impl Fn() -> bool,
) -> io::Result<(Vec<PathBuf>, usize)> {
    if !path_in_scope(path) {
        return Err(io::Error::other("Choose a local Fio queue."));
    }
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > QUEUE_BYTES {
        return Err(io::Error::other("Fio queue is too large or unavailable."));
    }
    let mut data = Vec::new();
    file.take(QUEUE_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > QUEUE_BYTES {
        return Err(io::Error::other("Fio queue is too large."));
    }
    let items: Vec<PathBuf> = serde_json::from_slice(&data)
        .map_err(|_| io::Error::other("This is not a saved Fio queue."))?;
    validate_queue_count(items.len())?;
    let mut files = Vec::new();
    let mut skipped = 0;
    for item in items {
        if cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Queue load canceled.",
            ));
        }
        if explicit_file(&item) {
            files.push(item);
        } else {
            skipped += 1;
        }
    }
    Ok((files, skipped))
}
/// Text in this computer's own old code page (Cyrillic, Japanese, …).
#[cfg(windows)]
fn ansi(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
    // A playlist is at most 1 MiB, and never becomes more units than bytes.
    let mut wide = vec![0u16; bytes.len()];
    let n = unsafe {
        MultiByteToWideChar(
            CP_ACP,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            wide.len() as i32,
        )
    };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}
/// Elsewhere such a list came from an unknown computer: Western European.
#[cfg(not(windows))]
fn ansi(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| crate::subtitle_cues::windows_1252(b))
        .collect()
}
fn decode_list(data: Vec<u8>) -> io::Result<String> {
    let bad = || io::Error::other("Use a UTF-8 or UTF-16 local playlist.");
    if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        let little = data[0] == 0xff;
        // A stray odd byte at the end is dropped, as the subtitle reader does.
        let (items, _) = data[2..].as_chunks::<2>();
        return String::from_utf16(
            &items
                .iter()
                .map(|x| {
                    if little {
                        u16::from_le_bytes(*x)
                    } else {
                        u16::from_be_bytes(*x)
                    }
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|_| bad());
    }
    // Older tools (Winamp, foobar2000's .m3u) write the ANSI code page.
    // A name that decodes wrongly fails `is_file` later.
    let s = String::from_utf8(data).unwrap_or_else(|e| ansi(e.as_bytes()));
    Ok(s.strip_prefix('\u{feff}').unwrap_or(&s).to_owned())
}
/// `entry` with its `%20`-style escapes undone, if that leaves valid text.
fn percent_decoded(entry: &str) -> Option<String> {
    let mut out = Vec::with_capacity(entry.len());
    let mut rest = entry.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        let hex = |b: u8| char::from(b).to_digit(16);
        rest = tail;
        out.push(match tail {
            [h, l, ..] if b == b'%' => match (hex(*h), hex(*l)) {
                (Some(h), Some(l)) => {
                    rest = &tail[2..];
                    (h * 16 + l) as u8
                }
                _ => b,
            },
            _ => b,
        });
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

/// A relative playlist entry from the list's own folder. `..` is resolved
/// here, so the queue holds the same path as when the file is opened itself.
fn beside(folder: &Path, entry: &Path) -> Option<PathBuf> {
    let mut path = folder.to_owned();
    for part in entry.components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                path.file_name()?;
                path.pop();
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

pub fn playlist(path: &Path, meta: &Metadata) -> io::Result<(Vec<PathBuf>, usize)> {
    const LIMIT: u64 = 1024 * 1024;
    if !meta.is_file() || meta.len() > LIMIT || !path_in_scope(path) {
        return Err(io::Error::other(
            "Playlist file is too large or unavailable.",
        ));
    }
    let mut data = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(io::Error::other("Playlist file is too large."));
    }
    let text = decode_list(data)?;
    // Old Mac tools end lines with CR alone.
    let text = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    };
    if text.contains('\0')
        || text
            .lines()
            .any(|l| l.trim_start().to_ascii_uppercase().starts_with("#EXT-X-"))
    {
        return Err(io::Error::other("This is not a local media playlist."));
    }
    let pls = extension(path, &["pls"]);
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut bad = 0;
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // `;` starts a comment only in PLS (INI); in M3U it can start a name.
        if l.starts_with('#') || (pls && l.starts_with(';')) {
            continue;
        }
        if pls {
            let Some((k, v)) = l.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            if let Some(n) = key.strip_prefix("file") {
                match n.parse() {
                    Ok(n) => lines.push((n, v.trim())),
                    Err(_) => bad += 1,
                }
            }
        } else {
            lines.push((lines.len(), l));
        }
        // As many as a queue holds, so a saved one always opens again.
        if lines.len() > QUEUE_ITEMS {
            return Err(io::Error::other("Playlist has more than 20,000 entries."));
        }
    }
    if pls {
        lines.sort_by_key(|(n, _)| *n);
    }
    let folder = path.parent().unwrap_or(path);
    let mut found = Vec::new();
    for (_, entry) in lines {
        let entry = entry
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(entry);
        // VLC writes file:// URLs, on Linux and Windows alike.
        let from_url = entry
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("file:"))
            .then(|| {
                url::Url::parse(entry)
                    .ok()
                    .filter(|u| u.host_str().is_none_or(str::is_empty))
                    .and_then(|u| u.to_file_path().ok())
            });
        // VLC percent-encodes names beside the list ("Ep%201.mkv"). A file
        // really named that way comes first.
        let decoded = (from_url.is_none()
            && entry.contains('%')
            && !entry.contains("://")
            && !folder.join(entry).is_file())
        .then(|| percent_decoded(entry))
        .flatten();
        let entry = decoded.as_deref().unwrap_or(entry);
        let file = match &from_url {
            Some(Some(p)) => p.as_path(),
            Some(None) => {
                bad += 1;
                continue;
            }
            None => Path::new(entry),
        };
        // A list made on Windows names `sub\a.mp3`; elsewhere a backslash
        // is part of a name, so it is a fallback only.
        let swapped;
        let file = if cfg!(not(windows))
            && from_url.is_none()
            && entry.contains('\\')
            && !file.is_absolute()
            && !folder.join(file).is_file()
        {
            swapped = entry.replace('\\', "/");
            Path::new(&swapped)
        } else {
            file
        };
        let p = if file.is_absolute() {
            file.to_owned()
        } else if from_url.is_none()
            && !entry.is_empty()
            && !entry.contains("://")
            // `C:name` is drive-relative on Windows; elsewhere a colon is
            // just part of a name ("Ep 1: Pilot.mkv").
            && (cfg!(not(windows)) || !entry.contains(':'))
            && let Some(p) = beside(folder, file)
        {
            p
        } else {
            bad += 1;
            continue;
        };
        // Imported records may reference only recognized local media and never
        // auto-open another list. Explicit selection is required for unknown suffixes.
        if !file_name_is_media(&p) || !path_in_scope(&p) || !p.is_file() {
            bad += 1;
        } else {
            found.push(p);
        }
    }
    Ok((found, bad))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_to_end_follows_the_speed() {
        assert_eq!(time_to_end(60., 360., 1.), Some(300.));
        assert_eq!(time_to_end(60., 360., 2.), Some(150.));
        assert_eq!(time_to_end(400., 360., 1.), Some(0.));
        assert_eq!(time_to_end(0., 0., 1.), None);
        assert_eq!(time_to_end(0., 360., 0.), None);
        assert_eq!(time_to_end(0., f64::INFINITY, 1.), None);
    }
    #[test]
    fn zero_padding_does_not_split_a_season() {
        let mut names = ["S1E10", "S01E02", "S1E03", "S01E01", "1x3", "01x2", "1x1"];
        names.sort_by(|a, b| natural_name_cmp(a, b));
        assert_eq!(
            names,
            ["1x1", "01x2", "1x3", "S01E01", "S01E02", "S1E03", "S1E10"]
        );
        assert!(natural_cmp("a1", "a01").is_lt());
    }
    #[test]
    fn the_first_film_comes_before_its_sequels() {
        let mut names = [
            "Toy Story 3.mkv",
            "Ep 1.5.mkv",
            "Toy Story.mkv",
            "ep10.mkv",
            "Toy Story 2.mkv",
            "Ep 1.mkv",
            "ep2.mkv",
        ];
        names.sort_by(|a, b| natural_name_cmp(a, b));
        assert_eq!(
            names,
            [
                "Ep 1.mkv",
                "Ep 1.5.mkv",
                "ep2.mkv",
                "ep10.mkv",
                "Toy Story.mkv",
                "Toy Story 2.mkv",
                "Toy Story 3.mkv",
            ]
        );
    }
    #[test]
    fn only_later_files_of_the_same_kind_follow() {
        let all = ["E1.mkv", "E2.mkv", "E3.mp4", "theme.mp3", "cover.jpg"];
        let list = || all.map(|n| Path::new("/tv").join(n)).to_vec();
        let after = |n: &str| following(list(), &Path::new("/tv").join(n));
        assert_eq!(after("E1.mkv"), list()[1..3]);
        assert!(after("E3.mp4").is_empty());
        assert!(after("gone.mkv").is_empty());
        assert_eq!(after("e2.MKV"), list()[2..3]);
    }
    #[test]
    fn typed_times_parse_like_the_windows_field() {
        assert_eq!(parse_time("1:02:03"), Some(3723.));
        assert_eq!(parse_time(" 12:30 "), Some(750.));
        assert_eq!(parse_time("90"), Some(90.));
        assert_eq!(parse_time("0:05,25"), Some(5.25));
        assert_eq!(parse_time("00:00:05,250"), Some(5.25));
        for bad in ["", "1:60", "-5", "1:2:3:4", "a", "1.5:00", "1,5:00"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }
    #[test]
    fn stream_addresses_need_explicit_http_and_never_format_credentials_or_tokens() {
        let stream =
            StreamUrl::parse("  https://example.invalid/movie.mp4?token=secret  ").unwrap();
        assert!(stream.as_str().starts_with("https://example.invalid/"));
        assert!(!format!("{stream:?}").contains("secret"));
        for invalid in [
            "http:local",
            "https:///missing-host",
            "file:///C:/movie.mp4",
            "ftp://example.invalid/movie.mp4",
            "https://user:password@example.invalid/audio",
            "https://@example.invalid/audio",
            "https://example.invalid/audio#fragment",
            "http://127.0.0.1:080/one.m3u8?test=1",
            "https://example.invalid/one.mpd",
            "https://example.invalid/n\n.mp4",
            "https://example.invalid/a path",
        ] {
            assert!(StreamUrl::parse(invalid).is_err(), "{invalid}");
        }
        assert!(StreamUrl::parse("http://[::1]:1234/live.ts").is_ok());
    }
    #[test]
    #[cfg(windows)]
    fn saved_queue_keeps_order_and_never_follows_nested_entries() {
        let dir = std::env::temp_dir().join(format!("fio-saved-queue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("Z-last.mp4"), dir.join("A-first.wav"));
        std::fs::write(&a, b"test fixture").unwrap();
        std::fs::write(&b, b"test fixture").unwrap();
        let list = dir.join("test.fioqueue");
        let items = [
            a.clone(),
            dir.join("missing.mp4"),
            PathBuf::from(r"\\invalid.invalid\never\open.mp4"),
            PathBuf::from("relative.mp4"),
            list.clone(),
            b.clone(),
        ];
        std::fs::write(&list, serde_json::to_vec(&items).unwrap()).unwrap();
        assert_eq!(saved_queue(&list, &|| false).unwrap(), (vec![a, b], 4));
        assert_eq!(
            saved_queue(&list, &|| true).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        std::fs::write(&list, b"{\"name\": \"not a path list\"}").unwrap();
        assert!(saved_queue(&list, &|| false).is_err());
        std::fs::write(&list, Vec::new()).unwrap();
        File::options()
            .write(true)
            .open(&list)
            .unwrap()
            .set_len(4 * 1024 * 1024 + 1)
            .unwrap();
        assert!(saved_queue(&list, &|| false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    #[cfg(windows)]
    fn names_and_protocol_scope() {
        assert!(path_in_scope(Path::new(r"C:\media\film.mov")));
        assert!(path_in_scope(Path::new(r"\\?\C:\media\film.mov")));
        for s in [
            r"\\host\shared\film.mov",
            r"\\?\UNC\host\shared\film.mov",
            r"\\.\C:\media\film.mov",
            r"C:\media\film.mov:other",
            r"file:foo.mp4",
            "https://example.invalid/movie.mp4",
            "D:relative.mov",
        ] {
            assert!(!path_in_scope(Path::new(s)), "{s}");
        }
        assert!(extension(Path::new("portrait.WebP"), PICTURES));
        assert!(extension(Path::new("voice.WV"), AUDIO));
        assert!(!file_name_is_media(Path::new("show.m3u8")));
    }
    #[test]
    fn signature_does_not_guess() {
        assert!(signature(b"\x1a\x45\xdf\xa3"));
        assert!(signature(b"\x00\x00\x00\x20ftypisom\x00\x00\x00\x00"));
        assert!(signature(b"RIFF\x01\x00\x00\x00WEBPVP8 "));
        for b in [
            &b"test"[..],
            b"#EXTM3U",
            b"file://outside",
            b"RIFF\xff\x00\x00\x00fakefake",
            b"MZ",
        ] {
            assert!(!signature(b));
        }
    }
    #[test]
    fn playlists_decode_boms_and_reject_invalid_units() {
        assert_eq!(decode_list(vec![0xff, 0xfe, 0x17, 0x01]).unwrap(), "ė");
        assert_eq!(decode_list(vec![0xfe, 0xff, 0x01, 0x17]).unwrap(), "ė");
        assert_eq!(decode_list(vec![0xef, 0xbb, 0xbf, b'a']).unwrap(), "a");
        // A stray trailing byte is dropped; an unpaired surrogate is not text.
        assert_eq!(
            decode_list(vec![0xff, 0xfe, 0x61, 0x00, b'\n']).unwrap(),
            "a"
        );
        assert!(decode_list(vec![0xff, 0xfe, 0x00, 0xd8]).is_err());
    }
    #[test]
    fn playlist_export_warns_before_losing_explicit_media() {
        let dir = std::env::temp_dir().join(format!("fio-extension-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let files = [dir.join("a.mp4"), dir.join("b"), dir.join("c.unknown")];
        for path in &files {
            std::fs::write(path, b"\x00\x00\x00\x20ftypisom\x00\x00\x00\x00").unwrap();
            assert!(explicit_file(path));
        }
        assert!(encode_playlist(&files[..1]).is_ok());
        for path in &files[1..] {
            let err = encode_playlist(&[files[0].clone(), path.clone()]).unwrap_err();
            assert!(err.to_string().contains(".fioqueue"));
        }
        let saved = dir.join("saved.fioqueue");
        std::fs::write(&saved, encode_queue(&files).unwrap()).unwrap();
        assert_eq!(saved_queue(&saved, &|| false).unwrap(), (files.to_vec(), 0));
        std::fs::remove_file(saved).unwrap();
        for path in files {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn playlist_order_and_scope() {
        let root = std::env::temp_dir().join(format!("fio-playlist-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let a = root.join("a.flac");
        let b = root.join("b.mkv");
        for p in [&a, &b] {
            std::fs::write(p, b"fixture").unwrap();
        }
        let p = root.join("playlist.PLS");
        std::fs::write(&p, b"[playlist]\nFile2=b.mkv\nFile1=a.flac\nFile3=https://example.invalid/film.mp4\nFile4=..\\out.mp4\nFile5=other.m3u\nFile6=C:drive-relative.mp4").unwrap();
        assert_eq!(
            playlist(&p, &p.metadata().unwrap()).unwrap(),
            (vec![a.clone(), b.clone()], 4)
        );
        let m3u = root.join("local.m3u");
        std::fs::write(
            &m3u,
            b"#EXTM3U\n#EXTINF:20,one\n\"b.mkv\"\na.flac\nmissing.mkv\n",
        )
        .unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
            (vec![b.clone(), a.clone()], 1)
        );
        // VLC's file:// entries, and an ANSI (Windows-1252) list.
        let url = url::Url::from_file_path(&a).unwrap();
        std::fs::write(&m3u, format!("#EXTM3U\n{url}\nfile://server/share/x.mkv\n")).unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
            (vec![a.clone()], 1)
        );
        let accented = root.join("café.flac");
        std::fs::write(&accented, b"fixture").unwrap();
        // A multi-byte character across the fifth byte must not panic.
        std::fs::write(&m3u, "ééé.mkv\n日本語.mkv\nb.mkv\n").unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
            (vec![b.clone()], 2)
        );
        // Escaped names, as VLC writes them, unless the file has that name.
        let spaced = root.join("Ep 1é.mkv");
        std::fs::write(&spaced, b"fixture").unwrap();
        std::fs::write(&m3u, "Ep%201%C3%A9.mkv\n100%.mkv\n%2Fetc%2Fx.mkv\n").unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
            (vec![spaced.clone()], 2)
        );
        let literal = root.join("Ep%201%C3%A9.mkv");
        std::fs::write(&literal, b"fixture").unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap().0,
            [literal.as_path()]
        );
        std::fs::remove_file(literal).unwrap();
        std::fs::remove_file(spaced).unwrap();
        // A list in its own folder points at files next to that folder.
        let lists = root.join("lists");
        std::fs::create_dir_all(&lists).unwrap();
        let mix = lists.join("mix.m3u");
        std::fs::write(&mix, "../b.mkv\n./../lists/../a.flac\n").unwrap();
        assert_eq!(
            playlist(&mix, &mix.metadata().unwrap()).unwrap(),
            (vec![b.clone(), a.clone()], 0)
        );
        std::fs::remove_dir_all(lists).unwrap();
        // CR-only line ends; a name starting with `;` in M3U.
        std::fs::write(&m3u, b"#EXTM3U\rb.mkv\r;x.mkv\ra.flac\r").unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
            (vec![b.clone(), a.clone()], 1)
        );
        // A PLS key that isn't FileN with a number is reported, not dropped.
        std::fs::write(
            &p,
            b"[playlist]\nFile1=b.mkv\nFile99999999999999999999999=a.flac\n",
        )
        .unwrap();
        assert_eq!(
            playlist(&p, &p.metadata().unwrap()).unwrap(),
            (vec![b.clone()], 1)
        );
        // A list written on Windows with a backslash subfolder.
        #[cfg(not(windows))]
        {
            let sub = root.join("sub");
            std::fs::create_dir_all(&sub).unwrap();
            let c = sub.join("c.mkv");
            std::fs::write(&c, b"fixture").unwrap();
            std::fs::write(&m3u, b"sub\\c.mkv\n..\\b.mkv\n").unwrap();
            assert_eq!(
                playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
                (vec![c.clone()], 1)
            );
            std::fs::remove_file(&c).unwrap();
            std::fs::remove_dir(&sub).unwrap();
        }
        std::fs::write(&m3u, b"caf\xe9.flac\nb.mkv\n").unwrap();
        assert_eq!(
            playlist(&m3u, &m3u.metadata().unwrap()).unwrap(),
            (vec![accented.clone(), b.clone()], 0)
        );
        std::fs::remove_file(&accented).unwrap();
        std::fs::write(&m3u, b"#EXTM3U\n#EXT-X-VERSION:3\na.flac\n").unwrap();
        assert!(playlist(&m3u, &m3u.metadata().unwrap()).is_err());
        for p in [a, b, p, m3u] {
            std::fs::remove_file(p).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}

#[cfg(test)]
#[test]
fn professional_media_names_and_distinct_image_signatures() {
    for file in ["A.qoi", "B.exr", "C.dpx", "D.jp2", "E.j2k"] {
        assert!(is_picture(Path::new(file)));
    }
    assert!(extension(Path::new("sample.obu"), VIDEO));
    assert!(signature(b"\x00\x00\x00\x0cJXL \r\n\x87\noriginal"));
    assert!(signature(b"qoif\0\0\0\x10\0\0\0\x10\x03\x00"));
    for candidate in [
        b"JXL".as_slice(),
        b"\xff\x0a",
        b"qoif",
        b"qoif\0\0\0\0\0\0\0\x10\x03\x00",
    ] {
        assert!(!signature(candidate));
    }
}

#[cfg(test)]
mod file_failure_tests {
    use super::file_failure_hint;
    #[test]
    fn playback_hints_distinguish_known_errors_without_polish_guesses() {
        assert!(file_failure_hint(-17).contains("downloaded completely"));
        assert!(file_failure_hint(-16).contains("No playable tracks"));
        assert!(file_failure_hint(-14).contains("Check the device"));
        assert!(file_failure_hint(-18).contains("another format"));
        assert!(!file_failure_hint(-13).contains("codec"));
    }
}
