//! Bounded, audio-only sampling for suggestions the viewer asked for.
//! The decoder writes into a new private pipe (a Windows named pipe, or a
//! FIFO in a fresh owner-only directory on Linux), never a file or audio
//! device. The caller owns episode discovery, consent, and scheduling.
//! This module neither opens playback nor decides that a repeat is an intro.

use crate::{
    intro_match::{Config, Episode, MIN_RUNTIME_MS},
    mpv::{Api, EndFile, Player},
};
use std::{
    ffi::CString,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
#[path = "intro_pcm/fifo.rs"]
mod pipe;
#[cfg(windows)]
#[path = "intro_pcm/named_pipe.rs"]
mod pipe;
use pipe::{Pipe, local_format};

pub(crate) const SAMPLE_RATE: usize = 8_000;
pub(crate) const MAX_DECODE_MS: u64 = 600_000;
const MAX_MEDIA_MS: u64 = 24 * 60 * 60 * 1_000;
const HEADER_SIZE: usize = 68;
const MAX_PCM_BYTES: usize = MAX_DECODE_MS as usize * (SAMPLE_RATE / 1_000) * 2;
const ALLOW_SAMPLE_DRIFT: usize = SAMPLE_RATE / 20; // 50 ms across resamplers.
const DEADLINE: Duration = Duration::from_secs(45);
const PIPE_BUFFER: usize = 16 * 1024;

#[derive(Default)]
pub(super) struct CaptureState {
    pub(super) stop: AtomicBool,
    pub(super) finished: AtomicBool,
    pub(super) enough: AtomicBool,
    pub(super) byte_limit: AtomicUsize,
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
                "Choose an ordinary local file, such as MKV, MP4, MOV, AVI, TS, WMV or FLAC."
            }
            Self::MissingDuration => "The episode length is unavailable.",
            Self::TooShort => "This episode is too short for intro analysis.",
            Self::NoAudio => "No usable audio track was found.",
            Self::InvalidAudio => "The audio sample was incomplete or used an unexpected format.",
            Self::DecoderUnavailable => "The private audio decoder is unavailable.",
        })
    }
}

/// An MP3 without an ID3 tag starts with a frame header: sync, a real
/// version, layer 3, and neither a free nor an invalid rate.
fn mpeg_audio(header: &[u8]) -> bool {
    matches!(header, [0xff, b, c, ..]
        if b & 0xe0 == 0xe0
            && b & 0x18 != 0x08
            && b & 0x06 == 0x02
            && !matches!(c >> 4, 0 | 15)
            && c & 0x0c != 0x0c)
}

pub(super) fn media_format_bytes(header: &[u8]) -> Option<&'static str> {
    if header.starts_with(b"\x1a\x45\xdf\xa3") {
        Some("matroska")
    } else if header
        .get(4..8)
        .is_some_and(|b| matches!(b, b"ftyp" | b"moov" | b"wide" | b"mdat" | b"free" | b"skip"))
    {
        Some("mov")
    } else if header.starts_with(b"RIFF") && header.get(8..12) == Some(b"AVI ") {
        Some("avi")
    } else if (header.starts_with(b"RIFF") || header.starts_with(b"RF64"))
        && header.get(8..12) == Some(b"WAVE")
    {
        Some("wav")
    } else if header.starts_with(b"FLV\x01") {
        Some("flv")
    } else if header.starts_with(b"\x30\x26\xb2\x75\x8e\x66\xcf\x11") {
        Some("asf")
    } else if header.starts_with(b"\x00\x00\x01\xba") {
        Some("mpeg")
    } else if header.starts_with(b"OggS") {
        Some("ogg")
    } else if header.starts_with(b"fLaC") {
        Some("flac")
    } else if header.starts_with(b"ID3") {
        Some("mp3")
    } else if [(0, 188), (4, 192)]
        .into_iter()
        .any(|(start, stride)| (0..3).all(|i| header.get(start + i * stride) == Some(&0x47)))
    {
        Some("mpegts")
    } else if header.starts_with(b"FORM") && matches!(header.get(8..12), Some(b"AIFF" | b"AIFC")) {
        Some("aiff")
    } else if header.starts_with(b"\x0b\x77") {
        Some("ac3")
    } else if header.starts_with(b"wvpk") {
        Some("wv")
    } else if matches!(header, [0xff, 0xf0 | 0xf1 | 0xf8 | 0xf9, ..]) {
        Some("aac")
    } else if mpeg_audio(header) {
        Some("mp3")
    } else {
        None
    }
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

fn open_decoder(
    api: Arc<Api>,
    pipe: &str,
    format: &str,
    rate: u32,
) -> Result<Player, IntroPcmError> {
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
        ("audio-samplerate", &rate.to_string()),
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
        (
            "af",
            &format!("lavfi=[aresample={rate}:async=1:first_pts=0]"),
        ),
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
    let player = open_decoder(api, &name, format, SAMPLE_RATE as u32)?;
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

/// Decode a whole local file's audio to a 16 kHz mono 16-bit WAV, the
/// input whisper.cpp expects. The file goes to `out`, which the caller
/// keeps in a private folder and deletes when done. `track` is the audio
/// track to read, or the file's default. Returns the media duration in
/// milliseconds.
pub(crate) fn whisper_wav(
    api: Arc<Api>,
    path: &Path,
    track: Option<i64>,
    out: &Path,
    cancel: &AtomicBool,
    allow_mapped: bool,
) -> Result<u64, IntroPcmError> {
    let format = local_format(path, allow_mapped)?;
    let path = path.to_str().ok_or(IntroPcmError::UnsupportedLocalFile)?;
    let out = out.to_str().ok_or(IntroPcmError::DecoderUnavailable)?;
    let player = open_decoder(api, out, format, 16_000)?;
    if let Some(track) = track {
        player
            .set("aid", &track.to_string())
            .map_err(|_| IntroPcmError::NoAudio)?;
    }
    player
        .command(&["loadfile", path, "replace", "-1", "pause=yes"])
        .map_err(|_| IntroPcmError::UnsupportedLocalFile)?;
    let mut duration = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(IntroPcmError::Cancelled);
        }
        let event = unsafe { (player.api.mpv_wait_event)(player.raw, 0.1).as_ref() };
        let Some(event) = event else {
            return Err(IntroPcmError::DecoderUnavailable);
        };
        match event.id {
            8 => {
                // MPV_EVENT_FILE_LOADED: drop the sampling cap, then play out.
                let ms = player
                    .number("duration")
                    .filter(|d| d.is_finite() && *d > 0.0 && d * 1_000.0 <= MAX_MEDIA_MS as f64)
                    .map(|d| (d * 1_000.0).round() as u64)
                    .ok_or(IntroPcmError::MissingDuration)?;
                player
                    .set("options/end", "none")
                    .and_then(|()| player.set("pause", "no"))
                    .map_err(|_| IntroPcmError::DecoderUnavailable)?;
                duration = Some(ms);
            }
            7 => {
                // MPV_EVENT_END_FILE before keep-open held the end.
                let file = unsafe { event.data.cast::<EndFile>().as_ref() };
                if file.is_none_or(|e| e.reason != 0 || e.error != 0) {
                    return Err(IntroPcmError::NoAudio);
                }
                return duration.ok_or(IntroPcmError::NoAudio);
            }
            1 => return Err(IntroPcmError::DecoderUnavailable),
            _ if duration.is_some() && player.flag("eof-reached") => {
                // keep-open holds the end; stopping closes and finalises the WAV.
                player
                    .command(&["stop"])
                    .map_err(|_| IntroPcmError::InvalidAudio)?;
                return duration.ok_or(IntroPcmError::NoAudio);
            }
            _ => {}
        }
    }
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
        assert_eq!(limit_for_duration(3_600_000), Ok(600_000));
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
        assert_eq!(media_format_bytes(b"FLV\x01\x05"), Some("flv"));
        assert_eq!(media_format_bytes(b"\x00\x00\x01\xba\x44"), Some("mpeg"));
        assert_eq!(media_format_bytes(b"\x00\x00\x01\xb3"), None);
        assert_eq!(media_format_bytes(b"fLaC\x00"), Some("flac"));
        assert_eq!(media_format_bytes(b"\xff\xfb\x90\x64"), Some("mp3"));
        assert_eq!(media_format_bytes(b"\xff\xf3\x40\xc4"), Some("mp3"));
        assert_eq!(media_format_bytes(b"\xff\xf1\x50\x80"), Some("aac"));
        assert_eq!(media_format_bytes(b"FORM\0\0\0\0AIFF"), Some("aiff"));
        assert_eq!(media_format_bytes(b"\0\0\0\x08free\0\0"), Some("mov"));
        // A UTF-16 text file (a playlist) is not audio.
        assert_eq!(media_format_bytes(b"\xff\xfe#\0E\0X\0T\0"), None);
        #[cfg(windows)]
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
        use std::{
            fs::{self, File},
            io::Write,
        };
        let api = Api::load().unwrap();
        let token = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "fio-intro-synthetic-{}-{token:x}.wav",
            std::process::id()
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
