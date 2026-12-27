//! Desktop player for GTK platforms. Input, GL ownership and all application
//! state stay on this thread. Media discovery and image decoding are isolated.
mod autosub;
#[cfg_attr(target_os = "macos", path = "linux/awake_mac.rs")]
mod awake;
mod bench;
mod clip;
mod decode;
mod dialogue;
mod dress;
mod ffi;
#[cfg(target_os = "macos")]
mod finder_mac;
mod hdr;
mod hwdec;
mod intro;
mod lab;
mod look;
mod mini;
mod model;
#[cfg(target_os = "linux")]
mod mpris;
mod notes;
mod picture;
mod playback;
mod preview;
mod render;
mod reveal;
mod scenes;
mod scopes;
mod tone;
mod tools;
mod turn;
mod ui;
mod updates;
mod zoom;

use crate::{
    caption_style::Color,
    glyphs,
    media::{self, Source},
    mpv::{Api, EndFile, Player, StartFile},
};
use ffi::{
    g_date_time_add_seconds, g_date_time_format, g_date_time_new_now_local, g_date_time_unref,
    g_free,
};
use model::{Info, clock, file_title};
use render::{REDRAW, Surface};
use std::{
    env, fs,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use ui::{Action, Ui};

use crate::hold::SPEEDS;
const ASPECT: &[&str] = &["-1", "16:9", "4:3", "2.39:1", "1:1", "9:16"];
/// The shortest time between two reads of the player's state.
const TICK: Duration = Duration::from_millis(90);
/// mpv has news: let the main loop run. Called on mpv's own threads.
unsafe extern "C" fn wake_window(_: *mut std::ffi::c_void) {
    unsafe { ffi::g_main_context_wakeup(null_mut()) }
}
struct Scan {
    append: bool,
    files: Vec<PathBuf>,
    skipped: usize,
    /// Asked for with "Add next files from this folder".
    following: bool,
    /// Subtitle files picked together with the media.
    captions: Vec<PathBuf>,
}
/// Unplayable files in a row the queue passes over by itself.
const PASS_OVER: usize = 3;
/// The local clock time that many seconds from now.
fn time_from_now(seconds: f64) -> Option<String> {
    unsafe {
        let now = g_date_time_new_now_local();
        if now.is_null() {
            return None;
        }
        let then = g_date_time_add_seconds(now, seconds);
        g_date_time_unref(now);
        if then.is_null() {
            return None;
        }
        let raw = g_date_time_format(then, c"%H:%M".as_ptr());
        g_date_time_unref(then);
        let text =
            (!raw.is_null()).then(|| std::ffi::CStr::from_ptr(raw).to_string_lossy().into_owned());
        g_free(raw.cast());
        text
    }
}
struct Desktop {
    /// Added to the file being opened once it has loaded.
    captions_next: Vec<PathBuf>,
    /// The queue is moving on by itself, not at the viewer's request.
    advancing: bool,
    /// Set while a file the queue moved on to is opening: how many
    /// unplayable ones it passed over to get there.
    skipped: Option<usize>,
    /// A frame to copy once a seek shows its picture.
    copy_after: Option<Instant>,
    // Declaration order matters: unhook the render callbacks and release the
    // context before the player and GTK widgets that provide its GL context.
    surface: Surface,
    /// Frame Lab's B owns a context on a GTK widget too: drop it as early.
    lab: Option<lab::Lab>,
    player: Player,
    ui: Ui,
    private: bool,
    queue: Vec<PathBuf>,
    current: Option<usize>,
    /// Queue rows shown in the queue list, after the search filter.
    queue_view: Vec<usize>,
    source: Option<Source>,
    pending: Option<mpsc::Receiver<Scan>>,
    pending_append: bool,
    /// A message held until the first file has loaded.
    startup_note: Option<String>,
    target: Option<i64>,
    playback: Option<i64>,
    loaded: bool,
    tracks: Info,
    position: f64,
    /// Where a seek is going, until mpv is there. It still reports the old
    /// place meanwhile.
    aim: Option<(f64, Instant)>,
    duration: f64,
    live: bool,
    ended: bool,
    mark_file: Option<PathBuf>,
    marks: Vec<u64>,
    intro: Option<f64>,
    /// The skip button opens the next file: end credits are playing.
    next_up: bool,
    /// This file's credits were skipped once; going back plays them.
    credits_skipped: bool,
    render_error: bool,
    repeat: bool,
    fullscreen: bool,
    paused: bool,
    muted: bool,
    /// "Over 100%" was said once this session.
    boost_warned: bool,
    /// After the last file, start again at the first (as on Windows).
    queue_repeat: bool,
    volume: f64,
    /// Picture zoom steps (0 = fit), pan, and the pan when a drag began.
    zoom: f64,
    pan: (f64, f64),
    pan_from: (f64, f64),
    /// Quarter turns from the Rotate button, in degrees clockwise.
    turn: i64,
    /// HDR tone mapping for the software surface.
    tone: tone::Tone,
    /// The clock shows time left instead of time played.
    remaining: bool,
    /// Stepped or sought while paused: reaching the end this way isn't
    /// playback, so it neither opens the next file nor ends a sleep timer.
    stepped: std::cell::Cell<bool>,
    /// Play or pause asked for by the desktop while a file was opening.
    pause_wanted: Option<bool>,
    /// Fullscreen as the window manager last reported it.
    wm_fullscreen: bool,
    /// Writes the periodic resume point away from the thread that paints.
    saver: playback::Saver,
    /// Last volume and caption size written to disk.
    levels: model::Levels,
    size: f64,
    subpos: f64,
    caption_color: Color,
    languages: model::Languages,
    /// Sound outputs as (mpv name, description), refreshed on opening
    /// the Audio and subtitles panel.
    audio_devices: Vec<(String, String)>,
    /// The chosen sound output, also while it isn't connected; empty
    /// follows the system.
    audio_wanted: String,
    deinterlace: bool,
    /// Recent local files, newest first (none in a private window).
    /// Shared with the resume save, which notes where the film stopped.
    recent: std::cell::RefCell<Vec<model::RecentItem>>,
    /// A Recent entry being opened, to drop it if it is gone.
    recent_try: Option<PathBuf>,
    toast_until: Option<Instant>,
    captions_hidden: bool,
    preview: preview::Preview,
    last_motion: Instant,
    last_clock: Instant,
    tools: tools::Tools,
    hwdec: bool,
    dialogue: bool,
    replay_gain: bool,
    stereo: bool,
    /// The mouse pointer is hidden over a fullscreen film.
    pointer_hidden: bool,
    whisper: crate::autosub::Tools,
    autosub: autosub::Autosub,
    notes: notes::Notes,
    ab: playback::Loop,
    /// Speed to restore when the hold-for-2x key is released.
    hold: Option<f64>,
    /// Keeps the screen on while a video plays.
    awake: awake::Awake,
    /// Counts opened files, so desktop media widgets see a track change.
    opened: u64,
    /// `opened` when the last file dialog appeared.
    dialog_for: u64,
    scenes: scenes::Scenes,
    introscan: intro::IntroState,
    scopes: scopes::ScopeState,
    look: look::LookState,
    hdr: hdr::HdrState,
    decode: decode::DecodeView,
    mini: mini::Mini,
    compact_audio: bool,
    prefs: model::Prefs,
    /// The intro end already skipped automatically in this file.
    intro_auto_skipped: Option<f64>,
    updates: updates::Updates,
    time_view: crate::time_view::Timeline,
    zoom_outside: bool,
    /// After Swap: (old A, offset, wipe, B position) to reopen as B.
    lab_pending: Option<lab::Swap>,
}
fn api() -> Result<std::sync::Arc<Api>, String> {
    let api = Api::load()?;
    let v = unsafe { (api.mpv_client_api_version)() };
    if v >> 16 != 2 || v & 0xffff < 3 {
        return Err("Fio requires libmpv 0.38 or newer (client API 2.3+).".into());
    }
    Ok(api)
}
pub fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1).peekable();
    let mut paths = vec![];
    let mut private = false;
    let mut muted = false;
    let mut pause = false;
    // A GL context can initialize and draw subtitles but still fail to
    // present the video. This happened on both Mesa and Apple Silicon CI.
    // Default to the same software renderer on both GTK platforms until
    // each accelerated path passes the same picture gate.
    let mut software = true;
    let mut smoke = false;
    let mut bench: Option<f64> = None;
    while let Some(arg) = args.next() {
        if arg == "--" {
            paths.extend(args.map(PathBuf::from));
            break;
        }
        match arg.to_str() {
            Some("--version") => {
                println!("Fio {}", env!("FIO_BUILD_VERSION"));
                return Ok(());
            }
            Some("--help" | "-h") => {
                println!(
                    "Usage: fio-player [--private] [--pause] [--mute] [--software] [--] [FILE or FOLDER …]"
                );
                return Ok(());
            }
            Some("--probe") => {
                let path = args.next().ok_or("--probe needs the CFR marker fixture")?;
                let file = media::normalize(Path::new(&path)).ok_or("Invalid fixture")?;
                let player = Player::new(api()?, 0, true, true, false, 75.)?;
                return render::probe(&player, &file);
            }
            Some("--smoke") => {
                smoke = true;
                private = true;
                muted = true;
            }
            Some("--bench") => {
                let secs = args
                    .next()
                    .and_then(|v| v.to_str()?.parse::<f64>().ok())
                    .filter(|v| (1.0..=600.).contains(v))
                    .ok_or("--bench needs a playback time in seconds (1 to 600)")?;
                bench = Some(secs);
                private = true;
                muted = true;
            }
            Some("--private") => private = true,
            Some("--mute") => muted = true,
            Some("--pause") => pause = true,
            Some("--software") => software = true,
            Some("--experimental-opengl") => software = false,
            Some(f) if f.starts_with("--") => {
                return Err("Unknown option. Use --help for supported options.".into());
            }
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    // On a Mac the check's clip may come from Finder instead.
    let from_finder = cfg!(target_os = "macos") && smoke && paths.is_empty();
    if (smoke || bench.is_some()) && ((paths.len() != 1 && !from_finder) || pause) {
        return Err("Use --smoke or --bench with one moving video and no --pause.".into());
    }
    #[cfg(target_os = "macos")]
    finder_mac::listen();
    let ui = Ui::new()?;
    let levels = model::levels(private);
    let player = Player::new(api()?, 0, true, muted, !software, levels.volume)?;
    player.set("volume-max", "150")?;
    player.wake_with(wake_window);
    player.observe(1, "track-list")?;
    player.observe(2, "chapter-list")?;
    let mut surface = Surface::new(&player, ui.w("gl"), ui.w("cpu"), software)?;
    if smoke {
        surface.test_color();
    }
    if bench.is_some() {
        surface.time_paints();
    }
    let mut bench_from: Option<(Instant, u64, f64)> = None;
    let start = Instant::now();
    let mut app = Desktop {
        surface,
        player,
        ui,
        private,
        queue: vec![],
        current: None,
        queue_view: vec![],
        source: None,
        pending: None,
        pending_append: false,
        startup_note: None,
        target: None,
        playback: None,
        loaded: false,
        tracks: Info::default(),
        position: 0.,
        aim: None,
        duration: 0.,
        live: false,
        ended: false,
        captions_next: Vec::new(),
        advancing: false,
        skipped: None,
        copy_after: None,
        mark_file: None,
        marks: vec![],
        intro: None,
        next_up: false,
        credits_skipped: false,
        render_error: false,
        boost_warned: false,
        queue_repeat: false,
        repeat: false,
        fullscreen: false,
        paused: true,
        muted,
        volume: levels.volume,
        size: levels.caption_size,
        levels,
        zoom: 0.,
        pan: (0., 0.),
        pan_from: (0., 0.),
        turn: 0,
        tone: tone::Tone::default(),
        remaining: false,
        stepped: Default::default(),
        pause_wanted: None,
        wm_fullscreen: false,
        saver: Default::default(),
        subpos: 100.,
        caption_color: model::caption_color(private),
        languages: model::languages(private),
        audio_devices: Vec::new(),
        audio_wanted: model::audio_device(private),
        deinterlace: false,
        recent: model::recent(private).into(),
        recent_try: None,
        toast_until: None,
        captions_hidden: false,
        preview: Default::default(),
        last_motion: start,
        last_clock: start,
        tools: Default::default(),
        hwdec: model::hardware_decoding(private),
        dialogue: model::dialogue_boost(private),
        replay_gain: model::replay_gain(private),
        stereo: model::stereo(private),
        pointer_hidden: false,
        whisper: model::whisper_tools(private),
        autosub: Default::default(),
        notes: Default::default(),
        ab: Default::default(),
        hold: None,
        awake: awake::Awake::default(),
        opened: 0,
        dialog_for: 0,
        scenes: Default::default(),
        introscan: Default::default(),
        scopes: Default::default(),
        lab: None,
        look: look::LookState::default(),
        hdr: Default::default(),
        decode: Default::default(),
        mini: Default::default(),
        compact_audio: model::compact_audio(private),
        prefs: model::prefs(private),
        intro_auto_skipped: None,
        updates: Default::default(),
        time_view: Default::default(),
        zoom_outside: false,
        lab_pending: None,
    };
    #[cfg(target_os = "linux")]
    mpris::start();
    app.hwdec_apply()?;
    app.dialogue_apply()?;
    app.replay_gain_apply()?;
    app.stereo_apply()?;
    app.compact_init();
    app.prefs_ui();
    app.scenes_init();
    app.sleep_choices();
    app.offsets_ui();
    app.loop_ui();
    app.crop_ui();
    app.ui.label(
        "version",
        &format!(
            "Fio {}  ·  {}  ·  {}",
            env!("FIO_BUILD_VERSION"),
            app.player.get("mpv-version"),
            if app.surface.gl() {
                "OpenGL"
            } else {
                "Software"
            }
        ),
    );
    app.ui.label(
        "about_version",
        &format!(
            "Version {}\n{}",
            env!("FIO_BUILD_VERSION"),
            app.player.get("mpv-version")
        ),
    );
    app.audio_ui();
    app.ui.choices(
        "caption_color",
        &Color::ALL.map(Color::label),
        Color::ALL.iter().position(|v| *v == app.caption_color),
    );
    app.player.set("sub-color", &app.caption_color.option())?;
    let names: Vec<_> = crate::languages::Lang::all().map(|l| l.name()).collect();
    app.ui
        .choices("alang", &names, Some(app.languages.audio.index()));
    app.ui
        .choices("slang", &names, Some(app.languages.subtitles.index()));
    app.player.set("alang", app.languages.audio.mpv())?;
    app.player.set("slang", app.languages.subtitles.mpv())?;
    app.ui.choices(
        "sub_speed",
        &media::SUBTITLE_SPEEDS.map(|(label, _)| label),
        Some(0),
    );
    app.devices_ui();
    // Opening a file clears messages; say these once that file plays.
    let mut startup = Vec::new();
    if !app.audio_wanted.is_empty() && app.player.get("audio-device") != app.audio_wanted {
        startup.push(
            "Your chosen sound output isn't connected. Playing through the system default."
                .to_owned(),
        );
    }
    app.recent_ui();
    app.sub_ui();
    app.empty();
    if let Some(kept) = model::take_notes_recovery(private) {
        startup.push(format!(
            "Review notes you didn't export last time are in {}",
            kept.display()
        ));
    }
    if !startup.is_empty() {
        let note = startup.join("\n");
        if paths.is_empty() {
            app.toast(&note);
        } else {
            app.startup_note = Some(note);
        }
    }
    if !paths.is_empty() {
        app.scan(paths, false);
    }
    let mut pause_first = pause;
    let mut first_draw = None;
    loop {
        // Never block waiting for media. GLib also wakes for a frame callback.
        unsafe {
            for _ in 0..96 {
                if ffi::gtk_events_pending() == 0 {
                    break;
                }
                ffi::gtk_main_iteration_do(0);
            }
        }
        while let Some(a) = ui::next() {
            match app.handle(a) {
                Ok(true) => return Ok(()),
                Ok(false) => (),
                Err(e) => app.toast(&e),
            }
        }
        if let Some(rx) = &app.pending {
            match rx.try_recv() {
                Ok(scan) => {
                    app.pending = None;
                    if let Err(e) = app.load_scan(scan, pause_first) {
                        app.toast(&e);
                    }
                    pause_first = false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    app.pending = None;
                    app.toast("Could not read this selection.");
                }
                _ => (),
            }
        }
        app.cue_poll();
        // Hover previews arrive between ticks.
        app.preview_poll();
        app.intro_poll();
        app.autosub_poll();
        app.scopes_poll();
        if let Err(e) = app.lab_tick() {
            app.toast(&e);
        }
        if app.events()? {
            break;
        }
        if REDRAW.swap(false, Ordering::AcqRel) {
            app.surface.refresh();
            app.lab_refresh();
        }
        if let Some(secs) = bench
            && app.loaded
            && app.position > 0.5
        {
            let (began, cpu, at) = *bench_from
                .get_or_insert_with(|| (Instant::now(), bench::cpu_ticks(), app.position));
            if began.elapsed().as_secs_f64() >= secs {
                println!("{}", bench::report(&app, began, cpu, at));
                return Ok(());
            }
        }
        if smoke {
            if app.loaded && app.tracks.video && app.position > 0.08 {
                let first = *first_draw.get_or_insert(app.surface.draws());
                if app.surface.draws() > first + 1
                    && app.position > 0.3
                    && app.surface.color_pixels() > 12
                    && app.surface.changed_samples() >= 2
                    && app.surface.mapped()
                    && !app.surface.failed()
                {
                    println!(
                        "{}",
                        serde_json::json!({"platform":std::env::consts::OS,"render":if app.surface.gl(){"opengl"}else{"software"},"frames_after_load":app.surface.draws()-first,"color_pixels":app.surface.color_pixels(),"changed_samples":app.surface.changed_samples(),"mapped":app.surface.mapped(),"position":app.position,"mpv":app.player.get("mpv-version"),"audio_active":app.player.number("audio-params/samplerate").is_some_and(|v|v>0.),"captions_active":app.player.number("sid").is_some_and(|v|v>0.),"audio_output":app.player.get("current-ao"),"chapter_count":app.tracks.chapters.len()})
                    );
                    return Ok(());
                }
            }
            if start.elapsed() > Duration::from_secs(15) {
                eprintln!(
                    "Render gate: {}",
                    serde_json::json!({
                        "platform": std::env::consts::OS, "requested": if software { "software" } else { "opengl" },
                        "render": if app.surface.gl() { "opengl" } else { "software" },
                        "mapped": app.surface.mapped(), "draws": app.surface.draws(),
                        "color_pixels": app.surface.color_pixels(), "changed_samples": app.surface.changed_samples(),
                        "failed": app.surface.failed(), "position": app.position, "loaded": app.loaded,
                        "video": app.tracks.video, "mpv": app.player.get("mpv-version"),
                    })
                );
                return Err("The color marker video did not display and advance.".into());
            }
        }
        if app.surface.failed() && !app.render_error {
            app.render_error = true;
            app.toast("The picture stopped drawing. Restart Fio to bring it back.");
        }
        let since = app.last_clock.elapsed();
        if since >= TICK {
            app.last_clock = Instant::now();
            app.tick();
        }
        // Waking eight times a second is only for a moving picture. mpv and
        // every worker wake this loop themselves.
        let busy = smoke || bench.is_some() || app.busy();
        app.ui.pace(busy);
        if !busy && since < TICK {
            // Whatever woke this pass still shows at once, not at the next
            // slow beat.
            app.ui.wake_after(TICK - since);
        }
        if !REDRAW.load(Ordering::Acquire) {
            unsafe {
                ffi::gtk_main_iteration_do(1);
            }
        }
    }
    Ok(())
}
impl Desktop {
    /// Something moves or is awaited, so the window needs its fast clock.
    fn busy(&self) -> bool {
        self.loaded && !self.paused
            || self.source.is_some() && !self.loaded
            || matches!(self.source, Some(Source::Stream(_)))
            || self.pending.is_some()
            || self.aim.is_some()
            || self.copy_after.is_some()
            || self.lab.is_some()
            || self.toast_until.is_some()
            || self.scopes_visible()
    }
    fn empty(&mut self) {
        self.loaded = false;
        self.live = false;
        self.duration = 0.;
        self.position = 0.;
        self.aim = None;
        self.ui.show("splash", true);
        self.ui.show("start_actions", true);
        self.ui.show("hint", true);
        self.recent_ui();
        self.ui.show("skip", false);
        self.ui.show("seek", true);
        self.ui.show("rejoin", false);
        self.ui.show("kicker", false);
        self.ui.show("start_mark", true);
        let headline = if cfg!(target_os = "macos") {
            "Windows + Linux Media Player · Mac preview"
        } else {
            "Windows + Linux Media Player"
        };
        self.ui.label("headline", headline);
        self.ui.label("byline", "Drop media here or choose a file.");
        self.ui.label("position", "00:00");
        self.ui.label("duration", "00:00");
        self.ui.value("seek", 0.);
        self.ui
            .label("badge", if self.private { "Private" } else { "" });
        self.ui.show("badge", self.private);
        self.ui.marks(std::iter::empty());
        self.ui.title("Player");
        self.ui.icon("play", glyphs::PLAY, 20);
        self.availability();
        self.queue_ui();
    }
    /// Time played, or time left after a click on the clock, as the
    /// Windows fullscreen clock offers.
    fn position_label(&self) {
        let text = if self.remaining && self.duration > 0. && !self.live {
            format!("-{}", clock((self.duration - self.position).max(0.)))
        } else {
            clock(self.position)
        };
        self.ui.label("position", &text);
        const CLICK: &str = "Click to switch between time played and time left";
        let speed = self.player.number("speed").unwrap_or(1.);
        let left = (self.loaded && !self.live)
            .then(|| media::time_to_end(self.position, self.duration, speed))
            .flatten();
        match left.and_then(time_from_now) {
            Some(end) => self
                .ui
                .name("position_box", &format!("Ends at {end}  ·  {CLICK}")),
            None => self.ui.name("position_box", CLICK),
        }
    }
    /// Ctrl+wheel zoom around the pointer, as on Windows. Frame Lab and
    /// audio-only files keep the fitted picture.
    fn picture_zoom(&mut self, steps: f64, x: f64, y: f64, w: f64, h: f64) {
        if self.lab.is_some() {
            return;
        }
        if !self.loaded || !self.tracks.video {
            return;
        }
        let aspect = match (
            self.player.number("video-out-params/dw"),
            self.player.number("video-out-params/dh"),
        ) {
            (Some(dw), Some(dh)) if dh > 0. => dw / dh,
            _ => w / h.max(1.),
        };
        let frame = picture::fit(w, h, aspect);
        let (zoom, pan) = picture::step(self.zoom, self.pan, steps, (x, y), frame);
        self.picture_apply(zoom, pan);
        self.toast(&format!(
            "Zoom {:.0}%   ·   0 resets",
            2f64.powf(zoom) * 100.
        ));
    }
    fn picture_pan(&mut self, dx: f64, dy: f64, w: f64, h: f64) {
        if self.zoom <= 0. {
            return;
        }
        let z = 2f64.powf(self.zoom);
        let pan = picture::clamp_pan(
            self.pan_from.0 + dx / (w.max(1.) * z),
            self.pan_from.1 + dy / (h.max(1.) * z),
        );
        self.picture_apply(self.zoom, pan);
    }
    fn picture_apply(&mut self, zoom: f64, pan: (f64, f64)) {
        let _ = self.player.set("video-zoom", &zoom.to_string());
        let _ = self.player.set("video-pan-x", &pan.0.to_string());
        let _ = self.player.set("video-pan-y", &pan.1.to_string());
        self.zoom = zoom;
        self.pan = pan;
        ui::set_zoomed(zoom > 0.);
    }
    /// A new file, or 0, shows the whole picture again.
    fn picture_reset(&mut self) {
        if self.zoom > 0. || self.pan != (0., 0.) {
            self.picture_apply(0., (0., 0.));
        }
    }
    /// The second subtitle track and H belong to one file, as on Windows.
    /// libmpv would otherwise keep the same track number and hidden state
    /// for the next file, which may be a different language.
    fn subs_forget(&mut self) {
        let _ = self.player.set("secondary-sid", "no");
        self.captions_show();
    }
    /// Subtitles chosen on purpose should be seen, even after H.
    fn captions_show(&mut self) {
        if self.captions_hidden {
            self.captions_hidden = false;
            let _ = self.player.set("sub-visibility", "yes");
            let _ = self.player.set("secondary-sub-visibility", "yes");
        }
    }
    /// H hides or shows both subtitle tracks, like the Windows shell.
    fn captions_toggle(&mut self) -> Result<(), String> {
        let shown = |name| self.player.number(name).is_some_and(|v| v > 0.);
        if !shown("sid") && !shown("secondary-sid") {
            return Ok(());
        }
        self.captions_hidden = !self.captions_hidden;
        let value = if self.captions_hidden { "no" } else { "yes" };
        self.player.set("sub-visibility", value)?;
        self.player.set("secondary-sub-visibility", value)?;
        self.toast(if self.captions_hidden {
            "Subtitles hidden. Press H to show."
        } else {
            "Subtitles shown."
        });
        Ok(())
    }

    fn toast(&mut self, message: &str) {
        self.ui.toast_aside();
        self.ui.label("toast", message);
        self.ui.show("toast", true);
        self.ui.announce("toast", message);
        // Longer messages wrap and stay a little longer to be read.
        self.toast_until = Some(Instant::now() + model::toast_time(message));
    }
    fn scan(&mut self, paths: Vec<PathBuf>, append: bool) {
        self.scan_from(paths, append, None);
    }
    /// Adds the files that follow the playing one in its own folder.
    fn add_following(&mut self) {
        let Some(file) = self.local().map(Path::to_owned) else {
            return;
        };
        let Some(folder) = file.parent() else { return };
        self.scan_from(vec![folder.to_owned()], true, Some(file));
    }
    /// With `after`, keeps only the files that follow it in the listing.
    fn scan_from(&mut self, paths: Vec<PathBuf>, append: bool, after: Option<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        // A second Add to queue joins one still being read.
        let earlier = self
            .pending
            .replace(rx)
            .filter(|_| append && self.pending_append);
        self.pending_append = append;
        // A video dropped with its subtitles: those belong to it.
        let (captions, paths) = if append {
            (Vec::new(), paths)
        } else {
            paths
                .into_iter()
                .partition::<Vec<_>, _>(|p| media::is_local_caption(p))
        };
        std::thread::spawn(move || {
            let (mut files, mut skipped) = model::files(paths);
            let following = after.is_some();
            if let Some(file) = after {
                files = media::following(files, &file);
                skipped = 0;
            }
            if let Some(before) = earlier.and_then(|rx| rx.recv().ok()) {
                files.splice(0..0, before.files);
                skipped += before.skipped;
            }
            let _ = tx.send(Scan {
                append,
                files,
                skipped,
                following,
                captions,
            });
            unsafe { ffi::g_main_context_wakeup(null_mut()) }
        });
    }
    fn load_scan(&mut self, scan: Scan, pause: bool) -> Result<(), String> {
        if scan.files.is_empty() {
            // A Recent entry that was moved or deleted leaves the list.
            if let Some(gone) = self.recent_try.take() {
                let _ = self.recent_edit(|list| list.retain(|r| r.path != gone));
                self.recent_ui();
                return Err(format!(
                    "{} is no longer there, so it was removed from Recent.",
                    file_title(&gone)
                ));
            }
            if scan.following {
                return Err("Nothing follows this file in its folder.".into());
            }
            return Err("No playable local media in this selection.".into());
        }
        self.recent_try = None;
        // Also after a file failed to play (no source): keep the queue. A
        // stream plays on with an empty queue.
        if scan.append && (self.source.is_some() || !self.queue.is_empty()) {
            let first_new = self.queue.len();
            let mut files = scan.files;
            if scan.following {
                // Opening the folder may have queued the season already.
                let known: std::collections::HashSet<_> = self.queue.iter().collect();
                files.retain(|p| !known.contains(p));
                if files.is_empty() {
                    return Err("Those files are already in the queue.".into());
                }
            }
            self.queue.extend(files);
            self.queue.truncate(20_000);
            if self.source.is_none() && first_new < self.queue.len() {
                return self.open_index(first_new, pause);
            }
            self.queue_ui();
            self.availability();
            self.toast("Added to queue.");
        } else {
            self.queue = scan.files;
            self.open_index(0, pause)?;
            self.captions_next = scan.captions;
        }
        if scan.skipped > 0 {
            self.toast(&format!(
                "Skipped {}.",
                model::count(scan.skipped, "unavailable entry", "unavailable entries")
            ));
        }
        Ok(())
    }
    fn open_index(&mut self, i: usize, pause: bool) -> Result<(), String> {
        let Some(path) = self.queue.get(i).cloned() else {
            return Ok(());
        };
        self.open(Source::File(path), Some(i), pause)
    }
    /// Go on to queue row `next` by itself. A file that can't be played is
    /// passed over, but only a few in a row: a whole queue on a drive that
    /// was unplugged should stop and say so.
    fn advance(&mut self, mut next: usize, mut passed: usize) {
        loop {
            self.advancing = true;
            let opened = self.open_index(next, false);
            self.advancing = false;
            self.skipped = Some(passed);
            let Err(why) = opened else { break };
            match self.pass_over() {
                Some((n, count)) => (next, passed) = (n, count),
                None => {
                    self.toast(&why);
                    return;
                }
            }
        }
        match passed {
            0 => {}
            1 => self.toast("Skipped a file that couldn't be played."),
            n => self.toast(&format!("Skipped {n} files that couldn't be played.")),
        }
    }
    /// After the queue moved on to a file that failed to open: the row to
    /// try instead and how many were passed over by then.
    fn pass_over(&mut self) -> Option<(usize, usize)> {
        let passed = self.skipped.take()? + 1;
        (passed <= PASS_OVER)
            .then(|| self.neighbor(true))
            .flatten()
            .map(|next| (next, passed))
    }
    /// Leave during the closing credits: this file is finished, so it does
    /// not come back at its credits next time.
    fn finish_at_credits(&mut self, next: usize) {
        self.position = self.duration;
        self.advance(next, 0);
    }
    fn open(&mut self, source: Source, index: Option<usize>, pause: bool) -> Result<(), String> {
        self.skipped = None;
        // The next file must not take a field away in the middle of a word;
        // the rest of it would act as shortcuts.
        if !(self.advancing && self.ui.typing()) {
            self.ui.dismiss();
        }
        self.captions_next.clear();
        self.copy_after = None;
        self.resume_save();
        self.lab_close();
        // Clear the last file's message first: the sleep timer may say
        // it was cancelled.
        self.ui.show("toast", false);
        self.toast_until = None;
        self.sleep_file_changed();
        self.decode_file_changed();
        self.crop_forget();
        // The next file may be SDR; its first frames must not pass
        // through this one's tone mapping.
        self.tone.clear(&self.player);
        // Nor through its turn or look; both are added back for the next
        // file once it has loaded.
        turn::clear(&self.player);
        self.look_clear();
        {
            self.next_up = false;
            self.opened += 1;
            // A swap waiting for its file must not land on a different one;
            // `lab_swap` sets it again after this.
            self.lab_pending = None;
        }
        self.cues_forget();
        // An Add to queue scan still running belongs to the queue, not to
        // this file; an Open scan is replaced by this pick.
        if !self.pending_append && self.pending.take().is_some() {
            // Its Recent entry, if any, was not found missing.
            self.recent_try = None;
        }
        self.target = None;
        self.playback = None;
        self.note_leave();
        self.source = None;
        self.current = index;
        self.tracks = Info::default();
        self.mark_file = None;
        self.marks.clear();
        self.ended = false;
        self.stepped.set(false);
        self.pause_wanted = None;
        self.intro = None;
        self.intro_forget();
        self.autosub_forget();
        self.paused = true;
        self.empty();
        // The old file's thumbnail must not wait for the pointer to move.
        self.preview_hover(None);
        self.subs_forget();
        self.picture_reset();
        self.deinterlace_set(false);
        let result = match &source {
            Source::File(path) => self.player.open_at(path, None, pause),
            Source::Stream(url) => self.player.open_stream(url, pause),
        };
        if let Err(e) = result {
            let _ = self.player.command(&["stop"]);
            // The start screen needs the full window back.
            self.mini_sync();
            return Err(match &source {
                Source::File(p) if !p.exists() => format!(
                    "Couldn't play {}. It was moved or deleted, or its drive isn't connected.",
                    file_title(p)
                ),
                Source::File(p) => format!("Couldn't play {}. {e}", file_title(p)),
                Source::Stream(_) => e,
            });
        }
        // Linux libmpv may not return an ID from loadfile. The new playlist
        // is synchronously replaced, even though decoding is asynchronous.
        self.target = self
            .player
            .read_node("playlist", |n| n.array().first()?.item("id")?.integer())
            .flatten();
        if self.target.is_none() {
            let _ = self.player.command(&["stop"]);
            self.mini_sync();
            return Err("Could not confirm playback source.".into());
        }
        self.ui.title(&match &source {
            Source::File(path) => file_title(path),
            Source::Stream(_) => "Network stream".to_owned(),
        });
        self.source = Some(source);
        self.ui.label("headline", "Opening…");
        self.ui.label("byline", "Preparing playback.");
        self.ui.show("hint", false);
        self.ui.show("start_actions", false);
        Ok(())
    }
    fn events(&mut self) -> Result<bool, String> {
        let mut refresh = false;
        for _ in 0..128 {
            let e = unsafe { &*(self.player.api.mpv_wait_event)(self.player.raw, 0.) };
            match e.id {
                0 => break,
                1 => return Ok(true),
                6 if !e.data.is_null() => {
                    self.playback = Some(unsafe { (*e.data.cast::<StartFile>()).entry });
                }
                7 if !e.data.is_null() => {
                    let end = unsafe { &*e.data.cast::<EndFile>() };
                    // 4 = error; 5 = mpv expanded a playlist Fio didn't
                    // ask for (a stream URL serving one). Both end the open.
                    if Some(end.entry) == self.target && matches!(end.reason, 4 | 5) {
                        if end.reason == 5 {
                            let _ = self.player.command(&["stop"]);
                        }
                        // Say which file failed and why, as Windows does.
                        let message = match &self.source {
                            Some(Source::File(p)) => format!(
                                "Couldn't play {}. {}",
                                file_title(p),
                                media::file_failure_hint(end.error)
                            ),
                            _ => {
                                "Could not play this source. Choose another file or stream.".into()
                            }
                        };
                        // A file lost mid-playback (drive unplugged) keeps
                        // its last position, and B stops with it.
                        if self.loaded {
                            self.resume_save();
                        } else if let Some((next, passed)) = self.pass_over() {
                            self.advance(next, passed);
                            continue;
                        }
                        self.lab_close();
                        self.target = None;
                        self.note_leave();
                        self.source = None;
                        self.empty();
                        // The start screen needs the full window back.
                        self.mini_sync();
                        self.toast(&message);
                    }
                }
                8 if self.target.is_some() && self.target == self.playback => {
                    self.loaded = true;
                    self.skipped = None;
                    self.note_restore();
                    refresh = true;
                    self.ended = false;
                    self.mark_file = match &self.source {
                        Some(Source::File(p)) => model::marks_path(p, self.private),
                        _ => None,
                    };
                    // Take the history generation before adding this file to
                    // Recent, so a concurrent clear wins over later saves.
                    self.resume_arm();
                    // Another window may have changed the preferences.
                    if !self.private && !self.mini.prefs_unsaved {
                        self.prefs = model::prefs(false);
                        self.prefs_ui();
                    }
                    self.device_return();
                    if let Some(Source::File(p)) = &self.source
                        && !self.private
                        && self.prefs.history
                    {
                        let p = p.clone();
                        let _ = self.recent_edit(|list| model::recent_first(list, &p));
                        self.recent_try = None;
                        self.recent_ui();
                    }
                    // Resume and saved tracks use the same key, so they go
                    // on when only the bookmarks can't be read.
                    let marks = self.mark_file.as_deref().map(model::read_marks);
                    let marks_lost = matches!(marks, Some(Err(_)));
                    self.marks = marks.and_then(Result::ok).unwrap_or_default();
                    self.ui.choose("aspect", 0);
                    // Speed carries over to the next file, as on Windows.
                    let speed = self.player.number("speed").unwrap_or(1.);
                    self.ui.choose("speed", crate::hold::nearest(speed));
                    // Rebuilt lists keep their selection; a new file starts
                    // at its first chapter and bookmark rows.
                    self.ui.choose("chapters", 0);
                    self.ui.choose("bookmarks", 0);
                    let _ = self.player.set("video-aspect-override", "-1");
                    self.turn = 0;
                    let _ = turn::apply(&self.player, !self.surface.gl(), 0);
                    // Timing offsets belong to one file, as on Windows.
                    self.offsets_reset();
                    // A rejected option must not close the player or drop
                    // the rest of this event batch.
                    if let Err(e) = self.apply_subs().and_then(|()| {
                        self.player
                            .set("loop-file", if self.repeat { "inf" } else { "no" })
                    }) {
                        self.toast(&e);
                    } else if marks_lost {
                        // After "Resumed at", which comes with the position.
                        self.startup_note.get_or_insert_with(|| {
                            "Saved bookmarks for this file could not be read.".into()
                        });
                    }
                    self.ui.show("splash", false);
                    // Paused (or played) from a media key while it opened.
                    if let Some(pause) = self.pause_wanted.take() {
                        let _ = self.player.set("pause", if pause { "yes" } else { "no" });
                    }
                    {
                        self.loop_forget();
                        self.preview_reset();
                    }
                    self.tick();
                    REDRAW.store(true, Ordering::Release);
                }
                // Observed track-list/chapter-list changes (for example a
                // subtitle added after load) and a coalesced event queue.
                22 | 24 if self.loaded && self.target == self.playback => {
                    refresh = true;
                    REDRAW.store(true, Ordering::Release);
                }
                _ => (),
            }
        }
        if refresh && self.loaded {
            self.metadata();
            // After the file's own saved tracks: these were picked now.
            for path in std::mem::take(&mut self.captions_next) {
                self.dialog_for = self.opened;
                if let Err(e) = self.files("add_sub", vec![path]) {
                    self.toast(&e);
                }
            }
        }
        Ok(false)
    }
    fn music_title(&self) -> String {
        model::label(&self.player.get("metadata/by-key/title"))
    }
    /// A file dialog that starts beside the playing file.
    fn file_dialog(&self, op: &str) {
        self.ui.file_dialog(op, self.local(), self.position);
    }
    fn copy_frame(&mut self) {
        let copied = self
            .player
            .frame_bgr0("subtitles")
            .and_then(|(w, h, px)| clip::copy_frame(w, h, &px));
        match copied {
            // Frame Lab's B is a separate player.
            Ok(()) if self.lab.is_some() => self.toast("Video A's frame copied."),
            Ok(()) => self.toast("Frame copied."),
            Err(e) => self.toast(&e),
        }
    }
    fn metadata(&mut self) {
        self.tracks = model::info(&self.player);
        if self.ab.tracks_pending && self.mark_file.is_some() {
            self.tracks_restore();
            self.tracks = model::info(&self.player);
        } else if self.ab.tracks_pending {
            self.ab.tracks_pending = false;
        }
        let t = &self.tracks;
        if !t.video && !t.audio.is_empty() {
            self.ui.show("splash", true);
            self.ui.show("kicker", true);
            self.ui.show("start_mark", false);
            let title = match &self.source {
                Some(Source::File(p)) => file_title(p),
                _ => "Network stream".into(),
            };
            let tagged = self.music_title();
            self.ui
                .label("headline", if tagged.is_empty() { &title } else { &tagged });
            let byline = ["artist", "album"]
                .map(|k| model::label(&self.player.get(&format!("metadata/by-key/{k}"))))
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  ");
            self.ui
                .label("byline", if byline.is_empty() { "Audio" } else { &byline });
        } else {
            self.ui.show("splash", false);
            // Cover art covers the card with the title; name the song above.
            if t.cover {
                let tagged = self.music_title();
                let artist = model::label(&self.player.get("metadata/by-key/artist"));
                if !tagged.is_empty() {
                    self.ui.title(&if artist.is_empty() {
                        tagged
                    } else {
                        format!("{tagged}  ·  {artist}")
                    });
                }
            }
        }
        let audio = t.audio.iter().map(|n| n.label.clone()).collect::<Vec<_>>();
        self.ui.choices(
            "audio",
            if audio.is_empty() {
                vec!["No audio".to_owned()]
            } else {
                audio
            }
            .as_slice(),
            // Audio turned off selects no row rather than the first.
            t.audio.iter().position(|n| n.selected),
        );
        let subtitles = std::iter::once("Off".to_owned())
            .chain(t.subs.iter().map(|n| n.label.clone()))
            .collect::<Vec<_>>();
        self.ui.choices(
            "subs",
            &subtitles,
            Some(t.subs.iter().position(|n| n.selected).map_or(0, |i| i + 1)),
        );
        self.second_ui();
        let mut chapters = t
            .chapters
            .iter()
            .map(|(s, name)| format!("{}   {name}", clock(*s)))
            .collect::<Vec<_>>();
        if chapters.is_empty() {
            chapters.push("No chapters in this file".into());
        }
        let chapter = self
            .ui
            .selection("chapters")
            .filter(|&i| i < chapters.len())
            .unwrap_or(0);
        self.ui.choices("chapters", &chapters, Some(chapter));
        self.update_marks();
        self.availability();
        self.crop_ui();
        // A loaded or newly selected subtitle file.
        self.cue_sync();
        self.mini_sync();
    }
    fn update_marks(&self) {
        let mut labels = self
            .marks
            .iter()
            .map(|v| format!("{}.{:03}", clock(*v as f64 / 1000.), *v % 1000))
            .collect::<Vec<_>>();
        // Keep the chosen row: Delete acts on the selection, and this list
        // is rebuilt whenever the reported duration changes.
        let chosen = self
            .ui
            .selection("bookmarks")
            .filter(|&i| i < self.marks.len())
            .unwrap_or(0);
        if labels.is_empty() {
            labels.push("No saved bookmarks".into());
        }
        self.ui.choices("bookmarks", &labels, Some(chosen));
        self.ui.label(
            "scope",
            if self.private {
                "Private mode · bookmarks are off."
            } else if self.mark_file.is_none() {
                "Bookmarks require a local media file."
            } else {
                "Saved for this cut on this device."
            },
        );
        self.ui
            .enable("add_mark", self.mark_file.is_some() && self.can_seek());
        for id in ["bookmarks", "del_mark", "jump_mark"] {
            self.ui
                .enable(id, !self.marks.is_empty() && self.can_seek());
        }
        let (lo, hi) = self.time_view.limits(self.duration);
        // Bookmarks first: the bar draws at most 100 ticks, and a file with
        // 100+ chapters must not hide them.
        self.ui.marks(
            self.marks
                .iter()
                .map(|v| *v as f64 / 1000.)
                .chain(self.tracks.chapters.iter().map(|n| n.0))
                .filter(|t| (lo..=hi).contains(t)),
        );
    }
    fn queue_ui(&mut self) {
        let titles = self.queue.iter().map(|p| file_title(p)).collect::<Vec<_>>();
        self.queue_view = model::queue_matches(&titles, &self.ui.entry("queue_find"));
        let rows = self
            .queue_view
            .iter()
            .map(|&i| (i, titles[i].clone()))
            .collect::<Vec<_>>();
        let empty = if self.queue.is_empty() {
            "Open files to begin."
        } else {
            "No matching files."
        };
        let left_out = self.ui.queue_list(rows, self.current, empty);
        let mut count = if self.queue_view.len() == self.queue.len() {
            model::count(self.queue.len(), "file", "files")
        } else {
            format!(
                "{} of {}",
                self.queue_view.len(),
                model::count(self.queue.len(), "file", "files")
            )
        };
        if left_out > 0 {
            count.push_str(&format!("  ·  search to find the {left_out} not listed"));
        }
        self.ui.label("queue_count", &count);
        self.ui.enable("save", !self.queue.is_empty());
        self.ui.enable("queue_find", !self.queue.is_empty());
        let after = self.current.map_or(0, |i| i + 1);
        self.ui
            .enable("queue_shuffle", self.queue.len().saturating_sub(after) > 1);
        self.ui
            .enable("queue_repeat", self.queue.len() > 1 || self.queue_repeat);
        self.ui.button_label(
            "queue_repeat",
            if self.queue_repeat {
                "Repeat queue: on"
            } else {
                "Repeat queue: off"
            },
        );
        self.ui
            .enable("queue_up", self.current.is_some_and(|i| i > 0));
        self.ui.enable(
            "queue_down",
            self.current.is_some_and(|i| i + 1 < self.queue.len()),
        );
    }
    /// Moves the playing file one place earlier or later in the queue.
    fn queue_move(&mut self, later: bool) {
        let Some(i) = self.current else { return };
        let j = if later { i + 1 } else { i.wrapping_sub(1) };
        if j < self.queue.len() {
            self.queue.swap(i, j);
            self.current = Some(j);
            self.queue_ui();
            self.availability();
        }
    }
    /// Takes one file out of the queue.
    fn queue_remove(&mut self, i: usize) {
        if i >= self.queue.len() {
            return;
        }
        if self.current == Some(i) {
            if self.source.is_some() {
                self.toast("Choose a different file before removing the playing one.");
                return;
            }
            // It failed to play. The one before counts as current, so Next
            // continues with the file after it.
            self.current = i.checked_sub(1);
        } else {
            self.current = model::queue_without(self.current, i);
        }
        let name = file_title(&self.queue.remove(i));
        self.queue_ui();
        self.availability();
        self.toast(&format!("Removed {name} from the queue."));
    }
    fn deinterlace_set(&mut self, on: bool) {
        self.deinterlace = on;
        let _ = self
            .player
            .set("deinterlace", if on { "yes" } else { "no" });
        self.ui.button_label(
            "deinterlace",
            if on {
                "Deinterlace: on"
            } else {
                "Deinterlace: off"
            },
        );
    }
    fn queue_shuffle(&mut self) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        model::shuffle_after(&mut self.queue, self.current, seed);
        self.queue_ui();
        self.availability();
        self.toast(if self.current.is_some() {
            "Shuffled the files after this one."
        } else {
            "Shuffled the queue."
        });
    }
    fn can_seek(&self) -> bool {
        self.loaded && !self.live && self.duration > 0.
    }
    /// The file after (or before) the playing one, wrapping around when
    /// Repeat queue is on.
    fn neighbor(&self, forward: bool) -> Option<usize> {
        let n = self.queue.len();
        let Some(i) = self.current else {
            return (forward && n > 0).then_some(0);
        };
        let wrap = self.queue_repeat && n > 1;
        match (forward, i) {
            (true, i) if i + 1 < n => Some(i + 1),
            (true, _) => wrap.then_some(0),
            (false, 0) => wrap.then_some(n - 1),
            (false, i) => Some(i - 1),
        }
    }
    /// Desktop media widgets and media keys (MPRIS).
    #[cfg(target_os = "linux")]
    fn mpris_sync(&self) {
        let title = if self.private {
            "Private playback".to_owned()
        } else {
            self.local().map(file_title).unwrap_or_else(|| {
                if self.loaded {
                    "Stream".to_owned()
                } else {
                    String::new()
                }
            })
        };
        mpris::update(mpris::State {
            loaded: self.loaded,
            playing: self.loaded && !self.paused,
            title,
            track: self.opened,
            length: self.duration,
            position: self.position,
            can_next: self.neighbor(true).is_some(),
            can_prev: self.neighbor(false).is_some(),
            can_seek: self.can_seek(),
            volume: self.volume,
            rate: self.player.number("speed").unwrap_or(1.),
            repeat_file: self.repeat,
            repeat_queue: self.queue_repeat,
        });
    }
    fn availability(&self) {
        for id in ["back", "forward", "seek", "repeat"] {
            self.ui.enable(id, self.can_seek());
        }
        self.ui.enable("play", self.loaded);
        self.ui.enable("prev", self.neighbor(false).is_some());
        self.ui.enable("next", self.neighbor(true).is_some());
        self.ui.enable("marks", self.can_seek());
        self.ui.enable("header_lab", self.lab_ready());
        for key in ["chapters", "jump_chapter"] {
            self.ui
                .enable(key, !self.tracks.chapters.is_empty() && self.can_seek());
        }
        // Preferred languages and the sound output are set before a file.
        self.ui.enable("captions", true);
        for id in [
            "add_audio",
            "add_sub",
            "search_subs",
            "sub_earlier",
            "sub_later",
            "sub_shift_prev",
            "sub_shift_next",
            "copy_sub",
            "sub_speed",
        ] {
            self.ui.enable(id, self.loaded && self.tracks.video);
        }
        self.ui.enable("audio", !self.tracks.audio.is_empty());
        self.ui.enable("subs", !self.tracks.subs.is_empty());
        for id in ["turn", "aspect", "reset", "screenshot", "copy_frame"] {
            self.ui.enable(id, self.loaded && self.tracks.video);
        }
        self.ui.enable("copy_time", self.can_seek());
        self.ui
            .enable("reveal", self.loaded && self.local().is_some());
        self.ui
            .enable("add_following", self.loaded && self.local().is_some());
        self.ui.enable("speed", self.loaded && !self.live);
    }
    fn tick(&mut self) {
        self.sleep_tick();
        if self.tone.sync(&self.player, !self.surface.gl()) {
            self.toast("Couldn't tone map this HDR video, so colours may look washed out.");
        }
        {
            self.resume_tick();
            self.preview_poll();
            self.look_sync();
            self.decode_tick();
            self.update_poll();
            // Moving pictures only: not cover art or a still image.
            self.awake.set(
                self.loaded
                    && !self.paused
                    && !self.ended
                    && self.tracks.video
                    && !self.tracks.cover
                    && !self.tracks.still,
            );
            #[cfg(target_os = "linux")]
            self.mpris_sync();
        }
        if self.toast_until.is_some_and(|t| t < Instant::now()) {
            self.toast_until = None;
            self.ui.show("toast", false);
        }
        self.fullscreen_follow();
        self.mini_follow();
        if self.fullscreen
            && self.loaded
            && !self.paused
            && self.tracks.video
            && !self.ui.busy()
            && self.last_motion.elapsed() > Duration::from_secs(3)
        {
            self.ui.show("top", false);
            self.ui.show("bottom", false);
            if !std::mem::replace(&mut self.pointer_hidden, true) {
                self.ui.pointer(false);
            }
        } else if self.pointer_hidden && (self.ui.busy() || !self.fullscreen || !self.loaded) {
            self.pointer_show();
        }
        if !self.loaded {
            return;
        }
        if self
            .copy_after
            .is_some_and(|at| !self.player.flag("seeking") || at.elapsed().as_secs() >= 5)
        {
            self.copy_after = None;
            self.copy_frame();
        }
        let was_ready = self.can_seek();
        let newlive = matches!(self.source, Some(Source::Stream(_)))
            && (!self.player.flag("seekable") || self.player.flag("partially-seekable"));
        let duration = if newlive {
            0.
        } else {
            self.player.number("duration").unwrap_or_default().max(0.)
        };
        let new_position = self.player.number("time-pos").unwrap_or_default().max(0.);
        if self.live != newlive || self.duration != duration {
            self.live = newlive;
            self.duration = duration;
            {
                self.time_view = Default::default();
            }
            self.ui.bounds("seek", 0., duration.max(0.01), 1., 5.);
            self.ui.label(
                "duration",
                if self.live {
                    "Live".to_string()
                } else {
                    clock(duration)
                }
                .as_str(),
            );
            self.ui.show("seek", !newlive);
            self.ui.show("rejoin", newlive);
            self.availability();
            self.update_marks();
            // The A-B buttons need a known length.
            self.loop_ui();
        }
        self.position = self.landed(new_position);
        self.position_label();
        // Right after the duration is known, so the file doesn't play a
        // moment from the start before jumping to the saved time.
        self.resume_restore();
        if self.can_seek() {
            let (lo, hi) = self.time_view.limits(self.duration);
            self.ui.value("seek", self.position.clamp(lo, hi.max(lo)));
        }
        self.zoom_tick();
        if !was_ready && self.can_seek() {
            self.availability();
        }
        let paused = self.player.flag("pause");
        if self.paused != paused {
            self.paused = paused;
            self.ui.icon(
                "play",
                if paused { glyphs::PLAY } else { glyphs::PAUSE },
                20,
            );
            if paused {
                self.motion();
            }
        }
        let loading = self.player.flag("paused-for-cache");
        let badge = if loading {
            "Buffering"
        } else if self.private {
            "Private"
        } else if self.paused {
            "Paused"
        } else {
            ""
        };
        self.ui.show("badge", !badge.is_empty());
        self.ui.label("badge", badge);
        let chapter = self
            .tracks
            .chapters
            .partition_point(|n| n.0 <= self.position);
        if chapter > 0 && self.ui.selection("chapters") != Some(chapter - 1) {
            self.ui.choose("chapters", chapter - 1);
        }
        self.intro = if self.can_seek() {
            model::intro(
                &self.tracks.chapters,
                self.position,
                self.duration,
                self.tracks.chapter_boundaries_reliable,
            )
        } else {
            None
        };
        let mut skip_label = "Skip intro".to_string();
        if self.can_seek() {
            self.scenes_load();
            if self.intro.is_none() && !self.scenes_previewing() {
                self.intro = self.intro_skip_target();
            }
            if self.intro.is_none() {
                match self.scene_cue() {
                    Ok(Some((to, label))) => {
                        self.intro = Some(to);
                        skip_label = label;
                    }
                    Ok(None) => {}
                    Err(why) => self.toast(&why),
                }
            }
            self.next_up = false;
            // Preferences: run past an intro once per file.
            if self.prefs.skip_intros
                && !self.paused
                && skip_label == "Skip intro"
                && let Some(to) = self.intro
                && self.intro_auto_skipped != Some(to)
            {
                self.intro_auto_skipped = Some(to);
                match self.seek(to) {
                    Ok(()) => self.toast("Skipped the intro."),
                    Err(e) => self.toast(&e),
                }
                self.intro = None;
            }
            if self.intro.is_none() && self.credits_reached() {
                match self.credits_cue() {
                    Some((_, Some(to))) => {
                        self.credits_skipped = true;
                        match self.seek(to) {
                            Ok(()) => self.toast("Skipped the credits."),
                            Err(e) => self.toast(&e),
                        }
                    }
                    Some((_, None)) if self.prefs.auto_next => {
                        if let Some(next) = self.neighbor(true) {
                            self.credits_skipped = true;
                            self.finish_at_credits(next);
                            return;
                        }
                    }
                    _ => {}
                }
            }
            if self.intro.is_none()
                && let Some((label, to)) = self.credits_cue()
            {
                skip_label = label;
                self.intro = to;
                self.next_up = to.is_none();
            }
        }
        self.intro_ui();
        let shown = self.intro.is_some() || self.next_up;
        if shown {
            self.ui.button_label("skip", &skip_label);
        }
        self.ui.show("skip", shown);
        self.cue_follow();
        let eof = self.player.flag("eof-reached") && !self.player.flag("seeking");
        // An end-of-file sleep timer consumes this end: stay on this file.
        let played = eof && !self.stepped.get();
        // Files just picked are still being read: they play next, not the
        // queue. If nothing comes of them, the queue goes on.
        let opening = self.pending.is_some() && !self.pending_append;
        let slept = played && !self.ended && self.sleep_at_end_reached();
        if played
            && !slept
            && !opening
            && !self.ended
            // A comparison holds A's last frame beside B, as on Windows.
            && self.lab.is_none()
            && self.lab_pending.is_none()
            && !self.repeat
            && self.prefs.auto_next
            && self.current.is_some()
            && let Some(next) = self.neighbor(true)
        {
            self.advance(next, 0);
        }
        self.ended = eof && (self.ended || slept || !opening);
        // Last, and only once nothing else is being said, such as where a
        // file resumed.
        if self.loaded
            && self.toast_until.is_none()
            && (self.live || !self.ab.resume)
            && let Some(note) = self.startup_note.take()
        {
            self.toast(&note);
        }
    }
    fn audio_ui(&self) {
        self.ui.name(
            "mute",
            if self.muted {
                "Unmute  ·  M"
            } else {
                "Mute  ·  M"
            },
        );
        self.ui.value("volume", self.volume);
        self.ui.label("percent", &format!("{:.0}%", self.volume));
        self.ui.icon(
            "mute",
            if self.muted || self.volume == 0. {
                glyphs::MUTED
            } else if self.volume < 40. {
                glyphs::QUIET
            } else {
                glyphs::SPEAKER
            },
            18,
        );
    }
    fn color_subs(&mut self, color: Color) -> Result<(), String> {
        if self.caption_color != color {
            self.player.set("sub-color", &color.option())?;
            self.caption_color = color;
            if model::save_caption_color(self.private, color).is_err() {
                self.toast("Color changed for this session. Could not save the preference.");
            }
        }
        if let Some(i) = Color::ALL.iter().position(|v| *v == color) {
            self.ui.choose("caption_color", i);
        }
        Ok(())
    }
    /// The Recent files list and the start screen's Continue button.
    fn recent_ui(&mut self) {
        let recent = self.recent.borrow().clone();
        let mut names = vec!["Open a recent file…".to_owned()];
        names.extend(recent.iter().map(|r| {
            let p = &r.path;
            let folder = p
                .parent()
                .and_then(|d| d.file_name())
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default();
            let title = model::file_title(p);
            if folder.is_empty() {
                title
            } else {
                format!("{title}  ·  {folder}")
            }
        }));
        self.ui.choices("recent", &names, Some(0));
        self.ui.enable("recent", !recent.is_empty());
        self.ui.enable("clear_recent", !recent.is_empty());
        self.ui.show("recent_heading", !self.private);
        self.ui.show("recent_row", !self.private);
        // As on Windows: the newest file with a place to continue from.
        match self.prefs.continuation(&recent) {
            Some((i, at)) => {
                let full = model::file_title(&recent[i].path);
                let mut title: String = full.chars().take(40).collect();
                if full.chars().count() > 40 {
                    title.push('…');
                }
                self.ui.button_label(
                    "start_continue",
                    &format!(
                        "Continue at {}  ·  {title}",
                        crate::review_notes::stamp(at, false)
                    ),
                );
                self.ui.show("start_continue", true);
            }
            None => self.ui.show("start_continue", false),
        }
    }
    fn recent_open(&mut self, i: usize) -> Result<(), String> {
        let Some(p) = self.recent.borrow().get(i).map(|r| r.path.clone()) else {
            return Ok(());
        };
        self.ui.dismiss();
        self.recent_try = Some(p.clone());
        self.files("open", vec![p])
    }
    fn recent_continue(&mut self) -> Result<(), String> {
        let at = self.prefs.continuation(&self.recent.borrow());
        match at {
            Some((i, _)) => self.recent_open(i),
            None => Ok(()),
        }
    }
    /// Use the chosen sound output again once it is back (plugged in,
    /// switched on), as on Windows.
    fn device_return(&mut self) {
        if !self.audio_wanted.is_empty()
            && self.player.get("audio-device") != self.audio_wanted
            && self
                .player
                .audio_devices()
                .iter()
                .any(|(n, _)| *n == self.audio_wanted)
        {
            let _ = self.player.set("audio-device", &self.audio_wanted);
        }
    }
    /// Fill the Sound output list; "auto" reads as the system default.
    fn devices_ui(&mut self) {
        self.device_return();
        self.audio_devices = self.player.audio_devices();
        let mut now = self.player.get("audio-device");
        // Show a chosen output that is away as the choice it still is, so
        // picking System default really changes it.
        let wanted = &self.audio_wanted;
        if !wanted.is_empty() && !self.audio_devices.iter().any(|(n, _)| n == wanted) {
            let away = "Your chosen output (not connected)".to_owned();
            self.audio_devices.push((wanted.clone(), away));
            now.clone_from(wanted);
        }
        let names: Vec<&str> = self
            .audio_devices
            .iter()
            .map(|(n, d)| {
                if n == "auto" {
                    "System default"
                } else {
                    d.as_str()
                }
            })
            .collect();
        let at = self.audio_devices.iter().position(|(n, _)| *n == now);
        self.ui.choices("audio_device", &names, at);
        self.ui.enable("audio_device", self.audio_devices.len() > 1);
    }
    fn sub_ui(&self) {
        self.ui.value("size", self.size);
        self.ui.label("size_text", &format!("{:.0}%", self.size));
        self.ui.value("subpos", self.subpos);
        self.ui.label("pos_text", &format!("{:.0}%", self.subpos));
    }
    fn apply_subs(&self) -> Result<(), String> {
        self.player
            .set("sub-scale", &(self.size / 100.).to_string())?;
        self.player.set("sub-pos", &self.subpos.to_string())?;
        self.sub_ui();
        Ok(())
    }
    /// Playback goes on from here, so reaching the end counts again.
    fn play_resumes(&self) {
        self.stepped.set(false);
    }
    fn pointer_show(&mut self) {
        if std::mem::take(&mut self.pointer_hidden) {
            self.ui.pointer(true);
        }
    }
    fn motion(&mut self) {
        self.pointer_show();
        self.last_motion = Instant::now();
        self.ui.show("top", true);
        self.ui.show("bottom", true);
    }
    fn fullscreen(&mut self) {
        if !self.fullscreen {
            self.mini_before_fullscreen();
        }
        self.fullscreen = !self.fullscreen;
        self.ui.fullscreen(self.fullscreen);
        self.fullscreen_icon();
        self.motion();
    }
    fn fullscreen_icon(&self) {
        self.ui.icon(
            "full",
            if self.fullscreen {
                glyphs::WINDOWED
            } else {
                glyphs::FULLSCREEN
            },
            18,
        );
    }
    /// Follows the desktop's own fullscreen shortcut, menu or (on a Mac)
    /// green button, so the bars, icon and Esc keep matching the window.
    fn fullscreen_follow(&mut self) {
        let now = self.ui.window_fullscreen();
        if now == std::mem::replace(&mut self.wm_fullscreen, now) || now == self.fullscreen {
            return;
        }
        self.fullscreen = now;
        self.fullscreen_icon();
        self.motion();
    }
    /// The place to show and to step on from: mpv's own, or the target of a
    /// seek it hasn't finished.
    fn landed(&mut self, reported: f64) -> f64 {
        match self.aim {
            // Playback may have run on a little since it arrived.
            Some((to, since))
                if !(to - 0.5..to + 1.5).contains(&reported)
                    && since.elapsed() < Duration::from_secs(2) =>
            {
                to
            }
            _ => {
                self.aim = None;
                reported
            }
        }
    }
    fn seek(&mut self, at: f64) -> Result<(), String> {
        if self.can_seek() {
            if self.player.flag("pause") {
                self.stepped.set(true);
            }
            let at = at.clamp(0., self.duration);
            self.player
                .command(&["seek", &at.to_string(), "absolute+exact"])?;
            // A held arrow key steps on from here, not from the last tick.
            self.position = at;
            self.aim = Some((at, Instant::now()));
        }
        Ok(())
    }
    /// Remember volume and caption size when they changed; Private mode
    /// writes nothing.
    fn levels_save(&mut self) {
        let now = model::Levels {
            volume: self.volume,
            caption_size: self.size,
        };
        if now != self.levels && model::save_levels(self.private, now).is_ok() {
            self.levels = now;
        }
    }
    /// The same while playing: written on the saving thread.
    fn levels_later(&mut self) {
        let now = model::Levels {
            volume: self.volume,
            caption_size: self.size,
        };
        if now != self.levels {
            self.levels = now;
            let private = self.private;
            self.saver.later(Box::new(move || {
                let _ = model::save_levels(private, now);
            }));
        }
    }
    fn volume(&mut self, v: f64) -> Result<(), String> {
        let v = v.round().clamp(0., 150.);
        // As on Windows: changing the volume unmutes, and going past 100%
        // warns once.
        if self.muted && v > 0. && v != self.volume {
            self.player.set("mute", "no")?;
            self.muted = false;
        }
        if v > 100. && !std::mem::replace(&mut self.boost_warned, true) {
            self.toast("Over 100% can be loud or clip.");
        }
        self.player.set("volume", &v.to_string())?;
        self.volume = v;
        self.audio_ui();
        Ok(())
    }
    fn mark(&mut self, add: bool) -> Result<(), String> {
        if !self.can_seek() {
            return Ok(());
        }
        let Some(path) = &self.mark_file else {
            return Err("Bookmarks need local media outside Private mode.".into());
        };
        let at = if add {
            (self.player.number("time-pos").unwrap_or(self.position) * 1000.).round() as u64
        } else {
            let Some(&t) = self
                .ui
                .selection("bookmarks")
                .and_then(|i| self.marks.get(i))
            else {
                return Ok(());
            };
            t
        };
        self.marks = model::edit_marks(path, at, add)
            .map_err(|_| "Could not save bookmarks. Existing marks are unchanged.")?;
        self.update_marks();
        if add && let Ok(i) = self.marks.binary_search(&at) {
            self.ui.choose("bookmarks", i);
        }
        self.toast(if add {
            "Bookmark saved."
        } else {
            "Bookmark removed."
        });
        Ok(())
    }
    fn files(&mut self, op: &str, paths: Vec<PathBuf>) -> Result<(), String> {
        let Some(path) = paths.first() else {
            return Ok(());
        };
        // A dialog stays open while playback moves on: never attach its
        // answer to the next file.
        if self.dialog_for != self.opened
            && matches!(
                op,
                "screenshot"
                    | "add_sub"
                    | "add_audio"
                    | "compare"
                    | "scene_import"
                    | "scene_export"
                    | "export_notes"
                    | "export_srt"
            )
        {
            return Err("A different file started while the dialog was open. Try again.".into());
        }
        // As on Windows: one subtitle file dropped or opened on a playing
        // video is added to it instead of replacing the queue.
        let op = if op == "open" && paths.len() == 1 && media::is_local_caption(path) {
            if !self.loaded || !self.tracks.video {
                return Err("Open a video before adding subtitles.".into());
            }
            "add_sub"
        } else {
            op
        };
        match op {
            "compare" => self.lab_open(path.clone())?,
            "scene_import" => self.scenes_import(path)?,
            "whisper_cli" | "whisper_model" => self.autosub_chose(op, path)?,
            "export_notes" => self.notes_export(path)?,
            "export_srt" => self.autosub_export(path)?,
            "add_audio" => self.audio_add(path)?,
            "scene_export" => self.scenes_export(path)?,
            "add_sub" => {
                if !media::is_local_caption(path) {
                    return Err("Choose a local subtitle file.".into());
                }
                // Search re-reads a file loaded again after an edit.
                self.cue_expect_reload();
                self.player.command(&[
                    "sub-add",
                    path.to_str().ok_or("Invalid subtitle filename.")?,
                    "select",
                ])?;
                self.captions_show();
                self.toast("Subtitles added.");
            }
            "save" => {
                // A name ending in .m3u8 saves a playlist other players read.
                let (path, data) = if media::extension(path, &["m3u8", "m3u"]) {
                    let data = media::encode_playlist(&self.queue);
                    (path.to_path_buf(), data)
                } else {
                    let path = model::save_name(path, "fioqueue")?;
                    (path, media::encode_queue(&self.queue))
                };
                let data = data.map_err(|e| e.to_string())?;
                fs::write(path, data).map_err(|_| "Could not save the queue.")?;
                self.toast("Queue saved.");
            }
            "screenshot" => {
                if !path.is_absolute() {
                    return Err("Choose a local folder.".into());
                }
                let path = model::save_name(path, "png")?;
                self.player.command(&[
                    "screenshot-to-file",
                    path.to_str().ok_or("Invalid filename.")?,
                    "subtitles",
                ])?;
                self.toast("Frame saved.");
            }
            _ => self.scan(paths, op == "append"),
        }
        Ok(())
    }
    fn handle(&mut self, action: Action) -> Result<bool, String> {
        if self.fullscreen {
            self.motion();
        }
        match action {
            Action::Close | Action::Click("quit") => {
                {
                    self.resume_save();
                    self.notes_recover();
                }
                // B's picture must go while the window still exists.
                self.lab_close();
                self.levels_save();
                self.saver.flush();
                clip::keep();
                return Ok(true);
            }
            Action::Move => self.motion(),
            Action::WideHeader(wide) => {
                self.ui.show("queue_label", wide);
                self.ui.show("header_lab", wide);
            }
            Action::Picture(steps, x, y, w, h) => self.picture_zoom(steps, x, y, w, h),
            Action::PanStart => self.pan_from = self.pan,
            Action::Pan(dx, dy, w, h) => self.picture_pan(dx, dy, w, h),
            Action::Hover(at) => self.preview_hover(at),
            Action::Zoom(fraction, ticks, pan) => self.zoom_wheel(fraction, ticks, pan),
            Action::Vol(v) => self.volume(self.volume + f64::from(v))?,
            Action::Files(op, paths) => self.files(op, paths)?,
            Action::Slide(name, v) => match name {
                "volume" => self.volume(v)?,
                "seek" => self.seek(v)?,
                "seek_by" => self.seek(self.position + v)?,
                "size" => {
                    self.size = v.round().clamp(50., 220.);
                    self.apply_subs()?;
                }
                "subpos" => {
                    self.subpos = v.round().clamp(10., 100.);
                    self.apply_subs()?;
                }
                "lab_divider" => self.lab_divider(v),
                "bright" => self.look_brightness(v),
                _ => (),
            },
            Action::Select(name, i) => match name {
                "recent" => {
                    if i > 0 {
                        self.ui.choose("recent", 0);
                        self.recent_open(i - 1)?;
                    }
                }
                "audio_device" => {
                    if let Some((device, about)) = self.audio_devices.get(i).cloned() {
                        let label = if device == "auto" {
                            "the system default".to_owned()
                        } else {
                            about
                        };
                        if self.player.set("audio-device", &device).is_err() {
                            self.toast("Couldn't switch to that sound output.");
                            self.devices_ui();
                        } else {
                            self.audio_wanted = if device == "auto" {
                                String::new()
                            } else {
                                device
                            };
                            self.devices_ui();
                            if model::save_audio_device(self.private, &self.audio_wanted).is_err() {
                                self.toast("Changed for this session. Could not save it.");
                            } else {
                                self.toast(&format!("Sound plays through {label}."));
                            }
                        }
                    }
                }
                "alang" | "slang" => {
                    if let Some(lang) = crate::languages::Lang::from_index(i) {
                        let audio = name == "alang";
                        let before = self.languages;
                        if audio {
                            self.languages.audio = lang;
                        } else {
                            self.languages.subtitles = lang;
                        }
                        if self.languages != before {
                            self.player.set(name, lang.mpv())?;
                            if model::save_languages(self.private, self.languages).is_err() {
                                self.toast("Changed for this session. Could not save it.");
                            } else {
                                self.toast(&format!("{}.", lang.chosen_message(audio)));
                            }
                        }
                    }
                }
                "sub_speed" => {
                    if let Some((label, v)) = media::SUBTITLE_SPEEDS.get(i) {
                        self.player.set("sub-speed", &format!("{v:.6}"))?;
                        self.toast(&format!("Subtitles: {}", label.to_lowercase()));
                    }
                }
                "caption_color" => {
                    if let Some(&color) = Color::ALL.get(i) {
                        self.color_subs(color)?;
                    }
                }
                "items" => {
                    if i < self.queue.len() {
                        self.open_index(i, false)?
                    }
                }
                "queue_remove" => self.queue_remove(i),
                "scene_warnings" => self.scenes_mode(i),
                "chapters" => {
                    if let Some((t, _)) = self.tracks.chapters.get(i) {
                        self.seek(*t)?;
                        self.ui.dismiss();
                    }
                }
                // Picking a bookmark only selects it: Go jumps, Delete
                // removes it without moving playback first.
                "bookmarks" => {}
                "aspect" => {
                    if let Some(v) = ASPECT.get(i) {
                        self.player.set("video-aspect-override", v)?;
                    }
                }
                "speed" => {
                    // A speed chosen while D is held stays after release.
                    {
                        self.hold = None;
                    }
                    if let Some(v) = SPEEDS.get(i) {
                        self.player.set("speed", &v.to_string())?;
                        // A desktop media widget can set it too.
                        self.ui.choose("speed", i);
                    }
                }
                "audio" => {
                    if let Some(track) = self.tracks.audio.get(i) {
                        self.player.set("aid", &track.id.to_string())?;
                    }
                }
                "subs2" => self.second_select(i)?,
                "subs" => {
                    if i == 0 {
                        self.player.set("sid", "no")?;
                    } else if let Some(track) = self.tracks.subs.get(i - 1) {
                        self.player.set("sid", &track.id.to_string())?;
                        self.captions_show();
                    }
                }
                "sleep" => self.sleep_select(i),
                "cue_results" => self.cue_play(Some(i))?,
                _ => (),
            },
            Action::Click(op) => match op {
                "raise" => self.ui.present(),
                "escape" if self.fullscreen => self.fullscreen(),
                "full" => self.fullscreen(),
                "start_open" => self.file_dialog("open"),
                "start_continue" => self.recent_continue()?,
                "clear_recent" => {
                    if !self.history_clear() {
                        self.toast("Could not clear recent files.");
                    } else {
                        self.toast("Recent files cleared.");
                    }
                    self.recent_ui();
                }
                // Ctrl+S and Ctrl+C reach here even while the button is disabled.
                "screenshot" | "copy_frame" if !(self.loaded && self.tracks.video) => {}
                // The clock is ahead of the picture during a seek.
                "copy_frame" if self.player.flag("seeking") => {
                    self.copy_after = Some(Instant::now());
                }
                "copy_frame" => self.copy_frame(),
                // L reaches here even while the button is disabled.
                "compare" if !self.lab_ready() => {
                    self.toast("Open a video first, then compare it with another.");
                }
                "open" | "folder" | "append" | "save" | "screenshot" | "add_sub" | "compare"
                | "scene_import" | "scene_export" | "export_notes" | "export_srt" | "add_audio" => {
                    self.dialog_for = self.opened;
                    self.file_dialog(op)
                }
                "time_mode" => {
                    self.remaining = !self.remaining;
                    self.position_label();
                }
                // G: type a time to jump to, as on Windows.
                "goto" if self.can_seek() => {
                    self.ui.set_entry("goto_text", &clock(self.position));
                    self.ui.show("goto_error", false);
                    self.ui.pop("goto");
                }
                "goto_go" => {
                    let text = self.ui.entry("goto_text");
                    match media::parse_time(&text) {
                        Some(t) if t <= self.duration => {
                            self.ui.dismiss();
                            self.seek(t)?;
                        }
                        Some(_) => {
                            self.ui.label(
                                "goto_error",
                                &format!("This file is {} long.", clock(self.duration)),
                            );
                            self.ui.show("goto_error", true);
                        }
                        None => {
                            self.ui.label(
                                "goto_error",
                                "Use hours:minutes:seconds, minutes:seconds or seconds.",
                            );
                            self.ui.show("goto_error", true);
                        }
                    }
                }
                "start_stream" | "stream" => {
                    self.ui.show("stream_error", false);
                    self.ui.pop("stream");
                }
                "connect" => match media::StreamUrl::parse(&self.ui.address()) {
                    Ok(url) => {
                        self.ui.clear_address();
                        self.open(Source::Stream(url), None, false)?;
                    }
                    Err(e) => {
                        self.ui.label("stream_error", e);
                        self.ui.show("stream_error", true);
                    }
                },
                "rejoin" if self.live => {
                    if let Some(Source::Stream(s)) = &self.source {
                        self.open(Source::Stream(s.clone()), None, self.paused)?;
                    }
                }
                "more" | "settings_menu" => {
                    self.hwdec_label();
                    if op == "settings_menu" {
                        self.ui.page("more", "settings");
                    }
                    self.ui.pop("more");
                }
                "queue" | "help" | "about" => self.ui.pop(op),
                "about_license" | "about_parts" | "about_source" => self.about_open(op),
                "add_following" => self.add_following(),
                "sub_shift_prev" => self.sub_step(false)?,
                "sub_shift_next" => self.sub_step(true)?,
                "copy_sub" => self.sub_copy(),
                "replay_gain" => self.replay_gain_toggle()?,
                "stereo" => self.stereo_toggle()?,
                "copy_time" => {
                    if self.can_seek() {
                        let at = self.player.number("time-pos").unwrap_or(self.position);
                        let at = media::exact_time(at);
                        clip::copy_text(&at);
                        self.toast(&format!("Copied {at}"));
                    }
                }
                "paste" => match ui::pasted() {
                    Some(ui::Pasted::Files(files)) => self.files("open", files)?,
                    Some(ui::Pasted::Text(text)) => {
                        let path = text
                            .strip_prefix("file://")
                            .and_then(|_| url::Url::parse(&text).ok()?.to_file_path().ok())
                            .unwrap_or_else(|| PathBuf::from(&text));
                        if path.is_absolute() {
                            self.files("open", vec![path])?;
                        } else if let Ok(url) = media::StreamUrl::parse(&text) {
                            self.open(Source::Stream(url), None, false)?;
                        } else {
                            return Err("Copy a file or a web address first, then paste it.".into());
                        }
                    }
                    None => self.toast("Nothing to open on the clipboard."),
                },
                "marks" | "chapters_menu" if self.can_seek() => {
                    self.note_unhold();
                    self.notes_ui();
                    if op == "chapters_menu" {
                        self.ui.page("marks", "chapters");
                    }
                    self.ui.pop("marks");
                }
                "captions" | "subs_menu" | "audio_menu" => {
                    self.devices_ui();
                    match op {
                        "subs_menu" => self.ui.page("captions", "subs"),
                        "audio_menu" => self.ui.page("captions", "audio"),
                        _ => (),
                    }
                    self.ui.pop("captions");
                }
                "shift_left" | "shift_right" => {
                    let left = op == "shift_left";
                    // Shift+arrow moves the Frame Lab wipe, otherwise seeks
                    // 30 s, as on Windows. Page Up/Down change file.
                    let moved = self.lab_step_divider(if left { -0.02 } else { 0.02 });
                    if !moved {
                        self.seek(self.position + if left { -30. } else { 30. })?;
                    }
                }
                "speed_down" | "speed_up" if self.loaded && !self.live => {
                    {
                        self.hold = None;
                    }
                    let now = self.player.number("speed").unwrap_or(1.);
                    // At either end, still say where speed is.
                    let v = crate::hold::step(now, op == "speed_up").unwrap_or(now);
                    self.player.set("speed", &v.to_string())?;
                    self.ui.choose("speed", crate::hold::nearest(v));
                    self.toast(&format!("Speed {}", crate::hold::speed_label(v)));
                }
                "prev" => {
                    if let Some(i) = self.neighbor(false) {
                        self.open_index(i, false)?
                    }
                }
                "next" => {
                    if let Some(i) = self.neighbor(true) {
                        self.open_index(i, false)?
                    }
                }
                "queue_repeat" if self.queue.len() > 1 || self.queue_repeat => {
                    self.queue_repeat = !self.queue_repeat;
                    self.queue_ui();
                    self.availability();
                    self.toast(if !self.queue_repeat {
                        "Repeat queue off."
                    } else if self.repeat {
                        "Repeat queue on. Repeat file still takes priority."
                    } else {
                        "Repeat queue on. Starts another pass after the last file."
                    });
                }
                "deinterlace" if self.loaded && self.tracks.video && !self.tracks.still => {
                    self.deinterlace_set(!self.deinterlace);
                    self.toast(if self.deinterlace {
                        "Deinterlace on for this file."
                    } else {
                        "Deinterlace off."
                    });
                }
                "deinterlace" => self.toast("Open a video first."),
                // A click on the picture; Frame Lab, stills and audio-only
                // files keep their own click behaviour. At the end, the first
                // press of a double-click would start the file over.
                "picture_click" => {
                    let lab = self.lab.is_some();
                    if self.loaded
                        && !self.ended
                        && self.tracks.video
                        && !lab
                        && (self.duration > 0. || self.live)
                    {
                        self.handle(Action::Click("play"))?;
                    }
                }
                "play" if self.loaded => {
                    self.play_resumes();
                    if self.ended {
                        self.seek(0.)?;
                        self.stepped.set(false);
                        self.player.set("pause", "no")?;
                    } else {
                        self.player.command(&["cycle", "pause"])?;
                    }
                }
                // Still opening: a file dialog here would replace it.
                "play" if self.source.is_some() => {}
                "play" => self.file_dialog("open"),
                // Desktop media controls say which state they want, so two
                // of them asking at once can't cancel each other out.
                "media_play" | "media_pause" if self.loaded => {
                    let pause = op == "media_pause";
                    if !pause {
                        self.play_resumes();
                        if self.ended {
                            self.seek(0.)?;
                            self.stepped.set(false);
                        }
                    }
                    self.player.set("pause", if pause { "yes" } else { "no" })?;
                }
                "media_play" | "media_pause" if self.source.is_some() => {
                    self.pause_wanted = Some(op == "media_pause");
                }
                "repeat" if self.can_seek() => {
                    self.player
                        .set("loop-file", if self.repeat { "no" } else { "inf" })?;
                    self.repeat = !self.repeat;
                    self.ui.repeat(self.repeat);
                    self.sleep_repeat_changed();
                }
                "sleep_badge" => self.sleep_cancel(true),
                "sleep_menu" => self.ui.pop_sleep(),
                "crop_detect" => self.crop_detect(),
                "crop_apply" => self.crop_apply()?,
                "crop_reset" => self.crop_reset()?,
                "audio_earlier" => self.nudge("audio-delay", -0.05)?,
                "audio_later" => self.nudge("audio-delay", 0.05)?,
                "sub_key_earlier" | "sub_key_later" if self.loaded => {
                    if self.player.number("sid").is_some_and(|v| v > 0.) {
                        let step = if op == "sub_key_later" { 0.1 } else { -0.1 };
                        self.nudge("sub-delay", step)?;
                        let now = self.player.number("sub-delay").unwrap_or_default();
                        self.toast(&format!("Subtitle delay {now:+.1} s"));
                    } else {
                        self.toast("Turn on subtitles to change their timing.");
                    }
                }
                "sub_earlier" => self.nudge("sub-delay", -0.1)?,
                "sub_later" => self.nudge("sub-delay", 0.1)?,
                "pin" => self.pin(),
                "search_subs" => self.cue_open(),
                "cue_filter" => self.cue_results(),
                "cue_play" => self.cue_play(None)?,
                "cue_copy" => self.cue_copy(),
                "queue_filter" => self.queue_ui(),
                "queue_shuffle" => self.queue_shuffle(),
                "queue_up" => self.queue_move(false),
                "queue_down" => self.queue_move(true),
                "hide_subs" if self.loaded => self.captions_toggle()?,
                "mute" => {
                    self.player
                        .set("mute", if self.muted { "no" } else { "yes" })?;
                    self.muted = !self.muted;
                    self.audio_ui();
                }
                "back" => self.seek(self.position - self.seek_step())?,
                "forward" => self.seek(self.position + self.seek_step())?,
                "home" => self.seek(0.)?,
                "chapter_prev" | "chapter_next" if self.can_seek() => {
                    let forward = op == "chapter_next";
                    if self.tracks.chapters.is_empty() {
                        self.toast("This file has no chapters.");
                    } else {
                        match crate::chapter_meta::step(
                            &self.tracks.chapters,
                            self.position,
                            forward,
                        ) {
                            Some((at, name)) => {
                                let name = name.trim();
                                let label = if name.is_empty() {
                                    model::clock(at)
                                } else {
                                    name.to_owned()
                                };
                                self.seek(at)?;
                                self.toast(&format!("Chapter: {label}"));
                            }
                            None if forward => self.toast("This is the last chapter."),
                            None => self.seek(0.)?,
                        }
                    }
                }
                tenth if tenth.starts_with("tenth") && self.can_seek() => {
                    if let Ok(n) = tenth[5..].parse::<u8>() {
                        self.seek(self.duration * f64::from(n) / 10.)?;
                    }
                }
                "reveal" => {
                    if let Some(file) = self.local().map(Path::to_path_buf) {
                        self.ui.dismiss();
                        if !reveal::show(&file, self.ui.w("window")) {
                            self.toast("Couldn't open the folder.");
                        }
                    }
                }
                "sub_prev" | "sub_next" if self.can_seek() && !self.tracks.still => {
                    // Previous or next subtitle line.
                    if self.player.number("sid").is_some_and(|v| v > 0.) {
                        let step = if op == "sub_prev" { "-1" } else { "1" };
                        self.aim = None;
                        self.player.command(&["sub-seek", step])?;
                    } else {
                        self.toast("Turn on subtitles to jump between lines");
                    }
                }
                "frame_back" if self.can_seek() => {
                    self.stepped.set(true);
                    self.player.command(&["frame-back-step"])?;
                }
                "frame_forward" if self.can_seek() => {
                    self.stepped.set(true);
                    self.player.command(&["frame-step"])?;
                }
                "skip" if self.next_up => {
                    self.next_up = false;
                    self.ui.show("skip", false);
                    if let Some(next) = self.current.and(self.neighbor(true)) {
                        self.finish_at_credits(next);
                    }
                }
                "skip" => {
                    if let Some(end) = self.intro {
                        self.seek(end)?;
                        self.ui.show("skip", false);
                    }
                }
                "turn" => {
                    // A crop is measured for the unrotated picture, and a
                    // zoomed spot would swap axes; start both again.
                    self.crop_forget();
                    self.picture_reset();
                    self.turn = (self.turn + 90) % 360;
                    turn::apply(&self.player, !self.surface.gl(), self.turn)?;
                }
                "reset" => {
                    self.player.set("video-aspect-override", "-1")?;
                    self.turn = 0;
                    turn::apply(&self.player, !self.surface.gl(), 0)?;
                    self.ui.choose("aspect", 0);
                    self.crop_forget();
                    self.picture_reset();
                }
                "reset_sub" => {
                    self.size = 100.;
                    self.subpos = 100.;
                    self.apply_subs()?;
                    self.color_subs(Color::White)?;
                }
                "hwdec" => self.hwdec_toggle()?,
                "dialogue" => self.dialogue_toggle()?,
                "zoom_reset" => self.zoom_reset(),
                "hdr_measure" => self.hdr_click(),
                "decode" => self.decode_toggle(),
                "compact" => self.compact_toggle(),
                "pref_next" | "pref_history" | "pref_resume" | "pref_skip_intros"
                | "pref_skip_credits" | "pref_long_seek" => self.prefs_toggle(op),
                "update" => self.update_click(),
                "look_cinema" => self.look_cinema(),
                "look_reset" => self.look_reset(),
                "autosub" => self.autosub_click()?,
                "add_note" => self.note_add()?,
                "edit_note" if self.loaded => self.note_edit(),
                "note_now" if self.loaded => self.note_now(),
                "note_cancel" if self.loaded => self.note_cancel(),
                "loop_a" if self.loaded => self.loop_start()?,
                "loop_b" if self.loaded => self.loop_end()?,
                "loop_clear" => {
                    self.loop_forget();
                    self.toast("Loop cleared.");
                }
                "jump_note" => self.note_go()?,
                "del_note" => self.note_remove(),
                "lab_note" if self.loaded => self.note_begin(),
                "note_changed" if self.loaded => self.note_changed(),
                // Key repeat sends more presses; only the first one counts.
                "hold_start"
                    if self.hold.is_none() && self.loaded && !self.paused && self.lab.is_none() =>
                {
                    let previous = self.player.number("speed").unwrap_or(1.);
                    if crate::hold::faster(previous, 2.).is_some() {
                        self.player.set("speed", "2")?;
                        self.hold = Some(previous);
                        self.toast("2× while D is held");
                    }
                }
                "hold_end" => {
                    if let Some(previous) = self.hold.take() {
                        self.player.set("speed", &previous.to_string())?;
                        // A file that opened meanwhile listed 2×.
                        self.ui.choose("speed", crate::hold::nearest(previous));
                        self.toast(&format!("Speed {}", crate::hold::speed_label(previous)));
                    }
                }
                "scene_cancel" => self.scenes_cancel(),
                "scene_replace" => self.scenes_accept()?,
                "scene_go" => self.scenes_go()?,
                "scene_remove" => self.scenes_remove()?,
                "scene_start" => self.scenes_mark_start(),
                "scene_end" => self.scenes_mark_end()?,
                "scopes" => {
                    self.ui.dismiss();
                    self.scopes_toggle();
                }
                "lab_mode" => self.lab_toggle_mode()?,
                "lab_b_back" => self.lab_frame(-1.),
                "lab_b_fwd" => self.lab_frame(1.),
                "lab_b_minus" => self.lab_nudge(-0.010),
                "lab_b_plus" => self.lab_nudge(0.010),
                "lab_reset" => self.lab_reset(),
                "zero" if self.lab.is_some() => self.lab_reset(),
                "zero" => {
                    if self.zoom > 0. {
                        self.picture_reset();
                        self.toast("Zoom 100%");
                    }
                }
                "lab_swap" => self.lab_swap()?,
                "lab_close" => self.lab_close(),
                "intro_find" => self.intro_find(),
                "intro_chapter" => self.intro_from_chapter(),
                "intro_use" => self.intro_use(),
                "intro_clear" => self.intro_clear(),
                "intro_cancel" => self.intro_cancel(),
                "jump_chapter" => {
                    if let Some((t, _)) = self
                        .ui
                        .selection("chapters")
                        .and_then(|i| self.tracks.chapters.get(i))
                    {
                        self.seek(*t)?;
                        self.ui.dismiss();
                    }
                }
                "jump_mark" => {
                    if let Some(t) = self
                        .ui
                        .selection("bookmarks")
                        .and_then(|i| self.marks.get(i))
                    {
                        self.seek(*t as f64 / 1000.)?;
                        self.ui.dismiss();
                    }
                }
                "add_mark" => self.mark(true)?,
                "del_mark" => self.mark(false)?,
                _ => (),
            },
        }
        Ok(false)
    }
}
