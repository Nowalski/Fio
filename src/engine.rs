//! The UI sends intents. The playback owner runs mpv's event loop off the UI thread.
use crate::{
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
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
pub const WAKE: u32 = WM_APP + 4;
#[derive(Clone, Debug, Serialize, Default)]
pub struct Track {
    pub id: i64,
    pub label: String,
    pub selected: bool,
    pub secondary: bool,
    pub text_subtitle: bool,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Info {
    pub width: i64,
    pub height: i64,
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
    let mut info = Info {
        width: p.number("width").unwrap_or_default() as i64,
        height: p.number("height").unwrap_or_default() as i64,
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
        audio_hz: p.number("audio-params/samplerate").unwrap_or_default() as i64,
        audio_channels: p.number("audio-params/channel-count").unwrap_or_default() as i64,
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
                text_subtitle: kind == "sub"
                    && matches!(
                        value("codec"),
                        "subrip"
                            | "srt"
                            | "ass"
                            | "ssa"
                            | "webvtt"
                            | "mov_text"
                            | "text"
                            | "sami"
                            | "ttml"
                    ),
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
    p.read_node("chapter-list", |list| {
        for (i, row) in list.array().iter().take(512).enumerate() {
            let Some(at) = row
                .item("time")
                .and_then(|v| v.real())
                .filter(|v| v.is_finite() && *v >= 0.)
            else {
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
    info.chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
    info.chapters.dedup_by(|a, b| a.0 == b.0);
    info
}
pub enum Command {
    Open(u64, crate::media::Source, bool, Option<f64>),
    Stop,
    Seek(f64),
    IndexReady(u64, Option<Index>),
    Resize(u32, u32),
    Control(Vec<String>),
    AdjustAudioDelay(Option<f64>),
    Picture(crate::picture::Recipe),
    Shot(PathBuf, bool),
    Quit,
    Wake,
    Render(Feedback),
}
#[derive(Debug)]
pub enum Notice {
    Ready(String),
    Loaded(u64, crate::media::Source),
    OpenFailed(u64, String),
    Info(Box<Info>),
    State(State),
    Restart(State),
    Shot(PathBuf),
    PictureRejected(&'static str),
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
                    loop {
                        match commands
                            .recv_timeout(Duration::from_secs(10))
                            .map_err(|_| "D3D11 timed out")?
                        {
                            Command::Render(Feedback::Ready(s)) => {
                                ui(Notice::Ready(s));
                                break;
                            }
                            Command::Render(Feedback::Error(e)) => return Err(e),
                            Command::Quit => return Ok(()),
                            op => buffered.push(op),
                        }
                    }
                    for op in buffered {
                        let _ = wake.send(op);
                    }
                } else {
                    ui(Notice::Ready("Native • gpu-next".into()));
                }
                for (i, k) in [
                    "pause",
                    "mute",
                    "volume",
                    "speed",
                    "eof-reached",
                    "sub-delay",
                    "video-zoom",
                    "aid",
                    "sid",
                    "hwdec-current",
                    "duration",
                    "chapter",
                    "track-list/count",
                    "video-target-params/gamma",
                    "secondary-sid",
                    "secondary-sub-delay",
                    "audio-delay",
                    "video-rotate",
                    "deinterlace",
                    "track-list",
                ]
                .iter()
                .enumerate()
                {
                    let _ = p.observe(i as u64 + 1, k);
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
unsafe extern "C" fn wakeup(ctx: *mut c_void) {
    let sender = unsafe { &*ctx.cast::<Sender<Command>>() };
    let _ = sender.send(Command::Wake);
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
fn drive(
    p: &Player,
    commands: &Receiver<Command>,
    tx: &Sender<Command>,
    ui: &impl Fn(Notice),
    presenter: Option<&Presenter>,
) -> Result<(), String> {
    let mut playing = false;
    let mut current: Option<crate::media::Source> = None;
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
    let mut epoch = 0_u64;
    let mut fast = 0;
    let mut fallback = 0;
    let mut seek_offset = 0.;
    let mut cached_state = None::<State>;
    let indexed_enabled = std::env::var_os("FIO_REFERENCE_SEEKS").is_none();
    loop {
        let timeout = if let Some(at) = primed_at {
            Duration::from_millis(180).saturating_sub(at.elapsed())
        } else if playing {
            Duration::from_millis(80).saturating_sub(last.elapsed())
        } else {
            Duration::from_secs(600)
        };
        let op = match commands.recv_timeout(timeout) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => Command::Wake,
            Err(_) => return Ok(()),
        };
        let mut todo: Vec<_> = vec![op];
        for cmd in commands.try_iter().take(255) {
            if matches!(
                (todo.last(), &cmd),
                (Some(Command::Seek(_)), Command::Seek(_))
                    | (Some(Command::Resize(..)), Command::Resize(..))
                    | (Some(Command::Picture(_)), Command::Picture(_))
                    | (Some(Command::Wake), Command::Wake)
            ) {
                todo.pop();
            }
            todo.push(cmd);
        }
        let mut dirty = playing && last.elapsed() >= Duration::from_millis(70);
        let mut info = false;
        let mut restarted = false;
        let mut static_state_changed = false;
        for op in todo {
            let status = match op {
                Command::Quit => return Ok(()),
                Command::Stop => {
                    current = None;
                    expected_entry = None;
                    playing_entry = None;
                    cached_state = None;
                    loaded = false;
                    priming = false;
                    primed_at = None;
                    playing = false;
                    review_target = None;
                    index = None;
                    epoch = epoch.wrapping_add(1);
                    p.command(&["stop"])
                }
                Command::Open(tag, source, pause, resume) => {
                    crate::startup::mark("engine_open_begin");
                    if picture != crate::picture::Recipe::default() {
                        let _ = crate::picture::apply(p, picture, Default::default(), true);
                        picture = Default::default();
                    }
                    // On the first file there is no playback state to reset.
                    // This bypasses ten synchronous libmpv calls on process startup.
                    update_backoff(p, &mut seek_offset, 0.)?;
                    if current.is_some() {
                        for (k, v) in [
                            ("ab-loop-a", "no"),
                            ("ab-loop-b", "no"),
                            ("secondary-sid", "no"),
                            ("secondary-sub-delay", "0"),
                            ("video-zoom", "0"),
                            ("video-pan-x", "0"),
                            ("video-pan-y", "0"),
                            ("sub-delay", "0"),
                            ("audio-delay", "0"),
                            ("video-rotate", "0"),
                            ("deinterlace", "no"),
                        ] {
                            p.set(k, v)?;
                        }
                    }
                    loaded = false;
                    priming = true;
                    primed_at = None;
                    review_target = None;
                    playing = false;
                    current = Some(source.clone());
                    open_tag = tag;
                    cached_state = None;
                    expected_entry = None;
                    playing_entry = None;
                    index = None;
                    epoch = epoch.wrapping_add(1);
                    fast = 0;
                    fallback = 0;
                    crate::startup::mark("engine_loadfile_call");
                    let opened = match &source {
                        crate::media::Source::File(path) => p.open_at(path, resume, pause),
                        crate::media::Source::Stream(stream) => p.open_stream(stream, pause),
                    };
                    crate::startup::mark("engine_loadfile_return");
                    match opened {
                        Ok(entry) => expected_entry = Some(entry),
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
                        let reply = tx.clone();
                        let tag = epoch;
                        thread::spawn(move || {
                            let _ = reply.send(Command::IndexReady(tag, Index::load(&path)));
                        });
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
                Command::Seek(t) => {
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
                    result
                }
                Command::Control(args) => {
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
                    let supported = presenter.is_none()
                        && crate::picture::availability(&inspect(p), loaded, false, !is_local)
                            .is_ok();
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
                Command::Shot(dest, gpu) => {
                    if let Some(r) = presenter.filter(|_| gpu) {
                        r.grab(dest);
                        Ok(())
                    } else {
                        let s = p.command(&[
                            "screenshot-to-file",
                            dest.to_str().ok_or("Invalid capture path")?,
                            "video",
                        ]);
                        if s.is_ok() {
                            ui(Notice::Shot(dest));
                        }
                        s
                    }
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
                        let err = p.api.check(end.error).err().unwrap_or_else(|| {
                            "This media could not be opened as a single file.".into()
                        });
                        ui(Notice::OpenFailed(
                            open_tag,
                            format!("Could not play this file: {err}"),
                        ));
                        playing = false;
                        loaded = false;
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
                    restarted = true;
                    dirty = true;
                }
                22 => {
                    dirty = true;
                    static_state_changed = true;
                    if matches!(ev.userdata, 8..=15 | 20) {
                        info = true;
                    }
                }
                24 => {
                    info = true;
                    dirty = true;
                }
                _ => {}
            }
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
                ui(Notice::Loaded(open_tag, source.clone()));
            }
            info = true;
            dirty = true;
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
            ui(Notice::Info(Box::new(facts)));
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
                                && p.number("width").is_some() =>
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
                ui(Notice::Restart(state));
            } else {
                ui(Notice::State(state));
            }
        }
    }
}
