//! Native buttons have real window text for UI Automation. Glyphs are presentation
//! only. Paint on demand; no timer or animation when the player is idle.
#![allow(unsafe_op_in_unsafe_fn)]
pub mod menu_art;
mod symbols;
mod textmask;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
/// Marks a button that is one row of a settings card.
pub const CARD_ROW: windows_sys::core::PCWSTR = w!("FioCard");
pub const OPEN: usize = 101;
pub const QUEUE: usize = 102;
pub const LAB: usize = 103;
pub const MORE: usize = 104;
pub const START: usize = 105;
pub const FOLDER: usize = 106;
pub const PREV: usize = 107;
pub const BACK: usize = 108;
pub const PLAY: usize = 109;
pub const FORWARD: usize = 110;
pub const NEXT: usize = 111;
pub const VOL: usize = 112;
pub const CLOCK: usize = 113;
pub const SUB: usize = 114;
pub const AUDIO: usize = 115;
pub const SPEED: usize = 116;
pub const FULL: usize = 117;
pub const CLOSE: usize = 118;
pub const ADD: usize = 119;
pub const UP: usize = 120;
pub const DOWN: usize = 121;
pub const REMOVE: usize = 122;
pub const JUMP: usize = 123;
pub const COMPARE: usize = 124;
pub const NOTE: usize = 125;
pub const EXPORT: usize = 126;
pub const DETAILS: usize = 127;
pub const STOP_COMPARE: usize = 128;
pub const OFFSET_MINUS: usize = 129;
pub const OFFSET_PLUS: usize = 130;
pub const COPY: usize = 131;
pub const WIPE: usize = 132;
pub const DEMO: usize = 133;
pub const PREFERENCES: usize = 134;
pub const PREF_COMPACT: usize = 135;
pub const PREF_DARK: usize = 136;
pub const PREF_NEXT: usize = 137;
pub const PREF_HW: usize = 138;
pub const PREF_HISTORY: usize = 139;
pub const PREF_CLEAR: usize = 140;
pub const REPEAT: usize = 141;
pub const CONTINUE: usize = 142;
pub const RECENT_HOME: usize = 143;
pub const PREF_RESUME: usize = 144;
pub const SKIP_FILE: usize = 145;
pub const OPEN_SAVED: usize = 146;
pub const SAVE_SAVED: usize = 147;
pub const CONNECT_STREAM: usize = 148;
pub const RETRY_MEDIA: usize = 149;
pub const UPDATE_CHECK_BUTTON: usize = 150;
pub const UPDATE_DOWNLOAD: usize = 151;
pub const UPDATE_FOLDER: usize = 152;
pub const UPDATE_TRACK_STABLE: usize = 153;
pub const UPDATE_TRACK_NIGHTLY: usize = 154;
pub const PICTURE_ORIGINAL: usize = 155;
pub const PICTURE_CINEMA: usize = 156;
pub const PICTURE_RESET: usize = 157;
pub const PAIR_PLAY: usize = 158;
pub const PAIR_VIEW: usize = 159;
pub const SOUND_RESET: usize = 160;
pub const SOUND_MUTE: usize = 161;
pub const FRAME_FROM_PICTURE: usize = 162;
pub const FRAME_ORIGINAL: usize = 163;
pub const FRAME_CLASSIC: usize = 164;
pub const FRAME_WIDE: usize = 165;
pub const FRAME_SCOPE: usize = 166;
pub const FRAME_SQUARE: usize = 167;
pub const QUEUE_REPEAT: usize = 168;
pub const HELP_SHORTCUTS: usize = 169;
pub const HELP_DOCTOR: usize = 170;
pub const HELP_ABOUT: usize = 171;
pub const ABOUT_LICENSE: usize = 172;
pub const ABOUT_NOTICES: usize = 173;
pub const HELP_CENTER_BUTTON: usize = 174;
pub const OPEN_LICENSES: usize = 175;
pub const LEGAL_BACK: usize = 176;
pub const REVIEW_KEEP: usize = 177;
pub const REVIEW_DISCARD: usize = 178;
pub const REVIEW_SAVE: usize = 179;
pub const QUEUE_SHUFFLE: usize = 180;
pub const QUEUE_PLAY_NEXT: usize = 181;
pub const QUEUE_PLAY_SELECTED: usize = 182;
pub const REJOIN_LIVE: usize = 183;
pub const CAPTIONS_RESET: usize = 184;
pub const SCENE_SKIP: usize = 185;
pub const SCENE_CONTINUE: usize = 186;
pub const CAPTION_COLOR_CHOICE: usize = 187;
pub const SCENE_NEW: usize = 188;
pub const SCENE_TYPE: usize = 189;
pub const SCENE_START_NOW: usize = 190;
pub const SCENE_END_NOW: usize = 191;
pub const SCENE_SAVE_MARKER: usize = 192;
pub const SCENE_REMOVE_MARKER: usize = 193;
pub const SCENE_EXPORT_BUTTON: usize = 194;
pub const SCENE_IMPORT_BUTTON: usize = 195;
pub const SCOPE_QUAD: usize = 196;
pub const SCOPE_PARADE: usize = 197;
pub const SCOPE_WAVE: usize = 198;
pub const SCOPE_VECTOR: usize = 199;
pub const SCOPE_HIST: usize = 200;
pub const LAST_BUTTON: usize = SCOPE_HIST;
pub const SEARCH: usize = 201;
pub const LIST: usize = 202;
pub const TIME: usize = 203;
pub const ENTRY: usize = 204;
pub const NOTES: usize = 205;
pub const URL_FIELD: usize = 206;
pub const BRIGHTNESS: usize = 208;
pub const VOLUME_SLIDER: usize = 209;
pub const LEGAL_TEXT: usize = 210;
pub const QUEUE_UP_NEXT_TEXT: usize = 211;
pub const CAPTION_SIZE: usize = 212;
pub const CAPTION_POSITION: usize = 213;
pub const CAPTION_SECOND_POSITION: usize = 214;
pub const SCENE_ROWS: usize = 215;
pub const SCENE_LABEL: usize = 216;
pub const SCENE_FROM: usize = 217;
pub const SCENE_UNTIL: usize = 218;
pub const SCENE_TARGET: usize = 219;
pub const DECODE_GPU: usize = 220;
pub const DECODE_CPU: usize = 221;
pub const DECODE_OVERLAY: usize = 222;
pub const HDR_MEASURE: usize = 223;
pub const SOUND_RECONNECT: usize = 224;
pub const PREF_AUTO_INTRO: usize = 225;
pub const CUE_QUERY: usize = 226;
pub const CUE_ROWS: usize = 227;
pub const CUE_GO: usize = 228;
pub const CUE_LOAD: usize = 229;
pub const SCENE_REVERT_DRAFT: usize = 230;
pub const SCENE_PREVIEW_START: usize = 231;
pub const SCENE_TARGET_NOW: usize = 232;
pub const SCENE_PREVIEW_TARGET: usize = 233;
pub const SCENE_EDIT_FEEDBACK: usize = 234;
pub const CROP_DETECT: usize = 235;
pub const CROP_APPLY: usize = 236;
pub const CROP_RESET: usize = 237;
pub const SOUND_DIALOGUE: usize = 238;
pub const SOUND_OUTPUT: usize = 239;
pub const ABOUT_UPDATES: usize = 240;
pub const PREF_SEARCH: usize = 241;
/// Picture, Sound and Captions share one panel with these tabs.
pub const TAB_PICTURE: usize = 242;
pub const TAB_SOUND: usize = 243;
pub const TAB_CAPTIONS: usize = 244;
/// Preferences › Advanced.
pub const PREF_ADVANCED: usize = 245;
pub const PREF_SKIP_INTROS: usize = 246;
pub const PREF_PREVIEWS: usize = 247;
pub const PREF_PAUSE_MIN: usize = 248;
pub const PREF_SEEK_STEP: usize = 249;
pub const PREF_SKIP_CREDITS: usize = 250;
pub const PREF_ALANG: usize = 251;
pub const PREF_SLANG: usize = 252;
/// A player-window control between tool IDs. Shown only while a sleep
/// timer is armed; activating it cancels the timer.
pub const SLEEP_BADGE: usize = 253;
pub const CUE_COPY: usize = 254;
pub const LAST_TOOL_CONTROL: usize = CUE_COPY;
pub const LAST_CONTROL: usize = LAST_TOOL_CONTROL;
pub const BUTTONS: &[(usize, &str)] = &[
    (OPEN, "Open media  (Ctrl+O)"),
    (QUEUE, "Play queue  (Q)"),
    (LAB, "Frame Lab  (L)"),
    (MORE, "More commands  (Alt+M)"),
    (START, "Open media"),
    (FOLDER, "Open folder"),
    (PREV, "Previous file  (PgUp)"),
    (BACK, "Previous frame  (,)"),
    (PLAY, "Play  (Space)"),
    (FORWARD, "Next frame  (.)"),
    (NEXT, "Next file  (PgDn)"),
    (VOL, "Mute  (M)"),
    (CLOCK, "00:00  /  00:00"),
    (SUB, "Subtitles  (S)"),
    (AUDIO, "Audio  (A)"),
    (SPEED, "1×"),
    (FULL, "Fullscreen  (F)"),
    (CLOSE, "Close panel  (Esc)"),
    (ADD, "Add files"),
    (UP, "Move up"),
    (DOWN, "Move down"),
    (REMOVE, "Remove"),
    (JUMP, "Go"),
    (COMPARE, "Compare files"),
    (NOTE, "Add"),
    (EXPORT, "Export notes"),
    (DETAILS, "Playback Doctor  (I)"),
    (STOP_COMPARE, "End comparison"),
    (OFFSET_MINUS, "B −10 ms"),
    (OFFSET_PLUS, "B +10 ms"),
    (COPY, "Save diagnostics"),
    (WIPE, "Wipe"),
    (DEMO, "Try the Frame Lab demo"),
    (PREFERENCES, "Preferences  (Ctrl+,)"),
    (PREF_COMPACT, "Compact audio window"),
    (PREF_DARK, "Dark menus"),
    (PREF_NEXT, "Play next automatically"),
    (PREF_HW, "Hardware decoding"),
    (PREF_HISTORY, "Remember recent files"),
    (PREF_CLEAR, "Clear recent files"),
    (REPEAT, "Repeat off  (R)"),
    (CONTINUE, "Continue watching"),
    (RECENT_HOME, "Recent files"),
    (PREF_RESUME, "Resume from saved time"),
    (SKIP_FILE, "Play next file"),
    (OPEN_SAVED, "Open saved queue…"),
    (SAVE_SAVED, "Save queue (includes file locations)"),
    (CONNECT_STREAM, "Play stream"),
    (RETRY_MEDIA, "Retry file"),
    (UPDATE_CHECK_BUTTON, "Check for updates"),
    (UPDATE_DOWNLOAD, "Download verified installer"),
    (UPDATE_FOLDER, "Open installer folder"),
    (UPDATE_TRACK_STABLE, "Stable updates"),
    (UPDATE_TRACK_NIGHTLY, "Nightly updates"),
    (PICTURE_ORIGINAL, "Original"),
    (PICTURE_CINEMA, "Cinema"),
    (PICTURE_RESET, "Reset picture"),
    (PAIR_PLAY, "Play both"),
    (PAIR_VIEW, "Wipe"),
    (SOUND_RESET, "Reset to 100%"),
    (SOUND_MUTE, "Mute"),
    (SOUND_RECONNECT, "Reconnect audio output"),
    (SOUND_OUTPUT, "Sound output"),
    (SOUND_DIALOGUE, "Dialogue boost"),
    (PREF_AUTO_INTRO, "Find intros automatically"),
    (FRAME_FROM_PICTURE, "Matte framing"),
    (FRAME_ORIGINAL, "Original (fit to window)"),
    (FRAME_CLASSIC, "Classic · 4:3"),
    (FRAME_WIDE, "Wide · 16:9"),
    (FRAME_SCOPE, "Cinema · 21:9"),
    (FRAME_SQUARE, "Square · 1:1"),
    (QUEUE_REPEAT, "Repeat queue: Off"),
    (HELP_SHORTCUTS, "Keyboard shortcuts"),
    (HELP_DOCTOR, "Playback Doctor"),
    (HELP_ABOUT, "About Fio"),
    (ABOUT_LICENSE, "Fio license"),
    (ABOUT_NOTICES, "Third-party notices"),
    (HELP_CENTER_BUTTON, "Help and guides"),
    (OPEN_LICENSES, "Licenses and notices"),
    (ABOUT_UPDATES, "Updates and release track"),
    (TAB_PICTURE, "Picture  (P)"),
    (TAB_SOUND, "Sound  (V)"),
    (TAB_CAPTIONS, "Captions"),
    (PREF_ADVANCED, "Advanced"),
    (PREF_SKIP_INTROS, "Skip intros automatically    Off"),
    (PREF_PREVIEWS, "Timeline previews    On"),
    (PREF_PAUSE_MIN, "Pause video when minimized    Off"),
    (PREF_SEEK_STEP, "Longer arrow-key seeks    Off"),
    (PREF_SKIP_CREDITS, "Skip end credits automatically    Off"),
    (PREF_ALANG, "Audio language"),
    (PREF_SLANG, "Subtitle language"),
    (LEGAL_BACK, "Back  (Alt+Left)"),
    (REVIEW_KEEP, "Keep editing"),
    (REVIEW_DISCARD, "Discard"),
    (REVIEW_SAVE, "Save all"),
    (QUEUE_SHUFFLE, "Shuffle: Off"),
    (QUEUE_PLAY_NEXT, "Play next"),
    (QUEUE_PLAY_SELECTED, "Play selected"),
    (REJOIN_LIVE, "Rejoin live"),
    (CAPTIONS_RESET, "Reset appearance"),
    (CAPTION_COLOR_CHOICE, "Color: White…"),
    (SCENE_REVERT_DRAFT, "Revert edits"),
    (SCENE_PREVIEW_START, "Preview start"),
    (SCENE_TARGET_NOW, "Use now for jump target"),
    (SCENE_PREVIEW_TARGET, "Preview jump"),
    (SCENE_NEW, "New marker"),
    (SCENE_TYPE, "Warning…"),
    (SCENE_START_NOW, "Set start to playback position"),
    (SCENE_END_NOW, "Set end to playback position"),
    (SCENE_SAVE_MARKER, "Add marker"),
    (SCENE_REMOVE_MARKER, "Remove"),
    (SCENE_EXPORT_BUTTON, "Export markers"),
    (SCENE_IMPORT_BUTTON, "Import…"),
    (SCOPE_QUAD, "Quad"),
    (SCOPE_PARADE, "Parade"),
    (SCOPE_WAVE, "Wave"),
    (SCOPE_VECTOR, "Vector"),
    (SCOPE_HIST, "RGB"),
    (SCENE_SKIP, "Skip intro"),
    (SCENE_CONTINUE, "Continue"),
    (DECODE_GPU, "Prefer GPU"),
    (DECODE_CPU, "Use CPU"),
    (DECODE_OVERLAY, "Show video overlay"),
    (HDR_MEASURE, "Measure source nits"),
    (CUE_GO, "Jump to line"),
    (CUE_LOAD, "Load subtitles…"),
    (CUE_COPY, "Copy line"),
    (CROP_DETECT, "Detect bars in this frame"),
    (CROP_APPLY, "Apply crop"),
    (CROP_RESET, "Reset crop"),
    (SLEEP_BADGE, "Cancel sleep timer"),
];
pub const BLACK: u32 = 0x06080c;
pub const BG: u32 = 0x10141b;
pub const PANEL: u32 = 0x141922;
pub const RAISED: u32 = 0x242e3b;
pub const LINE: u32 = 0x29323f;
pub const TEXT: u32 = 0xf2f4f9;
pub const MUTED: u32 = 0xa4afbf;
pub const ACCENT: u32 = 0x73ebcf;
pub const CORAL: u32 = 0xffa478;
pub const INK: u32 = 0x0e2726;
pub const LEFT: u32 = DT_LEFT;
pub const CENTER: u32 = DT_CENTER;
pub const RIGHT: u32 = DT_RIGHT;
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn text(hwnd: HWND) -> String {
    unsafe {
        let mut buf = vec![0; GetWindowTextLengthW(hwnd).clamp(0, 16_384) as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
/// Corner radius, in device pixels, that overlay buttons draw with
/// (`9 dp`). Their window region must use the same curve.
pub fn overlay_radius(dpi: i32) -> f32 {
    9. * dpi as f32 / 96.
}

/// Horizontal span `[left, right)` of each pixel row that a rounded
/// rectangle touches, symmetric left/right and top/bottom. A pixel is kept
/// when the antialiased shape covers any part of it, so the region never
/// cuts into the drawn edge (`CreateRoundRectRgn` rounds each corner a
/// little differently and clips the outer border pixels).
pub fn rounded_spans(w: i32, h: i32, radius: f32) -> Vec<(i32, i32)> {
    let r = radius.min(w as f32 / 2.).min(h as f32 / 2.).max(0.);
    (0..h)
        .map(|y| {
            // Distance from the corner circle's center to the nearest edge
            // of this pixel row, measured from the closer of top/bottom.
            let row = y.min(h - 1 - y) as f32;
            let dy = (r - (row + 1.)).max(0.);
            let inset = if dy > 0. {
                (r - (r * r - dy * dy).max(0.).sqrt()).floor() as i32
            } else {
                0
            };
            (inset, w - inset)
        })
        .collect()
}

/// Window region for a rounded overlay. Win32 owns the region once
/// `SetWindowRgn` succeeds.
pub fn rounded_region(w: i32, h: i32, radius: f32) -> HRGN {
    unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_null() {
            return region;
        }
        let spans = rounded_spans(w, h, radius);
        let mut y = 0;
        while y < spans.len() {
            // Merge equal consecutive rows into one rectangle.
            let mut end = y + 1;
            while end < spans.len() && spans[end] == spans[y] {
                end += 1;
            }
            let (l, r) = spans[y];
            let band = CreateRectRgn(l, y as i32, r, end as i32);
            if !band.is_null() {
                CombineRgn(region, region, band, RGN_OR);
                DeleteObject(band);
            }
            y = end;
        }
        region
    }
}

pub fn px(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}
pub fn dp(n: i32, dpi: i32) -> i32 {
    (n * 96 + dpi / 2) / dpi.max(1)
}
pub fn rgb(v: u32) -> u32 {
    (v & 255) << 16 | (v & 0xff00) | (v >> 16) & 255
}
pub fn font(face: &str, h: i32, bold: i32, dpi: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -px(h, dpi),
            0,
            0,
            0,
            bold,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            CLEARTYPE_QUALITY as _,
            0,
            wide(face).as_ptr(),
        )
    }
}
/// Painted labels reuse GDI fonts instead of creating and deleting one per
/// text run. A UI uses a handful of faces, sizes and DPIs; beyond the cap a
/// font is created for the caller to delete as before.
pub(crate) struct SharedFont {
    pub handle: HFONT,
    owned: bool,
}
impl Drop for SharedFont {
    fn drop(&mut self) {
        if self.owned {
            unsafe {
                DeleteObject(self.handle);
            }
        }
    }
}
/// How wide one line of text is, in DIPs, rounded up.
pub fn text_width(s: &str, size: i32, weight: i32, dpi: i32) -> i32 {
    if s.is_empty() {
        return 0;
    }
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let label = wide(s);
        let mut extent = SIZE::default();
        let mut ok = false;
        if !dc.is_null() {
            let f = shared_font("Segoe UI", size, weight, dpi);
            let old = SelectObject(dc, f.handle);
            let length = label.len() as i32 - 1;
            ok = GetTextExtentPoint32W(dc, label.as_ptr(), length, &mut extent) != 0;
            SelectObject(dc, old);
            DeleteDC(dc);
        }
        if ok {
            extent.cx * 96 / dpi.max(1) + 1
        } else {
            s.chars().count() as i32 * size / 2
        }
    }
}
pub(crate) fn shared_font(face: &str, h: i32, bold: i32, dpi: i32) -> SharedFont {
    type Key = (String, i32, i32, i32);
    thread_local! {
        static FONTS: std::cell::RefCell<Vec<(Key, HFONT)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    FONTS.with_borrow_mut(|fonts| {
        if let Some((_, handle)) = fonts
            .iter()
            .find(|((f, a, b, c), _)| f == face && (*a, *b, *c) == (h, bold, dpi))
        {
            return SharedFont {
                handle: *handle,
                owned: false,
            };
        }
        let handle = font(face, h, bold, dpi);
        if handle.is_null() || fonts.len() >= 128 {
            return SharedFont {
                handle,
                owned: !handle.is_null(),
            };
        }
        fonts.push(((face.to_owned(), h, bold, dpi), handle));
        SharedFont {
            handle,
            owned: false,
        }
    })
}
pub fn rect(dpi: i32, x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: px(x, dpi),
        top: px(y, dpi),
        right: px(x + w, dpi),
        bottom: px(y + h, dpi),
    }
}
pub struct Canvas {
    pub dc: HDC,
    pub dpi: i32,
}
impl Canvas {
    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(self.dc, rgb(c));
            FillRect(self.dc, &rect(self.dpi, x, y, w, h), brush);
        }
    }
    /// SetDIBitsToDevice copies exactly one opaque premultiplied pixel per
    /// output pixel. Convert RGBA to the top-down BGRA layout expected by GDI.
    fn blit(&self, x: i32, y: i32, image: tiny_skia::Pixmap) {
        self.blit_px(px(x, self.dpi), px(y, self.dpi), image);
    }
    fn blit_px(&self, x: i32, y: i32, mut image: tiny_skia::Pixmap) {
        let (w, h) = (image.width(), image.height());
        let bitmap = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        for pixel in image.data_mut().as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        unsafe {
            SetDIBitsToDevice(
                self.dc,
                x,
                y,
                w,
                h,
                0,
                0,
                0,
                h,
                image.data().as_ptr().cast(),
                &bitmap,
                DIB_RGB_COLORS,
            );
        }
    }
    /// Menu rows arrive in real pixels, so their edges never round apart.
    pub fn menu_row(&self, r: RECT, row: &menu_art::Row) -> bool {
        let Some(image) = row.render() else {
            return false;
        };
        self.blit_px(r.left, r.top, image);
        true
    }
    /// The box behind a group of settings.
    pub fn card(&self, x: i32, y: i32, w: i32, h: i32) {
        let r = rect(self.dpi, x, y, w, h);
        if let Some(image) = menu_art::card(r.right - r.left, r.bottom - r.top, self.dpi) {
            self.blit_px(r.left, r.top, image);
        }
    }
    pub fn waveform(&self, cx: i32, cy: i32, span: i32) {
        use crate::art::*;
        let width = span.clamp(100, 520);
        let (w, h) = (px(width, self.dpi), px(60, self.dpi));
        let Some(mut image) = tiny_skia::Pixmap::new(w as _, h as _) else {
            return;
        };
        image.fill(color(BLACK));
        let s = self.dpi as f32 / 96.;
        let limit = (width / 2 - 48).max(0) / 6;
        for i in 0..limit {
            let t = i as f32 / limit as f32;
            let j = i as f32;
            let bar = (4.
                + (39. * (j * 0.49 + 0.6).sin().abs() + 8. * (j * 2.12).cos())
                    * (1. - t).powf(1.4))
            .max(3.)
                * s;
            let value = (1. - t).powi(2) * (0.82 + 0.18 * (j * 0.71).sin());
            let shade = 0x13242b
                + ((46. * value) as u32) * 65536
                + ((114. * value) as u32) * 256
                + (96. * value) as u32;
            let stroke = (2.4 * s).round();
            for side in [-1., 1.] {
                let x = (w as f32 / 2. + side * (48. + j * 6.) * s - stroke / 2.).round();
                fill(
                    &mut image,
                    &rounded(x, (h as f32 - bar) / 2., stroke, bar, stroke / 2.),
                    &flat(shade),
                );
            }
        }
        self.blit(cx - width / 2, cy - 30, image);
    }
    /// A 16-DIP strip only. Don't rerasterize the entire player or video.
    pub fn track(
        &self,
        at: (i32, i32, i32),
        value: Option<i32>,
        ink: u32,
        thumb: u32,
        radius: i32,
    ) {
        use crate::art::*;
        let (x, y, len) = at;
        let (w, h) = (px(len + 16, self.dpi), px(16, self.dpi));
        let Some(mut image) = tiny_skia::Pixmap::new(w as _, h as _) else {
            return;
        };
        image.fill(color(BG));
        let scale = |n| px(n, self.dpi) as f32;
        let center = h as f32 / 2.;
        let size = scale(4);
        let top = (center - size * 0.5).round();
        fill(
            &mut image,
            &rounded(scale(8), top, scale(len), size, size / 2.),
            &flat(0x586980),
        );
        if let Some(t) = value {
            let progress = scale(t.clamp(0, len));
            if progress > 0. {
                fill(
                    &mut image,
                    &rounded(scale(8), top, progress, size, size / 2.),
                    &flat(ink),
                );
            }
            let x = scale(8) + progress;
            let r = scale(radius);
            if let Some(ball) = tiny_skia::PathBuilder::from_circle(x, center, r) {
                fill(&mut image, &ball, &flat(thumb));
            }
        }
        self.blit(x - 8, y - 8, image);
    }
    pub fn field(&self, x: i32, y: i32, width: i32, focused: bool) {
        use crate::art::*;
        let (a, b) = (px(width, self.dpi), px(32, self.dpi));
        let Some(mut image) = tiny_skia::Pixmap::new(a as _, b as _) else {
            return;
        };
        image.fill(color(PANEL));
        let s = self.dpi as f32 / 96.;
        for (d, c) in [
            (0., if focused { ACCENT } else { 0x5a6b82 }),
            ((if focused { 1.65 } else { 1. }) * s, RAISED),
        ] {
            fill(
                &mut image,
                &rounded(d, d, a as f32 - 2. * d, b as f32 - 2. * d, 8. * s - d),
                &flat(c),
            );
        }
        self.blit(x, y, image);
    }
    pub fn tooltip(&self, x: i32, y: i32, w: i32, h: i32) {
        use crate::art::*;
        let (a, b) = (px(w, self.dpi), px(h, self.dpi));
        let Some(mut image) = tiny_skia::Pixmap::new(a as _, b as _) else {
            return;
        };
        image.fill(color(BG));
        fill(
            &mut image,
            &rounded(0., 0., a as f32, b as f32, px(5, self.dpi) as f32),
            &flat(RAISED),
        );
        self.blit(x, y, image);
    }
    pub fn label(&self, r: [i32; 4], s: &str, size: i32, weight: i32, col: u32, align: u32) {
        self.face(r, s, size, weight, col, align, "Segoe UI")
    }
    pub fn mono(&self, r: [i32; 4], s: &str, size: i32, col: u32, align: u32) {
        self.face(r, s, size, 400, col, align, "Consolas")
    }
    /// A small mint heading over a value or a list.
    pub fn eyebrow(&self, r: [i32; 4], s: &str, col: u32, align: u32) {
        self.label(r, s, 12, 650, col, align)
    }
    pub fn glyph(&self, r: [i32; 4], s: &str, size: i32, col: u32) {
        self.face(r, s, size, 400, col, CENTER, "Segoe MDL2 Assets")
    }
    #[allow(clippy::too_many_arguments)] // One text run with explicit typography.
    pub fn face(
        &self,
        [x, y, w, h]: [i32; 4],
        s: &str,
        size: i32,
        weight: i32,
        col: u32,
        align: u32,
        face: &str,
    ) {
        if s.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let mut bounds = rect(self.dpi, x, y, w, h);
            let label = wide(s);
            let flags = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | align;
            if (textmask::Run {
                rect: bounds,
                text: &label,
                size,
                weight,
                color: col,
                flags,
                face,
            })
            .draw(self)
            {
                return;
            }
            let f = shared_font(face, size, weight, self.dpi);
            let old = SelectObject(self.dc, f.handle);
            SetTextColor(self.dc, rgb(col));
            SetBkMode(self.dc, TRANSPARENT as _);
            DrawTextW(self.dc, label.as_ptr(), -1, &mut bounds, flags);
            SelectObject(self.dc, old);
        }
    }
    pub fn logo(&self, x: i32, y: i32, size: i32, back: u32) {
        self.blit(
            x,
            y,
            crate::art::mark(px(size, self.dpi) as u32, Some(back)),
        );
    }
}
/// GDI buffering is restricted to the invalidated rectangle. The D3D child
/// always paints itself, even when the controls are being scrubbed.
pub unsafe fn buffered(dc: HDC, dpi: i32, r: RECT, draw: impl FnOnce(&Canvas)) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 1 || h < 1 {
        return;
    }
    let tmp = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w, h);
    if bmp.is_null() || tmp.is_null() {
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        if !tmp.is_null() {
            DeleteDC(tmp);
        }
        draw(&Canvas { dc, dpi });
        return;
    }
    let old = SelectObject(tmp, bmp);
    SetViewportOrgEx(tmp, -r.left, -r.top, null_mut());
    draw(&Canvas { dc: tmp, dpi });
    SetViewportOrgEx(tmp, 0, 0, null_mut());
    BitBlt(dc, r.left, r.top, w, h, tmp, 0, 0, SRCCOPY);
    SelectObject(tmp, old);
    DeleteObject(bmp);
    DeleteDC(tmp);
}
unsafe extern "system" fn hover(
    h: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    match msg {
        // Owner-drawn buttons cover every pixel themselves. Letting the stock
        // button erase first can commit a white rectangle to the compositor.
        WM_ERASEBKGND => return 1,
        WM_PRINTCLIENT => {
            let mut rect = RECT::default();
            GetClientRect(h, &mut rect);
            paint_button_window(h, id, w as HDC, rect);
            return 0;
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut paint);
            let mut rect = RECT::default();
            GetClientRect(h, &mut rect);
            paint_button_window(h, id, dc, rect);
            EndPaint(h, &paint);
            return 0;
        }
        WM_RBUTTONUP => {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ClientToScreen(h, &mut pt);
            let packed = (u32::from(pt.x as u16) | (u32::from(pt.y as u16) << 16)) as isize;
            PostMessageW(GetParent(h), WM_CONTEXTMENU, h as usize, packed);
            return 0;
        }
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // Keep native focus and accessibility, but avoid leaving a white ring
            // around a button that was only clicked. Tab still gets an outline.
            SetPropW(h, w!("FioPointer"), 1 as _);
            InvalidateRect(h, null(), 0);
            // Windows reports the second of two quick presses of an
            // owner-drawn button as a double-click, which no command listens
            // to. It is a press like any other (frame steps, mute, queue).
            if msg == WM_LBUTTONDBLCLK && !matches!(id, OPEN | FULL) {
                return DefSubclassProc(h, WM_LBUTTONDOWN, w, l);
            }
        }
        // Shift, volume and other keys that do nothing here leave Space as
        // play/pause: the focus ring returns only when a key uses the button.
        WM_KEYDOWN if matches!(w as u16, 0x10..=0x12 | 0x14 | 0x5b | 0x5c | 0xa0..=0xb7) => {}
        WM_KILLFOCUS | WM_KEYDOWN => {
            if !RemovePropW(h, w!("FioPointer")).is_null() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEMOVE if GetPropW(h, w!("FioOver")).is_null() => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            SetPropW(h, w!("FioOver"), 1 as _);
            InvalidateRect(h, null(), 0);
        }
        WM_MOUSELEAVE => {
            RemovePropW(h, w!("FioOver"));
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP
            if matches!(
                id,
                BACK | FORWARD | OFFSET_PLUS | OFFSET_MINUS | PREV | NEXT
            ) =>
        {
            // A pointer step should not turn the next Space into another step.
            // Leave focus untouched for keyboard-activated native buttons.
            let result = DefSubclassProc(h, msg, w, l);
            if GetFocus() == h {
                SetFocus(GetParent(h));
            }
            return result;
        }
        WM_NCDESTROY => {
            RemovePropW(h, w!("FioOver"));
            RemovePropW(h, w!("FioPointer"));
            RemoveWindowSubclass(h, Some(hover), id);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, w, l)
}
pub unsafe fn create_button(parent: HWND, tip: HWND, id: usize, title: &str) -> HWND {
    let mut name = wide(title);
    let b = CreateWindowExW(
        0,
        WC_BUTTONW,
        name.as_ptr(),
        WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
        0,
        0,
        0,
        0,
        parent,
        id as _,
        null_mut(),
        null(),
    );
    SetWindowSubclass(b, Some(hover), id, 0);
    {
        let mut tip_text = if id == CLOCK {
            wide("Go to a time (G). In fullscreen, switch between time played and time left.")
        } else {
            std::mem::take(&mut name)
        };
        let tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as _,
            hwnd: parent,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            uId: b as _,
            lpszText: tip_text.as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(tip, TTM_ADDTOOLW, 0, &tool as *const _ as _);
    }
    b
}
unsafe fn paint_button_window(h: HWND, id: usize, dc: HDC, r: RECT) {
    let native = SendMessageW(h, BM_GETSTATE, 0, 0) as u32;
    let state = (if IsWindowEnabled(h) == 0 {
        ODS_DISABLED
    } else {
        0
    }) | (if native & BST_PUSHED != 0 {
        ODS_SELECTED
    } else {
        0
    }) | (if GetFocus() == h { ODS_FOCUS } else { 0 });
    draw_button(&DRAWITEMSTRUCT {
        CtlType: ODT_BUTTON,
        CtlID: id as u32,
        hwndItem: h,
        hDC: dc,
        itemState: state,
        rcItem: r,
        ..Default::default()
    });
}
pub unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let hwnd = item.hwndItem;
    let id = item.CtlID as usize;
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let text = text(hwnd);
    let button = symbols::Button {
        id,
        text: &text,
        dpi,
        state: if GetPropW(hwnd, w!("FioPointer")).is_null() {
            item.itemState
        } else {
            item.itemState & !ODS_FOCUS
        },
        active: GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0,
        hover: !GetPropW(hwnd, w!("FioOver")).is_null(),
        card: !GetPropW(hwnd, CARD_ROW).is_null(),
    };
    buffered(item.hDC, dpi, item.rcItem, |p| {
        button.draw(p, item.rcItem.right, item.rcItem.bottom)
    });
}

// Layout keeps a seen-flag per control id up to these limits; an id past
// them would panic on the first layout, so refuse to build instead.
const _: () = {
    let mut i = 0;
    while i < BUTTONS.len() {
        assert!(BUTTONS[i].0 <= LAST_CONTROL);
        if BUTTONS[i].0 >= SEARCH && BUTTONS[i].0 != SLEEP_BADGE {
            assert!(BUTTONS[i].0 <= LAST_TOOL_CONTROL);
        }
        i += 1;
    }
};

#[cfg(test)]
mod region_tests {
    use super::rounded_spans;

    #[test]
    fn rounded_spans_are_symmetric_and_match_the_drawn_radius() {
        let spans = rounded_spans(200, 46, 9.);
        assert_eq!(spans.len(), 46);
        for (y, &(l, r)) in spans.iter().enumerate() {
            assert_eq!(l, 200 - r, "row {y} left/right");
            assert_eq!(spans[45 - y], (l, r), "row {y} top/bottom");
        }
        // Straight sides in the middle, corners rounded at the ends.
        assert_eq!(spans[23], (0, 200));
        assert!(spans[0].0 > 2 && spans[0].0 < 9, "{:?}", spans[0]);
        assert!(spans[8].0 <= 1, "{:?}", spans[8]);
        // Insets only shrink toward the middle.
        assert!(spans.windows(2).take(22).all(|p| p[1].0 <= p[0].0));
        // Radius larger than the box is capped, and a zero radius is square.
        assert_eq!(rounded_spans(10, 4, 50.).len(), 4);
        assert!(rounded_spans(10, 4, 0.).iter().all(|&s| s == (0, 10)));
    }
}
