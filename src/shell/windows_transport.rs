//! App-scoped Windows media controls and Explorer thumbnail transport.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use windows::{
    Foundation::TimeSpan,
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Win32::{
        Foundation::HWND as ComWindow,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            WinRT::{
                ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize,
                RoUninitialize,
            },
        },
        UI::Shell::{
            ITaskbarList3, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, THB_FLAGS, THB_ICON,
            THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBF_HIDDEN, THUMBBUTTON, TaskbarList,
        },
    },
    core::{HSTRING, factory},
};

pub(super) const MEDIA_COMMAND: u32 = WM_APP + 31;
/// The media flyout's seek bar: wParam is the position in ms.
pub(super) const MEDIA_SEEK: u32 = WM_APP + 32;
pub(super) const THUMB_CLICKED: usize = 0x1800;
const FIRST_THUMB: usize = 29_000;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Play = 1,
    Pause,
    Toggle,
    Previous,
    Next,
    Stop,
    Forward,
    Rewind,
}
impl Action {
    pub(super) fn from_message(k: usize) -> Option<Self> {
        Some(match k {
            1 => Self::Play,
            2 => Self::Pause,
            3 => Self::Toggle,
            4 => Self::Previous,
            5 => Self::Next,
            6 => Self::Stop,
            7 => Self::Forward,
            8 => Self::Rewind,
            _ => return None,
        })
    }
    pub(super) fn from_app_command(lparam: isize) -> Option<Self> {
        use windows_sys::Win32::System::SystemServices::*;
        Some(match ((lparam as u32) >> 16) & 0x0fff {
            APPCOMMAND_MEDIA_PLAY => Self::Play,
            APPCOMMAND_MEDIA_PAUSE => Self::Pause,
            APPCOMMAND_MEDIA_PLAY_PAUSE => Self::Toggle,
            APPCOMMAND_MEDIA_PREVIOUSTRACK => Self::Previous,
            APPCOMMAND_MEDIA_NEXTTRACK => Self::Next,
            APPCOMMAND_MEDIA_STOP => Self::Stop,
            APPCOMMAND_MEDIA_FAST_FORWARD => Self::Forward,
            APPCOMMAND_MEDIA_REWIND => Self::Rewind,
            _ => return None,
        })
    }
    pub(super) fn from_thumb(id: usize) -> Option<Self> {
        Some(match id.checked_sub(FIRST_THUMB)? {
            0 => Self::Previous,
            1 => Self::Toggle,
            2 => Self::Next,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Snapshot {
    generation: u64,
    has_media: bool,
    audio: bool,
    motion: bool,
    playing: bool,
    next: bool,
    previous: bool,
    /// Whole seconds played and the file's length (0 when unknown or live),
    /// for the taskbar progress bar and the media flyout's seek bar.
    seconds: u32,
    length: u32,
}
impl Snapshot {
    /// Everything but the moving position.
    fn still(self) -> Self {
        Self { seconds: 0, ..self }
    }
}

#[derive(Default)]
pub(super) struct WindowsTransport {
    pub timer_started: bool,
    pub ready: bool,
    session: Option<Session>,
    thumb: Option<ThumbnailPipe>,
}
impl WindowsTransport {
    pub fn active(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.enabled.load(Ordering::Acquire))
    }
    pub fn stop(&mut self) {
        self.session.take();
        self.thumb.take();
    }
}

struct Session {
    tx: mpsc::Sender<Option<Snapshot>>,
    last: Option<Snapshot>,
    enabled: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}
impl Session {
    fn start(hwnd: HWND, private: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(false));
        let flag = enabled.clone();
        let closed = Arc::new(AtomicBool::new(false));
        let cancelled = closed.clone();
        let handle = hwnd as usize;
        let _ = thread::Builder::new()
            .name("fio-windows-media".into())
            .spawn(move || {
                let _ = register(handle, private, rx, &flag, cancelled);
                flag.store(false, Ordering::Release);
            });
        Self {
            tx,
            last: None,
            enabled,
            closed,
        }
    }
    fn update(&mut self, state: Snapshot) {
        if self.last != Some(state) {
            self.last = Some(state);
            let _ = self.tx.send(Some(state));
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // After this UI drops its sender, the worker exits even if it hasn't started yet.
        self.closed.store(true, Ordering::Release);
        self.enabled.store(false, Ordering::Release);
        let _ = self.tx.send(None);
    }
}

fn register(
    handle: usize,
    private: bool,
    updates: Receiver<Option<Snapshot>>,
    enabled: &Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
) -> windows::core::Result<()> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    if closed.load(Ordering::Acquire) {
        return Ok(());
    }
    let factory = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let media: SystemMediaTransportControls =
        unsafe { factory.GetForWindow(ComWindow(handle as _))? };
    let generation = Arc::new(AtomicU64::new(0));
    let button_generation = generation.clone();
    let accept_buttons = enabled.clone();
    let callback_closed = closed.clone();
    let handler = TypedEventHandler::<
        SystemMediaTransportControls,
        SystemMediaTransportControlsButtonPressedEventArgs,
    >::new(move |_, args| {
        if callback_closed.load(Ordering::Acquire) || !accept_buttons.load(Ordering::Acquire) {
            return Ok(());
        }
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        let action = match args.Button()? {
            Button::Play => Action::Play,
            Button::Pause => Action::Pause,
            Button::Previous => Action::Previous,
            Button::Next => Action::Next,
            Button::Stop => Action::Stop,
            Button::FastForward => Action::Forward,
            Button::Rewind => Action::Rewind,
            _ => return Ok(()),
        };
        let id = button_generation.load(Ordering::Acquire);
        // Never use the HWND or the player from a COM callback thread.
        unsafe { PostMessageW(handle as _, MEDIA_COMMAND, action as usize, id as isize) };
        Ok(())
    });
    let token = media.ButtonPressed(&handler)?;
    let seek_generation = generation.clone();
    let seek_enabled = enabled.clone();
    let seek_closed = closed.clone();
    let seek_handler = TypedEventHandler::<
        SystemMediaTransportControls,
        PlaybackPositionChangeRequestedEventArgs,
    >::new(move |_, args| {
        if seek_closed.load(Ordering::Acquire) || !seek_enabled.load(Ordering::Acquire) {
            return Ok(());
        }
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        // TimeSpan counts 100 ns ticks.
        let ms = (args.RequestedPlaybackPosition()?.Duration / 10_000).max(0) as usize;
        let id = seek_generation.load(Ordering::Acquire);
        unsafe { PostMessageW(handle as _, MEDIA_SEEK, ms, id as isize) };
        Ok(())
    });
    let seek_token = media.PlaybackPositionChangeRequested(&seek_handler)?;
    let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
    let result = (|| {
        let mut known_type = None;
        for message in updates {
            let Some(state) = message else { break };
            if closed.load(Ordering::Acquire) {
                break;
            }
            let live = state.motion && state.has_media;
            generation.store(state.generation, Ordering::Release);
            if !live {
                enabled.store(false, Ordering::Release);
                media.SetIsEnabled(false)?;
                media.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
                continue;
            }
            if known_type != Some(state.audio) {
                let display = media.DisplayUpdater()?;
                display.ClearAll()?;
                // Windows can show this outside the player, including on the
                // lock screen. No paths, filenames, tags, cover art or URLs.
                let title = HSTRING::from(if private {
                    "Private playback"
                } else {
                    "Fio Player"
                });
                if state.audio {
                    display.SetType(MediaPlaybackType::Music)?;
                    display.MusicProperties()?.SetTitle(&title)?;
                } else {
                    display.SetType(MediaPlaybackType::Video)?;
                    display.VideoProperties()?.SetTitle(&title)?;
                }
                display.Update()?;
                known_type = Some(state.audio);
            }
            media.SetIsPlayEnabled(true)?;
            media.SetIsPauseEnabled(true)?;
            media.SetIsStopEnabled(true)?;
            media.SetIsNextEnabled(state.next)?;
            media.SetIsPreviousEnabled(state.previous)?;
            media.SetIsFastForwardEnabled(state.length > 0)?;
            media.SetIsRewindEnabled(state.length > 0)?;
            let span = |secs: u32| TimeSpan {
                Duration: i64::from(secs) * 10_000_000,
            };
            timeline.SetStartTime(span(0))?;
            timeline.SetMinSeekTime(span(0))?;
            timeline.SetEndTime(span(state.length))?;
            timeline.SetMaxSeekTime(span(state.length))?;
            timeline.SetPosition(span(state.seconds.min(state.length)))?;
            media.UpdateTimelineProperties(&timeline)?;
            media.SetPlaybackStatus(if state.playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            })?;
            media.SetIsEnabled(true)?;
            crate::startup::mark("native_media_session_enabled");
            enabled.store(true, Ordering::Release);
        }
        Ok(())
    })();
    enabled.store(false, Ordering::Release);
    let _ = media.RemoveButtonPressed(token);
    let _ = media.RemovePlaybackPositionChangeRequested(seek_token);
    let _ = media.SetIsEnabled(false);
    let _ = media.SetPlaybackStatus(MediaPlaybackStatus::Closed);
    result
}

enum ThumbnailCommand {
    State(Snapshot),
    ExplorerRestarted,
}
struct ThumbnailPipe {
    tx: mpsc::Sender<ThumbnailCommand>,
    last: Option<Snapshot>,
    closed: Arc<AtomicBool>,
}
impl ThumbnailPipe {
    fn start(hwnd: HWND) -> Self {
        let (tx, rx) = mpsc::channel();
        let closed = Arc::new(AtomicBool::new(false));
        let stop = closed.clone();
        let handle = hwnd as usize;
        // Explorer calls may enter a nested COM message loop. Never make
        // them from the Win32 UI while it holds the current App borrow.
        let _ = thread::Builder::new()
            .name("fio-explorer-toolbar".into())
            .spawn(move || unsafe {
                if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
                    return;
                }
                let mut tracker = Thumbnail::default();
                let mut latest = None;
                for event in rx {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    match event {
                        ThumbnailCommand::ExplorerRestarted => tracker.reset(),
                        ThumbnailCommand::State(state) => latest = Some(state),
                    }
                    if let Some(state) = latest {
                        tracker.update(handle as HWND, state);
                    }
                }
                drop(tracker);
                RoUninitialize();
            });
        Self {
            tx,
            last: None,
            closed,
        }
    }
    fn update(&mut self, state: Snapshot) {
        if self.last != Some(state) {
            self.last = Some(state);
            let _ = self.tx.send(ThumbnailCommand::State(state));
        }
    }
    fn reset(&self) {
        let _ = self.tx.send(ThumbnailCommand::ExplorerRestarted);
    }
}
impl Drop for ThumbnailPipe {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

#[derive(Default)]
struct Thumbnail {
    shell: Option<ITaskbarList3>,
    installed: bool,
    last: Option<Snapshot>,
    tries: u8,
    icons: [HICON; 4],
}
impl Thumbnail {
    fn reset(&mut self) {
        self.installed = false;
        self.shell = None;
        self.last = None;
        self.tries = 0;
    }
    fn update(&mut self, hwnd: HWND, state: Snapshot) {
        if self.last == Some(state) || self.tries >= 4 || (!self.installed && !state.has_media) {
            return;
        }
        if self.installed && self.last.map(Snapshot::still) == Some(state.still()) {
            // Only the position moved: the buttons stay as they are.
            self.progress(hwnd, state);
            self.last = Some(state);
            return;
        }
        unsafe {
            if self.shell.is_none() {
                let Ok(shell) =
                    CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                else {
                    self.tries += 1;
                    return;
                };
                if shell.HrInit().is_err() {
                    self.tries += 1;
                    return;
                }
                self.shell = Some(shell);
            }
            for (shape, icon) in self.icons.iter_mut().enumerate() {
                if icon.is_null() {
                    *icon = make_icon(shape);
                }
            }
            if self.icons.iter().any(|i| i.is_null()) {
                self.tries += 1;
                return;
            }
            let entry = |i, icon: usize, title: &str, enabled| {
                let mut tip = [0u16; 260];
                for (dest, src) in tip.iter_mut().take(259).zip(title.encode_utf16()) {
                    *dest = src;
                }
                THUMBBUTTON {
                    dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    iId: (FIRST_THUMB + i) as u32,
                    hIcon: windows::Win32::UI::WindowsAndMessaging::HICON(self.icons[icon]),
                    szTip: tip,
                    dwFlags: if !state.has_media {
                        THBF_HIDDEN
                    } else if enabled {
                        THBF_ENABLED
                    } else {
                        THBF_DISABLED
                    },
                    ..Default::default()
                }
            };
            let buttons = [
                entry(0, 0, "Previous file", state.previous),
                entry(
                    1,
                    if state.playing { 2 } else { 1 },
                    if state.playing { "Pause" } else { "Play" },
                    state.motion,
                ),
                entry(2, 3, "Next file", state.next),
            ];
            let shell = self.shell.as_ref().unwrap();
            let result = if self.installed {
                shell.ThumbBarUpdateButtons(ComWindow(hwnd), &buttons)
            } else {
                shell.ThumbBarAddButtons(ComWindow(hwnd), &buttons)
            };
            if result.is_ok() {
                if !self.installed {
                    crate::startup::mark("explorer_thumbnail_registered");
                }
                self.installed = true;
                self.last = Some(state);
                self.tries = 0;
                self.progress(hwnd, state);
            } else {
                self.tries += 1;
            }
        }
    }
}
impl Thumbnail {
    /// The playback position on the taskbar button, paused in yellow.
    fn progress(&self, hwnd: HWND, state: Snapshot) {
        let Some(shell) = self.shell.as_ref() else {
            return;
        };
        let window = ComWindow(hwnd);
        unsafe {
            if !state.has_media || state.length == 0 {
                let _ = shell.SetProgressState(window, TBPF_NOPROGRESS);
                return;
            }
            let _ = shell.SetProgressState(
                window,
                if state.playing {
                    TBPF_NORMAL
                } else {
                    TBPF_PAUSED
                },
            );
            let _ = shell.SetProgressValue(
                window,
                u64::from(state.seconds.min(state.length)),
                u64::from(state.length),
            );
        }
    }
}
impl Drop for Thumbnail {
    fn drop(&mut self) {
        for icon in self.icons {
            if !icon.is_null() {
                unsafe { DestroyIcon(icon) };
            }
        }
    }
}

unsafe fn make_icon(shape: usize) -> HICON {
    // Transparent, antialias-friendly 16px symbols with contrast on either
    // shell theme. Native Explorer owns the button hover/pressed/focus states.
    const N: usize = 16;
    let content = |x: i32, y: i32| match shape {
        0 => {
            ((3..=4).contains(&x) && (4..=11).contains(&y))
                || ((5..=12).contains(&x) && (2 * y - 15).abs() <= x - 4)
        }
        1 => (4..=12).contains(&x) && (2 * y - 15).abs() <= 14 - x,
        2 => ((4..=6).contains(&x) || (9..=11).contains(&x)) && (3..=12).contains(&y),
        _ => {
            ((11..=12).contains(&x) && (4..=11).contains(&y))
                || ((3..=10).contains(&x) && (2 * y - 15).abs() <= 11 - x)
        }
    };
    let mut mask = [0xff_u8; N * N / 8];
    let mut bgra = [0_u8; 4 * N * N];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as i32, y as i32);
            let fill = content(u, v);
            let outline = [(0, 1), (1, 0), (-1, 0), (0, -1)]
                .iter()
                .any(|&(dx, dy)| content(u + dx, v + dy));
            if fill || outline {
                let row = N - 1 - y;
                let i = row * N + x;
                mask[i / 8] &= !(0x80 >> (i % 8));
                bgra[4 * i..4 * i + 4].copy_from_slice(if fill {
                    &[242, 248, 246, 255]
                } else {
                    &[36, 28, 22, 255]
                });
            }
        }
    }
    CreateIcon(
        GetModuleHandleW(null()),
        N as i32,
        N as i32,
        1,
        32,
        mask.as_ptr(),
        bgra.as_ptr(),
    )
}

impl App {
    pub(super) fn sync_windows_transport(&mut self) {
        if self.closing {
            return;
        }
        if !self.native_transport.ready {
            if self.loaded && !self.loading && !self.native_transport.timer_started {
                // Do not activate WinRT COM or Explorer while the first frame is warming up.
                self.native_transport.timer_started =
                    unsafe { SetTimer(self.hwnd, TIMER_NATIVE_TRANSPORT, 350, None) } != 0;
            }
            return;
        }
        // The next queued file is opening: keep the media flyout as it is
        // instead of closing and reopening it on every track change. A
        // failed open ends `loading` and closes it then.
        if self.loading && self.queue.playing().is_some() && self.native_transport.session.is_some()
        {
            return;
        }
        let active = self.loaded && !self.loading;
        let next = self.queue_neighbor(1).is_some();
        let previous = self.queue_neighbor(-1).is_some();
        // A file that failed keeps Next and Previous working, also from the
        // keyboard or a headset while Fio is in the background.
        let stuck = self.fail.is_some() && !self.loading && !self.dead && (next || previous);
        let update = Snapshot {
            generation: self.source_generation,
            has_media: active || stuck,
            audio: self.info.audio_only(),
            motion: (active && !self.info.still) || stuck,
            playing: active
                && !self.state.eof
                && if self.compare.is_some() {
                    self.pair_playing()
                } else {
                    !self.state.paused
                },
            next: (active || stuck) && next,
            previous: (active || stuck) && previous,
            seconds: self.state.position.max(0.) as u32,
            length: if active && !self.info.still && self.timeline_enabled() {
                self.seek_span().unwrap_or_default().max(0.) as u32
            } else {
                0
            },
        };
        if self.native_transport.session.is_none() && update.motion {
            self.native_transport.session = Some(Session::start(self.hwnd, self.private));
        }
        if let Some(session) = self.native_transport.session.as_mut() {
            session.update(update);
        }
        if self.native_transport.thumb.is_none() && update.has_media {
            self.native_transport.thumb = Some(ThumbnailPipe::start(self.hwnd));
        }
        if let Some(toolbar) = self.native_transport.thumb.as_mut() {
            toolbar.update(update);
        }
    }
    pub(super) fn refresh_thumbnail_toolbar(&mut self) {
        if let Some(toolbar) = self.native_transport.thumb.as_ref() {
            toolbar.reset();
        }
        self.sync_windows_transport();
    }
    pub(super) fn windows_transport_action(&mut self, action: Action) -> bool {
        if self.closing || self.dead {
            return false;
        }
        // Also while a file is opening or after it failed, like Page Down.
        match action {
            Action::Next if self.queue_neighbor(1).is_some() => {
                self.action(NEXT);
                return true;
            }
            Action::Previous if self.queue_neighbor(-1).is_some() => {
                self.action(PREV);
                return true;
            }
            _ => {}
        }
        if !self.loaded || self.loading {
            return false;
        }
        // A choice made while minimized outlives the automatic pause.
        if matches!(
            action,
            Action::Toggle | Action::Play | Action::Pause | Action::Stop
        ) {
            self.paused_for_minimize = false;
        }
        match action {
            Action::Toggle if !self.info.still => self.action(PLAY),
            Action::Play | Action::Pause if !self.info.still => {
                let playing = if self.compare.is_some() {
                    self.pair_playing()
                } else {
                    !self.state.paused && !self.state.eof
                };
                let wants_play = matches!(action, Action::Play);
                if playing != wants_play {
                    if self.compare.is_some() || self.state.eof {
                        self.action(PLAY);
                    } else {
                        if wants_play {
                            self.hdr_transport_changed();
                        }
                        self.set("pause", if wants_play { "no" } else { "yes" });
                    }
                }
            }
            Action::Forward | Action::Rewind if self.timeline_enabled() => {
                self.seek_by(if matches!(action, Action::Forward) {
                    5.
                } else {
                    -5.
                });
            }
            Action::Stop if self.stream.is_some() => self.stop_stream(),
            Action::Stop if !self.info.still => {
                self.pause_for_review();
                self.seek(0.);
            }
            _ => return false,
        }
        true
    }
}
