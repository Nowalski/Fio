//! A modeless tool and a transparent, non-activating readout. Samples come
//! from the playback owner only; moving the cursor never requests a frame.
use super::*;
use crate::scopes::{Frame, OFF, Rgb, SIDE};

pub(super) const TIMER: usize = 6;
const CLASS: *const u16 = w!("FioScopeReadout");
const W: i32 = 222;
const H: i32 = 68;
// Plot cadence is independent of cursor cadence and backs off for expensive outputs.
const FASTEST: Duration = Duration::from_millis(60);
const MAX_SAMPLE_AGE: Duration = Duration::from_millis(1800);
const DRAIN_RETRY: Duration = Duration::from_millis(250);
const SLOWEST: Duration = Duration::from_millis(1200);
fn cadence(area: i64, cost: Duration) -> Duration {
    let floor = match area {
        0..=1_500_000 => FASTEST,
        1_500_001..=2_500_000 => Duration::from_millis(90),
        2_500_001..=5_500_000 => Duration::from_millis(180),
        _ => Duration::from_millis(250),
    };
    // Fullscreen GPU readback is bigger. Never run it at the mouse/paint
    // clock, and slow it further if this adapter needs longer to copy.
    (cost * 6).clamp(floor, SLOWEST)
}

#[derive(PartialEq, Clone, Copy)]
struct SampleKey {
    generation: u64,
    viewport: (i32, i32),
    monitor: usize,
    dpi: i32,
    paused_at: Option<f64>,
    rotation: i64,
    zoom: f64,
    pan: (f64, f64),
    aspect: presentation::Shape,
    aspect_override: presentation::Shape,
    look: crate::picture::Recipe,
}

#[derive(Default)]
pub(super) struct Scopes {
    pub(super) mode: usize,
    chip: HWND,
    point: Option<(i32, i32, Rgb)>,
    worker: Option<crate::scopes::Worker>,
    pending: bool,
    interval: Duration,
    watchdog_ms: u32,
    frame: Option<Frame>,
    last: Option<Instant>,
    key: Option<SampleKey>,
    status: &'static str,
    misses: u8,
}

impl App {
    pub(super) fn scope_available(&self) -> bool {
        self.local_viewing() && !self.owned && !self.mini && !self.closing && !self.dead
    }
    pub(super) fn scope_windows_visible(&self) -> bool {
        unsafe {
            if self.tool.hwnd.is_null()
                || IsIconic(self.hwnd) != 0
                || IsIconic(self.tool.hwnd) != 0
                || IsWindowVisible(self.tool.hwnd) == 0
                || IsWindowVisible(self.video) == 0
            {
                return false;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                self.tool.hwnd,
                DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            ) != 0
                || cloaked == 0
        }
    }

    pub(super) fn raise_fullscreen_scopes(&mut self) {
        if self.drawer != Drawer::Scopes || !self.scope_windows_visible() {
            return;
        }
        unsafe {
            let active = GetForegroundWindow();
            if active == self.hwnd || active == self.tool.hwnd {
                SetWindowPos(
                    self.tool.hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    pub(super) fn invalidate_scope_readout(&self) {
        if !self.scopes.chip.is_null() {
            unsafe {
                InvalidateRect(self.scopes.chip, null(), 0);
            }
        }
    }
    pub(super) fn start_scopes(&mut self) {
        let window = self.hwnd as usize;
        self.scopes.worker = crate::scopes::Worker::start(move || unsafe {
            PostMessageW(window as _, crate::scopes::READY, 0, 0);
        });
        self.scopes.interval = FASTEST;
        self.scope_tick();
    }
    pub(super) fn stop_scopes(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER);
            if !self.scopes.chip.is_null() {
                DestroyWindow(self.scopes.chip);
            }
        }
        self.scopes = Scopes::default();
    }

    pub(super) fn suspend_scopes(&mut self) {
        if self.drawer == Drawer::Scopes {
            self.forget_sample("Waiting for a stable picture");
        }
    }

    fn forget_sample(&mut self, status: &'static str) {
        let changed = self.scopes.status != status || self.scopes.frame.is_some();
        self.scopes.frame = None;
        self.scopes.key = None;
        self.scopes.status = status;
        self.hide_readout();
        if changed {
            self.repaint_scope_frame();
        }
    }

    fn watchdog(&mut self, ms: u32) {
        if self.scopes.watchdog_ms != ms {
            self.scopes.watchdog_ms = ms;
            unsafe {
                SetTimer(self.hwnd, TIMER, ms, None);
            }
        }
    }
    pub(super) fn scope_tick(&mut self) {
        if self.drawer != Drawer::Scopes {
            return;
        }
        // The timer is a watchdog, not the pointer clock. Hidden and
        // paused sessions need only occasional state checks.
        let hidden = !self.scope_windows_visible();
        self.watchdog(if hidden {
            // DWM can cloak/uncloak without a main window size event.
            1000
        } else if !self.scope_available() {
            250
        } else if self.state.paused {
            if self.scopes.pending { 80 } else { 250 }
        } else {
            33
        });
        if !self.scope_available() {
            self.forget_sample("Open a single local video to inspect it");
            return;
        }
        let mut r = RECT::default();
        if popup::tracking() {
            self.hide_readout();
            return;
        }
        if self.moving
            || matches!(
                self.drag,
                Some(Drag::Time(_) | Drag::Pan(..) | Drag::Divider)
            )
            || self.state.seeking
            || self.warned_position(self.state.position).is_some()
            || hidden
            || unsafe { GetClientRect(self.video, &mut r) == 0 }
        {
            self.suspend_scopes();
            return;
        }
        let area = i64::from(r.right) * i64::from(r.bottom);
        if !(2..=8192).contains(&r.right)
            || !(2..=8192).contains(&r.bottom)
            || area > crate::scopes::MAX_VIEW_PIXELS as i64
        {
            self.forget_sample("Reduce the video window to 9 megapixels or less");
            return;
        }
        let key = SampleKey {
            generation: self.source_generation,
            viewport: (r.right, r.bottom),
            monitor: unsafe { MonitorFromWindow(self.video, MONITOR_DEFAULTTONEAREST) as usize },
            dpi: self.dpi,
            paused_at: self
                .state
                .paused
                .then_some(self.state.pts.unwrap_or(self.state.position)),
            rotation: self.state.rotation,
            zoom: self.state.zoom,
            pan: self.pan,
            aspect: self.effective_shape(),
            aspect_override: self.aspect_sent,
            look: self.picture_effect(),
        };
        if self.scopes.key != Some(key) {
            self.forget_sample("Sampling the rendered picture");
            self.scopes.misses = 0;
        }
        // One pending capture survives a seek/resize until its reply is
        // drained. A different key can never display that stale result.
        if self.scopes.worker.is_none() {
            self.forget_sample("The scope worker could not start");
            return;
        }
        if self.scopes.pending {
            let worker = self.scopes.worker.as_ref().unwrap();
            let result = match worker.results.try_recv() {
                Ok(frame) => frame,
                Err(mpsc::TryRecvError::Empty) => {
                    self.track_readout(None);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scopes.worker = None;
                    self.forget_sample("The scope worker stopped");
                    return;
                }
            };
            self.scopes.pending = false;
            if self.scopes.key == Some(key) {
                let frame = result.filter(|f| {
                    f.bounds.fits(r.right, r.bottom)
                        && self.warned_position(f.at).is_none()
                        && (self.state.paused || f.started.elapsed() < MAX_SAMPLE_AGE)
                });
                if let Some(frame) = frame {
                    // Back off immediately under load; recover gradually so a
                    // single cheap frame cannot trigger a burst of readbacks.
                    let interval = cadence(area, frame.capture_cost);
                    self.scopes.interval = interval.max(
                        self.scopes
                            .interval
                            .saturating_sub(Duration::from_millis(25)),
                    );
                    if let Some(old) = self.scopes.frame.replace(frame)
                        && let Some(worker) = &self.scopes.worker
                    {
                        worker.recycle(old);
                    }
                    self.scopes.misses = 0;
                    self.scopes.status = "";
                    self.repaint_scope_frame();
                } else {
                    // VO may briefly reject a live readback. Keep the last
                    // same-geometry sample instead of flashing an empty plot.
                    self.scopes.misses = self.scopes.misses.saturating_add(1);
                    self.scopes.interval = self.scopes.interval.max(DRAIN_RETRY);
                    if self.scopes.frame.is_none() {
                        self.scopes.status = "Waiting for a sample from the video renderer";
                    }
                    if self.scopes.misses == 1 {
                        self.repaint_scope_frame();
                    }
                }
            }
        }
        let interval = if self.scopes.key != Some(key) {
            cadence(area, Duration::ZERO)
        } else {
            self.scopes.interval
        };
        if (!self.state.paused || self.scopes.frame.is_none())
            && self
                .scopes
                .last
                .is_none_or(|last| last.elapsed() >= interval)
            && let Some(worker) = &self.scopes.worker
        {
            self.scopes.pending = true;
            self.scopes.key = Some(key);
            self.scopes.last = Some(Instant::now());
            self.engine
                .send(Command::Sample(self.source_generation, worker.request()));
        }
        self.track_readout(None);
    }

    /// Directly follow WM_MOUSEMOVE using the last validated sample. No
    /// screenshot, plot generation, or tool invalidation on the input path.
    pub(super) fn scope_pointer(&mut self, mut pt: POINT) {
        if self.drag.is_none()
            && !self.moving
            && !self.state.seeking
            && self
                .scopes
                .key
                .is_some_and(|k| k.generation == self.source_generation)
            && unsafe { ClientToScreen(self.hwnd, &mut pt) != 0 }
        {
            self.track_readout(Some(pt));
        } else {
            self.hide_readout();
        }
    }

    pub(super) fn scope_popup(&self) -> HWND {
        self.scopes.chip
    }

    pub(super) fn hide_readout(&mut self) {
        if self.scopes.point.take().is_some() && !self.scopes.chip.is_null() {
            unsafe {
                ShowWindow(self.scopes.chip, SW_HIDE);
            }
        }
    }

    fn track_readout(&mut self, event: Option<POINT>) {
        let Some(f) = self
            .scopes
            .frame
            .as_ref()
            .filter(|f| self.state.paused || f.started.elapsed() < MAX_SAMPLE_AGE)
        else {
            self.hide_readout();
            return;
        };
        unsafe {
            // A visible frame can be inspected without first activating or
            // clicking the player. Only the exposed video is a valid target.
            let mut screen = event.unwrap_or_default();
            if event.is_none() && GetCursorPos(&mut screen) == 0 {
                self.hide_readout();
                return;
            }
            let under = WindowFromPoint(screen);
            let mut local = screen;
            // GetClientRect, ScreenToClient and the VO use physical device
            // pixels in Fio's per-monitor-aware thread. Scale only the chip.
            if (under != self.hwnd
                && under != self.video
                && under != self.scopes.chip
                && IsChild(self.video, under) == 0)
                || ScreenToClient(self.video, &mut local) == 0
                || self.hud_contains(dp(local.x, self.dpi), dp(local.y, self.dpi))
            {
                self.hide_readout();
                return;
            }
            let (x, y) = (local.x, local.y);
            let Some(rgb) = f.rgb(x, y) else {
                self.hide_readout();
                return;
            };
            let point = (x, y, rgb);
            if self.scopes.point == Some(point) && !self.scopes.chip.is_null() {
                return;
            }
            let (cw, ch, gap) = (px(W, self.dpi), px(H, self.dpi), px(17, self.dpi));
            let (width, height) = (f.bounds.width as i32, f.bounds.height as i32);
            if width < cw + 2 * gap || height < ch + 2 * gap {
                self.hide_readout();
                return;
            }
            let left = place(x, width, cw, gap);
            let top = place(y, height, ch, gap);
            if self.scopes.chip.is_null() {
                self.scopes.chip = create(self.hwnd);
            }
            if self.scopes.chip.is_null() {
                return;
            }
            let previous = self.scopes.point.replace(point);
            if previous.is_some_and(|(cx, cy, _)| (x, y) == (cx, cy)) {
                InvalidateRect(self.scopes.chip, null(), 0);
                return;
            }
            let moving = previous.is_some();
            if !moving {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
            }
            SetWindowPos(
                self.scopes.chip,
                self.tool.hwnd, // Keep the readout below the interactive tool.
                screen.x - x + left,
                screen.y - y + top,
                cw,
                ch,
                SWP_NOACTIVATE
                    | SWP_NOOWNERZORDER
                    | if moving {
                        SWP_NOSIZE | SWP_NOZORDER
                    } else {
                        SWP_SHOWWINDOW
                    },
            );
            InvalidateRect(self.scopes.chip, null(), 0);
        }
    }

    pub(super) fn paint_scopes(&self, p: &Canvas, x: i32, w: i32, h: i32) {
        let bottom = h - 94;
        let Some(frame) = &self.scopes.frame else {
            p.fill(x, 124, w, (bottom - 124).max(1), OFF);
            p.label(
                [x + 4, (bottom + 124) / 2 - 16, w - 8, 32],
                self.scopes.status,
                14,
                500,
                MUTED,
                CENTER,
            );
            p.label(
                [x, bottom + 12, w, 22],
                "Rendered samples only • no desktop recording",
                13,
                450,
                MUTED,
                LEFT,
            );
            return;
        };
        let quad = self.scopes.mode == SCOPE_QUAD;
        let cols = if quad { 2 } else { 1 };
        let cell_w = (w + 8) / cols;
        let cell_h = (bottom - 124) / cols;
        let hdr = self.hdr_frame();
        for (i, title) in ["RGB PARADE", "Y′ WAVEFORM", "VECTORSCOPE", "RGB HISTOGRAM"]
            .into_iter()
            .enumerate()
        {
            if !quad && i + SCOPE_PARADE != self.scopes.mode {
                continue;
            }
            let cx = if quad { x + (i as i32 % 2) * cell_w } else { x };
            let cy = if quad {
                124 + (i as i32 / 2) * cell_h
            } else {
                124
            };
            let (cw, ch) = (cell_w - 8, cell_h - 8);
            let source = hdr.filter(|_| i == 1 || i == 3);
            let title = match (i, source.is_some()) {
                (1, true) => "SOURCE PQ WAVEFORM",
                (3, true) => "SOURCE PQ HISTOGRAM",
                _ => title,
            };
            p.fill(cx, cy, cw, ch, OFF);
            p.mono([cx + 9, cy + 3, cw - 18, 20], title, 11, MUTED, LEFT);
            if cw >= 208 || !quad {
                let reference = ["0–255", "0–255", "Cb / Cr", "LOG"];
                p.mono(
                    [cx + 9, cy + 3, cw - 18, 20],
                    if source.is_some() {
                        if i == 1 { "0–10k nits" } else { "LOG COUNT" }
                    } else {
                        reference[i]
                    },
                    10,
                    0x78909f,
                    RIGHT,
                );
            }
            let (mut dw, mut dh) = ((cw - 16).max(1), (ch - 31).max(1));
            if i == 2 {
                dw = dw.min(dh);
                dh = dw;
            }
            draw_plot(
                p,
                [cx + (cw - dw) / 2, cy + 24 + (ch - 31 - dh) / 2, dw, dh],
                source
                    .map(|f| {
                        if i == 1 {
                            f.waveform.as_slice()
                        } else {
                            f.histogram.as_slice()
                        }
                    })
                    .unwrap_or(&frame.plots[i]),
            );
        }
        let y = bottom;
        let clock = if self.state.paused {
            "PAUSED"
        } else if self.scopes.misses > 0 {
            "LAST"
        } else {
            "LIVE"
        };
        let t = format!("{clock}  {}", stamp(frame.at, true));
        p.mono(
            [x, y, w - 142, 21],
            &format!(
                "Render Y′ {:>3} avg  {:>3} peak / 255",
                frame.mean, frame.peak
            ),
            12,
            ACCENT,
            LEFT,
        );
        p.mono([x + w - 142, y, 142, 21], &t, 12, TEXT, RIGHT);
        p.fill(x, y + 25, w, 1, LINE);
        let signal = match self.info.transfer.as_str() {
            "pq" => "HDR · PQ",
            "hlg" => "HDR · HLG",
            "" => "Transfer unknown",
            t => t,
        };
        p.label(
            [x, y + 29, w, 22],
            &format!(
                "Decoded signal    {}    {}    {}",
                signal, self.info.primaries, frame.decoded_format
            ),
            14,
            600,
            TEXT,
            LEFT,
        );
        let value = |n: Option<u32>| n.map(|v| v.to_string()).unwrap_or_else(|| "—".to_owned());
        let details = if frame.max_cll.is_some()
            || frame.max_fall.is_some()
            || frame.mastering_peak.is_some()
        {
            format!(
                "Metadata (nits): MaxCLL {}  MaxFALL {}  Master {}",
                value(frame.max_cll),
                value(frame.max_fall),
                value(frame.mastering_peak)
            )
        } else {
            "No authored light-level tags reported".into()
        };
        p.label([x, y + 52, w, 19], &details, 12, 400, MUTED, LEFT);
        p.label(
            [x, y + 72, w, 20],
            "Hover for rendered 8-bit RGB and Y′709.",
            13,
            450,
            MUTED,
            LEFT,
        );
    }
}

fn place(at: i32, extent: i32, size: i32, gap: i32) -> i32 {
    let preferred = if at + size + gap <= extent {
        at + gap
    } else {
        at - gap - size
    };
    preferred.clamp(0, extent - size)
}

fn draw_plot(p: &Canvas, [x, y, width, height]: [i32; 4], pixels: &[u32]) {
    if pixels.len() != SIDE * SIDE {
        return;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: SIDE as i32,
            biHeight: -(SIDE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        SetStretchBltMode(p.dc, HALFTONE);
        SetBrushOrgEx(p.dc, 0, 0, null_mut());
        StretchDIBits(
            p.dc,
            px(x, p.dpi),
            px(y, p.dpi),
            px(width, p.dpi),
            px(height, p.dpi),
            0,
            0,
            SIDE as i32,
            SIDE as i32,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}

unsafe fn create(owner: HWND) -> HWND {
    let module = GetModuleHandleW(null());
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: module,
        lpszClassName: CLASS,
        ..Default::default()
    };
    RegisterClassW(&class);
    let chip = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        CLASS,
        w!("Rendered pixel sample"),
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
    if !chip.is_null() {
        let corner = DWMWCP_ROUNDSMALL;
        DwmSetWindowAttribute(
            chip,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corner).cast(),
            4,
        );
    }
    chip
}

unsafe extern "system" fn proc(hwnd: HWND, message: u32, w: usize, l: isize) -> isize {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = if message == WM_PAINT {
                BeginPaint(hwnd, &mut paint)
            } else {
                w as HDC
            };
            let p = Canvas {
                dc,
                dpi: GetDpiForWindow(hwnd).max(96) as i32,
            };
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            inspect(|a| {
                buffered(dc, p.dpi, rect, |p| {
                    let Some((x, y, c)) = a.scopes.point else {
                        return;
                    };
                    p.fill(0, 0, W, H, LINE);
                    p.fill(1, 1, W - 2, H - 2, PANEL);
                    p.fill(12, 12, 44, 44, 0x465566);
                    p.fill(13, 13, 42, 42, c.color());
                    p.mono(
                        [66, 5, W - 73, 19],
                        &format!("RGB {:>3} {:>3} {:>3}", c.0, c.1, c.2),
                        13,
                        TEXT,
                        LEFT,
                    );
                    p.mono(
                        [66, 24, W - 73, 19],
                        &format!("#{:06X}   Y′ {:>3}", c.color(), c.luma()),
                        12,
                        ACCENT,
                        LEFT,
                    );
                    let signal = match a.info.transfer.as_str() {
                        "pq" => "PQ",
                        "hlg" => "HLG",
                        _ => "OUT",
                    };
                    p.mono(
                        [66, 42, W - 73, 19],
                        &a.scopes
                            .frame
                            .as_ref()
                            .and_then(|f| a.hdr_point(f.bounds, x, y))
                            .map_or_else(
                                || format!("{signal}  {x}, {y}"),
                                |n| format!("Src ≈ {n:.1} nits"),
                            ),
                        11,
                        MUTED,
                        LEFT,
                    );
                })
            });
            if message == WM_PAINT {
                EndPaint(hwnd, &paint);
            }
            0
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, FASTEST, SLOWEST, cadence, place};
    #[test]
    fn cadence_follows_capture_cost_with_a_hard_ceiling() {
        assert_eq!(cadence(680_000, Duration::from_millis(3)), FASTEST);
        assert_eq!(
            cadence(680_000, Duration::from_millis(19)),
            Duration::from_millis(114)
        );
        assert_eq!(
            cadence(2_000_000, Duration::ZERO),
            Duration::from_millis(90)
        );
        assert_eq!(
            cadence(4_953_600, Duration::ZERO),
            Duration::from_millis(180)
        );
        assert_eq!(
            cadence(8_294_400, Duration::ZERO),
            Duration::from_millis(250)
        );
        assert_eq!(
            cadence(8_294_400, Duration::from_millis(60)),
            Duration::from_millis(360)
        );
        assert_eq!(cadence(1_000_000, Duration::from_millis(200)), SLOWEST);
    }
    #[test]
    fn chip_flips_at_each_edge_on_normal_and_high_dpi_windows() {
        for scale in [1, 2, 3] {
            let (extent, size, gap) = (900 * scale, 222 * scale, 17 * scale);
            for at in 0..extent {
                let origin = place(at, extent, size, gap);
                assert!(origin >= 0 && origin + size <= extent);
                assert!(at < origin || at >= origin + size);
            }
        }
    }
}
