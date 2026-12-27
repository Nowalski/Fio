//! The UI sends intents. The playback owner runs mpv's event loop off the UI thread.
use crate::{
    audio_output::{Format as AudioFormat, Reconnect, ReconnectResult},
    mpv::{Api, EndFile, Player, StartFile},
    render::{Feedback, Presenter},
    seek_index::Index,
};
use serde::Serialize;
use std::{
    ffi::c_void,
    path::PathBuf,
    ptr,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
type IndexJob = (u64, PathBuf, Arc<AtomicBool>);

#[derive(Default)]
struct IndexJobs {
    running: bool,
    next: Option<IndexJob>,
}

#[derive(Default)]
struct IndexLane {
    jobs: Arc<Mutex<IndexJobs>>,
    cancel: Option<Arc<AtomicBool>>,
}

impl IndexLane {
    fn cancel(&mut self) {
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Release);
        }
        self.jobs.lock().unwrap().next = None;
    }

    fn submit(&mut self, tag: u64, path: PathBuf, reply: Sender<Command>) {
        self.cancel();
        let flag = Arc::new(AtomicBool::new(false));
        self.cancel = Some(Arc::clone(&flag));
        let owned = Arc::clone(&self.jobs);
        let mut jobs = owned.lock().unwrap();
        jobs.next = Some((tag, path, flag));
        if jobs.running {
            return;
        }
        jobs.running = true;
        drop(jobs);
        let slot = Arc::clone(&owned);
        if thread::Builder::new()
            .name("fio-seek-index".into())
            .spawn(move || {
                loop {
                    let (tag, path, flag) = {
                        let mut jobs = slot.lock().unwrap();
                        let Some(job) = jobs.next.take() else {
                            jobs.running = false;
                            return;
                        };
                        job
                    };
                    let found = Index::load(&path, || flag.load(Ordering::Acquire));
                    if !flag.load(Ordering::Acquire)
                        && reply.send(Command::IndexReady(tag, found)).is_err()
                    {
                        return;
                    }
                }
            })
            .is_err()
        {
            let mut jobs = owned.lock().unwrap();
            jobs.running = false;
            jobs.next = None;
        }
    }
}
impl Drop for IndexLane {
    fn drop(&mut self) {
        self.cancel();
    }
}
#[cfg(test)]
mod index_lane_tests {
    use super::*;
    #[test]
    fn replacement_coalesces_to_latest_and_drop_cancels() {
        let (tx, _rx) = mpsc::channel();
        let mut lane = IndexLane::default();
        // Keep a simulated worker occupied so both submissions share one slot.
        lane.jobs.lock().unwrap().running = true;
        lane.submit(7, "a.mp4".into(), tx.clone());
        let old = lane.cancel.as_ref().unwrap().clone();
        lane.submit(8, "b.mp4".into(), tx);
        let new = lane.cancel.as_ref().unwrap().clone();
        assert!(old.load(Ordering::Acquire));
        assert!(!new.load(Ordering::Acquire));
        let jobs = lane.jobs.clone();
        assert_eq!(jobs.lock().unwrap().next.as_ref().unwrap().0, 8);
        drop(lane);
        assert!(new.load(Ordering::Acquire));
        assert!(jobs.lock().unwrap().next.is_none());
    }
}
pub const WAKE: u32 = WM_APP + 4;
/// High bit marks asynchronous frame-save replies.
const SHOT_REPLY: u64 = 1 << 63;
#[derive(Clone, Debug, Serialize, Default)]
pub struct Track {
    pub id: i64,
    pub label: String,
    pub selected: bool,
    pub secondary: bool,
    pub text_subtitle: bool,
    #[serde(skip)]
    pub embedded: Option<crate::subtitle_cues::Embedded>,
    /// Local sidecar file, for subtitle search and transcribing. Never exported.
    #[serde(skip)]
    pub external: Option<PathBuf>,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Info {
    pub width: i64,
    pub height: i64,
    /// Total clockwise picture rotation: container metadata plus the user's.
    pub rotate: i64,
    pub fps: f64,
    pub video: String,
    pub audio: String,
    pub transfer: String,
    pub primaries: String,
    pub hw: String,
    pub vo: String,
    pub pixfmt: String,
    pub output_trc: String,
    pub audio_out: String,
    pub subs: Vec<Track>,
    pub audio_tracks: Vec<Track>,
    pub chapters: Vec<(f64, String)>,
    pub chapter_boundaries_reliable: bool,
    pub ffmpeg: String,
    pub mpv: String,
    pub source_demux: String,
    pub still: bool,
    pub cover: bool,
    pub has_video: bool,
    pub music_title: String,
    pub artist: String,
    pub album: String,
    pub audio_hz: i64,
    pub audio_channels: i64,
    pub audio_layout: String,
    pub output_audio: AudioFormat,
}
impl Info {
    pub fn motion_video(&self) -> bool {
        self.width > 0 && !self.still && !self.cover
    }
    pub fn audio_only(&self) -> bool {
        !self.audio_tracks.is_empty() && !self.has_video && (self.width == 0 || self.cover)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct NetworkTiming {
    pub seekable: bool,
    pub cache_only: bool,
    pub buffering: bool,
}
impl NetworkTiming {
    pub fn can_scrub(self) -> bool {
        self.seekable && !self.cache_only
    }
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct State {
    pub position: f64,
    pub duration: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkTiming>,
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub zoom: f64,
    pub delay: f64,
    pub secondary_delay: f64,
    pub frame: Option<f64>,
    pub pts: Option<f64>,
    pub seeking: bool,
    pub eof: bool,
    pub dropped: u64,
    pub avsync: Option<f64>,
    pub audio_delay: f64,
    pub rotation: i64,
    pub deinterlace: bool,
    /// mpv's `sub-speed`; 0 until first read.
    pub sub_speed: f64,
    pub indexed_seeks: u64,
    pub index_fallbacks: u64,
}
impl State {
    fn read(p: &Player) -> Self {
        let mut state = Self {
            duration: p.number("duration").unwrap_or_default(),
            paused: p.flag("pause"),
            volume: p.number("volume").unwrap_or_default(),
            muted: p.flag("mute"),
            speed: p.number("speed").unwrap_or(1.),
            zoom: p.number("video-zoom").unwrap_or_default(),
            delay: p.number("sub-delay").unwrap_or(0.),
            secondary_delay: p.number("secondary-sub-delay").unwrap_or_default(),
            audio_delay: p.number("audio-delay").unwrap_or_default(),
            rotation: p.number("video-rotate").unwrap_or_default() as i64,
            deinterlace: p.flag("deinterlace"),
            sub_speed: p.number("sub-speed").unwrap_or(1.),
            ..Self::default()
        };
        state.refresh_dynamic(p);
        state
    }

    /// The transport clock, seek state and presentation counters can move
    /// each frame. Controls and media length only need their property events.
    fn refresh_dynamic(&mut self, p: &Player) {
        self.position = p.number("time-pos").unwrap_or_default();
        self.frame = p.number("estimated-frame-number");
        self.pts = p.number("video-pts");
        self.seeking = p.flag("seeking");
        self.eof = p.flag("eof-reached");
        self.dropped = p.number("frame-drop-count").unwrap_or_default() as u64;
        self.avsync = p.number("avsync");
    }
}
fn clean_label(s: &str, limit: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}
fn inspect(p: &Player) -> Info {
    let audio = AudioFormat::read(p, "audio-params");
    let mut info = Info {
        width: p.number("width").unwrap_or_default() as i64,
        height: p.number("height").unwrap_or_default() as i64,
        rotate: p.number("video-params/rotate").unwrap_or_default() as i64,
        fps: p.number("container-fps").unwrap_or_default(),
        video: p.get("video-format"),
        audio: p.get("audio-codec-name"),
        transfer: p.get("video-params/gamma"),
        primaries: p.get("video-params/primaries"),
        hw: p.get("hwdec-current"),
        vo: p.get("current-vo"),
        pixfmt: p.get("video-params/pixelformat"),
        output_trc: p.get("video-target-params/gamma"),
        audio_out: p.get("current-ao"),
        ffmpeg: p.get("ffmpeg-version"),
        mpv: p.get("mpv-version"),
        source_demux: p.get("current-demuxer"),
        audio_hz: audio.hz,
        audio_channels: audio.channels,
        audio_layout: audio.layout,
        output_audio: AudioFormat::read(p, "audio-out-params"),
        ..Default::default()
    };
    let second = p.get("secondary-sid").parse::<i64>().ok();
    p.read_node("track-list", |list| {
        for row in list.array().iter().take(128) {
            let value = |k| row.item(k).and_then(|v| v.as_str()).unwrap_or_default();
            let flagged = |k| row.item(k).is_some_and(|v| v.flag());
            let kind = value("type");
            if kind == "video" {
                info.has_video |= !flagged("image") && !flagged("albumart");
                if flagged("selected") {
                    info.cover = flagged("albumart");
                    info.still = flagged("image") && !info.cover && info.audio.is_empty();
                }
                continue;
            }
            if kind != "audio" && kind != "sub" {
                continue;
            }
            let Some(id) = row.item("id").and_then(|v| v.integer()) else {
                continue;
            };
            let names: Vec<_> = ["lang", "title", "codec"]
                .iter()
                .map(|s| value(s))
                .filter(|s| !s.is_empty())
                .map(|s| clean_label(s, 120))
                .collect();
            let secondary = kind == "sub" && second == Some(id);
            let track = Track {
                id,
                label: if names.is_empty() {
                    format!("Track {id}")
                } else {
                    names.join(" · ")
                },
                selected: !secondary && flagged("selected"),
                secondary,
                text_subtitle: kind == "sub" && crate::subtitle_cues::is_text_codec(value("codec")),
                embedded: crate::subtitle_cues::Embedded::selected(row, p),
                external: flagged("external")
                    .then(|| value("external-filename"))
                    .filter(|f| !f.is_empty())
                    .map(PathBuf::from),
            };
            if kind == "audio" {
                info.audio_tracks.push(track)
            } else {
                info.subs.push(track)
            }
        }
    });
    // AV1 is usually video; mpv may not mark still AVIF tracks as images.
    // Only classify known still-image formats here, not GIF or APNG sequences.
    if info.audio.is_empty() && info.width > 0 {
        let source = p.get("path");
        info.still |= crate::media::extension(std::path::Path::new(&source), &["avif", "webp"])
            && p.number("duration").is_none_or(|d| d <= 0.1);
    }
    if !info.audio.is_empty() && (info.width == 0 || info.cover) {
        info.music_title = clean_label(&p.get("metadata/by-key/title"), 255);
        info.artist = clean_label(&p.get("metadata/by-key/artist"), 255);
        info.album = clean_label(&p.get("metadata/by-key/album"), 255);
    }
    let mut chapters_complete = true;
    p.read_node("chapter-list", |list| {
        chapters_complete = list.array().len() <= 512;
        for (i, row) in list.array().iter().take(512).enumerate() {
            let Some(at) = row
                .item("time")
                .and_then(|v| v.real())
                .filter(|v| v.is_finite() && *v >= 0.)
            else {
                chapters_complete = false;
                continue;
            };
            let name = clean_label(
                row.item("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
                255,
            );
            info.chapters.push((
                at,
                if name.is_empty() {
                    format!("Chapter {}", i + 1)
                } else {
                    name
                },
            ));
        }
    });
    info.chapter_boundaries_reliable =
        crate::chapter_meta::prepare(&mut info.chapters, chapters_complete);
    info
}
impl crate::playback_stats::PlaybackStatsSource for Player {
    fn number(&self, key: &str) -> Option<f64> {
        self.number(key)
    }
    fn integer(&self, key: &str) -> Option<i64> {
        self.read_node(key, |v| v.integer()).flatten()
    }
    fn string(&self, key: &str) -> Option<String> {
        let value = self.get(key);
        (!value.is_empty()).then_some(value)
    }
}

pub enum Command {
    /// Tag, source, start paused, and a saved resume time with the file
    /// identity it was recorded for.
    Open(
        u64,
        crate::media::Source,
        bool,
        Option<(f64, crate::core::Identity)>,
    ),
    Stop,
    Seek(f64),
    /// A relative seek (arrow keys): no step back to the exact frame.
    Nudge(f64),
    IndexReady(u64, Option<Index>),
    Resize(u32, u32),
    Control(Vec<String>),
    AdjustAudioDelay(Option<f64>),
    ReconnectAudio(u64),
    WatchDecode(bool),
    DecodeMode(u64, bool),
    Picture(crate::picture::Recipe),
    Sample(u64, crate::scopes::Request),
    Letterbox(u64),
    /// Destination, grab from the presenter, include subtitles.
    Shot(PathBuf, bool, bool),
    /// Only --proof needs a presentation barrier before its D3D11 readback.
    ProofStep,
    /// With subtitles or without.
    CopyFrame(bool),
    CopySubtitle,
    /// Shift subtitle timing so the next (or previous) line shows now.
    StepSubtitle(bool),
    /// Use this sound output (empty: the system default) if it is
    /// connected, then report the outputs.
    AudioDevice(Option<String>),
    Quit,
    Wake,
    Render(Feedback),
}
#[derive(Debug)]
pub enum Notice {
    Ready(String),
    Loaded(u64, crate::media::Source, Option<crate::core::Identity>),
    OpenFailed(u64, String),
    Info(Box<Info>),
    State(State),
    Restart(State),
    Shot(PathBuf),
    /// The current frame as BGR0 rows, for the clipboard.
    Frame(Result<(usize, usize, Vec<u8>), String>),
    /// The subtitle text on screen now; empty between lines.
    SubtitleLine(String),
    /// Whether it was the next line, and whether there was one to move to.
    SubtitleStepped(bool, bool),
    /// Sound outputs, the one in use, and whether the asked one was missing.
    AudioDevices(Vec<(String, String)>, String, bool),
    PictureRejected(&'static str),
    LiveDecode(u64, crate::playback_stats::Sample),
    DecodeMode(u64, bool, bool),
    AudioReconnected(u64, ReconnectResult),
    Letterbox(u64, Result<crate::letterbox::Measured, &'static str>),
    Problem(String),
    Closed,
}
pub struct Engine {
    tx: Sender<Command>,
    pub rx: Receiver<Notice>,
}
impl Engine {
    pub fn start(
        window: usize,
        child: usize,
        size: (u32, u32),
        owned: bool,
        muted: bool,
        hardware: bool,
        volume: f64,
    ) -> Self {
        let (tx, commands) = mpsc::channel::<Command>();
        let (events, rx) = mpsc::channel();
        let callback = tx.clone();
        thread::spawn(move || {
            let ui = move |n| {
                if events.send(n).is_ok() {
                    unsafe {
                        PostMessageW(window as _, WAKE, 0, 0);
                    }
                }
            };
            let result = (|| -> Result<(), String> {
                crate::startup::mark("engine_thread");
                let api = Api::load()?;
                crate::startup::mark("engine_api");
                let p = Player::new(api, child, owned, muted, hardware, volume)?;
                crate::startup::mark("engine_player");
                let sender = callback.clone();
                let mut wake = Box::new(callback);
                let mut presenter = None;
                if owned {
                    presenter = Some(Presenter::start(
                        p.api.clone(),
                        p.raw as usize,
                        child,
                        size.0,
                        size.1,
                        move |x| {
                            let _ = sender.send(Command::Render(x));
                        },
                    ));
                    // No loadfile until the render thread has created its context.
                    let mut buffered = vec![];
                    let adapter = loop {
                        match commands
                            .recv_timeout(Duration::from_secs(10))
                            .map_err(|_| "D3D11 timed out")?
                        {
                            Command::Render(Feedback::Ready(s)) => break s,
                            Command::Render(Feedback::Error(e)) => return Err(e),
                            Command::Quit => return Ok(()),
                            op => buffered.push(op),
                        }
                    };
                    // Requeue held commands before announcing readiness, so
                    // a command sent in reply to Ready can't overtake them.
                    for op in buffered {
                        let _ = wake.send(op);
                    }
                    ui(Notice::Ready(adapter));
                } else {
                    ui(Notice::Ready("Native • gpu-next".into()));
                }
                for (i, observation) in OBSERVERS.iter().enumerate() {
                    let _ = p.observe(i as u64 + 1, observation.0);
                }
                // The callback only signals. Deregister before dropping its stable storage.
                unsafe {
                    (p.api.mpv_set_wakeup_callback)(
                        p.raw,
                        Some(wakeup),
                        ptr::from_mut(&mut *wake).cast(),
                    )
                };
                crate::startup::mark("engine_drive");
                let result = drive(&p, &commands, &wake, &ui, presenter.as_ref());
                unsafe { (p.api.mpv_set_wakeup_callback)(p.raw, None, ptr::null_mut()) };
                drop(presenter);
                drop(p);
                result
            })();
            if let Err(e) = result {
                ui(Notice::Problem(e));
            }
            ui(Notice::Closed);
        });
        Self { tx, rx }
    }
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }
    pub fn run(&self, args: &[&str]) {
        self.send(Command::Control(args.iter().map(|s| (*s).into()).collect()));
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Quit);
    }
}
/// mpv's name for a capture with or without subtitles.
fn capture(subtitles: bool) -> &'static str {
    if subtitles { "subtitles" } else { "video" }
}
unsafe extern "C" fn wakeup(ctx: *mut c_void) {
    let sender = unsafe { &*ctx.cast::<Sender<Command>>() };
    let _ = sender.send(Command::Wake);
}

// Metadata invalidations trigger a substantial inspect() (track and chapter
// copies among other properties). Duration belongs to State, not Info;
// current chapter is derived from position and the already loaded table.
const OBSERVERS: &[(&str, bool)] = &[
    ("pause", false),
    ("mute", false),
    ("volume", false),
    ("speed", false),
    ("eof-reached", false),
    ("sub-delay", false),
    ("video-zoom", false),
    ("aid", true),
    ("sid", true),
    ("hwdec-current", true),
    ("duration", false),
    ("track-list/count", true),
    ("video-target-params/gamma", true),
    ("secondary-sid", true),
    ("secondary-sub-delay", false),
    ("audio-delay", false),
    ("video-rotate", false),
    ("deinterlace", false),
    ("sub-speed", false),
    ("track-list", true),
    // Sound outputs: sent on their own, without a full inspect().
    ("audio-device-list", false),
    ("audio-device", false),
];
fn is_device_observer(userdata: u64) -> bool {
    usize::try_from(userdata)
        .ok()
        .and_then(|id| id.checked_sub(1))
        .and_then(|i| OBSERVERS.get(i))
        .is_some_and(|o| o.0.starts_with("audio-device"))
}
fn changes_info(userdata: u64) -> bool {
    usize::try_from(userdata)
        .ok()
        .and_then(|id| id.checked_sub(1))
        .and_then(|i| OBSERVERS.get(i))
        .is_some_and(|o| o.1)
}

fn supersedes(previous: &Command, next: &Command) -> bool {
    match (previous, next) {
        (Command::Seek(_) | Command::Nudge(_), Command::Seek(_) | Command::Nudge(_))
        | (Command::Resize(..), Command::Resize(..))
        | (Command::Picture(_), Command::Picture(_))
        | (Command::Wake, Command::Wake) => true,
        (Command::DecodeMode(a, _), Command::DecodeMode(b, _))
        | (Command::ReconnectAudio(a), Command::ReconnectAudio(b)) => a == b,
        _ => false,
    }
}

fn matching_decode_preference(configured: &str, prefer_gpu: bool) -> bool {
    if prefer_gpu {
        matches!(configured, "auto-safe" | "auto" | "yes")
    } else {
        configured == "no"
    }
}

enum SeekPending {
    Indexed {
        requested: f64,
        chosen: f64,
        retry: bool,
    },
    General(f64),
}
fn update_backoff(p: &Player, current: &mut f64, seconds: f64) -> Result<(), String> {
    if (*current - seconds).abs() > 0.0001 {
        p.set("hr-seek-demuxer-offset", &format!("{seconds:.6}"))?;
        *current = seconds;
    }
    Ok(())
}
fn command_seek(p: &Player, to: f64) -> Result<(), String> {
    p.command(&["seek", &format!("{to:.7}"), "absolute+exact"])
}

#[derive(Default)]
struct FrameExports {
    tag: u64,
    encoding: Vec<(u64, PathBuf)>,
    /// Saves (with a path) and copies waiting for the picture of a seek.
    after_seek: Vec<(Option<PathBuf>, bool)>,
    /// When the last seek started, until its picture is there.
    moving: Option<Instant>,
}
/// Longest wait once mpv is done seeking. A seek that shows nothing new (no
/// restart event) must not hold a copy or save back for good.
const SEEK_PICTURE: Duration = Duration::from_secs(3);

impl FrameExports {
    // mpv encodes the PNG asynchronously. Keep the destination until its reply.
    fn submit(&mut self, p: &Player, dest: PathBuf, subtitles: bool) -> Result<(), String> {
        let path = dest.to_str().ok_or("Invalid capture path")?;
        self.tag = SHOT_REPLY | (self.tag.wrapping_add(1) & !SHOT_REPLY);
        p.command_async(self.tag, &["screenshot-to-file", path, capture(subtitles)])?;
        self.encoding.push((self.tag, dest));
        Ok(())
    }
    /// The clock can already show the target while the old picture is still
    /// visible.
    fn waiting(&self, p: &Player) -> bool {
        self.moving
            .is_some_and(|at| at.elapsed() < SEEK_PICTURE || p.flag("seeking"))
    }
    /// The picture has settled: take what waited for it.
    fn settled(&mut self, p: &Player, ui: &impl Fn(Notice)) {
        self.moving = None;
        for (dest, subtitles) in std::mem::take(&mut self.after_seek) {
            match dest {
                Some(dest) => {
                    if let Err(e) = self.submit(p, dest, subtitles) {
                        ui(Notice::Problem(e));
                    }
                }
                None => ui(Notice::Frame(p.frame_bgr0(capture(subtitles)))),
            }
        }
    }
}

fn drive(
    p: &Player,
    commands: &Receiver<Command>,
    tx: &Sender<Command>,
    ui: &impl Fn(Notice),
    presenter: Option<&Presenter>,
) -> Result<(), String> {
    let mut playing = false;
    let mut current: Option<crate::media::Source> = None;
    let mut source_identity = None;
    let mut ever_opened = false;
    let mut open_tag = 0;
    let mut expected_entry = None::<i64>;
    let mut playing_entry = None::<i64>;
    let mut last = Instant::now();
    let mut loaded = false;
    let mut priming = false;
    let mut primed_at = None::<Instant>;
    let mut picture = crate::picture::Recipe::default();
    let mut review_target: Option<SeekPending> = None;
    let mut index = None;
    let mut index_lane = IndexLane::default();
    let mut epoch = 0_u64;
    let mut fast = 0;
    let mut fallback = 0;
    let mut seek_offset = 0.;
    let mut cached_state = None::<State>;
    let mut watch_decode = false;
    let mut reconnect = None::<Reconnect>;
    let mut samples = crate::playback_stats::PlaybackStats::default();
    let indexed_enabled = std::env::var_os("FIO_REFERENCE_SEEKS").is_none();
    let mut todo = Vec::with_capacity(8);
    let mut inspected = None::<Info>;
    let mut shots = FrameExports::default();
    loop {
        let timeout = if let Some(at) = primed_at {
            Duration::from_millis(180).saturating_sub(at.elapsed())
        } else if playing {
            Duration::from_millis(80).saturating_sub(last.elapsed())
        } else {
            Duration::from_secs(600)
        };
        // Paused frames have nothing to measure; sampling resumes with play.
        let timeout = if watch_decode && loaded && playing {
            timeout.min(crate::playback_stats::SAMPLE_INTERVAL)
        } else {
            timeout
        };
        let timeout = reconnect.as_ref().map_or(timeout, |retry| {
            timeout.min(retry.until.saturating_duration_since(Instant::now()))
        });
        let timeout = match shots.moving {
            Some(at) if !shots.after_seek.is_empty() => {
                let left = SEEK_PICTURE.saturating_sub(at.elapsed());
                timeout.min(left.max(Duration::from_millis(100)))
            }
            _ => timeout,
        };
        let op = match commands.recv_timeout(timeout) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => Command::Wake,
            Err(_) => return Ok(()),
        };
        todo.push(op);
        for cmd in commands.try_iter().take(255) {
            if todo.last().is_some_and(|last| supersedes(last, &cmd)) {
                todo.pop();
            }
            todo.push(cmd);
        }
        let mut dirty = playing && last.elapsed() >= Duration::from_millis(70);
        let mut info = false;
        let mut restarted = false;
        let mut static_state_changed = false;
        for op in todo.drain(..) {
            if !shots.after_seek.is_empty()
                && matches!(
                    op,
                    Command::Open(..) | Command::Stop | Command::Seek(_) | Command::Nudge(_)
                )
            {
                shots.after_seek.clear();
                shots.moving = None;
                ui(Notice::Problem(
                    "Frame not saved or copied, because the target changed.".into(),
                ));
            }
            let nudge = matches!(op, Command::Nudge(_));
            let status = match op {
                Command::Quit => return Ok(()),
                Command::Stop => {
                    inspected = None;
                    reconnect = None;
                    samples.reset();
                    current = None;
                    source_identity = None;
                    expected_entry = None;
                    playing_entry = None;
                    cached_state = None;
                    loaded = false;
                    priming = false;
                    shots.moving = None;
                    primed_at = None;
                    playing = false;
                    review_target = None;
                    index = None;
                    index_lane.cancel();
                    epoch = epoch.wrapping_add(1);
                    p.command(&["stop"])
                }
                Command::Open(tag, source, pause, resume) => {
                    inspected = None;
                    reconnect = None;
                    samples.reset();
                    crate::startup::mark("engine_open_begin");
                    if picture != crate::picture::Recipe::default() {
                        let _ = crate::picture::apply(p, picture, Default::default(), true);
                        picture = Default::default();
                    }
                    // On the first file there is no playback state to reset.
                    // This bypasses ten synchronous libmpv calls on process startup.
                    // A rejected reset must not end the playback owner: that
                    // would leave the player unusable until Fio restarts.
                    let _ = update_backoff(p, &mut seek_offset, 0.);
                    if ever_opened {
                        for (k, v) in [
                            ("ab-loop-a", "no"),
                            ("ab-loop-b", "no"),
                            ("secondary-sid", "no"),
                            ("secondary-sub-delay", "0"),
                            ("video-zoom", "0"),
                            ("video-pan-x", "0"),
                            ("video-pan-y", "0"),
                            ("sub-delay", "0"),
                            ("sub-speed", "1"),
                            ("audio-delay", "0"),
                            ("video-rotate", "0"),
                            ("video-crop", ""),
                            ("deinterlace", "no"),
                        ] {
                            let _ = p.set(k, v);
                        }
                    }
                    loaded = false;
                    priming = true;
                    shots.moving = None;
                    primed_at = None;
                    review_target = None;
                    playing = false;
                    current = Some(source.clone());
                    source_identity = None;
                    ever_opened = true;
                    open_tag = tag;
                    cached_state = None;
                    expected_entry = None;
                    playing_entry = None;
                    index = None;
                    index_lane.cancel();
                    epoch = epoch.wrapping_add(1);
                    fast = 0;
                    fallback = 0;
                    crate::startup::mark("engine_loadfile_call");
                    let opened = match &source {
                        crate::media::Source::File(path) => p.open_identified(path, resume, pause),
                        crate::media::Source::Stream(stream) => {
                            p.open_stream(stream, pause).map(|entry| (entry, None))
                        }
                    };
                    crate::startup::mark("engine_loadfile_return");
                    match opened {
                        Ok((entry, identity)) => {
                            expected_entry = Some(entry);
                            source_identity = identity;
                        }
                        Err(e) => {
                            // Failed replacement must not leave old media running.
                            let _ = p.command(&["stop"]);
                            current = None;
                            priming = false;
                            ui(Notice::OpenFailed(tag, e));
                        }
                    }
                    if expected_entry.is_some()
                        && indexed_enabled
                        && let crate::media::Source::File(path) = source
                        && crate::media::extension(
                            &path,
                            &["mp4", "m4v", "mov", "3gp", "3g2", "qt", "f4v"],
                        )
                    {
                        index_lane.submit(epoch, path, tx.clone());
                    }
                    Ok(())
                }
                Command::Resize(w, h) => {
                    if let Some(r) = presenter {
                        r.resize(w, h);
                    }
                    Ok(())
                }
                Command::IndexReady(tag, found) => {
                    if tag == epoch {
                        index = found;
                    }
                    Ok(())
                }
                Command::Seek(t) | Command::Nudge(t) => {
                    if let Some(pending) = reconnect.as_mut() {
                        pending.user_moved();
                    }
                    samples.mark_discontinuity();
                    shots.moving = None;
                    let requested = t.max(0.);
                    let chosen = index
                        .as_ref()
                        .and_then(|i: &Index| i.at(requested))
                        .filter(|_| p.flag("pause") && !p.flag("deinterlace"));
                    let preroll = match (&index, chosen) {
                        (Some(i), Some(pts)) => i.preroll(pts),
                        _ => 0.,
                    };
                    let result = update_backoff(p, &mut seek_offset, preroll)
                        .and_then(|()| command_seek(p, chosen.unwrap_or(requested)));
                    review_target = result.is_ok().then_some(if let Some(chosen) = chosen {
                        SeekPending::Indexed {
                            requested,
                            chosen,
                            retry: false,
                        }
                    } else {
                        SeekPending::General(requested)
                    });
                    // A relative step (arrow keys) takes the first frame at
                    // or after the target; only exact requests step back to
                    // the frame showing at that time, which costs a 2nd seek.
                    if nudge && matches!(review_target, Some(SeekPending::General(_))) {
                        review_target = None;
                    }
                    if result.is_ok() && loaded {
                        shots.moving = Some(Instant::now());
                    }
                    result
                }
                Command::WatchDecode(visible) => {
                    watch_decode = visible;
                    samples.mark_discontinuity();
                    Ok(())
                }
                Command::DecodeMode(tag, prefer_hardware) => {
                    if tag == open_tag
                        && loaded
                        && !priming
                        && matches!(current, Some(crate::media::Source::File(_)))
                    {
                        let same = matching_decode_preference(&p.get("hwdec"), prefer_hardware);
                        let accepted = same
                            || p.set("hwdec", if prefer_hardware { "auto-safe" } else { "no" })
                                .is_ok();
                        if accepted && !same {
                            samples.mark_discontinuity();
                        }
                        ui(Notice::DecodeMode(tag, prefer_hardware, accepted));
                    }
                    Ok(())
                }
                Command::Control(args) => {
                    if let Some(pending) = reconnect.as_mut()
                        && crate::audio_output::moves_transport(&args)
                    {
                        pending.user_moved();
                    }
                    let result = p.command(&args.iter().map(|x| x.as_str()).collect::<Vec<_>>());
                    if result.is_ok()
                        && args.first().is_some_and(|v| {
                            matches!(
                                v.as_str(),
                                "set" | "cycle" | "add" | "multiply" | "cycle-values"
                            )
                        })
                    {
                        // Reflect our own synchronous writes even if libmpv
                        // coalesces the observers before this wake-up.
                        dirty = true;
                        static_state_changed = true;
                    }
                    result
                }
                Command::Picture(next) => {
                    let is_local = matches!(current, Some(crate::media::Source::File(_)));
                    // Reuse the last inspection: a brightness drag would
                    // otherwise copy every track and chapter per step. Any
                    // later metadata change re-checks availability below.
                    let facts = match &inspected {
                        Some(facts) => std::borrow::Cow::Borrowed(facts),
                        None => std::borrow::Cow::Owned(inspect(p)),
                    };
                    let supported = presenter.is_none()
                        && crate::picture::availability(&facts, loaded, false, !is_local).is_ok();
                    match crate::picture::apply(p, picture, next, supported) {
                        Ok(v) => picture = v,
                        Err(e) => {
                            let _ = crate::picture::apply(p, picture, Default::default(), true);
                            picture = Default::default();
                            ui(Notice::PictureRejected(e));
                        }
                    }
                    Ok(())
                }
                Command::ReconnectAudio(tag) => {
                    if tag == open_tag && reconnect.is_none() {
                        if loaded && !priming {
                            let local = matches!(current, Some(crate::media::Source::File(_)));
                            match Reconnect::start(p, local) {
                                Ok(pending) => reconnect = Some(pending),
                                Err(result) => ui(Notice::AudioReconnected(tag, result)),
                            }
                        } else {
                            ui(Notice::AudioReconnected(tag, ReconnectResult::Unavailable));
                        }
                    }
                    Ok(())
                }
                Command::AdjustAudioDelay(delta) => {
                    // Read the playback owner's latest value, not a UI snapshot
                    // that can lag previously queued writes during repeated input.
                    let value = delta
                        .map(|step| {
                            (p.number("audio-delay").unwrap_or_default() + step).clamp(-5., 5.)
                        })
                        .unwrap_or(0.);
                    let result = p.set("audio-delay", &value.to_string());
                    dirty |= result.is_ok();
                    static_state_changed |= result.is_ok();
                    result
                }
                Command::Sample(tag, reply) => {
                    let ready = open_tag == tag
                        && loaded
                        && !priming
                        && review_target.is_none()
                        && presenter.is_none()
                        && matches!(current, Some(crate::media::Source::File(_)));
                    // Only the in-memory snapshot touches the playback owner.
                    reply.submit(ready.then_some(p));
                    Ok(())
                }
                Command::Letterbox(tag) => {
                    if tag == open_tag {
                        let ready = loaded && !priming && review_target.is_none();
                        ui(Notice::Letterbox(
                            tag,
                            if ready {
                                p.letterbox_frame()
                            } else {
                                Err("Wait for the picture to settle, then try again.")
                            },
                        ));
                    }
                    Ok(())
                }
                Command::ProofStep => {
                    if let Some(r) = presenter {
                        r.arm_proof_step();
                        Ok(())
                    } else {
                        p.command(&["frame-step"])
                    }
                }
                Command::Render(Feedback::StepArmed) => p.command(&["frame-step"]),
                Command::Shot(dest, gpu, subtitles) => {
                    if let Some(r) = presenter.filter(|_| gpu) {
                        r.grab(dest);
                        Ok(())
                    } else if shots.waiting(p) {
                        // Wait for the final restart, including any index
                        // retry or backward correction.
                        shots.after_seek.push((Some(dest), subtitles));
                        Ok(())
                    } else {
                        shots.submit(p, dest, subtitles)
                    }
                }
                Command::CopyFrame(subtitles) => {
                    if shots.waiting(p) {
                        shots.after_seek.push((None, subtitles));
                    } else {
                        ui(Notice::Frame(p.frame_bgr0(capture(subtitles))));
                    }
                    Ok(())
                }
                Command::CopySubtitle => {
                    ui(Notice::SubtitleLine(p.get("sub-text")));
                    Ok(())
                }
                Command::StepSubtitle(next) => {
                    // mpv also succeeds when no line is left in that direction.
                    let before = p.number("sub-delay");
                    let s = p.command(&["sub-step", if next { "1" } else { "-1" }]);
                    if s.is_ok() {
                        ui(Notice::SubtitleStepped(
                            next,
                            p.number("sub-delay") != before,
                        ));
                    }
                    s
                }
                Command::AudioDevice(want) => {
                    let list = p.audio_devices();
                    let mut missing = false;
                    if let Some(name) = want {
                        let name = if name.is_empty() {
                            "auto".to_owned()
                        } else {
                            name
                        };
                        missing = !list.iter().any(|(n, _)| *n == name)
                            || p.set("audio-device", &name).is_err();
                        if missing {
                            // Never stay on an output the viewer moved away from.
                            let _ = p.set("audio-device", "auto");
                        }
                    }
                    ui(Notice::AudioDevices(list, p.get("audio-device"), missing));
                    Ok(())
                }
                Command::Render(Feedback::Grabbed(p)) => {
                    ui(Notice::Shot(p));
                    Ok(())
                }
                Command::Render(Feedback::Error(e)) => return Err(e),
                Command::Render(Feedback::Ready(_)) | Command::Wake => Ok(()),
            };
            if let Err(e) = status {
                ui(Notice::Problem(e));
            }
        }
        loop {
            let ev = unsafe { &*(p.api.mpv_wait_event)(p.raw, 0.) };
            match ev.id {
                0 => break,
                1 => return Ok(()),
                5 => {
                    if let Some(i) = shots
                        .encoding
                        .iter()
                        .position(|(tag, _)| *tag == ev.userdata)
                    {
                        let (_, dest) = shots.encoding.swap_remove(i);
                        ui(if ev.error >= 0 {
                            Notice::Shot(dest)
                        } else {
                            Notice::Problem("Couldn't save the frame. Check free space.".into())
                        });
                    }
                }
                6 if !ev.data.is_null() => {
                    let start = unsafe { &*ev.data.cast::<StartFile>() };
                    playing_entry = Some(start.entry);
                    if playing_entry == expected_entry {
                        crate::startup::mark("mpv_start_file");
                    }
                }
                7 if !ev.data.is_null() => {
                    let end = unsafe { &*ev.data.cast::<EndFile>() };
                    if Some(end.entry) == expected_entry && matches!(end.reason, 4 | 5) {
                        ui(Notice::OpenFailed(
                            open_tag,
                            crate::media::file_failure_hint(end.error).into(),
                        ));
                        playing = false;
                        loaded = false;
                        reconnect = None;
                        priming = false;
                        primed_at = None;
                        expected_entry = None;
                        playing_entry = None;
                    }
                }
                8 if expected_entry.is_some() && playing_entry == expected_entry => {
                    crate::startup::mark("mpv_file_loaded");
                    loaded = true;
                    if priming {
                        primed_at = Some(Instant::now());
                    }
                    info = true;
                    dirty = true;
                }
                17 | 18 => {
                    if ev.id == 18
                        && let Some(pending) = reconnect.as_mut()
                    {
                        pending.reconfigured = true;
                    }
                    crate::startup::mark(if ev.id == 17 {
                        "mpv_video_reconfig"
                    } else {
                        "mpv_audio_reconfig"
                    });
                    info = true;
                    dirty = true;
                }
                21 if loaded && expected_entry.is_some() && playing_entry == expected_entry => {
                    crate::startup::mark("mpv_first_restart");
                    if let Some(pending) = reconnect.as_mut() {
                        pending.restarted = true;
                    }
                    restarted = true;
                    dirty = true;
                }
                22 => {
                    dirty = true;
                    static_state_changed = true;
                    if changes_info(ev.userdata) {
                        info = true;
                    }
                    if is_device_observer(ev.userdata) {
                        ui(Notice::AudioDevices(
                            p.audio_devices(),
                            p.get("audio-device"),
                            false,
                        ));
                    }
                }
                24 => {
                    info = true;
                    dirty = true;
                }
                _ => {}
            }
        }
        if !shots.after_seek.is_empty() && !shots.waiting(p) {
            shots.settled(p, ui);
        }
        // Avoid twenty-plus synchronous property requests while mpv is
        // still priming its first picture (or audio sample). The initial
        // metadata and transport state are read together after the restart.
        // The deadline preserves controls for inputs without a restart event.
        if priming {
            if !loaded
                || (!restarted
                    && primed_at.is_some_and(|at| at.elapsed() < Duration::from_millis(180)))
            {
                continue;
            }
            priming = false;
            primed_at = None;
            if let Some(source) = current.as_ref() {
                ui(Notice::Loaded(open_tag, source.clone(), source_identity));
            }
            info = true;
            dirty = true;
        }
        if let Some(pending) = reconnect.as_ref()
            && let Some(result) = pending.result(p, info || restarted)
        {
            reconnect = None;
            ui(Notice::AudioReconnected(open_tag, result));
        }
        if loaded && info {
            crate::startup::mark("engine_inspect_begin");
            let facts = inspect(p);
            crate::startup::mark("engine_inspect_end");
            if picture != crate::picture::Recipe::default()
                && crate::picture::availability(&facts, true, false, false).is_err()
            {
                let _ = crate::picture::apply(p, picture, Default::default(), true);
                picture = Default::default();
            }
            inspected = Some(facts.clone());
            ui(Notice::Info(Box::new(facts)));
        }
        if watch_decode
            && loaded
            && playing
            && !priming
            && !cached_state.as_ref().is_some_and(|s| s.seeking || s.eof)
            && samples.sample_for(open_tag, Instant::now(), p)
            && let Some(sample) = samples.latest()
        {
            ui(Notice::LiveDecode(open_tag, sample.clone()));
        }
        if dirty || restarted {
            let mut state = if static_state_changed || restarted || info {
                State::read(p)
            } else if let Some(mut stable) = cached_state.take() {
                stable.refresh_dynamic(p);
                stable
            } else {
                State::read(p)
            };
            // mpv can report a growing pseudo-duration for a live stream
            // and expose cached-only seeking as ordinary "seekable". The
            // shell needs both capabilities, not a duration-based guess.
            // These lightweight property reads do not change playback.
            state.network = if loaded && matches!(current, Some(crate::media::Source::Stream(_))) {
                Some(NetworkTiming {
                    seekable: p.flag("seekable"),
                    cache_only: p.flag("partially-seekable"),
                    buffering: p.flag("paused-for-cache"),
                })
            } else {
                None
            };
            state.indexed_seeks = fast;
            state.index_fallbacks = fallback;
            playing = loaded && !state.paused && !state.eof;
            last = Instant::now();
            cached_state = Some(state.clone());
            if restarted && loaded {
                if !state.seeking {
                    match review_target.take() {
                        // Play immediately after an exact seek (e.g. looping)
                        // stops paused-frame verification, not the whole index.
                        Some(SeekPending::Indexed { .. }) if !state.paused => {
                            if let Err(e) = update_backoff(p, &mut seek_offset, 0.) {
                                ui(Notice::Problem(e));
                            }
                        }
                        Some(SeekPending::Indexed {
                            requested,
                            chosen,
                            retry,
                        }) => {
                            // Demuxer offsets, filter graphs, or externally replaced
                            // files must never silently make fast seeking approximate.
                            let valid = (state.position - chosen).abs() < 0.000_5
                                && state.position <= requested + 0.000_001
                                && state.paused;
                            if valid {
                                fast += 1;
                                state.indexed_seeks = fast;
                            } else if !retry && state.paused {
                                let result = update_backoff(p, &mut seek_offset, 0.35)
                                    .and_then(|()| command_seek(p, chosen));
                                if result.is_ok() {
                                    review_target = Some(SeekPending::Indexed {
                                        requested,
                                        chosen,
                                        retry: true,
                                    });
                                    continue;
                                }
                                index = None;
                                fallback += 1;
                            } else {
                                fallback += 1;
                                index = None;
                                let result = update_backoff(p, &mut seek_offset, 0.)
                                    .and_then(|()| command_seek(p, requested));
                                match result {
                                    Ok(()) => {
                                        review_target = Some(SeekPending::General(requested));
                                        continue;
                                    }
                                    Err(e) => ui(Notice::Problem(e)),
                                }
                            }
                        }
                        Some(SeekPending::General(t))
                            if state.paused
                                && t > 0.
                                && state.position > t + 0.000_001
                                && p.number("width").is_some()
                                // Not cover art or a still: no earlier picture.
                                && inspected.as_ref().is_some_and(Info::motion_video) =>
                        {
                            // General path for unknown, fragmented and dense timelines.
                            // Correct to the preceding picture without a 1/fps guess.
                            if let Err(e) = p.command(&["frame-back-step"]) {
                                ui(Notice::Problem(e));
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                if !state.seeking {
                    shots.settled(p, ui);
                }
                ui(Notice::Restart(state));
            } else {
                ui(Notice::State(state));
            }
        }
    }
}

#[cfg(test)]
mod decode_cost_tests {
    use super::*;

    #[test]
    fn decoder_changes_coalesce_only_for_the_same_source() {
        assert!(supersedes(
            &Command::DecodeMode(7, true),
            &Command::DecodeMode(7, false)
        ));
        assert!(!supersedes(
            &Command::DecodeMode(7, true),
            &Command::DecodeMode(8, false)
        ));
        assert!(!supersedes(
            &Command::DecodeMode(7, true),
            &Command::Seek(1.)
        ));
        assert!(matching_decode_preference("auto-safe", true));
        assert!(matching_decode_preference("auto", true));
        assert!(matching_decode_preference("no", false));
        // "Software is active" is not the same as "force CPU is configured".
        assert!(!matching_decode_preference("no", true));
        assert!(!matching_decode_preference("d3d11va", true));
        assert!(!matching_decode_preference("", false));
    }

    #[test]
    fn chapter_motion_does_not_copy_static_metadata() {
        let id = |s| {
            OBSERVERS
                .iter()
                .position(|item| item.0 == s)
                .map(|i| i as u64 + 1)
        };
        assert!(id("chapter").is_none());
        assert!(!changes_info(id("duration").unwrap()));
        for name in [
            "hwdec-current",
            "track-list/count",
            "video-target-params/gamma",
            "track-list",
            "aid",
            "sid",
            "secondary-sid",
        ] {
            assert!(changes_info(id(name).unwrap()), "{name}");
        }
        assert!(!changes_info(0));
        assert!(!changes_info(u64::MAX));
    }
}
