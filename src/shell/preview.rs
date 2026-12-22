//! Volatile local-video seek previews. No decoder, window, file scan or timer
//! is started until the pointer dwells on an eligible timeline.
use super::*;
use crate::mpv::{Api, EndFile, Player, StartFile};
use std::{
    collections::VecDeque,
    os::windows::fs::MetadataExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::SyncSender,
    },
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
};

const CLASS: windows_sys::core::PCWSTR = w!("Fio.TimelinePreview.1");
const W: i32 = 246;
const H: i32 = 164;
const CACHE_CAPACITY: usize = 10;
const IDLE: Duration = Duration::from_secs(6);
const BUDGET: Duration = Duration::from_millis(1500);
pub(super) const READY: u32 = WM_APP + 22;
pub(super) const TIMER: usize = 5;

// These are small in-memory snapshots. Neither the decoded image nor its
// filename, position or key is persisted or handed to another process.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    source_generation: u64,
    ms: u64,
}

#[derive(Clone, Copy)]
struct Target {
    key: Key,
    display_x: i32,
}

struct Request {
    key: Key,
    token: u64,
    file: PathBuf,
    identity: core::Identity,
}

struct Frame {
    stamp: f64,
    w: i32,
    h: i32,
    bytes: Vec<u8>,
}

struct ResultFrame {
    key: Key,
    token: u64,
    image: Result<Arc<Frame>, Failed>,
}

// Only a deterministically out-of-scope file is blocked for its whole load.
// A slow seek or superseded request says nothing about later frames.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Failed {
    SourceOutOfScope,
    Retry,
    Cancelled,
}

impl From<String> for Failed {
    fn from(_: String) -> Self {
        Self::Retry
    }
}

#[derive(Default)]
struct Mail {
    active: AtomicU64,
    reset: AtomicBool,
    request: Mutex<Option<Request>>,
    reply: Mutex<Option<ResultFrame>>,
}

struct Worker {
    mail: Arc<Mail>,
    wake: SyncSender<()>,
}

impl Worker {
    fn start(owner: HWND) -> Option<Self> {
        let mail = Arc::new(Mail::default());
        let shared = mail.clone();
        let owner = owner as usize;
        let (wake, received) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("fio-preview".into())
            .spawn(move || {
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                worker(owner, &shared, received);
            })
            .ok()?;
        Some(Self { mail, wake })
    }

    fn ask(&self, request: Request) -> bool {
        self.mail.active.store(request.token, Ordering::Release);
        if let Ok(mut next) = self.mail.request.lock() {
            *next = Some(request);
        } else {
            return false;
        }
        !matches!(
            self.wake.try_send(()),
            Err(mpsc::TrySendError::Disconnected(()))
        )
    }

    fn cancel(&self) {
        self.mail.active.store(0, Ordering::Release);
        if let Ok(mut request) = self.mail.request.lock() {
            *request = None;
        }
        if let Ok(mut reply) = self.mail.reply.lock() {
            *reply = None;
        }
    }
}

impl Worker {
    fn forget(&self) {
        self.cancel();
        self.mail.reset.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        // Only the worker can destroy its libmpv instance. The UI and app
        // shutdown must never wait for a decoder or filesystem operation.
    }
}

fn next_wake(
    ready: &mpsc::Receiver<()>,
    warm: bool,
    idle: Duration,
    on_idle: impl FnOnce(),
) -> bool {
    if !warm {
        return ready.recv().is_ok();
    }
    match ready.recv_timeout(idle) {
        Ok(()) => true,
        Err(mpsc::RecvTimeoutError::Disconnected) => false,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // Release the decoder and its buffers, but keep receiving. Otherwise
            // a send during timeout teardown can succeed without a consumer.
            on_idle();
            ready.recv().is_ok()
        }
    }
}

fn worker(owner: usize, mail: &Mail, ready: mpsc::Receiver<()>) {
    let mut decoder = None;
    while next_wake(&ready, decoder.is_some(), IDLE, || decoder = None) {
        if mail.reset.swap(false, Ordering::AcqRel) {
            decoder = None;
        }
        let Some(request) = mail.request.lock().ok().and_then(|mut v| v.take()) else {
            continue;
        };
        let active = || mail.active.load(Ordering::Acquire) == request.token;
        if !active() {
            continue;
        }
        crate::startup::mark("timeline_preview_decode_begin");
        let image = load(&mut decoder, &request, active).map(Arc::new);
        crate::startup::mark(match image {
            Ok(_) => "timeline_preview_decode_end",
            Err(Failed::Cancelled) => "timeline_preview_decode_cancelled",
            Err(_) => "timeline_preview_fallback",
        });
        match &image {
            // A newer hover cancelled this one. Keep the warm instance, but
            // make the next request reload with an entry-ID check so events
            // from the interrupted seek can't be taken for the new one.
            Err(Failed::Cancelled) => {
                if let Some(d) = decoder.as_mut() {
                    d.generation = None;
                }
            }
            // Close any failed operation before starting a new one. Keep
            // that work on this lane, never on the GUI thread.
            Err(_) => decoder = None,
            Ok(_) => {}
        }
        if !active() {
            continue;
        }
        if let Ok(mut reply) = mail.reply.lock() {
            *reply = Some(ResultFrame {
                key: request.key,
                token: request.token,
                image,
            });
        }
        if active() {
            unsafe { PostMessageW(owner as HWND, READY, 0, 0) };
        }
    }
}

struct Decoder {
    player: Player,
    generation: Option<u64>,
    /// The checked source is on a Windows-mapped network drive.
    remote: bool,
}

// Check the selected leaf and all parents once per opened preview source.
// Refuse mapped network drives and stop at an ancestor junction/reparse
// point rather than silently opening another path or recalling cloud data.
pub(super) fn local_file(path: &Path) -> bool {
    checked_drive_file(path, false).is_some()
}

/// For explicit drops only, permit a Windows-mapped drive, not raw UNC.
pub(super) fn checked_drive_file(path: &Path, mapped: bool) -> Option<bool> {
    if !crate::media::path_in_scope(path)
        || path
            .components()
            .any(|p| matches!(p, std::path::Component::ParentDir))
    {
        return None;
    }
    let parts: Vec<_> = path.ancestors().collect();
    let root = parts.last()?;
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;
    let drive = unsafe { GetDriveTypeW(wide(&root.to_string_lossy()).as_ptr()) };
    if !(matches!(drive, DRIVE_FIXED | DRIVE_REMOVABLE) || mapped && drive == DRIVE_REMOTE) {
        return None;
    }
    parts
        .iter()
        .rev()
        .all(|part| {
            std::fs::symlink_metadata(part).is_ok_and(|metadata| {
                // OFFLINE and RECALL_ON_{OPEN,DATA_ACCESS} can fetch an absent file.
                metadata.file_attributes()
                    & (FILE_ATTRIBUTE_REPARSE_POINT | 0x1000 | 0x40000 | 0x400000)
                    == 0
                    && (*part != path || metadata.is_file())
            })
        })
        .then_some(drive == DRIVE_REMOTE)
}

fn sdr(transfer: &str) -> bool {
    matches!(
        transfer,
        "bt.1886" | "bt.709" | "srgb" | "gamma2.2" | "gamma2.4" | "bt.470m" | "bt.470bg"
    )
}

fn load(
    decoder: &mut Option<Decoder>,
    request: &Request,
    active: impl Fn() -> bool,
) -> Result<Frame, Failed> {
    let still_wanted = || active().then_some(()).ok_or(Failed::Cancelled);
    still_wanted()?;
    let same = decoder
        .as_ref()
        .is_some_and(|d| d.generation == Some(request.key.source_generation));
    // The playing file was opened explicitly, so a mapped drive is allowed
    // here too; raw UNC paths, reparse points and cloud placeholders are not.
    let checked = if same {
        decoder.as_ref().map(|d| d.remote)
    } else {
        checked_drive_file(&request.file, true)
    };
    let Some(remote) =
        checked.filter(|_| core::Identity::of(&request.file) == Some(request.identity))
    else {
        crate::startup::mark("timeline_preview_scope_fallback");
        return Err(Failed::SourceOutOfScope);
    };
    still_wanted()?;
    if decoder.is_none() {
        crate::startup::mark("timeline_preview_decoder_create");
        *decoder = Some(Decoder {
            player: Player::new_preview(Api::load()?)?,
            generation: None,
            remote,
        });
    }
    still_wanted()?;
    let d = decoder.as_mut().expect("preview decoder present");
    d.remote = remote;
    let p = &d.player;
    let at = request.key.ms as f64 / 1000.;
    // Do not mistake the previous operation's queued events for this seek.
    for _ in 0..128 {
        if unsafe { (*((p.api.mpv_wait_event)(p.raw, 0.))).id } == 0 {
            break;
        }
    }
    still_wanted()?;
    let expected = if same {
        p.command(&["seek", &format!("{at:.7}"), "absolute+exact"])?;
        None
    } else {
        Some(p.open_preview(&request.file, at)?)
    };
    let mut started = same;
    let mut boundary = false;
    let mut rendered = false;
    // Network reads can take longer to reach a keyframe.
    let limit = Instant::now() + if remote { BUDGET * 2 } else { BUDGET };
    while Instant::now() < limit {
        still_wanted()?;
        let event = unsafe { &*(p.api.mpv_wait_event)(p.raw, 0.016) };
        match event.id {
            6 if !event.data.is_null() && expected.is_some() => {
                started = Some(unsafe { (*event.data.cast::<StartFile>()).entry }) == expected;
            }
            7 if !event.data.is_null() => {
                let ended = unsafe { &*event.data.cast::<EndFile>() };
                if (same || Some(ended.entry) == expected) && matches!(ended.reason, 4 | 5) {
                    return Err(Failed::Retry);
                }
            }
            8 if started && !same => boundary = true,
            20 if same => boundary = true,
            21 if started && boundary => {
                rendered = true;
                break;
            }
            _ => {}
        }
    }
    still_wanted()?;
    if !rendered || p.flag("seeking") || !sdr(&p.get("video-params/gamma")) {
        return Err(Failed::Retry);
    }
    let stamp = p
        .number("time-pos")
        .filter(|v| (*v - at).abs() <= 0.8)
        .ok_or(Failed::Retry)?;
    still_wanted()?;
    let (w, h, bytes) = p.preview_picture()?;
    still_wanted()?;
    if core::Identity::of(&request.file) != Some(request.identity) {
        return Err(Failed::SourceOutOfScope);
    }
    d.generation = Some(request.key.source_generation);
    Ok(Frame { stamp, w, h, bytes })
}

#[derive(Default)]
pub(super) struct Preview {
    hwnd: HWND,
    pending: Option<Target>,
    token: u64,
    issued: Option<u64>,
    lane: Option<Worker>,
    visible: Option<Arc<Frame>>,
    cache: VecDeque<(Key, Arc<Frame>)>,
    blocked: Option<u64>,
    recent_miss: Option<(Key, Instant)>,
}

impl Preview {
    fn cancel(&mut self, owner: HWND, forget: bool) {
        if !forget && self.pending.is_none() && self.visible.is_none() {
            return;
        }
        if self.pending.take().is_some() {
            unsafe { KillTimer(owner, TIMER) };
        }
        self.issued = None;
        if let Some(worker) = &self.lane {
            if forget {
                worker.forget();
            } else {
                worker.cancel();
            }
        }
        self.hide();
        if forget {
            self.cache.clear();
            self.blocked = None;
            self.recent_miss = None;
            self.destroy_card();
        }
    }

    fn hide(&mut self) {
        self.visible = None;
        if !self.hwnd.is_null() {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
    }

    fn destroy_card(&mut self) {
        self.visible = None;
        if !self.hwnd.is_null() {
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
    }

    fn position(&mut self, owner: HWND, dpi: i32, x: i32, rail: i32) {
        let Some(frame) = self.visible.as_ref() else {
            return;
        };
        unsafe {
            if self.hwnd.is_null() {
                self.hwnd = create(owner);
                if self.hwnd.is_null() {
                    return;
                }
            }
            let mut point = POINT {
                x: px(x, dpi),
                y: px(rail - 25, dpi),
            };
            if ClientToScreen(owner, &mut point) == 0 {
                return;
            }
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            let mut bounds = RECT::default();
            if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(owner, &mut bounds) == 0 {
                return;
            }
            let w = px(W, dpi);
            let h = px(H, dpi);
            let left = (point.x - w / 2).clamp(
                bounds.left.max(info.rcMonitor.left),
                (bounds.right.min(info.rcMonitor.right) - w)
                    .max(bounds.left.max(info.rcMonitor.left)),
            );
            let top = (point.y - h).max(bounds.top.max(info.rcMonitor.top));
            if top + h > point.y {
                crate::startup::mark("timeline_preview_not_enough_room");
                return;
            }
            SetWindowTextW(
                self.hwnd,
                wide(&format!("Timeline preview at {}", stamp(frame.stamp, true))).as_ptr(),
            );
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                left,
                top,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    fn request(&mut self, owner: HWND, file: PathBuf, identity: core::Identity) {
        let Some(target) = self.pending else { return };
        if self.issued == Some(self.token) {
            return;
        }
        if self.lane.is_none() {
            self.lane = Worker::start(owner);
        }
        for _ in 0..2 {
            let Some(worker) = &self.lane else { break };
            if worker.ask(Request {
                key: target.key,
                token: self.token,
                file: file.clone(),
                identity,
            }) {
                self.issued = Some(self.token);
                return;
            }
            // A quiet worker can expire while the same file is still playing.
            self.lane = Worker::start(owner);
        }
        self.recent_miss = Some((target.key, Instant::now()));
    }
}

impl App {
    fn preview_available(&self) -> bool {
        self.settings.timeline_previews
            && self.source_identity.is_some()
            && self.loaded
            && !self.loading
            && !self.closing
            && !self.moving
            && self.drag.is_none()
            && self.stream.is_none()
            && self.compare.is_none()
            && !self.mini
            // The fullscreen HUD has independent visibility and focus
            // ownership. Preserve its time-only hover until the image
            // popup can be verified across that lifecycle.
            && self.full.is_none()
            && self.info.motion_video()
            && sdr(&self.info.transfer)
            && self.info.width > 0
            && self.info.height > 0
            && self.info.width <= 4096
            && self.info.height <= 4096
            && self.info.width * self.info.height <= 9_000_000
            && !popup::tracking()
            && self.preview.blocked != Some(self.source_generation)
            && unsafe { IsIconic(self.hwnd) == 0 }
    }
    pub(super) fn preview_hover(&mut self, x: i32, t: f64) {
        if !self.preview_available() || !t.is_finite() || self.warned_position(t).is_some() {
            self.preview_cancel(false);
            return;
        }
        let (timeline_left, rail, len) = self.timeline();
        let display_x = x.clamp(timeline_left, timeline_left + len.max(0));
        let at = t.clamp(0., (self.state.duration - 0.005).max(0.));
        let key = Key {
            source_generation: self.source_generation,
            ms: (at * 1000.).round() as u64,
        };
        if self.preview.recent_miss.is_some_and(|(failed_key, at)| {
            key == failed_key && at.elapsed() < Duration::from_millis(750)
        }) {
            self.preview_cancel(false);
            return;
        }
        if self.preview.pending.is_some_and(|p| p.key == key) {
            self.preview.pending = Some(Target { key, display_x });
            return;
        }
        self.preview_cancel(false);
        self.preview.pending = Some(Target { key, display_x });
        self.preview.token = self.preview.token.wrapping_add(1).max(1);
        crate::startup::mark("timeline_preview_pointer");
        if let Some(index) = self
            .preview
            .cache
            .iter()
            .position(|(cached, _)| *cached == key)
            && let Some((_, frame)) = self.preview.cache.remove(index)
        {
            self.preview.visible = Some(frame.clone());
            self.preview.cache.push_front((key, frame));
            self.preview.position(self.hwnd, self.dpi, display_x, rail);
            return;
        }
        unsafe { SetTimer(self.hwnd, TIMER, 125, None) };
    }
    pub(super) fn preview_time(&mut self) {
        crate::startup::mark("timeline_preview_dwell");
        if !self.preview_available() {
            self.preview_cancel(false);
            return;
        }
        if let (Some(file), Some(identity)) = (
            self.queue.playing().map(Path::to_owned),
            self.source_identity,
        ) {
            self.preview.request(self.hwnd, file, identity);
        }
    }
    pub(super) fn preview_reply(&mut self) {
        let reply = self
            .preview
            .lane
            .as_ref()
            .and_then(|lane| lane.mail.reply.lock().ok()?.take());
        let Some(result) = reply else { return };
        if !self.preview_available() || result.token != self.preview.token {
            return;
        }
        let Some(target) = self
            .preview
            .pending
            .filter(|target| target.key == result.key)
        else {
            return;
        };
        let frame = match result.image {
            Ok(frame) => frame,
            Err(Failed::SourceOutOfScope) => {
                self.preview.blocked = Some(target.key.source_generation);
                self.preview_cancel(false);
                return;
            }
            Err(Failed::Retry) => {
                self.preview.recent_miss = Some((target.key, Instant::now()));
                self.preview_cancel(false);
                return;
            }
            Err(Failed::Cancelled) => return,
        };
        self.preview.cache.push_front((target.key, frame.clone()));
        self.preview.cache.truncate(CACHE_CAPACITY);
        crate::startup::mark("timeline_preview_present");
        self.preview.visible = Some(frame);
        self.preview
            .position(self.hwnd, self.dpi, target.display_x, self.timeline().1);
    }
    pub(super) fn preview_cancel(&mut self, forget: bool) {
        self.preview.cancel(self.hwnd, forget);
    }
    pub(super) fn preview_forget_window(&mut self) {
        // Win32 can restore the visibility bit of an owned popup when its
        // minimized parent returns. Don't let it resurrect an old image.
        self.preview.cancel(self.hwnd, false);
        self.preview.destroy_card();
    }
    pub(super) fn preview_shutdown(&mut self) {
        self.preview.cancel(self.hwnd, true);
        self.preview.lane.take();
    }
}

unsafe fn create(owner: HWND) -> HWND {
    let module = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: module,
        lpszClassName: CLASS,
        ..Default::default()
    };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        CLASS,
        w!("Timeline preview"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        owner,
        null_mut(),
        module,
        null(),
    );
    if !hwnd.is_null() {
        let corner = DWMWCP_ROUNDSMALL;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corner).cast(),
            4,
        );
    }
    hwnd
}

unsafe extern "system" fn proc(hwnd: HWND, message: u32, w: usize, l: isize) -> isize {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            inspect(|a| {
                if let Some(frame) = &a.preview.visible {
                    display(dc, GetDpiForWindow(hwnd).max(96) as i32, frame);
                }
            });
            EndPaint(hwnd, &paint);
            0
        }
        WM_PRINTCLIENT => {
            inspect(|a| {
                if let Some(frame) = &a.preview.visible {
                    display(w as HDC, GetDpiForWindow(hwnd).max(96) as i32, frame);
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

unsafe fn display(dc: HDC, dpi: i32, frame: &Frame) {
    let p = Canvas { dc, dpi };
    p.fill(0, 0, W, H, LINE);
    p.fill(1, 1, W - 2, H - 2, PANEL);
    p.fill(7, 7, W - 14, 130, BLACK);
    let scale = (232. / frame.w as f64).min(130. / frame.h as f64);
    let width = (frame.w as f64 * scale).round() as i32;
    let height = (frame.h as f64 * scale).round() as i32;
    let x = (W - width) / 2;
    let y = 7 + (130 - height) / 2;
    let bitmap = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: frame.w,
            biHeight: -frame.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, null_mut());
    StretchDIBits(
        dc,
        px(x, dpi),
        px(y, dpi),
        px(width, dpi),
        px(height, dpi),
        0,
        0,
        frame.w,
        frame.h,
        frame.bytes.as_ptr().cast(),
        &bitmap,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    p.mono([8, 139, 114, 20], &stamp(frame.stamp, true), 12, TEXT, LEFT);
    p.label([124, 139, 113, 20], "Source preview", 12, 400, MUTED, RIGHT);
}

#[cfg(test)]
mod idle_tests {
    use super::*;
    #[test]
    fn request_arriving_during_idle_cleanup_still_wakes_worker() {
        let (tx, rx) = mpsc::sync_channel(1);
        assert!(next_wake(&rx, true, Duration::ZERO, || {
            tx.try_send(()).unwrap();
        }));
        drop(tx);
        assert!(!next_wake(&rx, false, Duration::ZERO, || panic!(
            "cold worker has no decoder"
        )));
    }
}
