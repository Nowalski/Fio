//! Transient fullscreen transport. The video surfaces remain the same size;
//! a separate opaque child hosts the plate and the existing Win32 controls
//! stay foreground siblings with their original focus and accessibility.
use super::*;

const CLASS: windows_sys::core::PCWSTR = w!("Fio.FullscreenTransport.1");
const HEIGHT: i32 = 104;
const INSET: i32 = 18;
const HOLD: Duration = Duration::from_millis(2800);
pub(super) const IDS: [usize; 13] = [
    VOL,
    CLOCK,
    PREV,
    BACK,
    PLAY,
    FORWARD,
    NEXT,
    REPEAT,
    AUDIO,
    SUB,
    SPEED,
    FULL,
    REJOIN_LIVE,
];

#[derive(Default)]
pub(super) struct Hud {
    pub hwnd: HWND,
    until: Option<Instant>,
    pointer: Option<(i32, i32)>,
    keyboard: bool,
    pub(super) remaining: bool,
}

impl Hud {
    pub(super) fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            ..Default::default()
        }
    }
}

pub(super) unsafe fn create(parent: HWND, instance: HINSTANCE) -> HWND {
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: CLASS,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return null_mut();
    }
    CreateWindowExW(
        0,
        CLASS,
        w!("Fullscreen transport"),
        WS_CHILD | WS_CLIPSIBLINGS,
        0,
        0,
        1,
        1,
        parent,
        null_mut(),
        instance,
        null(),
    )
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if inspect(|a| buffered(dc, a.dpi, ps.rcPaint, |p| a.paint_hud(p))).is_none() {
                SetDCBrushColor(dc, rgb(BG));
                FillRect(dc, &ps.rcPaint, GetStockObject(DC_BRUSH));
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

fn bounds(w: i32, h: i32) -> (i32, i32, i32) {
    let width = (w - INSET * 2).clamp(1, 1104);
    ((w - width) / 2, (h - HEIGHT - INSET).max(0), width)
}

impl App {
    pub(super) fn hud_box(&self) -> (i32, i32, i32) {
        bounds(self.w, self.h)
    }
    pub(super) fn hud_open(&self) -> bool {
        self.full.is_some() && !self.hud.hwnd.is_null() && self.hud.until.is_some()
    }
    pub(super) fn hud_contains(&self, x: i32, y: i32) -> bool {
        let (left, top, width) = self.hud_box();
        self.hud_open() && (left..left + width).contains(&x) && (top..top + HEIGHT).contains(&y)
    }
    pub(super) fn hud_seek(&self) -> (i32, i32, i32) {
        let (x, y, w) = self.hud_box();
        (x + 20, y + 41, w - 40)
    }
    pub(super) fn hud_volume(&self) -> (i32, i32, i32) {
        let (x, y, w) = self.hud_box();
        (x + 55, y + 76, if w >= 790 { 78 } else { 48 })
    }
    pub(super) fn hud_reveal(&mut self, keyboard: bool) {
        if self.full.is_none() || self.hud.hwnd.is_null() {
            return;
        }
        let already = self.hud_open();
        self.hud.keyboard |= keyboard;
        self.hud.until = Some(Instant::now() + HOLD);
        if !already {
            self.sync_labels();
            self.place_hud(&mut |id, x, y, w, h, enabled| self.show(id, x, y, w, h, enabled));
            self.layout_hud_plate();
            unsafe { SetTimer(self.hwnd, TIMER_HUD, 150, None) };
        }
    }
    pub(super) fn hud_pointer(&mut self, x: i32, y: i32) {
        if self.full.is_none() || self.hud.pointer == Some((x, y)) {
            return;
        }
        self.hud.pointer = Some((x, y));
        self.hud.keyboard = false;
        self.hud_reveal(false);
        unsafe {
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        }
    }
    pub(super) fn hud_hide(&mut self) {
        if self.hud.until.take().is_some() {
            self.preview_cancel(false);
            self.hover = None;
            unsafe {
                KillTimer(self.hwnd, TIMER_HUD);
                ShowWindow(self.hud.hwnd, SW_HIDE);
                if self.full.is_some() {
                    if IDS.iter().any(|id| self.ctrl(*id) == GetFocus()) {
                        SetFocus(self.hwnd);
                    }
                    for id in IDS {
                        ShowWindow(self.ctrl(id), SW_HIDE);
                    }
                    self.layout_sleep();
                    // Expose the uncovered band even when the picture is paused.
                    // This repaints, but does not resize or seek the video.
                    let (x, y, w) = self.hud_box();
                    RedrawWindow(
                        self.hwnd,
                        &rect(self.dpi, x, y, w, HEIGHT),
                        null_mut(),
                        RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN,
                    );
                }
            }
        }
        self.hud.pointer = unsafe {
            let mut point = POINT::default();
            (self.full.is_some()
                && GetCursorPos(&mut point) != 0
                && ScreenToClient(self.hwnd, &mut point) != 0)
                .then(|| (dp(point.x, self.dpi), dp(point.y, self.dpi)))
        };
        // Windows may synthesize WM_MOUSEMOVE when a child below the cursor
        // disappears. Do not reopen until the coordinates actually change.
        self.hud.keyboard = false;
    }
    pub(super) fn hud_idle(&mut self) {
        if !self.hud_open() {
            return;
        }
        // Pin keyboard navigation only as long as focus rests on a dock
        // control. Moving into an owned tool does not deactivate this app,
        // so WM_ACTIVATEAPP alone cannot release the fullscreen dock.
        let focus = unsafe { GetFocus() };
        let keyboard_controls =
            self.hud.keyboard && !focus.is_null() && IDS.iter().any(|id| self.ctrl(*id) == focus);
        self.hud.keyboard = keyboard_controls;
        if self.drag.is_some() || popup::tracking() || keyboard_controls {
            self.hud.until = Some(Instant::now() + HOLD);
            return;
        }
        // The buttons take the mouse messages over the bar, so look here:
        // moving on it keeps it open, and so does resting on it while
        // paused (stepping frames). Playing, a resting mouse lets it hide.
        let over = unsafe {
            let mut point = POINT::default();
            (GetForegroundWindow() == self.hwnd
                && GetCursorPos(&mut point) != 0
                && ScreenToClient(self.hwnd, &mut point) != 0)
                .then(|| (dp(point.x, self.dpi), dp(point.y, self.dpi)))
                .filter(|&(x, y)| self.hud_contains(x, y))
        };
        if over.is_some() && (self.state.paused || self.hud.pointer != over) {
            self.hud.pointer = over;
            self.hud.until = Some(Instant::now() + HOLD);
            return;
        }
        if self.hud.until.is_some_and(|at| at <= Instant::now()) {
            self.hud_hide();
            unsafe {
                let mut point = POINT::default();
                if GetForegroundWindow() == self.hwnd && GetCursorPos(&mut point) != 0 {
                    let hovered = WindowFromPoint(point);
                    if hovered == self.hwnd || IsChild(self.hwnd, hovered) != 0 {
                        SetCursor(null_mut());
                    }
                }
            }
        }
    }
    pub(super) fn place_hud(&self, place: &mut impl FnMut(usize, i32, i32, i32, i32, bool)) {
        if !self.hud_open() {
            return;
        }
        let (left, top, width) = self.hud_box();
        let mid = left + width / 2;
        let right = left + width;
        let y = top + 76;
        let prior = self.queue_neighbor(-1).is_some();
        let next = self.queue_neighbor(1).is_some();
        let still = self.info.still;
        let motion = self.info.motion_video();
        place(VOL, left + 12, y - 18, 36, 36, !still);
        if let Some((x, y, w, h, enabled)) = self.live_action_rect() {
            place(REJOIN_LIVE, x, y, w, h, enabled);
        }
        if width >= 790 {
            place(
                CLOCK,
                left + 147,
                y - 16,
                156.min(width / 2 - 266),
                32,
                self.loaded,
            );
        }
        // One 6 DIP gap between transport buttons, and in the right group.
        place(PREV, mid - 111, y - 19, 38, 38, prior);
        place(BACK, mid - 67, y - 19, 38, 38, motion);
        place(
            PLAY,
            mid - 23,
            y - 23,
            46,
            46,
            self.loaded && (!still || next),
        );
        place(FORWARD, mid + 29, y - 19, 38, 38, motion);
        place(NEXT, mid + 73, y - 19, 38, 38, next);
        place(REPEAT, mid + 117, y - 19, 38, 38, self.loaded && !still);
        place(FULL, right - 47, y - 19, 38, 38, true);
        if width >= 590 {
            place(SPEED, right - 111, y - 17, 58, 34, self.loaded && !still);
        }
        if width >= 675 {
            place(SUB, right - 155, y - 19, 38, 38, motion);
        }
        if width >= 750 {
            place(AUDIO, right - 199, y - 19, 38, 38, self.loaded && !still);
        }
    }
    pub(super) fn layout_hud_plate(&self) {
        unsafe {
            if !self.hud_open() {
                if !self.hud.hwnd.is_null() {
                    ShowWindow(self.hud.hwnd, SW_HIDE);
                }
                return;
            }
            let (x, y, w) = self.hud_box();
            let (width, height) = (px(w, self.dpi), px(HEIGHT, self.dpi));
            SetWindowPos(
                self.hud.hwnd,
                HWND_TOP,
                px(x, self.dpi),
                px(y, self.dpi),
                width,
                height,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
            let region = crate::chrome::rounded_region(
                width,
                height,
                crate::chrome::overlay_radius(self.dpi),
            );
            if !region.is_null() && SetWindowRgn(self.hud.hwnd, region, 1) == 0 {
                DeleteObject(region);
            }
            for id in IDS {
                let button = self.ctrl(id);
                if IsWindowVisible(button) != 0 {
                    SetWindowPos(
                        button,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            InvalidateRect(self.hud.hwnd, null(), 0);
        }
        self.layout_sleep();
    }
    fn paint_hud(&self, p: &Canvas) {
        let (lx, ly, w) = self.hud_box();
        p.fill(0, 0, w + 2, HEIGHT + 2, BG);
        p.fill(8, 0, w - 16, 1, LINE);
        p.fill(0, 8, 1, HEIGHT - 16, LINE);
        p.fill(w - 1, 8, 1, HEIGHT - 16, LINE);
        p.fill(8, HEIGHT - 1, w - 16, 1, LINE);
        let name = self.queue.playing().map(title).unwrap_or_else(|| {
            if self.stream.is_some() {
                "Network stream".into()
            } else {
                String::new()
            }
        });
        if let Some(toast) = &self.toast {
            // Fullscreen has no title bar; the plate carries notices.
            p.label([19, 5, w - 38, 25], toast, 13, 600, ACCENT, LEFT);
        } else {
            p.label([19, 5, w - 322, 25], &name, 14, 600, TEXT, LEFT);
        }
        let hint = if self.toast.is_some() {
            ""
        } else if self.wiping() {
            "A/B wipe  ·  Esc exits fullscreen"
        } else if self.compare.is_some() {
            "A/B compare  ·  Esc exits fullscreen"
        } else {
            "Esc exits fullscreen"
        };
        p.mono([w - 282, 6, 262, 23], hint, 11, MUTED, RIGHT);
        let (gx, gy, len) = self.hud_seek();
        let (x, y) = (gx - lx, gy - ly);
        let drag = match self.drag {
            Some(Drag::Time(t)) => Some(t),
            _ => None,
        };
        let progress = drag.unwrap_or(self.state.position);
        self.paint_timeline(p, (x, y, len), w);
        let (x, y, len) = self.hud_volume();
        self.paint_volume(p, (x - lx, y - ly, len));
        if (650..790).contains(&w) && self.loaded {
            p.mono(
                [x - lx + len + 8, 60, w / 2 - (x - lx + len + 8) - 115, 30],
                &if self.live_timeline() {
                    self.live_time_label()
                } else {
                    stamp(progress, false)
                },
                11,
                MUTED,
                LEFT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fullscreen_transport_fits_and_centres_at_normal_and_ultrawide_sizes() {
        assert_eq!(bounds(3440, 1440), (1168, 1318, 1104));
        assert_eq!(bounds(640, 480), (18, 358, 604));
        assert_eq!(bounds(800, 600), (18, 478, 764));
    }
}
