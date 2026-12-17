use super::*;
use crate::picture::{self, Recipe};

pub(super) unsafe fn create(parent: HWND, module: HINSTANCE) {
    new_slider(
        parent,
        module,
        BRIGHTNESS,
        w!("Picture brightness"),
        -(picture::LIMIT as isize),
        picture::LIMIT as isize,
    );
    new_slider(
        parent,
        module,
        VOLUME_SLIDER,
        w!("Fio playback volume"),
        0,
        150,
    );
    new_slider(
        parent,
        module,
        CAPTION_SIZE,
        w!("Subtitle text size, 65 to 175 percent"),
        65,
        175,
    );
    new_slider(
        parent,
        module,
        CAPTION_POSITION,
        w!("Primary subtitle position, top to bottom"),
        0,
        100,
    );
    new_slider(
        parent,
        module,
        CAPTION_SECOND_POSITION,
        w!("Second subtitle position, top to bottom"),
        0,
        100,
    );
}

unsafe fn new_slider(
    parent: HWND,
    module: HINSTANCE,
    id: usize,
    name: windows_sys::core::PCWSTR,
    min: isize,
    max: isize,
) {
    let slider = CreateWindowExW(
        0,
        TRACKBAR_CLASSW,
        name,
        WS_TABSTOP | WS_CHILD | TBS_NOTICKS,
        0,
        0,
        1,
        1,
        parent,
        id as _,
        module,
        null(),
    );
    SendMessageW(slider, TBM_SETRANGEMIN, 0, min);
    SendMessageW(slider, TBM_SETRANGEMAX, 0, max);
    SendMessageW(slider, TBM_SETLINESIZE, 0, 1);
    SendMessageW(slider, TBM_SETPAGESIZE, 0, 5);
    SendMessageW(slider, TBM_SETPOS, 0, 0);
    SetWindowSubclass(slider, Some(slider_proc), id, 0);
}

unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN
            if matches!(
                id,
                VOLUME_SLIDER | CAPTION_SIZE | CAPTION_POSITION | CAPTION_SECOND_POSITION
            ) =>
        {
            let mut channel = RECT::default();
            let mut thumb = RECT::default();
            SendMessageW(hwnd, TBM_GETCHANNELRECT, 0, (&raw mut channel) as isize);
            SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, (&raw mut thumb) as isize);
            let x = l as u16 as i16 as i32;
            if (x < thumb.left || x >= thumb.right) && channel.right > channel.left {
                let fraction =
                    f64::from(x - channel.left) / f64::from(channel.right - channel.left);
                let max = SendMessageW(hwnd, TBM_GETRANGEMAX, 0, 0) as f64;
                let min = SendMessageW(hwnd, TBM_GETRANGEMIN, 0, 0) as f64;
                let pos = if id == VOLUME_SLIDER && max == 150. {
                    presentation::volume_at(x - channel.left, channel.right - channel.left).round()
                        as isize
                } else {
                    (min + fraction.clamp(0., 1.) * (max - min)).round() as isize
                };
                SendMessageW(hwnd, TBM_SETPOS, 1, pos);
                SendMessageW(
                    GetParent(hwnd),
                    WM_HSCROLL,
                    TB_THUMBTRACK as usize,
                    hwnd as isize,
                );
            }
            // The native trackbar keeps capture, tab focus and keyboard handling.
            let result = DefSubclassProc(hwnd, msg, w, l);
            repaint_slider(hwnd);
            result
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            paint_slider(hwnd, id, dc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_PRINTCLIENT => {
            paint_slider(hwnd, id, w as HDC);
            0
        }
        // Native geometry refreshes the thumb; then invalidate our whole rail, which
        // can change ink at 100% even where the thumb didn't pass.
        TBM_SETPOS | TBM_SETRANGE | TBM_SETRANGEMIN | TBM_SETRANGEMAX => {
            let result = DefSubclassProc(hwnd, msg, w, l);
            if w != 0 {
                repaint_slider(hwnd);
            }
            result
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(slider_proc), id);
            DefSubclassProc(hwnd, msg, w, l)
        }
        _ => {
            let track_input = matches!(
                msg,
                WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_KEYDOWN
            ) || (msg == WM_MOUSEMOVE && GetCapture() == hwnd);
            let before = if track_input {
                SendMessageW(hwnd, TBM_GETPOS, 0, 0)
            } else {
                0
            };
            let result = DefSubclassProc(hwnd, msg, w, l);
            if (track_input && SendMessageW(hwnd, TBM_GETPOS, 0, 0) != before)
                || matches!(
                    msg,
                    WM_SETFOCUS
                        | WM_KILLFOCUS
                        | WM_ENABLE
                        | WM_CAPTURECHANGED
                        | WM_CANCELMODE
                        | WM_SIZE
                        | WM_DPICHANGED_AFTERPARENT
                        | WM_THEMECHANGED
                        | TBM_SETPOSNOTIFY
                )
            {
                repaint_slider(hwnd);
            }
            result
        }
    }
}

unsafe fn repaint_slider(hwnd: HWND) {
    // Invalidate the entire child, not its parent or other sliders. Windows
    // coalesces pointer motion into one paint when the queue can render it.
    InvalidateRect(hwnd, null(), 0);
}

unsafe fn paint_slider(hwnd: HWND, id: usize, dc: HDC) {
    if dc.is_null() {
        return;
    }
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let mut all = RECT::default();
    let mut track = RECT::default();
    let mut thumb = RECT::default();
    GetClientRect(hwnd, &mut all);
    SendMessageW(hwnd, TBM_GETCHANNELRECT, 0, (&raw mut track) as isize);
    SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, (&raw mut thumb) as isize);
    let (width, height) = (dp(all.right, dpi), dp(all.bottom, dpi));
    let left = dp(track.left, dpi).max(9);
    let width_track = (dp(track.right, dpi).min(width - 9) - left).max(1);
    let cx = dp((thumb.left + thumb.right) / 2, dpi) - left;
    let enabled = IsWindowEnabled(hwnd) != 0;
    let gain = id == VOLUME_SLIDER;
    let boosted = gain && SendMessageW(hwnd, TBM_GETPOS, 0, 0) > 100;
    let ink = if !enabled {
        LINE
    } else if boosted {
        CORAL
    } else {
        ACCENT
    };
    buffered(dc, dpi, all, |p| {
        p.fill(0, 0, width + 2, height + 2, PANEL);
        p.track(
            (left, height / 2, width_track),
            Some(cx),
            ink,
            if enabled { TEXT } else { MUTED },
            5,
        );
        if gain && SendMessageW(hwnd, TBM_GETRANGEMAX, 0, 0) > 100 {
            let normal = presentation::normal_tick(track.right - track.left);
            let logical = dp(track.left + normal, dpi).clamp(left, left + width_track);
            p.fill(logical, height / 2 - 7, 1, 14, MUTED);
        }
        if enabled && GetFocus() == hwnd {
            p.fill(left, height - 3, width_track, 1, ACCENT);
        }
    });
}

impl App {
    pub(super) fn picture_available(&self) -> Result<(), &'static str> {
        picture::availability(
            &self.info,
            self.loaded,
            self.compare.is_some(),
            self.stream.is_some(),
        )
    }
    pub(super) fn picture_effect(&self) -> Recipe {
        if self.picture_available().is_ok() {
            self.picture
        } else {
            Recipe::default()
        }
    }
    pub(super) fn sync_picture(&mut self) {
        let effect = self.picture_effect();
        if effect != self.picture_sent {
            self.picture_sent = effect;
            self.engine.send(Command::Picture(effect));
        }
    }
    pub(super) fn set_picture(&mut self, new: Recipe) {
        if self.picture_available().is_err() && new != Recipe::default() {
            return;
        }
        self.picture_problem = None;
        self.picture = new.normalized();
        self.sync_picture();
        self.layout_tool();
    }
}
