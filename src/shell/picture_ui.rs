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
        w!("Fio playback volume, 0 to 150 percent"),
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
                let pos = (min + fraction.clamp(0., 1.) * (max - min)).round() as isize;
                SendMessageW(hwnd, TBM_SETPOS, 1, pos);
                SendMessageW(
                    GetParent(hwnd),
                    WM_HSCROLL,
                    TB_THUMBTRACK as usize,
                    hwnd as isize,
                );
            }
            // The native trackbar keeps capture, tab focus and keyboard handling.
            DefSubclassProc(hwnd, msg, w, l)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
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
            let en = IsWindowEnabled(hwnd) != 0;
            let boosted = id == VOLUME_SLIDER && SendMessageW(hwnd, WM_USER, 0, 0) > 100;
            buffered(dc, dpi, all, |p| {
                p.fill(0, 0, width + 2, height + 2, PANEL);
                p.fill(left - 8, height / 2 - 8, width_track + 16, 16, BG);
                p.track(
                    (left, height / 2, width_track),
                    Some(cx),
                    if boosted {
                        CORAL
                    } else if en {
                        ACCENT
                    } else {
                        LINE
                    },
                    if en { TEXT } else { MUTED },
                    5,
                );
                if id == VOLUME_SLIDER && SendMessageW(hwnd, TBM_GETRANGEMAX, 0, 0) > 100 {
                    p.fill(left + width_track * 2 / 3, height / 2 - 7, 1, 14, MUTED);
                }
                if GetFocus() == hwnd {
                    p.fill(left, height - 3, width_track, 1, ACCENT);
                }
            });
            EndPaint(hwnd, &ps);
            0
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(slider_proc), id);
            DefSubclassProc(hwnd, msg, w, l)
        }
        _ => {
            let result = DefSubclassProc(hwnd, msg, w, l);
            if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE) {
                InvalidateRect(hwnd, null(), 0);
            }
            result
        }
    }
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
