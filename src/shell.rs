//! UI thread only. Modal windows and child controls can re-enter the parent
//! procedure. Never keep a raw mutable App pointer in window user data.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    chrome::*,
    core::{self, Settings, parse_time, stamp, title},
    dialog::{self, Pick},
    engine::{self, Command, Engine, Info, Notice, State},
    workspace::{self, Journal, Queue},
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW, SystemServices::SS_BLACKRECT},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
mod actions;
mod announce;
mod autosub_ui;
mod crop_ui;
mod cue_search;
mod decode;
mod hold_speed;
mod hud;
mod intro_scan;
mod lab_drop;
mod layout;
mod legal;
mod mini;
mod pair;
mod picture_ui;
mod platform;
mod popup;
mod pq_ui;
mod presentation;
mod preview;
mod review_close;
mod scopes_ui;
mod session;
mod sleep;
mod timeline;
mod tool;
mod viewing_ui;
mod windows_pin;
mod windows_transport;
pub use platform::run;
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn mutate<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}
fn inspect<R>(f: impl FnOnce(&App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow().ok()?.as_ref().map(f))
}
#[derive(Copy, Clone, Eq, PartialEq)]
enum Drawer {
    None,
    Queue,
    Lab,
    Doctor,
    Preferences,
    Network,
    Updates,
    Shortcuts,
    Help,
    About,
    Licenses,
    ReviewExit,
    Picture,
    Sound,
    Framing,
    Captions,
    Scenes,
    Scopes,
    Decode,
    Transcript,
    Crop,
    Advanced,
}
#[derive(Copy, Clone)]
enum Drag {
    Divider,
    Time(f64),
    Volume,
    Pan(i32, i32, f64, f64),
}
pub struct Launch {
    pub owned: bool,
    pub software: bool,
    pub private: bool,
    pub paused: bool,
    pub mute: bool,
    pub files: Vec<PathBuf>,
    pub compare: Option<PathBuf>,
}
struct Comparison {
    path: PathBuf,
    engine: Engine,
    state: State,
    ready: bool,
    loaded: bool,
    offset: f64,
    wipe: bool,
    divider: f64,
    requested: Option<f64>,
    last: Option<f64>,
    outside: bool,
    transport: pair::PairTransport,
    seen: Instant,
    sent_speed: f64,
    audio_selected: bool,
}
struct Job {
    rx: Receiver<(core::ScannedFiles, usize, Option<String>)>,
    append: bool,
    paused: bool,
    continue_pick: bool,
    /// Keep only the files after this one ("Add next files from folder").
    after: Option<PathBuf>,
    captions: Vec<PathBuf>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
const REPAINT: u32 = WM_APP + 5;
const SEARCH_DONE: u32 = WM_APP + 6;
const PICK: u32 = WM_APP + 7;
const POPUP: u32 = WM_APP + 8;
const MODE_SYNC: u32 = WM_APP + 9;
const UPDATE_DONE: u32 = WM_APP + 10;
const OPEN_FOLDER: usize = 310;
const ADD_CAPTION: usize = 311;
const SCREENSHOT: usize = 312;
const CLEAR: usize = 313;
const HISTORY: usize = 314;
const AUTONEXT: usize = 315;
const EXPORT_REVIEW: usize = 339;
const ACCEL: usize = 316;
const SUB_OFF: usize = 317;
const DELAY_UP: usize = 318;
const DELAY_DOWN: usize = 319;
const SCALE_UP: usize = 320;
const SCALE_DOWN: usize = 321;
const LOOP: usize = 322;
const CHAPTERS: usize = 323;
const HELP: usize = 324;
const RESET_ZOOM: usize = 325;
const QUIT: usize = 326;
const EXPORT_FOLDER: usize = 327;
const NOTES_DEL: usize = 328;
const AUTOFOCUS: usize = 329;
const GO_START: usize = 330;
const GO_TO_TIME: usize = 461;
const SHOW_IN_FOLDER: usize = 331;
const COPY_FRAME: usize = 335;

const SAVE_QUEUE: usize = 332;
const LOAD_QUEUE: usize = 333;
const RECENT: usize = 334;

const REMOVE_LOOP: usize = 336;
const MARK_A: usize = 337;
const MARK_B: usize = 338;
use crate::hold::SPEEDS;
const RATE: usize = 500;
const AUD: usize = 600;
const CAP: usize = 800;
const FILES: usize = 1000;
const CHAP: usize = 1100;
const DUAL_MENU: usize = 340;
const DUAL_OFF: usize = 341;
const DUAL_EARLY: usize = 342;
const DUAL_LATE: usize = 343;
const DUAL_TRACK: usize = 1700;
const ADD_AUDIO: usize = 344;
const AUDIO_EARLY: usize = 345;
const AUDIO_LATE: usize = 346;
const AUDIO_SYNC_RESET: usize = 347;
const ROTATE: usize = 348;
const RESET_ROTATION: usize = 349;
const DEINTERLACE: usize = 350;
const CONTEXT_MENU: usize = 351;
const TIMELINE_MENU: usize = 352;
const TL_GO: usize = 353;
const TL_ZOOM_IN: usize = 354;
const TL_ZOOM_OUT: usize = 355;
const TL_PAN_BACK: usize = 356;
const TL_PAN_FWD: usize = 357;
const TL_RESET: usize = 358;
const TL_MARK_START: usize = 359;
const TL_MARK_END: usize = 360;
const TL_PLAY_LOOP: usize = 361;
const OPEN_STREAM: usize = 362;
const STOP_STREAM: usize = 363;
const CHECK_UPDATES: usize = 364;
const MEDIA_MENU: usize = 365;
const PLAYBACK_MENU: usize = 366;
const CAPTION_DELAY_RESET: usize = 367;
const TOP_DELAY_RESET: usize = 368;
const CAPTION_SIZE_RESET: usize = 369;
const PICTURE_WINDOW: usize = 370;
const SOUND_WINDOW: usize = 371;
const FRAME_WINDOW: usize = 372;
const HELP_CENTER: usize = 373;
const REVIEW_MENU: usize = 374;
const QUEUE_ORDER_MENU: usize = 375;
const CAPTION_TUNING: usize = 376;
const AUDIO_SYNC_MENU: usize = 377;
const PREVIEW_TOGGLE: usize = 378;
const ASPECT_MENU: usize = 379;
const ASPECT_ORIGINAL: usize = 380;
const ASPECT_CLASSIC: usize = 381;
const ASPECT_WIDE: usize = 382;
const ASPECT_SCOPE: usize = 383;
const ASPECT_SQUARE: usize = 384;
const CAPTIONS_WINDOW: usize = 385;
const BOOKMARKS_MENU: usize = 386;
const BOOKMARK_ADD: usize = 387;
const BOOKMARK_REMOVE_MENU: usize = 388;
const SCENE_MENU: usize = 389;
const SCENE_IMPORT: usize = 390;
const SCENE_UNLOAD: usize = 391;
const SCENE_OFF: usize = 392;
const SCENE_ASK: usize = 393;
const SCENE_AUTO: usize = 394;
const SCENE_EDITOR: usize = 395;
const SCENE_KIND_WARNING: usize = 396;
const SCENE_KIND_INTRO: usize = 397;
const SCENE_KIND_ACTION: usize = 398;
const SCOPES_WINDOW: usize = 399;
const CAPTION_COLOR: usize = 400;
const INTRO_MARK: usize = 420;
const INTRO_FIND: usize = 421;
const INTRO_CANCEL: usize = 422;
const INTRO_REVIEW: usize = 423;
const PIN_WINDOW: usize = 424;
const INTRO_FROM_CHAPTER: usize = 425;
const SLEEP_MENU: usize = 430;
const SLEEP_OFF: usize = 431;
const SLEEP_END: usize = 432;
const SLEEP_EXTEND: usize = 433;
const SLEEP_PRESET: usize = 434;
const SUB_SEARCH: usize = 441;
const CROP_WINDOW: usize = 442;
const AUTOSUB: usize = 443;
const AUTOSUB_CLI: usize = 444;
const AUTOSUB_MODEL: usize = 445;
const TBM_GETPOS: u32 = WM_USER;
const DECODE_TOOL: usize = 418;
const TOGGLE_CAPTIONS: usize = 419;
const BOOKMARK_JUMP: usize = 1900;
const BOOKMARK_REMOVE: usize = 1950;
/// Preferred audio and subtitle language submenus and their rows.
const ALANG_MENU: usize = 446;
const SLANG_MENU: usize = 447;
const ALANG: usize = 2000;
const SLANG: usize = 2050;
/// Sound output submenu and its rows (at most 64).
const DEVICE_MENU: usize = 448;
const DEVICE: usize = 2100;
const ADD_FOLLOWING: usize = 449;
const SUB_STEP_NEXT: usize = 450;
const SUB_STEP_PREV: usize = 451;
const COPY_SUB_LINE: usize = 452;
const COPY_FRAME_SUBS: usize = 453;
const SCREENSHOT_SUBS: usize = 454;
const REPLAY_GAIN: usize = 455;
const COPY_TIME: usize = 456;
const STEREO_MIX: usize = 457;
const SAVE_PLAYLIST: usize = 458;
/// Subtitle speed submenu and its rows.
const SUB_SPEED_MENU: usize = 459;
const EXPORT_SRT: usize = 460;
const SUB_SPEED: usize = 2200;

const ETIP: usize = 1;
const TIMER_CLOSE: usize = 2;
const TIMER_HUD: usize = 3;
const TIMER_NATIVE_TRANSPORT: usize = 4;
enum UpdateReply {
    Checked(Result<crate::update::Check, &'static str>),
    Downloaded(Result<Box<crate::update::install::Installer>, &'static str>),
}
#[derive(Default)]
struct UpdateProgress {
    percent: std::sync::atomic::AtomicU64,
    cancelled: std::sync::atomic::AtomicBool,
}
struct App {
    hwnd: HWND,
    video: HWND,
    video_b: HWND,
    tip: HWND,
    tool: tool::Tool,
    dpi: i32,
    w: i32,
    h: i32,
    drawer: Drawer,
    boost_warned: bool,
    shape: presentation::Shape,
    aspect: presentation::Shape,
    captions_hidden: bool,
    /// Sound outputs (mpv name, description) and the one in use.
    audio_devices: Vec<(String, String)>,
    audio_device: String,
    /// The outputs as the open menu listed them: the list can change while
    /// a menu is open, and a row must pick what it showed.
    device_menu: std::cell::RefCell<Vec<(String, String)>>,
    /// Per-file track memory: waiting for the first track list, the
    /// file's own choice as it opened, and what is saved for it now.
    tracks_pending: bool,
    tracks_auto: Option<crate::track_memory::Tracks>,
    tracks_saved: crate::track_memory::Tracks,
    aspect_sent: presentation::Shape,
    viewing: viewing_ui::Viewing,
    scopes: scopes_ui::Scopes,
    decode: decode::View,
    hdr: pq_ui::HdrView,
    intro_scan: intro_scan::IntroScan,
    autosub: autosub_ui::Autosub,
    cues: cue_search::Cues,
    crop: crop_ui::CropView,
    sleep: sleep::Sleep,
    /// Speed to restore when the hold-for-2x key is released.
    hold_speed: Option<f64>,
    picture: crate::picture::Recipe,
    picture_sent: crate::picture::Recipe,
    picture_problem: Option<&'static str>,
    full: Option<WINDOWPLACEMENT>,
    pin_window: bool,
    hud: hud::Hud,
    mini: bool,
    expanded_size: Option<(i32, i32)>,
    mini_size: Option<(i32, i32)>,
    expand_on_restore: bool,
    moving: bool,
    /// Preferences › Advanced paused this video when Fio was minimized.
    paused_for_minimize: bool,
    /// The file just loaded and may have done so behind a minimized window.
    minimize_check: bool,
    engine: Engine,
    state: State,
    a_seen: Instant,
    /// When resume and preferences were last saved during playback.
    checkpoint_at: Instant,
    info: Info,
    ready: bool,
    loaded: bool,
    closing: bool,
    dead: bool,
    hardware: bool,
    audio_reconnect: Option<u64>,
    private: bool,
    owned: bool,
    settings: Settings,
    queue: Queue,
    queue_finish: workspace::QueueFinish,
    stream: Option<crate::media::StreamUrl>,
    live_clock: timeline::LiveClock,
    rejoin_pause: Option<bool>,
    source_generation: u64,
    source_identity: Option<core::Identity>,
    native_transport: windows_transport::WindowsTransport,
    taskbar_created: u32,
    update_task: Option<Receiver<UpdateReply>>,
    update_offer: Option<crate::update::Offer>,
    update_page: Option<crate::update::public::ReleasePage>,
    update_message: String,
    update_ready: Option<crate::update::install::Installer>,
    update_progress: Option<std::sync::Arc<UpdateProgress>>,
    pending_update_install: bool,
    journal: Journal,
    initial_b: Option<PathBuf>,
    /// Subtitle files opened together with a video, for when it has loaded.
    captions_next: Vec<PathBuf>,
    lab_drop: lab_drop::State,
    demo: Option<[PathBuf; 2]>,
    job: Option<Job>,
    compare: Option<Comparison>,
    retiring: Option<Engine>,
    drag: Option<Drag>,
    hover: Option<f64>,
    preview: preview::Preview,
    time_view: timeline::Timeline,
    toast: Option<String>,
    fail: Option<String>,
    loading: bool,
    skip_current_history: bool,
    repeat: bool,
    queue_repeat: bool,
    pan: (f64, f64),
    last_scrub: Option<Instant>,
    mark: (Option<f64>, Option<f64>),
    last_fps_width: i32,
    /// Set while a file the queue moved on to is opening: how many
    /// unplayable ones it passed over to get there.
    advanced: Option<usize>,
    /// Hour and minute this file ends, as the clock's tooltip says.
    clock_ends: std::cell::Cell<Option<(u16, u16)>>,
    painted_transport: [i64; 4],
    resume_preloaded: Option<f64>,
    /// The identity `resume_preloaded` was saved for; confirmed on load.
    resume_identity: Option<core::Identity>,
    unsaved: std::collections::HashSet<PathBuf>,
    return_from_review_exit: Option<Drawer>,
    /// Volume steps from wheel notches not applied yet: touchpads and
    /// smooth-scroll mice send fractions of a notch.
    wheel_volume: f64,
    /// File whose bookmarks `viewing.reading` holds, so opening a menu does
    /// not touch a sleeping network drive again for the same file.
    bookmarks_for: Option<(PathBuf, core::Identity)>,
    /// The last click on the picture toggled pause (a double-click undoes it).
    click_toggled: bool,
    /// The last seek sent and when, until the engine reports it landed.
    seek_target: Option<(f64, std::time::Instant)>,
    review_exit_error: Option<&'static str>,
    legal_tab: legal::Tab,
}
/// A time of day the way this PC writes it, such as 22:41 or 10:41 PM.
fn short_time((hour, minute): (u16, u16)) -> String {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, Globalization};
    let time = SYSTEMTIME {
        wHour: hour,
        wMinute: minute,
        ..unsafe { std::mem::zeroed() }
    };
    let mut text = [0u16; 32];
    let n = unsafe {
        Globalization::GetTimeFormatEx(
            null(),
            Globalization::TIME_NOSECONDS,
            &time,
            null(),
            text.as_mut_ptr(),
            text.len() as i32,
        )
    };
    if n > 1 {
        String::from_utf16_lossy(&text[..n as usize - 1])
    } else {
        format!("{hour:02}:{minute:02}")
    }
}
impl App {
    fn show_demo(&self) -> bool {
        self.demo.is_some()
            && !self.loading
            && !self.loaded
            && self.fail.is_none()
            && !self.dead
            && self.job.is_none()
    }
    fn select_update_channel(&mut self, channel: crate::update::Channel) {
        if self.update_task.is_some() || self.settings.update_channel == channel {
            return;
        }
        self.settings.update_channel = channel;
        self.update_offer = None;
        self.update_page = None;
        self.update_message.clear();
        self.update_ready = None;
        if !self.private && self.settings.write().is_err() {
            self.update_message =
                "Could not save the release channel. It applies only to this session.".into();
        }
        self.layout();
    }
    fn update_job(&mut self, offer: Option<crate::update::Offer>) {
        let channel = self.settings.update_channel;
        if self.update_task.is_some()
            || self.closing
            || self.private
            || offer
                .as_ref()
                .is_some_and(|o| o.channel != channel || !crate::update::install::is_installed())
        {
            return;
        }
        let (send, receive) = mpsc::channel();
        self.update_task = Some(receive);
        self.update_progress = offer
            .as_ref()
            .map(|_| std::sync::Arc::new(UpdateProgress::default()));
        let status = self.update_progress.clone();
        self.update_message = if offer.is_some() {
            "Downloading the verified installer… 0%".into()
        } else {
            self.update_offer = None;
            self.update_page = None;
            self.update_ready = None;
            format!("Checking GitHub Releases for {} builds…", channel.label())
        };
        self.layout();
        let window = self.hwnd as usize;
        thread::spawn(move || {
            let result = if let (Some(offer), Some(status)) = (offer, status) {
                use std::sync::atomic::Ordering::Relaxed;
                let mut last_notice = Instant::now();
                UpdateReply::Downloaded(
                    crate::update::install::download(offer, |received, total| {
                        if status.cancelled.load(Relaxed) {
                            return Err(std::io::ErrorKind::Interrupted.into());
                        }
                        status.percent.store(
                            (received.saturating_mul(100) / total.max(1)).min(100),
                            Relaxed,
                        );
                        if last_notice.elapsed() >= std::time::Duration::from_millis(120) {
                            last_notice = Instant::now();
                            unsafe {
                                PostMessageW(window as _, UPDATE_DONE, 0, 0);
                            }
                        }
                        Ok(())
                    })
                    .map(Box::new),
                )
            } else {
                UpdateReply::Checked(crate::update::check(channel))
            };
            if send.send(result).is_ok() {
                unsafe {
                    PostMessageW(window as _, UPDATE_DONE, 0, 0);
                }
            }
        });
    }
    fn cancel_update(&mut self) {
        if let Some(status) = &self.update_progress {
            status
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.update_message = "Cancelling download…".into();
            self.layout_tool();
        }
    }
    fn ctrl(&self, id: usize) -> HWND {
        let parent = self.control_host(id);
        if parent.is_null() {
            null_mut()
        } else {
            unsafe { GetDlgItem(parent, id as i32) }
        }
    }
    /// The playing local file, if any (not a stream).
    fn playing_file(&self) -> Option<&std::path::Path> {
        if self.stream.is_some() || !self.loaded {
            return None;
        }
        self.queue
            .current
            .and_then(|i| self.queue.files.get(i))
            .map(PathBuf::as_path)
    }
    fn cmd(&self, args: &[&str]) {
        self.engine.run(args);
    }
    fn set(&self, name: &str, s: &str) {
        self.cmd(&["set", name, s]);
    }
    fn name(&self, id: usize, label: &str) {
        unsafe {
            let h = self.ctrl(id);
            let prior = text(h);
            if prior != label {
                let update_tip =
                    id != CLOCK || prior.ends_with(" elapsed") != label.ends_with(" elapsed");
                let value = wide(label);
                SetWindowTextW(h, value.as_ptr());
                if !update_tip {
                    InvalidateRect(h, null(), 0);
                    return;
                }
                let mut caption = if id == CLOCK {
                    self.clock_tip()
                } else {
                    wide(label.trim_end_matches('›').trim_end())
                };
                // A settings row already shows all of its text.
                if !GetPropW(h, CARD_ROW).is_null() && id != SOUND_OUTPUT {
                    caption = wide("");
                }
                self.set_tip(id, &mut caption);
                InvalidateRect(h, null(), 0);
            }
        }
    }
    fn clock_tip(&self) -> Vec<u16> {
        if self.live_timeline() {
            return wide("Elapsed playback time. This live stream cannot be scrubbed.");
        }
        let hint = "Go to a time (G). In fullscreen, switch between time played and time left.";
        match self.clock_ends.get() {
            Some(at) => wide(&format!("Ends at {}. {hint}", short_time(at))),
            None => wide(hint),
        }
    }
    /// Keeps "Ends at 22:41" on the clock's tooltip right.
    fn sync_clock_tip(&self) {
        let ends = (self.loaded && !self.info.still && !self.live_timeline())
            .then(|| {
                crate::media::time_to_end(
                    self.state.position,
                    self.state.duration,
                    self.state.speed,
                )
            })
            .flatten()
            .map(|left| {
                let now = unsafe {
                    let mut t = std::mem::zeroed();
                    windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
                    t
                };
                let now = u32::from(now.wHour) * 3600
                    + u32::from(now.wMinute) * 60
                    + u32::from(now.wSecond);
                let minute = (now + left as u32) / 60 % (24 * 60);
                ((minute / 60) as u16, (minute % 60) as u16)
            });
        if self.clock_ends.replace(ends) != ends {
            unsafe { self.set_tip(CLOCK, &mut self.clock_tip()) };
        }
    }
    unsafe fn set_tip(&self, id: usize, caption: &mut [u16]) {
        let tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as _,
            hwnd: self.control_host(id),
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            uId: self.ctrl(id) as _,
            lpszText: caption.as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(self.tip, TTM_UPDATETIPTEXTW, 0, &tool as *const _ as _);
    }
    fn repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn partial(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            InvalidateRect(self.hwnd, &rect(self.dpi, x, y, w, h), 0);
        }
    }
    fn footer(&self) {
        if self.full.is_none() {
            self.partial(0, self.h - 96, self.w + 2, 98);
        } else if self.hud_open() {
            unsafe { InvalidateRect(self.hud.hwnd, null(), 0) };
        }
    }
    fn notify(&mut self, s: impl Into<String>) {
        let text = s.into();
        announce::say(self.hwnd, &text);
        self.toast = Some(text);
        unsafe {
            SetTimer(self.hwnd, ETIP, 3600, None);
        }
        self.partial(0, 0, self.w, 60);
        if self.full.is_some() && !self.closing {
            self.hud_reveal(false);
            unsafe {
                InvalidateRect(self.hud.hwnd, null(), 0);
            }
        }
        self.repaint_tool();
    }
}
