//! Bounded, audio-only sampling for suggestions the viewer asked for.
//! The Windows runtime writes into a new local kernel pipe, never a file or
//! audio device. The caller owns episode discovery, consent, and scheduling.
//! This module neither opens playback nor decides that a repeat is an intro.

use crate::{
    intro_match::{Config, Episode, MIN_RUNTIME_MS},
    mpv::{Api, EndFile, Player},
};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    ffi::{CString, c_void},
    fs::{self, File},
    io::Read,
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};

pub(crate) const SAMPLE_RATE: usize = 8_000;
pub(crate) const MAX_DECODE_MS: u64 = 240_000;
const MAX_MEDIA_MS: u64 = 24 * 60 * 60 * 1_000;
const HEADER_SIZE: usize = 68;
const MAX_PCM_BYTES: usize = MAX_DECODE_MS as usize * (SAMPLE_RATE / 1_000) * 2;
const ALLOW_SAMPLE_DRIFT: usize = SAMPLE_RATE / 20; // 50 ms across resamplers.
const DEADLINE: Duration = Duration::from_secs(25);
const PIPE_BUFFER: usize = 16 * 1024;

#[derive(Default)]
struct CaptureState {
    stop: AtomicBool,
    finished: AtomicBool,
    enough: AtomicBool,
    byte_limit: AtomicUsize,
}

#[derive(Debug)]
pub(crate) struct DecodedEpisode {
    pub duration_ms: u64,
    pub pcm: Vec<i16>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IntroPcmError {
    Cancelled,
    Timeout,
    UnsupportedLocalFile,
    MissingDuration,
    TooShort,
    NoAudio,
    InvalidAudio,
    DecoderUnavailable,
}

impl std::fmt::Display for IntroPcmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "Intro analysis was cancelled.",
            Self::Timeout => "The audio sample did not finish in time.",
            Self::UnsupportedLocalFile => {
                "Choose an ordinary local MKV, MP4, MOV, AVI, TS, or WAV file."
            }
            Self::MissingDuration => "The episode length is unavailable.",
            Self::TooShort => "This episode is too short for intro analysis.",
            Self::NoAudio => "No usable audio track was found.",
            Self::InvalidAudio => "The audio sample was incomplete or used an unexpected format.",
            Self::DecoderUnavailable => "The private audio decoder is unavailable.",
        })
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        mode: u32,
        kind: u32,
        instances: u32,
        output_buf: u32,
        input_buf: u32,
        default_timeout: u32,
        security: *const c_void,
    ) -> HANDLE;
    fn ConnectNamedPipe(pipe: HANDLE, overlapped: *mut c_void) -> i32;
    fn PeekNamedPipe(
        pipe: HANDLE,
        buffer: *mut c_void,
        size: u32,
        read: *mut u32,
        bytes: *mut u32,
        remaining: *mut u32,
    ) -> i32;
    fn ReadFile(
        file: HANDLE,
        buffer: *mut c_void,
        count: u32,
        read: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn GetNamedPipeClientProcessId(pipe: HANDLE, pid: *mut u32) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}

// The handle is owned by exactly one value, sent to the reader thread before
// it is used there, never borrowed across threads, and closed exactly once.
struct Pipe(usize);
impl Pipe {
    fn raw(&self) -> HANDLE {
        self.0 as HANDLE
    }

    fn create() -> Result<(Self, String), IntroPcmError> {
        let mut random = [0u8; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| IntroPcmError::DecoderUnavailable)?;
        let name = format!(r"\\.\pipe\Fio.Intro.{:032x}", u128::from_le_bytes(random));
        let name_wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE.
        // One read-only, non-inheritable server, random unadvertised name,
        // PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS; no persisted bytes.
        let raw = unsafe {
            CreateNamedPipeW(
                name_wide.as_ptr(),
                1 | 0x0008_0000,
                1 | 8,
                1,
                0,
                PIPE_BUFFER as u32,
                0,
                std::ptr::null(),
            )
        };
        if raw.is_null() || raw == (-1isize as HANDLE) {
            return Err(IntroPcmError::DecoderUnavailable);
        }
        let pipe = Self(raw as usize);
        let connected = unsafe { ConnectNamedPipe(raw, std::ptr::null_mut()) };
        // ERROR_PIPE_CONNECTED / ERROR_PIPE_LISTENING.
        if connected == 0 && !matches!(unsafe { GetLastError() }, 535 | 536) {
            return Err(IntroPcmError::DecoderUnavailable);
        }
        Ok((pipe, name))
    }

    fn drain(
        &self,
        cancel: &AtomicBool,
        state: &CaptureState,
        until: Instant,
    ) -> Result<Vec<u8>, IntroPcmError> {
        let mut pcm = Vec::new();
        let mut checked_peer = false;
        let mut buf = [0u8; PIPE_BUFFER];
        loop {
            if cancel.load(Ordering::Relaxed) || state.stop.load(Ordering::Acquire) {
                return Err(IntroPcmError::Cancelled);
            }
            if Instant::now() >= until {
                return Err(IntroPcmError::Timeout);
            }
            let limit = state.byte_limit.load(Ordering::Acquire);
            if limit > 0 && pcm.len() >= limit {
                pcm.truncate(limit);
                state.enough.store(true, Ordering::Release);
                return Ok(pcm);
            }
            // Grow once to the known bound instead of doubling up to it.
            if limit > pcm.capacity() {
                pcm.reserve_exact(limit - pcm.len());
            }
            let mut available = 0;
            let ready = unsafe {
                PeekNamedPipe(
                    self.raw(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ready == 0 {
                let error = unsafe { GetLastError() };
                if matches!(error, 109 | 232 | 233) && !pcm.is_empty() {
                    return Ok(pcm);
                }
                if !matches!(error, 109 | 230 | 232 | 233 | 536) {
                    return Err(IntroPcmError::InvalidAudio);
                }
                if state.finished.load(Ordering::Acquire) {
                    return if pcm.is_empty() {
                        Err(IntroPcmError::NoAudio)
                    } else {
                        Ok(pcm)
                    };
                }
            } else if available > 0 {
                if !checked_peer {
                    let mut pid = 0;
                    let known = unsafe { GetNamedPipeClientProcessId(self.raw(), &mut pid) };
                    if known == 0 || pid != std::process::id() {
                        return Err(IntroPcmError::InvalidAudio);
                    }
                    checked_peer = true;
                }
                let mut read = 0;
                let remaining = if limit == 0 {
                    HEADER_SIZE + MAX_PCM_BYTES - pcm.len()
                } else {
                    limit - pcm.len()
                };
                if remaining == 0 {
                    return Err(IntroPcmError::InvalidAudio);
                }
                let count = available.min(buf.len() as u32).min(remaining as u32);
                let got = unsafe {
                    ReadFile(
                        self.raw(),
                        buf.as_mut_ptr().cast(),
                        count,
                        &mut read,
                        std::ptr::null_mut(),
                    )
                };
                if got == 0 || read > count {
                    return Err(IntroPcmError::InvalidAudio);
                }
                if pcm.len() + read as usize > HEADER_SIZE + MAX_PCM_BYTES + ALLOW_SAMPLE_DRIFT * 2
                {
                    return Err(IntroPcmError::InvalidAudio);
                }
                pcm.extend_from_slice(&buf[..read as usize]);
                continue;
            }
            // Only the decoder holds the write end. Stop normally closes it;
            // the flag also ends cases where an output was never opened.
            if state.finished.load(Ordering::Acquire) {
                return if pcm.is_empty() {
                    Err(IntroPcmError::NoAudio)
                } else {
                    Ok(pcm)
                };
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.raw());
        }
    }
}

fn media_format_bytes(header: &[u8]) -> Option<&'static str> {
    if header.starts_with(b"\x1a\x45\xdf\xa3") {
        Some("matroska")
    } else if header
        .get(4..8)
        .is_some_and(|b| matches!(b, b"ftyp" | b"moov" | b"wide"))
    {
        Some("mov")
    } else if header.starts_with(b"RIFF") && header.get(8..12) == Some(b"AVI ") {
        Some("avi")
    } else if (header.starts_with(b"RIFF") || header.starts_with(b"RF64"))
        && header.get(8..12) == Some(b"WAVE")
    {
        Some("wav")
    } else if [(0, 188), (4, 192)]
        .into_iter()
        .any(|(start, stride)| (0..3).all(|i| header.get(start + i * stride) == Some(&0x47)))
    {
        Some("mpegts")
    } else {
        None
    }
}

fn local_format(path: &Path, allow_mapped: bool) -> Result<&'static str, IntroPcmError> {
    let bad = IntroPcmError::UnsupportedLocalFile;
    if !crate::media::path_in_scope(path) {
        return Err(bad);
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(bad);
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return Err(bad),
    };
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // Allow mapped drives only on an explicit scan.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !(matches!(kind, 2 | 3) || allow_mapped && kind == 4) {
        return Err(bad);
    }
    let mut checked = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => checked.push(part.as_os_str()),
            Component::Normal(name) => {
                checked.push(name);
                // Reject symbolic links, junctions, and other reparse points
                // before following any of them. No recursive directory scan.
                if fs::symlink_metadata(&checked)
                    .map_err(|_| bad)?
                    .file_attributes()
                    & crate::episode_folder::SKIP_ATTRS
                    != 0
                {
                    return Err(bad);
                }
            }
            _ => return Err(bad),
        }
    }
    if !fs::symlink_metadata(path).map_err(|_| bad)?.is_file() {
        return Err(bad);
    }
    // A known signature with an explicit demuxer prevents disguised
    // playlists, shortcuts, scripts, device streams, and demuxer guessing.
    let mut front = Vec::with_capacity(600);
    File::open(path)
        .map_err(|_| bad)?
        .take(600)
        .read_to_end(&mut front)
        .map_err(|_| bad)?;
    media_format_bytes(&front).ok_or(bad)
}

fn limit_for_duration(duration_ms: u64) -> Result<u64, IntroPcmError> {
    if duration_ms == 0 || duration_ms > MAX_MEDIA_MS {
        return Err(IntroPcmError::MissingDuration);
    }
    if duration_ms < MIN_RUNTIME_MS {
        return Err(IntroPcmError::TooShort);
    }
    let ms = Episode::leading_limit_ms(duration_ms, &Config::default()).min(MAX_DECODE_MS);
    Ok(ms)
}

fn open_decoder(api: Arc<Api>, pipe: &str, format: &str) -> Result<Player, IntroPcmError> {
    let raw = unsafe { (api.mpv_create)() };
    if raw.is_null() {
        return Err(IntroPcmError::DecoderUnavailable);
    }
    let player = Player { api, raw };
    let lavf_opts = if format == "mov" {
        "protocol_whitelist=file,enable_drefs=0,use_absolute_path=0"
    } else {
        "protocol_whitelist=file"
    };
    for (key, value) in [
        ("config", "no"),
        ("load-scripts", "no"),
        ("terminal", "no"),
        ("force-window", "no"),
        ("vo", "null"),
        ("video", "no"),
        ("sub", "no"),
        ("hwdec", "no"),
        ("idle", "yes"),
        ("pause", "yes"),
        ("keep-open", "yes"),
        ("keep-open-pause", "yes"),
        ("resume-playback", "no"),
        ("save-position-on-quit", "no"),
        ("ao", "pcm"),
        ("ao-pcm-file", pipe),
        ("ao-pcm-waveheader", "yes"),
        ("ao-pcm-append", "no"),
        ("audio-samplerate", "8000"),
        ("audio-channels", "mono"),
        ("audio-format", "s16"),
        ("ad-lavc-threads", "1"),
        ("audio-normalize-downmix", "yes"),
        ("audio-file-auto", "no"),
        ("cover-art-auto", "no"),
        ("autoload-files", "no"),
        ("access-references", "no"),
        ("load-unsafe-playlists", "no"),
        ("ordered-chapters", "no"),
        ("demuxer", "lavf"),
        ("demuxer-lavf-format", format),
        ("demuxer-lavf-o", lavf_opts),
        ("demuxer-max-bytes", "8MiB"),
        ("demuxer-max-back-bytes", "2MiB"),
        ("end", "240.000"),
        // Align the audio sample clock to t=0 (including leading audio delay).
        ("af", "lavfi=[aresample=8000:async=1:first_pts=0]"),
    ] {
        let key = CString::new(key).map_err(|_| IntroPcmError::DecoderUnavailable)?;
        let value = CString::new(value).map_err(|_| IntroPcmError::DecoderUnavailable)?;
        let code = unsafe { (player.api.mpv_set_option_string)(raw, key.as_ptr(), value.as_ptr()) };
        if code < 0 {
            return Err(IntroPcmError::DecoderUnavailable);
        }
    }
    if unsafe { (player.api.mpv_initialize)(raw) } < 0 {
        return Err(IntroPcmError::DecoderUnavailable);
    }
    Ok(player)
}

fn run_decode(
    player: &Player,
    path: &str,
    cancel: &AtomicBool,
    state: &CaptureState,
    until: Instant,
    with_limit: impl FnOnce(u64) -> Result<u64, IntroPcmError>,
) -> Result<(u64, u64), IntroPcmError> {
    player
        .command(&["loadfile", path, "replace", "-1", "pause=yes"])
        .map_err(|_| IntroPcmError::UnsupportedLocalFile)?;
    let mut select_limit = Some(with_limit);
    let mut timing = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(IntroPcmError::Cancelled);
        }
        if Instant::now() >= until {
            return Err(IntroPcmError::Timeout);
        }
        if let Some(result) = timing
            && (state.enough.load(Ordering::Acquire) || player.flag("eof-reached"))
        {
            // The untimed PCM AO can finish the clipped interval before
            // FILE_LOADED is consumed. Holding EOF preserves properties and
            // stopping here closes and flushes the runtime's pipe writer.
            player
                .command(&["stop"])
                .map_err(|_| IntroPcmError::InvalidAudio)?;
            return Ok(result);
        }
        let event = unsafe { (player.api.mpv_wait_event)(player.raw, 0.01).as_ref() };
        let Some(event) = event else {
            return Err(IntroPcmError::DecoderUnavailable);
        };
        match event.id {
            8 => {
                // MPV_EVENT_FILE_LOADED; still paused.
                let full_ms = player
                    .number("duration")
                    .filter(|d| d.is_finite() && *d > 0.0 && d * 1_000.0 <= MAX_MEDIA_MS as f64)
                    .map(|d| (d * 1_000.0).round() as u64)
                    .ok_or(IntroPcmError::MissingDuration)?;
                let limit = select_limit.take().ok_or(IntroPcmError::InvalidAudio)?(full_ms)?;
                if limit == 0 || limit > MAX_DECODE_MS || limit >= full_ms {
                    return Err(IntroPcmError::InvalidAudio);
                }
                let target_bytes = HEADER_SIZE + limit as usize * (SAMPLE_RATE / 1_000) * 2;
                state.byte_limit.store(target_bytes, Ordering::Release);
                let end = format!("{}.{:03}", limit / 1_000, limit % 1_000);
                player
                    .set("options/end", &end)
                    .map_err(|_| IntroPcmError::DecoderUnavailable)?;
                player
                    .set("pause", "no")
                    .map_err(|_| IntroPcmError::DecoderUnavailable)?;
                timing = Some((full_ms, limit));
            }
            7 => {
                // MPV_EVENT_END_FILE.
                let file = unsafe { event.data.cast::<EndFile>().as_ref() };
                if state.enough.load(Ordering::Acquire) {
                    return timing.ok_or(IntroPcmError::NoAudio);
                }
                if file.is_none_or(|e| e.reason != 0 || e.error != 0) {
                    return Err(IntroPcmError::NoAudio);
                }
                return timing.ok_or(IntroPcmError::NoAudio);
            }
            1 => return Err(IntroPcmError::DecoderUnavailable), // SHUTDOWN.
            _ => {}
        }
    }
}

fn parse_pcm(bytes: &[u8], limit: u64) -> Result<Vec<i16>, IntroPcmError> {
    let h = bytes.get(..HEADER_SIZE).ok_or(IntroPcmError::NoAudio)?;
    // Exact RIFF/WAVEFORMATEXTENSIBLE produced by the pinned AO. Header length
    // fields are placeholders for a pipe; the data is independently capped.
    if &h[..4] != b"RIFF"
        || &h[8..16] != b"WAVEfmt "
        || h[16..20] != 40u32.to_le_bytes()
        || h[20..22] != 0xfffeu16.to_le_bytes()
        || h[22..24] != 1u16.to_le_bytes()
        || h[24..28] != 8_000u32.to_le_bytes()
        || h[28..32] != 16_000u32.to_le_bytes()
        || h[32..34] != 2u16.to_le_bytes()
        || h[34..36] != 16u16.to_le_bytes()
        || h[36..38] != 22u16.to_le_bytes()
        || h[38..40] != 16u16.to_le_bytes()
        || h[44..60] != [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
        || &h[60..64] != b"data"
    {
        return Err(IntroPcmError::InvalidAudio);
    }
    let count = bytes.len() - HEADER_SIZE;
    if count == 0 {
        return Err(IntroPcmError::NoAudio);
    }
    let target = limit as usize * (SAMPLE_RATE / 1_000);
    if !count.is_multiple_of(2) || (count / 2).abs_diff(target) > ALLOW_SAMPLE_DRIFT {
        return Err(IntroPcmError::InvalidAudio);
    }
    Ok(bytes[HEADER_SIZE..]
        .as_chunks::<2>()
        .0
        .iter()
        .take(target)
        .map(|&s| i16::from_le_bytes(s))
        .collect())
}

/// Run on a single background worker, one episode at a time. Paths are never
/// logged or persisted. Cancellation is cooperative, with a decoder deadline;
/// it cannot interrupt an OS-level local filesystem stall.
pub(crate) fn decode_episode_pcm(
    api: Arc<Api>,
    path: &Path,
    cancel: &AtomicBool,
    batch_deadline: Instant,
    allow_mapped: bool,
) -> Result<DecodedEpisode, IntroPcmError> {
    decode(
        api,
        path,
        cancel,
        batch_deadline,
        allow_mapped,
        limit_for_duration,
    )
}

fn decode(
    api: Arc<Api>,
    path: &Path,
    cancel: &AtomicBool,
    batch_deadline: Instant,
    allow_mapped: bool,
    with_limit: impl FnOnce(u64) -> Result<u64, IntroPcmError>,
) -> Result<DecodedEpisode, IntroPcmError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(IntroPcmError::Cancelled);
    }
    let now = Instant::now();
    let until = batch_deadline.min(now + DEADLINE);
    if now >= until {
        return Err(IntroPcmError::Timeout);
    }
    let format = local_format(path, allow_mapped)?;
    let path = path.to_str().ok_or(IntroPcmError::UnsupportedLocalFile)?;
    let (pipe, name) = Pipe::create()?;
    let player = open_decoder(api, &name, format)?;
    let state = CaptureState::default();
    thread::scope(|scope| {
        let capture = &state;
        let read = scope.spawn(move || {
            // Closing the server unblocks a pending synchronous PCM write.
            pipe.drain(cancel, capture, until)
        });
        let output = run_decode(&player, path, cancel, &state, until, with_limit);
        if output.is_err() {
            state.stop.store(true, Ordering::Release);
        }
        drop(player);
        state.finished.store(true, Ordering::Release);
        let bytes = read.join().map_err(|_| IntroPcmError::InvalidAudio)?;
        let (duration_ms, limit) = output?;
        let pcm = parse_pcm(&bytes?, limit)?;
        Ok(DecodedEpisode { duration_ms, pcm })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intro_scope_uses_cap_and_keeps_clear_of_late_credits() {
        assert_eq!(limit_for_duration(0), Err(IntroPcmError::MissingDuration));
        assert_eq!(limit_for_duration(77_999), Err(IntroPcmError::TooShort));
        assert_eq!(limit_for_duration(78_000), Err(IntroPcmError::TooShort));
        assert_eq!(limit_for_duration(89_999), Err(IntroPcmError::TooShort));
        assert_eq!(limit_for_duration(90_000), Ok(30_000));
        assert_eq!(limit_for_duration(120_000), Ok(48_000));
        assert_eq!(limit_for_duration(3_600_000), Ok(240_000));
        assert_eq!(
            limit_for_duration(MAX_MEDIA_MS + 1),
            Err(IntroPcmError::MissingDuration)
        );
    }

    #[test]
    fn intro_scope_rejects_disguised_playlists_and_nonmedia() {
        assert_eq!(
            media_format_bytes(b"#EXTM3U\nhttps://example.invalid/"),
            None
        );
        assert_eq!(media_format_bytes(b"EDL"), None);
        assert_eq!(media_format_bytes(b"\x1a\x45\xdf\xa3"), Some("matroska"));
        assert_eq!(media_format_bytes(b"\x00\x00\x00\x20ftypisom"), Some("mov"));
        assert_eq!(media_format_bytes(b"RIFFrandWAVE"), Some("wav"));
        assert_eq!(media_format_bytes(b"RIFFrandWEBP"), None);
        assert_eq!(
            local_format(Path::new(r"\\not-local\m\movie.mkv"), true),
            Err(IntroPcmError::UnsupportedLocalFile)
        );
    }

    #[test]
    fn intro_pcm_rejects_wrong_negotiated_format_and_partial_audio() {
        let mut wav = b"RIFF\x3c\xf0\xff\x7fWAVEfmt \x28\x00\x00\x00\xfe\xff\x01\x00\x40\x1f\x00\x00\x80\x3e\x00\x00\x02\x00\x10\x00\x16\x00\x10\x00\x04\x00\x00\x00\x01\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71data\x00\xf0\xff\x7f".to_vec();
        assert_eq!(wav.len(), HEADER_SIZE);
        assert_eq!(parse_pcm(&wav, 1000), Err(IntroPcmError::NoAudio));
        wav.extend(std::iter::repeat_n(0, 16_000));
        wav[HEADER_SIZE..HEADER_SIZE + 2].copy_from_slice(&(-5000_i16).to_le_bytes());
        let pcm = parse_pcm(&wav, 1000).unwrap();
        assert_eq!(pcm.len(), SAMPLE_RATE);
        assert_eq!(pcm[0], -5000);
        wav[22] = 2;
        assert_eq!(parse_pcm(&wav, 1000), Err(IntroPcmError::InvalidAudio));
        wav[22] = 1;
        wav.pop();
        assert_eq!(parse_pcm(&wav, 1000), Err(IntroPcmError::InvalidAudio));
    }

    #[test]
    #[ignore = "uses only a synthetic WAV and requires the matching app-local DLL beside the test executable"]
    fn exact_windows_intro_decoder_reads_pipe_and_keeps_time_zero() {
        use std::io::Write;
        let api = Api::load().unwrap();
        let mut token = [0u8; 16];
        SystemRandom::new().fill(&mut token).unwrap();
        let path = std::env::temp_dir().join(format!(
            "fio-intro-synthetic-{:032x}.wav",
            u128::from_le_bytes(token)
        ));
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let cleanup = Remove(path.clone());
        let mut wav = File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let sr = 48_000_u32;
        let data_len = sr * 12 * 4;
        let mut header = b"RIFF".to_vec();
        header.extend((36 + data_len).to_le_bytes());
        header.extend(b"WAVEfmt \x10\x00\x00\x00\x01\x00\x02\x00");
        header.extend(sr.to_le_bytes());
        header.extend((sr * 4).to_le_bytes());
        header.extend(b"\x04\x00\x10\x00data");
        header.extend(data_len.to_le_bytes());
        wav.write_all(&header).unwrap();
        for second in 0..12 {
            let mut samples = Vec::new();
            for i in 0..sr {
                let v = if second < 3 {
                    0
                } else {
                    (22_000.0
                        * (std::f64::consts::TAU * 226.0 * f64::from(i) / f64::from(sr)).sin())
                        as i16
                };
                samples.extend(v.to_le_bytes());
                samples.extend(v.to_le_bytes());
            }
            wav.write_all(&samples).unwrap();
        }
        drop(wav);
        let cancel = AtomicBool::new(true);
        assert_eq!(
            decode_episode_pcm(
                api.clone(),
                &path,
                &cancel,
                Instant::now() + DEADLINE,
                false
            )
            .unwrap_err(),
            IntroPcmError::Cancelled
        );
        cancel.store(false, Ordering::Relaxed);
        let cancelled = decode(
            api.clone(),
            &path,
            &cancel,
            Instant::now() + DEADLINE,
            false,
            |_| {
                cancel.store(true, Ordering::Relaxed);
                Ok(5_500)
            },
        );
        assert_eq!(cancelled.unwrap_err(), IntroPcmError::Cancelled);
        cancel.store(false, Ordering::Relaxed);
        let sample = decode(
            api,
            &path,
            &cancel,
            Instant::now() + DEADLINE,
            false,
            |_| Ok(5_500),
        )
        .unwrap();
        assert_eq!(sample.duration_ms, 12_000);
        assert!(sample.pcm.len().abs_diff(44_000) <= 400);
        let tone = sample
            .pcm
            .iter()
            .position(|s| s.unsigned_abs() >= 1_000)
            .unwrap();
        assert!(tone.abs_diff(24_000) <= 32, "{tone}");
        drop(cleanup);
        assert!(!path.exists());
    }
}
