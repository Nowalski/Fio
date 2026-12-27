//! The player owns one modeless utility window. Its controls never share the
//! picture's layout, swap chain, tab order, or sizing rules.
use super::*;

const CLASS: windows_sys::core::PCWSTR = w!("Fio.Tools.1");
const RELAYOUT: u32 = WM_APP + 21;
const SHORTCUT_LIST: usize = 207;

const PANEL_BASE: u32 = PANEL;
const HEADER: u32 = 0x181f2b;
const ROW_BASE: u32 = 0x161d28;
const ROW_ALT: u32 = 0x18212d;
const MARGIN: i32 = 18;
const HEADER_H: i32 = 68;
const PANEL_W: i32 = 540;
const SCENE_NAME_Y: i32 = 283;
const SCENE_RANGE_Y: i32 = 347;
const SCENE_TARGET_Y: i32 = 393;
const SCENE_PREVIEW_Y: i32 = 432;
const SCENE_STATUS_Y: i32 = 470;
const SCENE_SAVE_Y: i32 = 505;
const HELP_LINKS_Y: i32 = 112;
/// First heading, card and row heights of the Advanced page: two cards of four.
const ADVANCED_TOP: i32 = 78;
/// Advanced in a panel `height` high: the row height and where the second
/// group starts. Rows are lower on a short screen, so the last one stays on.
fn advanced_geometry(height: i32) -> (i32, i32) {
    let row = ((height - 158) / ADVANCED_ROWS.len() as i32).clamp(34, 44);
    let card = ADVANCED_PLAYBACK as i32 * row + 2 * CARD_PAD;
    (row, ADVANCED_TOP + CARD_HEAD + card + 12)
}
/// The heading above a settings card, and the space inside its edge.
const CARD_HEAD: i32 = 24;
const CARD_PAD: i32 = 3;
/// A link row of Help and About.
const LINK_ROW: i32 = 58;
/// Rows of the first group, Playback.
const ADVANCED_PLAYBACK: usize = 5;
const ADVANCED_ROWS: [usize; 9] = [
    PREF_SKIP_INTROS,
    PREF_SKIP_CREDITS,
    PREF_PREVIEWS,
    PREF_PAUSE_MIN,
    PREF_SEEK_STEP,
    PREF_ALANG,
    PREF_SLANG,
    SOUND_OUTPUT,
    ABOUT_UPDATES,
];
const ABOUT_LINKS_Y: i32 = 236;
/// Fixed-title buttons of which one per group is selected.
const CHOICES: [usize; 17] = [
    TAB_PICTURE,
    TAB_SOUND,
    TAB_CAPTIONS,
    PICTURE_ORIGINAL,
    PICTURE_CINEMA,
    FRAME_ORIGINAL,
    FRAME_CLASSIC,
    FRAME_WIDE,
    FRAME_SCOPE,
    FRAME_SQUARE,
    SCOPE_QUAD,
    SCOPE_PARADE,
    SCOPE_WAVE,
    SCOPE_VECTOR,
    SCOPE_HIST,
    ABOUT_LICENSE,
    ABOUT_NOTICES,
];

fn scene_list_height(window_height: i32) -> i32 {
    (window_height - 466).clamp(36, 112)
}

fn scene_shift(window_height: i32) -> i32 {
    scene_list_height(window_height) - 112
}
// No system caption: the painted header (title, Back, Close) is the whole
// frame, so the panel reads as part of the player rather than a second app
// window. The header drags it, its edges resize it (see `hit`).
const STYLE: u32 = WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN;
const EX: u32 = WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT;
const LISTS: [usize; 5] = [LIST, NOTES, SHORTCUT_LIST, SCENE_ROWS, CUE_ROWS];
const EDITS: [usize; 10] = [
    SEARCH,
    PREF_SEARCH,
    TIME,
    ENTRY,
    URL_FIELD,
    SCENE_LABEL,
    SCENE_FROM,
    SCENE_UNTIL,
    SCENE_TARGET,
    CUE_QUERY,
];

#[derive(Clone, Copy)]
struct Position {
    rect: RECT,
    dpi: i32,
}

#[derive(Default)]
pub(super) struct Tool {
    pub hwnd: HWND,
    pub font: HFONT,
    dpi: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    returning: HWND,
    doctor_painted: std::cell::Cell<Option<std::time::Instant>>,
    positions: [Option<Position>; 21],
    /// Pages this one was reached from, for the header's Back button.
    trail: Vec<Drawer>,
    /// Sits over the player's top-right corner and follows it, until the
    /// user drags or resizes it away.
    docked: bool,
    /// Set by a page link inside the panel just before it opens the next
    /// page; anything else (toolbar, menu, keys) starts a fresh trail.
    pub(super) link: bool,
}

impl Drawer {
    fn index(self) -> Option<usize> {
        Some(match self {
            Self::Queue => 0,
            Self::Lab => 1,
            Self::Doctor => 2,
            Self::Preferences => 3,
            Self::Network => 4,
            Self::Updates => 5,
            Self::Shortcuts => 6,
            Self::Picture => 7,
            Self::Sound => 8,
            Self::Framing => 9,
            Self::Help => 10,
            Self::About => 11,
            Self::Licenses => 12,
            Self::ReviewExit => 13,
            Self::Captions => 14,
            Self::Scenes => 15,
            Self::Scopes => 16,
            Self::Decode => 17,
            Self::Transcript => 18,
            Self::Crop => 19,
            Self::Advanced => 20,
            Self::None => return None,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Self::Queue => "Play queue",
            Self::Lab => "Frame Lab",
            Self::Doctor => "Playback Doctor",
            Self::Preferences => "Preferences",
            Self::Network => "Open network stream",
            Self::Updates => "Updates",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::Help => "Help center",
            Self::About => "About Fio",
            Self::Licenses => "Licenses and notices",
            Self::ReviewExit => "Save your review notes?",
            Self::Picture => "Picture",
            Self::Sound => "Sound",
            Self::Framing => "Matte framing",
            Self::Captions => "Subtitle appearance",
            Self::Scenes => "Scene markers",
            Self::Scopes => "Video scopes",
            Self::Decode => "Live decode and bitrate",
            Self::Transcript => "Subtitle search",
            Self::Crop => "Crop black bars",
            Self::Advanced => "Advanced",
            Self::None => "",
        }
    }

    fn eyebrow(self) -> &'static str {
        match self {
            Self::Queue => "Playback",
            Self::Lab => "Review",
            Self::Doctor => "Playback",
            Self::Preferences => "Fio",
            Self::Network => "Media",
            Self::Updates => "Release channel",
            Self::Shortcuts => "Quick reference",
            Self::Help => "Getting started",
            Self::About => "This build",
            Self::Licenses => "Open source",
            Self::ReviewExit => "Before you close",
            Self::Picture => "Playback",
            Self::Sound => "Playback",
            Self::Framing => "Playback",
            Self::Captions => "Playback",
            Self::Scenes => "Timeline",
            Self::Scopes => "Review",
            Self::Decode => "Playback",
            Self::Transcript => "Subtitles",
            Self::Crop => "Playback",
            Self::Advanced => "Settings",
            Self::None => "",
        }
    }

    /// One width for every page, so moving between pages doesn't jump;
    /// Picture, Sound and Captions also share a height, as tabs.
    fn size(self) -> (i32, i32) {
        match self {
            Self::Queue => (PANEL_W, 556),
            Self::Lab => (PANEL_W, 602),
            Self::Doctor => (PANEL_W, 524),
            Self::Preferences => (PANEL_W, 660),
            Self::Help => (PANEL_W, 344),
            Self::About => (PANEL_W, 436),
            Self::Licenses => (PANEL_W, 600),
            Self::ReviewExit => (PANEL_W, 270),
            Self::Network => (PANEL_W, 344),
            Self::Updates => (PANEL_W, 411),
            Self::Shortcuts => (PANEL_W, 540),
            Self::Picture => (PANEL_W, 480),
            Self::Sound => (PANEL_W, 480),
            Self::Framing => (PANEL_W, 381),
            Self::Captions => (PANEL_W, 480),
            Self::Scenes => (PANEL_W, 583),
            Self::Scopes => (PANEL_W, 710),
            Self::Decode => (PANEL_W, 488),
            Self::Transcript => (PANEL_W, 600),
            Self::Crop => (PANEL_W, 392),
            Self::Advanced => (PANEL_W, 584),
            Self::None => (PANEL_W, 420),
        }
    }

    /// The smallest client size that still shows every control of the page.
    fn min_size(self) -> (i32, i32) {
        match self {
            Self::Queue => (376, 447),
            Self::Network => (335, 312),
            Self::Updates => (350, 360),
            Self::Lab => (424, 505),
            Self::Preferences => (364, 399),
            Self::Help => (385, 318),
            Self::About => (380, 432),
            Self::Licenses => (420, 365),
            Self::ReviewExit => (392, 260),
            // These three show their tabs beside Close.
            Self::Picture => (424, 377),
            Self::Sound => (424, 480),
            Self::Framing => (342, 323),
            Self::Captions => (424, 453),
            Self::Scopes => (400, 500),
            Self::Scenes => (514, 552),
            Self::Decode => (455, 472),
            Self::Transcript => (420, 430),
            Self::Crop => (380, 380),
            Self::Advanced => (380, 556),
            _ => (343, 363),
        }
    }

    pub(super) fn tab(self) -> &'static [usize] {
        match self {
            Self::Queue => &[
                OPEN_SAVED,
                SAVE_SAVED,
                QUEUE_SHUFFLE,
                QUEUE_REPEAT,
                QUEUE_PLAY_NEXT,
                SEARCH,
                LIST,
                ADD,
                QUEUE_PLAY_SELECTED,
                UP,
                DOWN,
                REMOVE,
            ],
            Self::Lab => &[
                TIME, JUMP, ENTRY, NOTE, NOTES, PAIR_PLAY, PAIR_VIEW, COMPARE, EXPORT, DETAILS,
            ],
            Self::Doctor => &[COPY],
            Self::Preferences => &[
                PREF_SEARCH,
                PREF_COMPACT,
                PREF_DARK,
                PREF_NEXT,
                PREF_HW,
                PREF_AUTO_INTRO,
                PREF_HISTORY,
                PREF_RESUME,
                // Shown here only as search results.
                PREF_SKIP_INTROS,
                PREF_SKIP_CREDITS,
                PREF_PREVIEWS,
                PREF_PAUSE_MIN,
                PREF_SEEK_STEP,
                PREF_ALANG,
                PREF_SLANG,
                SOUND_OUTPUT,
                ABOUT_UPDATES,
                PREF_CLEAR,
                PREF_ADVANCED,
                HELP_CENTER_BUTTON,
            ],
            Self::Help => &[HELP_SHORTCUTS, HELP_DOCTOR, HELP_ABOUT],
            Self::About => &[OPEN_LICENSES, ABOUT_UPDATES, HELP_CENTER_BUTTON],
            Self::Licenses => &[ABOUT_LICENSE, ABOUT_NOTICES, LEGAL_TEXT],
            Self::ReviewExit => &[REVIEW_KEEP, REVIEW_DISCARD, REVIEW_SAVE],
            Self::Network => &[URL_FIELD, CONNECT_STREAM],
            Self::Updates => &[
                UPDATE_TRACK_STABLE,
                UPDATE_TRACK_NIGHTLY,
                UPDATE_CHECK_BUTTON,
                UPDATE_DOWNLOAD,
                UPDATE_FOLDER,
            ],
            Self::Shortcuts => &[SHORTCUT_LIST],
            Self::Picture => &[
                TAB_PICTURE,
                TAB_SOUND,
                TAB_CAPTIONS,
                PICTURE_ORIGINAL,
                PICTURE_CINEMA,
                BRIGHTNESS,
                PICTURE_RESET,
                FRAME_FROM_PICTURE,
            ],
            Self::Sound => &[
                TAB_PICTURE,
                TAB_SOUND,
                TAB_CAPTIONS,
                VOLUME_SLIDER,
                SOUND_RESET,
                SOUND_MUTE,
                SOUND_DIALOGUE,
                SOUND_OUTPUT,
                SOUND_RECONNECT,
            ],
            Self::Scopes => &[
                SCOPE_QUAD,
                SCOPE_PARADE,
                SCOPE_WAVE,
                SCOPE_VECTOR,
                SCOPE_HIST,
                HDR_MEASURE,
            ],
            Self::Decode => &[DECODE_GPU, DECODE_CPU, DECODE_OVERLAY],
            Self::Transcript => &[CUE_QUERY, CUE_ROWS, CUE_LOAD, CUE_COPY, CUE_GO],
            Self::Crop => &[CROP_DETECT, CROP_APPLY, CROP_RESET],
            Self::Advanced => &ADVANCED_ROWS,
            Self::Scenes => &[
                SCENE_ROWS,
                SCENE_NEW,
                SCENE_LABEL,
                SCENE_TYPE,
                SCENE_FROM,
                SCENE_START_NOW,
                SCENE_UNTIL,
                SCENE_END_NOW,
                SCENE_TARGET,
                SCENE_TARGET_NOW,
                SCENE_PREVIEW_START,
                SCENE_PREVIEW_TARGET,
                SCENE_REVERT_DRAFT,
                SCENE_IMPORT_BUTTON,
                SCENE_EXPORT_BUTTON,
                SCENE_REMOVE_MARKER,
                SCENE_SAVE_MARKER,
            ],
            Self::Captions => &[
                TAB_PICTURE,
                TAB_SOUND,
                TAB_CAPTIONS,
                CAPTION_SIZE,
                CAPTION_POSITION,
                CAPTION_SECOND_POSITION,
                CAPTION_COLOR_CHOICE,
                CAPTIONS_RESET,
            ],
            Self::Framing => &[
                FRAME_ORIGINAL,
                FRAME_CLASSIC,
                FRAME_WIDE,
                FRAME_SCOPE,
                FRAME_SQUARE,
            ],
            Self::None => &[],
        }
    }

    fn focus(self) -> usize {
        match self {
            Self::Queue => SEARCH,
            Self::Lab => TIME,
            Self::Doctor => COPY,
            Self::Preferences => PREF_COMPACT,
            Self::Help => HELP_SHORTCUTS,
            Self::About => OPEN_LICENSES,
            Self::Licenses => ABOUT_LICENSE,
            Self::ReviewExit => REVIEW_KEEP,
            Self::Network => URL_FIELD,
            Self::Updates => UPDATE_CHECK_BUTTON,
            Self::Shortcuts => SHORTCUT_LIST,
            Self::Picture => PICTURE_ORIGINAL,
            Self::Sound => VOLUME_SLIDER,
            Self::Framing => FRAME_ORIGINAL,
            Self::Captions => CAPTION_SIZE,
            Self::Scopes => SCOPE_QUAD,
            Self::Scenes => SCENE_LABEL,
            Self::Decode => DECODE_OVERLAY,
            Self::Transcript => CUE_QUERY,
            Self::Crop => CROP_DETECT,
            Self::Advanced => PREF_SKIP_INTROS,
            Self::None => 0,
        }
    }
}

pub(super) fn is_control(id: usize) -> bool {
    id != SLEEP_BADGE
        && matches!(
            id,
            CLOSE | ADD..=DETAILS | COPY | PREF_COMPACT..=PREF_CLEAR | PREF_RESUME | PREF_AUTO_INTRO
            | OPEN_SAVED | SAVE_SAVED | CONNECT_STREAM
            | UPDATE_CHECK_BUTTON..=QUEUE_PLAY_SELECTED | CAPTIONS_RESET | CAPTION_COLOR_CHOICE..=SCOPE_HIST | SEARCH..=LAST_TOOL_CONTROL
        )
}

pub(super) unsafe fn create(owner: HWND, module: HINSTANCE) -> Option<Tool> {
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: module,
        lpszClassName: CLASS,
        hIcon: LoadIconW(module, 1 as _),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return None;
    }
    let hwnd = CreateWindowExW(
        EX,
        CLASS,
        w!("Fio Tools"),
        STYLE,
        0,
        0,
        1,
        1,
        owner,
        null_mut(),
        module,
        null(),
    );
    if hwnd.is_null() {
        return None;
    }
    for (id, val) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, 1),
        (DWMWA_CAPTION_COLOR, rgb(BG)),
        (DWMWA_TEXT_COLOR, rgb(TEXT)),
        (DWMWA_BORDER_COLOR, rgb(LINE)),
        // Rounded like a Windows 11 flyout; ignored on Windows 10.
        (DWMWA_WINDOW_CORNER_PREFERENCE, 2),
    ] {
        DwmSetWindowAttribute(hwnd, id as u32, (&raw const val).cast(), 4);
    }
    Some(Tool {
        hwnd,
        font: null_mut(),
        dpi: 0,
        width: 0,
        height: 0,
        returning: null_mut(),
        doctor_painted: Default::default(),
        positions: Default::default(),
        trail: Vec::new(),
        docked: true,
        link: false,
    })
}

pub(super) unsafe fn create_lists(parent: HWND, module: HINSTANCE) {
    for id in LISTS {
        let rows = LBS_OWNERDRAWFIXED
            | LBS_NOTIFY
            | LBS_NOINTEGRALHEIGHT
            // Rows carry their text, so screen readers can read them.
            | if matches!(id, SHORTCUT_LIST | SCENE_ROWS | CUE_ROWS | LIST | NOTES) {
                LBS_HASSTRINGS
            } else {
                LBS_NODATA
            };
        let hwnd = CreateWindowExW(
            0,
            w!("LISTBOX"),
            w!(""),
            WS_CHILD | WS_TABSTOP | WS_VSCROLL | rows as u32,
            0,
            0,
            1,
            1,
            parent,
            id as _,
            module,
            null(),
        );
        SetWindowTheme(hwnd, w!("DarkMode_Explorer"), null());
        SetWindowSubclass(hwnd, Some(list_surface), id, 0);
        // Their headings are painted, so name the lists themselves.
        super::announce::name(
            hwnd,
            match id {
                LIST => "Play queue",
                NOTES => "Review notes",
                SHORTCUT_LIST => "Keyboard shortcuts",
                SCENE_ROWS => "Scene markers",
                _ => "Subtitle lines",
            },
        );
        if id == SHORTCUT_LIST {
            for (keys, label) in SHORTCUTS {
                let text = if keys.is_empty() {
                    (*label).to_string()
                } else {
                    format!("{label}; {keys}")
                };
                SendMessageW(hwnd, LB_ADDSTRING, 0, wide(&text).as_ptr() as _);
            }
        }
    }
}
unsafe extern "system" fn list_surface(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    match msg {
        WM_ERASEBKGND => {
            let mut bounds = RECT::default();
            GetClientRect(hwnd, &mut bounds);
            let dc = w as HDC;
            SetDCBrushColor(dc, rgb(ROW_BASE));
            FillRect(dc, &bounds, GetStockObject(DC_BRUSH));
            1
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(list_surface), id);
            DefSubclassProc(hwnd, msg, w, l)
        }
        _ => DefSubclassProc(hwnd, msg, w, l),
    }
}

struct PrefGeometry {
    /// Tops of the three headings and of the cards under them.
    heads: [i32; 3],
    cards: [i32; 3],
    row: i32,
    footer: i32,
    footer_h: i32,
}

/// Rows in each card: Player window, Playback, History and privacy.
const PREF_GROUPS: [i32; 3] = [2, 3, 3];

/// The shortest Preferences panel that still has its search box.
const PREF_SEARCH_H: i32 = 450;

fn prefs_geometry(h: i32) -> PrefGeometry {
    // The explanations, the status line and then the search box go when the
    // panel is short.
    let (start, head, gap, footer_h) = if h >= 520 {
        (123, CARD_HEAD, 11, 40)
    } else if h >= PREF_SEARCH_H {
        (118, 18, 5, 32)
    } else {
        (73, 18, 5, 32)
    };
    let footer = h - footer_h - if h >= 495 { 32 } else { 10 };
    let fixed = 3 * (head + 2 * CARD_PAD + gap);
    let row = ((footer - start - fixed) / 8).clamp(24, 46);
    let mut heads = [start; 3];
    let mut cards = [start + head; 3];
    for i in 1..3 {
        heads[i] = cards[i - 1] + PREF_GROUPS[i - 1] * row + 2 * CARD_PAD + gap;
        cards[i] = heads[i] + head;
    }
    PrefGeometry {
        heads,
        cards,
        row,
        footer,
        footer_h,
    }
}

/// Search results that fit above the footer.
fn hits_shown(prefs: &PrefGeometry, hits: usize) -> usize {
    let room = prefs.footer - prefs.cards[0] - 2 * CARD_PAD - 5;
    hits.min((room / prefs.row).max(0) as usize)
}

fn screen_work(window: HWND, last: Option<&RECT>) -> Option<RECT> {
    unsafe {
        let last_screen = last.map_or(null_mut(), |r| MonitorFromRect(r, MONITOR_DEFAULTTONULL));
        let screen = if last_screen.is_null() {
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)
        } else {
            last_screen
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        (GetMonitorInfoW(screen, &mut info) != 0).then_some(info.rcWork)
    }
}

fn fit(x: i32, y: i32, w: i32, h: i32, work: RECT) -> RECT {
    let width = w.clamp(1, (work.right - work.left).max(1));
    let height = h.clamp(1, (work.bottom - work.top).max(1));
    let left = x.clamp(work.left, work.right - width);
    let top = y.clamp(work.top, work.bottom - height);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn fit_suggested(frame: RECT, work: RECT) -> RECT {
    fit(
        frame.left,
        frame.top,
        frame.right - frame.left,
        frame.bottom - frame.top,
        work,
    )
}

#[cfg(test)]
mod dpi_placement_tests {
    use super::*;

    #[test]
    fn dpi_suggestions_stay_in_target_work_area() {
        let work = RECT {
            left: -1280,
            top: 0,
            right: 0,
            bottom: 720,
        };
        for dpi in [96, 120, 144, 192] {
            let suggested = rect(dpi, 0, 0, 514, 552);
            let (width, height) = (suggested.right, suggested.bottom);
            let frame = fit_suggested(
                RECT {
                    left: -220,
                    top: 250,
                    right: -220 + width,
                    bottom: 250 + height,
                },
                work,
            );
            assert_eq!(frame.right, 0);
            assert_eq!(frame.bottom, 720);
            assert_eq!(frame.right - frame.left, width);
            assert_eq!(frame.bottom - frame.top, height.min(720));
        }
    }

    #[test]
    fn an_in_bounds_suggestion_does_not_jump() {
        let work = RECT {
            left: -1280,
            top: 0,
            right: 0,
            bottom: 900,
        };
        let frame = RECT {
            left: -1024,
            top: 70,
            right: -324,
            bottom: 840,
        };
        let fitted = fit_suggested(frame, work);
        assert_eq!(
            (fitted.left, fitted.top, fitted.right, fitted.bottom),
            (-1024, 70, -324, 840)
        );
    }
}

unsafe fn place(hwnd: HWND, frame: RECT) {
    SetWindowPos(
        hwnd,
        null_mut(),
        frame.left,
        frame.top,
        frame.right - frame.left,
        frame.bottom - frame.top,
        SWP_NOACTIVATE | SWP_NOZORDER,
    );
}

impl App {
    pub(super) fn control_host(&self, id: usize) -> HWND {
        if is_control(id) {
            self.tool.hwnd
        } else {
            self.hwnd
        }
    }

    pub(super) fn tool_contains(&self, hwnd: HWND) -> bool {
        !hwnd.is_null()
            && !self.tool.hwnd.is_null()
            && (hwnd == self.tool.hwnd || unsafe { IsChild(self.tool.hwnd, hwnd) != 0 })
    }

    fn ensure_tool_window(&mut self) -> bool {
        if !self.tool.hwnd.is_null() {
            return true;
        }
        unsafe {
            let module = GetModuleHandleW(null());
            let Some(tool) = create(self.hwnd, module) else {
                return false;
            };
            for &(id, label) in BUTTONS.iter().filter(|(id, _)| is_control(*id)) {
                create_button(tool.hwnd, self.tip, id, label);
            }
            for (id, label) in [
                (SEARCH, "Filter queue"),
                (TIME, "Jump to  00:00.000"),
                (ENTRY, "Write a note on this frame"),
                (URL_FIELD, "http:// or https://"),
                (SCENE_LABEL, "Name this scene"),
                (SCENE_FROM, "Starting at (mm:ss.fff)"),
                (SCENE_UNTIL, "Ending at (mm:ss.fff)"),
                (SCENE_TARGET, "Jump to (mm:ss.fff)"),
                (CUE_QUERY, "Search words in subtitle lines"),
                (PREF_SEARCH, "Search preferences"),
            ] {
                let h = CreateWindowExW(
                    0,
                    w!("EDIT"),
                    w!(""),
                    WS_TABSTOP | WS_CHILD | ES_AUTOHSCROLL as u32,
                    0,
                    0,
                    0,
                    0,
                    tool.hwnd,
                    id as _,
                    module,
                    null(),
                );
                SendMessageW(h, EM_SETCUEBANNER, 1, wide(label).as_ptr() as _);
                announce::name(h, label);
                SendMessageW(h, EM_SETMARGINS, 3, 3 | (3 << 16));
                SendMessageW(
                    h,
                    EM_SETLIMITTEXT,
                    match id {
                        TIME | SCENE_FROM | SCENE_UNTIL | SCENE_TARGET => 24,
                        SCENE_LABEL => 80,
                        CUE_QUERY | PREF_SEARCH => 120,
                        URL_FIELD => 4096,
                        _ => 512,
                    },
                    0,
                );
            }
            create_lists(tool.hwnd, module);
            picture_ui::create(tool.hwnd, module);
            legal::create(tool.hwnd, module);
            use windows_sys::Win32::System::SystemServices::{
                SS_CENTERIMAGE, SS_ENDELLIPSIS, SS_NOPREFIX,
            };
            for id in [QUEUE_UP_NEXT_TEXT, SCENE_EDIT_FEEDBACK] {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    w!(""),
                    WS_CHILD | SS_CENTERIMAGE | SS_ENDELLIPSIS | SS_NOPREFIX,
                    0,
                    0,
                    1,
                    1,
                    tool.hwnd,
                    id as _,
                    module,
                    null(),
                );
            }
            self.tool = tool;
            self.refresh_queue(self.queue.current);
            self.refresh_notes();
        }
        true
    }

    pub(super) fn modal_owner(&self, command: usize) -> HWND {
        if unsafe { IsWindowVisible(self.tool.hwnd) != 0 }
            && (matches!(command, ADD | COMPARE | LOAD_QUEUE)
                || command == SCENE_IMPORT && self.drawer == Drawer::Scenes)
        {
            self.tool.hwnd
        } else {
            self.hwnd
        }
    }

    pub(super) fn toggle(&mut self, tool: Drawer) {
        if self.drawer == tool && self.tool_contains(unsafe { GetFocus() }) {
            self.close_tool(true);
        } else {
            self.open_tool(tool);
        }
    }

    pub(super) fn open_tool(&mut self, next: Drawer) {
        if self.closing
            || next == Drawer::None
            || (self.drawer == Drawer::ReviewExit
                && next != Drawer::ReviewExit
                && self.return_from_review_exit.is_some())
        {
            return;
        }
        if self.drawer == Drawer::Scenes
            && next != Drawer::Scenes
            && next != Drawer::ReviewExit
            && !self.scene_can_leave()
        {
            return;
        }
        self.preview_cancel(false);
        if !self.ensure_tool_window() {
            self.notify("Could not open that tool.");
            return;
        }
        let changed = self.drawer != next;
        unsafe {
            let hwnd = self.tool.hwnd;
            if self.drawer == Drawer::None {
                self.tool.returning = GetFocus();
                if self.tool_contains(self.tool.returning) || self.tool.returning.is_null() {
                    self.tool.returning = self.hwnd;
                }
            } else if changed {
                self.remember_tool_position();
            }
            if changed {
                self.tool_trail(next);
                if self.drawer == Drawer::Transcript {
                    self.cue_cancel_load();
                }
                if self.drawer == Drawer::Scopes {
                    self.stop_scopes();
                    self.hdr_cancel();
                }
                if self.drawer == Drawer::Lab {
                    self.lab_drop.leave_lab();
                }
                DragAcceptFiles(hwnd, i32::from(next == Drawer::Lab));
                self.drawer = next;
                SetWindowTextW(hwnd, wide(&format!("{}  ·  Fio", next.title())).as_ptr());
                self.fit_tool(false);
            }
            if changed && next == Drawer::Scopes {
                self.scopes.mode = SCOPE_QUAD;
            }
            if changed && next == Drawer::Preferences {
                SetWindowTextW(self.ctrl(PREF_SEARCH), wide("").as_ptr());
            }
            self.layout_tool();
            if changed && next == Drawer::Transcript {
                self.cue_sync_source();
            }
            if changed && next == Drawer::Queue && self.tool.positions[0].is_none() {
                let list = self.ctrl(LIST);
                let selected = SendMessageW(list, LB_GETCURSEL, 0, 0);
                if selected >= 0 {
                    SendMessageW(list, LB_SETTOPINDEX, selected as usize, 0);
                }
            }
            self.tool_badges();
            let scopes_fullscreen = next == Drawer::Scopes && self.full.is_some();
            ShowWindow(
                hwnd,
                if scopes_fullscreen {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_SHOW
                },
            );
            if changed && next == Drawer::Scopes {
                self.start_scopes();
            }
            self.sync_decode_view();
            if scopes_fullscreen {
                self.raise_fullscreen_scopes();
                return;
            }
            SetActiveWindow(hwnd);
            let focus = if next == Drawer::Updates && self.private {
                UPDATE_TRACK_STABLE
            } else {
                next.focus()
            };
            let desired = self.ctrl(focus);
            if !desired.is_null() && IsWindowEnabled(desired) != 0 && IsWindowVisible(desired) != 0
            {
                if !EDITS.contains(&focus) {
                    // Keep focus here for Tab, Space and screen readers, but
                    // like Windows Settings, no ring until a key moves it.
                    SetPropW(desired, w!("FioPointer"), 1 as _);
                }
                SetFocus(desired);
                InvalidateRect(desired, null(), 0);
            } else {
                SetFocus(hwnd);
            }
        }
    }

    pub(super) fn close_tool(&mut self, restore_focus: bool) {
        if self.drawer == Drawer::None {
            return;
        }
        if self.drawer == Drawer::Transcript {
            self.cue_cancel_load();
        }
        if self.drawer == Drawer::Lab {
            self.lab_drop.leave_lab();
            unsafe {
                DragAcceptFiles(self.tool.hwnd, 0);
            }
        }
        if restore_focus && self.drawer == Drawer::Scenes && !self.scene_can_leave() {
            return;
        }
        if self.drawer == Drawer::ReviewExit {
            self.lab_drop.cancel_review();
            self.pending_update_install = false;
            self.review_exit_error = None;
            if let Some(previous) = self.return_from_review_exit.take()
                && previous != Drawer::None
                && previous != Drawer::ReviewExit
            {
                self.open_tool(previous);
                if previous == Drawer::Lab {
                    unsafe {
                        SetFocus(self.ctrl(ENTRY));
                    }
                }
                return;
            }
        }
        let active = unsafe { GetActiveWindow() == self.tool.hwnd };
        self.remember_tool_position();
        if self.drawer == Drawer::Scopes {
            self.stop_scopes();
            self.hdr_cancel();
        }
        self.drawer = Drawer::None;
        self.tool.trail.clear();
        // A panel dragged aside stays there while it is open; the next one
        // opens attached to the player again.
        self.tool.positions = Default::default();
        self.tool.docked = true;
        unsafe {
            ShowWindow(self.tool.hwnd, SW_HIDE);
            if restore_focus && active {
                SetActiveWindow(self.hwnd);
                let former = self.tool.returning;
                self.tool.trail.clear();
                let valid = !former.is_null()
                    && (former == self.hwnd || IsChild(self.hwnd, former) != 0)
                    && IsWindowEnabled(former) != 0
                    && IsWindowVisible(former) != 0;
                SetFocus(if valid { former } else { self.hwnd });
            }
        }
        self.tool_badges();
        self.sync_decode_view();
    }

    fn tool_badges(&self) {
        unsafe {
            for (id, target) in [
                (QUEUE, Drawer::Queue),
                (LAB, Drawer::Lab),
                (PREFERENCES, Drawer::Preferences),
            ] {
                let hwnd = self.ctrl(id);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, isize::from(self.drawer == target));
                InvalidateRect(hwnd, null(), 0);
            }
        }
    }

    /// Going to a page already in the trail is going back to it; anything
    /// else reached from an open page can come back here.
    fn tool_trail(&mut self, next: Drawer) {
        let from = self.drawer;
        let link = std::mem::take(&mut self.tool.link);
        if from == Drawer::ReviewExit || next == Drawer::ReviewExit {
            // Review prompts keep their own way back.
        } else if let Some(at) = self.tool.trail.iter().position(|&d| d == next) {
            self.tool.trail.truncate(at);
        } else if !link || from == Drawer::None {
            self.tool.trail.clear();
        } else {
            self.tool.trail.push(from);
            if self.tool.trail.len() > 8 {
                self.tool.trail.remove(0);
            }
        }
    }

    /// Where the header's Back button goes, if anywhere.
    pub(super) fn tool_back_target(&self) -> Option<Drawer> {
        if self.drawer == Drawer::ReviewExit {
            return None;
        }
        self.tool.trail.last().copied().or(match self.drawer {
            Drawer::Licenses => Some(Drawer::About),
            _ => None,
        })
    }

    pub(super) fn tool_back(&mut self) {
        let from = self.drawer;
        if let Some(target) = self.tool_back_target() {
            self.open_tool(target);
            // Land on the link that led forward, like a browser.
            let link = match (target, from) {
                (Drawer::Help, Drawer::Shortcuts) => HELP_SHORTCUTS,
                (Drawer::Help, Drawer::Doctor) => HELP_DOCTOR,
                (Drawer::Help, Drawer::About) => HELP_ABOUT,
                (Drawer::About, Drawer::Licenses) => OPEN_LICENSES,
                (Drawer::About, Drawer::Updates) => ABOUT_UPDATES,
                (Drawer::Picture, Drawer::Framing) => FRAME_FROM_PICTURE,
                (Drawer::Preferences | Drawer::About, Drawer::Help) => HELP_CENTER_BUTTON,
                (Drawer::Preferences, Drawer::Advanced) => PREF_ADVANCED,
                (Drawer::Advanced, Drawer::Updates) => ABOUT_UPDATES,
                _ => 0,
            };
            if link != 0 && self.drawer == target {
                unsafe {
                    let h = self.ctrl(link);
                    if IsWindowVisible(h) != 0 && IsWindowEnabled(h) != 0 {
                        SetPropW(h, w!("FioPointer"), 1 as _);
                        SetFocus(h);
                    }
                }
            }
        }
    }

    fn remember_tool_position(&mut self) {
        if self.tool.docked {
            return;
        }
        if let Some(i) = self.drawer.index() {
            unsafe {
                let mut rect = RECT::default();
                if GetWindowRect(self.tool.hwnd, &mut rect) != 0 && rect.right - rect.left > 20 {
                    self.tool.positions[i] = Some(Position {
                        rect,
                        dpi: GetDpiForWindow(self.tool.hwnd).max(96) as i32,
                    });
                }
            }
        }
    }

    pub(super) fn fit_tool(&mut self, keep: bool) {
        let Some(i) = self.drawer.index() else { return };
        unsafe {
            let hwnd = self.tool.hwnd;
            if keep {
                let mut r = RECT::default();
                if GetWindowRect(hwnd, &mut r) != 0
                    && let Some(work) = screen_work(self.hwnd, Some(&r))
                {
                    let new = fit(r.left, r.top, r.right - r.left, r.bottom - r.top, work);
                    if (new.left, new.top, new.right, new.bottom)
                        != (r.left, r.top, r.right, r.bottom)
                    {
                        place(hwnd, new);
                    }
                }
                return;
            }
            let old = self.tool.positions[i];
            self.tool.docked = old.is_none();
            let Some(work) = screen_work(self.hwnd, old.as_ref().map(|p| &p.rect)) else {
                return;
            };
            let mut owner = RECT::default();
            GetWindowRect(self.hwnd, &mut owner);
            let dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
            let (width, height) = self.drawer.size();
            let docked = self.dock_frame(dpi, width, height);
            let frame = if let Some(last) = old {
                // When the saved screen remains connected the cached rect is already
                // physical; if it went away, re-fit at the owner's current scale.
                let f = last.rect;
                let fallback = MonitorFromRect(&f, MONITOR_DEFAULTTONULL).is_null();
                let dw = f.right - f.left;
                let dh = f.bottom - f.top;
                let (w, h) = if fallback {
                    (px(dp(dw, last.dpi), dpi), px(dp(dh, last.dpi), dpi))
                } else {
                    (dw, dh)
                };
                fit(f.left, f.top, w, h, work)
            } else if let Some(frame) = docked {
                fit_suggested(frame, work)
            } else {
                // The player is too small to hold the panel (the compact
                // audio window): sit beside it instead.
                let outer = rect(dpi, 0, 0, width, height);
                let width = outer.right - outer.left;
                let height = outer.bottom - outer.top;
                let gap = px(16, dpi);
                let x = if work.right - owner.right >= width + gap {
                    owner.right + gap
                } else if owner.left - work.left >= width + gap {
                    owner.left - width - gap
                } else {
                    owner.right - width - px(27, dpi)
                };
                fit(x, owner.top + px(38, dpi), width, height, work)
            };
            place(hwnd, frame);
        }
    }

    /// Focus a panel control without painting the keyboard ring.
    pub(super) fn focus_quiet(&self, id: usize) {
        unsafe {
            let h = self.ctrl(id);
            if !h.is_null() && IsWindowVisible(h) != 0 && IsWindowEnabled(h) != 0 {
                SetPropW(h, w!("FioPointer"), 1 as _);
                SetFocus(h);
                InvalidateRect(h, null(), 0);
            }
        }
    }

    fn pref_query(&self) -> String {
        // A panel too short for the search box shows every row.
        if self.tool.hwnd.is_null() || self.tool.height < PREF_SEARCH_H {
            return String::new();
        }
        text(self.ctrl(PREF_SEARCH)).trim().to_string()
    }

    /// The panel's place over the player's top-right corner, under the top
    /// bar, or None when the player window is too small to hold it.
    fn dock_frame(&self, dpi: i32, width: i32, height: i32) -> Option<RECT> {
        unsafe {
            let mut client = RECT::default();
            if GetClientRect(self.hwnd, &mut client) == 0 || IsIconic(self.hwnd) != 0 {
                return None;
            }
            MapWindowPoints(self.hwnd, null_mut(), (&raw mut client).cast(), 2);
            let (w, h) = (px(width, dpi), px(height, dpi));
            let top = if self.full.is_some() {
                px(12, dpi)
            } else {
                px(super::layout::TOP + 8, dpi)
            };
            let room_w = client.right - client.left - px(24, dpi);
            // Stay above the playback bar, so the panel never hides play,
            // the timeline or volume.
            let room_h = client.bottom - client.top - top - px(super::layout::FOOT + 8, dpi);
            // Keep some picture visible to the left; a panel that covers the
            // whole player is better off beside it.
            // The same goes for a player too short for the page's controls.
            let least = px(self.drawer.min_size().1.min(height), dpi);
            if room_w < w + px(160, dpi) || room_h < least {
                return None;
            }
            let h = h.min(room_h);
            let right = client.right - px(12, dpi);
            Some(RECT {
                left: right - w,
                top: client.top + top,
                right,
                bottom: client.top + top + h,
            })
        }
    }

    /// The player moved or resized: a docked panel moves with it.
    pub(super) fn follow_player(&mut self) {
        if self.drawer == Drawer::None
            || !self.tool.docked
            || self.tool.hwnd.is_null()
            || unsafe { IsWindowVisible(self.tool.hwnd) == 0 }
        {
            return;
        }
        let dpi = unsafe { GetDpiForWindow(self.hwnd).max(96) as i32 };
        let (width, height) = self.drawer.size();
        let Some(frame) = self.dock_frame(dpi, width, height) else {
            // The player is too small now (compact audio window): sit beside it.
            self.fit_tool(false);
            return;
        };
        {
            let work = screen_work(self.hwnd, Some(&frame));
            let frame = work.map_or(frame, |work| fit_suggested(frame, work));
            unsafe {
                let mut now = RECT::default();
                GetWindowRect(self.tool.hwnd, &mut now);
                if (now.left, now.top, now.right, now.bottom)
                    != (frame.left, frame.top, frame.right, frame.bottom)
                {
                    place(self.tool.hwnd, frame);
                }
            }
        }
    }

    /// Double-clicking the header puts a dragged panel back in its place.
    fn redock_tool(&mut self) {
        if let Some(i) = self.drawer.index() {
            self.tool.positions[i] = None;
            self.fit_tool(false);
        }
    }

    pub(super) fn repaint_scope_frame(&self) {
        if self.drawer == Drawer::Scopes {
            unsafe {
                let mut dirty = RECT::default();
                if GetClientRect(self.tool.hwnd, &mut dirty) != 0 {
                    dirty.top = px(120, self.tool.dpi.max(96));
                    InvalidateRect(self.tool.hwnd, &dirty, 0);
                }
            }
        }
    }
    pub(super) fn repaint_tool(&self) {
        if self.drawer != Drawer::None && unsafe { IsWindowVisible(self.tool.hwnd) != 0 } {
            unsafe {
                InvalidateRect(self.tool.hwnd, null(), 0);
            }
        }
    }

    pub(super) fn refresh_live_tool(&self) {
        if unsafe { IsWindowVisible(self.tool.hwnd) == 0 } {
            return;
        }
        match self.drawer {
            Drawer::Lab => {
                let r = rect(
                    self.tool.dpi,
                    MARGIN,
                    HEADER_H + 3,
                    self.tool.width - MARGIN * 2,
                    33,
                );
                unsafe {
                    InvalidateRect(self.tool.hwnd, &r, 0);
                }
            }
            Drawer::Doctor => {
                // The full Doctor page repaints its text; a few times a
                // second is plenty for live numbers.
                let now = std::time::Instant::now();
                let due = self.state.paused
                    || self.state.eof
                    || self.tool.doctor_painted.get().is_none_or(|at| {
                        now.duration_since(at) >= std::time::Duration::from_millis(330)
                    });
                if due {
                    self.tool.doctor_painted.set(Some(now));
                    self.repaint_tool();
                }
            }
            _ => {}
        }
    }

    pub(super) unsafe fn tool_key(
        &mut self,
        key: u16,
        alt: bool,
        from: HWND,
        id: usize,
        shift: bool,
        ctrl: bool,
    ) -> bool {
        if alt && key == VK_F4 {
            self.close_tool(true);
            return true;
        }
        if ((alt && key == VK_LEFT) || (!alt && key == VK_BACK && !EDITS.contains(&id)))
            && self.tool_back_target().is_some()
        {
            self.tool_back();
            return true;
        }
        if alt {
            return false;
        }
        if key == VK_ESCAPE {
            if id == PREF_SEARCH && !self.pref_query().is_empty() {
                SetWindowTextW(from, wide("").as_ptr());
                // The edit's own change notice arrives while the app is
                // busy here, so bring the full list back now.
                self.layout_tool();
                return true;
            }
            self.close_tool(true);
            return true;
        }
        if ctrl && key == u16::from(b'C') && id == CUE_ROWS {
            self.cue_copy_selected();
            return true;
        }
        if ctrl
            && key == u16::from(b'F')
            && matches!(self.drawer, Drawer::Preferences | Drawer::Transcript)
        {
            let search = self.ctrl(if self.drawer == Drawer::Transcript {
                CUE_QUERY
            } else {
                PREF_SEARCH
            });
            if IsWindowVisible(search) != 0 {
                SetFocus(search);
                SendMessageW(search, EM_SETSEL, 0, -1);
            }
            return true;
        }
        if key == VK_F6 {
            // Back to the player, so Space, arrows and the other player
            // keys work while the tool stays open.
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
            return true;
        }
        if key == VK_TAB {
            let visible: Vec<_> = self
                .drawer
                .tab()
                .iter()
                .copied()
                .chain([LEGAL_BACK, CLOSE])
                .map(|id| self.ctrl(id))
                .filter(|&h| !h.is_null() && IsWindowEnabled(h) != 0 && IsWindowVisible(h) != 0)
                .collect();
            if !visible.is_empty() {
                let n = visible.len();
                let idx = visible.iter().position(|&h| h == from);
                let next = idx.map_or(if shift { n - 1 } else { 0 }, |i| {
                    (i + if shift { n - 1 } else { 1 }) % n
                });
                SetFocus(visible[next]);
                // The note field's EN_SETFOCUS reaches the player while this
                // key handler holds the app, so apply its pause here.
                if visible[next] == self.ctrl(ENTRY) && self.loaded {
                    self.pause_for_review();
                }
            }
            return true;
        }
        if id == LEGAL_TEXT && ctrl && key == b'A' as u16 {
            SendMessageW(from, EM_SETSEL, 0, -1);
            return true;
        }
        if key == VK_RETURN {
            match id {
                SEARCH => self.queue_enter(),
                TIME => self.action(JUMP),
                ENTRY => self.action(NOTE),
                URL_FIELD => self.action(CONNECT_STREAM),
                SCENE_ROWS => self.scene_select(usize::try_from(self.selected(SCENE_ROWS)).ok()),
                SCENE_LABEL | SCENE_FROM | SCENE_UNTIL | SCENE_TARGET => self.scene_save(false),
                CUE_QUERY | CUE_ROWS => self.cue_play_selected(),
                LIST | NOTES => self.action(id),
                SHORTCUT_LIST | LEGAL_TEXT => {}
                CLOSE => self.close_tool(true),
                LEGAL_BACK => self.tool_back(),
                _ if self.drawer.tab().contains(&id)
                    && IsWindowEnabled(from) != 0
                    && !self.scene_local_action(id) =>
                {
                    self.action(id)
                }
                _ => {}
            }
            return true;
        }
        if key == VK_DOWN && id == CUE_QUERY {
            self.cue_query_down();
            return true;
        }
        if key == VK_DELETE && matches!(id, LIST | NOTES) {
            self.action(if id == LIST { REMOVE } else { NOTES_DEL });
            return true;
        }
        if key == VK_F1 {
            self.open_tool(Drawer::Shortcuts);
            return true;
        }
        if self.drawer == Drawer::Scopes && ctrl && key == u16::from(b'I') {
            self.close_tool(true);
            return true;
        }
        if ctrl && key == VK_OEM_COMMA {
            self.open_tool(Drawer::Preferences);
            return true;
        }
        false
    }
}

impl App {
    fn tool_field(&self, id: usize) -> Option<(i32, i32, i32)> {
        let width = self.tool.width - MARGIN * 2;
        let shift = scene_shift(self.tool.height);
        let half = (width - 14) / 2;
        match (self.drawer, id) {
            (Drawer::Queue, SEARCH) => Some((MARGIN, 236, width)),
            (Drawer::Network, URL_FIELD) => Some((MARGIN, 110, width)),
            (Drawer::Transcript, CUE_QUERY) => Some((MARGIN, 104, width)),
            (Drawer::Preferences, PREF_SEARCH) if self.tool.height >= PREF_SEARCH_H => {
                Some((MARGIN, 80, width))
            }
            (Drawer::Lab, TIME) => Some((MARGIN, 200, width - 75)),
            (Drawer::Lab, ENTRY) => Some((MARGIN, 261, width - 75)),
            (Drawer::Scenes, SCENE_LABEL) => Some((MARGIN, SCENE_NAME_Y + shift, width - 154)),
            (Drawer::Scenes, SCENE_FROM) => Some((MARGIN, SCENE_RANGE_Y + shift, half - 82)),
            (Drawer::Scenes, SCENE_UNTIL) => Some((
                MARGIN + half + 14,
                SCENE_RANGE_Y + shift,
                width - half - 14 - 82,
            )),
            (Drawer::Scenes, SCENE_TARGET) if self.scene_kind() == crate::viewing::Kind::Action => {
                Some((MARGIN + 90, SCENE_TARGET_Y + shift, 157))
            }
            _ => None,
        }
    }

    /// Names an Advanced row with its current value; true when usable.
    fn name_advanced(&self, id: usize) -> bool {
        let title = button_title(id);
        let text = match id {
            PREF_SKIP_INTROS..=PREF_SKIP_CREDITS => {
                format!(
                    "{title}    {}",
                    if self.pref_value(id) { "On" } else { "Off" }
                )
            }
            PREF_ALANG => format!("{title}: {}  ›", self.settings.audio_lang.name()),
            PREF_SLANG => format!("{title}: {}  ›", self.settings.sub_lang.name()),
            SOUND_OUTPUT => format!("{title}: {}  ›", self.device_name()),
            _ => return true,
        };
        self.name(id, &text);
        id != SOUND_OUTPUT || self.audio_devices.len() > 1
    }

    pub(super) fn layout_tool(&mut self) {
        if self.drawer == Drawer::None {
            return;
        }
        unsafe {
            let hwnd = self.tool.hwnd;
            let mut result = RECT::default();
            GetClientRect(hwnd, &mut result);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let (w, h) = (dp(result.right, dpi), dp(result.bottom, dpi));
            if w < 150 || h < 150 {
                return;
            }
            self.tool.width = w;
            self.tool.height = h;
            if dpi != self.tool.dpi {
                let new_font = font("Segoe UI", 15, 400, dpi);
                for id in EDITS.into_iter().chain(LISTS).chain([
                    LEGAL_TEXT,
                    QUEUE_UP_NEXT_TEXT,
                    SCENE_EDIT_FEEDBACK,
                ]) {
                    SendMessageW(self.ctrl(id), WM_SETFONT, new_font as _, 1);
                    if LISTS.contains(&id) {
                        SendMessageW(
                            self.ctrl(id),
                            LB_SETITEMHEIGHT,
                            0,
                            px(if id == SHORTCUT_LIST { 38 } else { 35 }, dpi) as _,
                        );
                    }
                }
                if !self.tool.font.is_null() {
                    DeleteObject(self.tool.font);
                }
                self.tool.font = new_font;
                self.tool.dpi = dpi;
            }
            let mut seen = [false; LAST_TOOL_CONTROL + 1];
            let mut put = |id: usize, x: i32, y: i32, width: i32, height: i32, active: bool| {
                let c = self.ctrl(id);
                let r = if let Some((x, y, width)) = self.tool_field(id) {
                    rect(dpi, x + 6, y + 6, width - 12, 20)
                } else {
                    rect(dpi, x, y, width.max(1), height.max(1))
                };
                let selected = self.pref_value(id);
                let change = (IsWindowEnabled(c) != 0) != active
                    || (GetWindowLongPtrW(c, GWLP_USERDATA) != 0) != selected;
                if change {
                    // Disabling the focused control would leave keyboard focus
                    // nowhere; keep it on this tool so Tab and Esc still work.
                    if !active && GetFocus() == c {
                        SetFocus(hwnd);
                    }
                    SetWindowLongPtrW(c, GWLP_USERDATA, isize::from(selected));
                    EnableWindow(c, i32::from(active));
                    // The chosen tab or option is only painted; say it too.
                    if CHOICES.contains(&id) {
                        // On HDR sources two scopes show another plot.
                        let shown = text(c);
                        let title = match id {
                            SCOPE_WAVE | SCOPE_HIST => shown.as_str(),
                            _ => button_title(id),
                        };
                        let said = if selected {
                            format!("{title}, selected")
                        } else {
                            title.to_owned()
                        };
                        announce::name(c, &said);
                    }
                }
                let mut old = RECT::default();
                GetWindowRect(c, &mut old);
                MapWindowPoints(null_mut(), hwnd, (&raw mut old).cast(), 2);
                let shown = (GetWindowLongPtrW(c, GWL_STYLE) as u32 & WS_VISIBLE) != 0;
                if !shown
                    || (old.left, old.top, old.right, old.bottom)
                        != (r.left, r.top, r.right, r.bottom)
                {
                    SetWindowPos(
                        c,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    InvalidateRect(c, null(), 0);
                } else if change {
                    InvalidateRect(c, null(), 0);
                }
                seen[id] = true;
            };
            // The same button is a plain link on other pages.
            let cards = matches!(
                self.drawer,
                Drawer::Preferences
                    | Drawer::Advanced
                    | Drawer::Sound
                    | Drawer::Help
                    | Drawer::About
            );
            for &id in Drawer::Preferences.tab()[1..]
                .iter()
                .chain(&[SOUND_DIALOGUE])
                .chain(&[HELP_SHORTCUTS, HELP_DOCTOR, HELP_ABOUT, OPEN_LICENSES])
            {
                let c = self.ctrl(id);
                if cards == !GetPropW(c, CARD_ROW).is_null() {
                    continue;
                }
                let mut tip = wide("");
                if cards {
                    SetPropW(c, CARD_ROW, 1 as _);
                } else {
                    RemovePropW(c, CARD_ROW);
                    tip = wide(&text(c));
                }
                if id != SOUND_OUTPUT {
                    self.set_tip(id, &mut tip);
                }
            }
            let x = MARGIN;
            let a = w - x * 2;
            let y = h - 61;
            if self.drawer != Drawer::ReviewExit {
                put(CLOSE, w - MARGIN - 82, 16, 82, 35, true);
            }
            if matches!(
                self.drawer,
                Drawer::Picture | Drawer::Sound | Drawer::Captions
            ) {
                for (i, id) in [TAB_PICTURE, TAB_SOUND, TAB_CAPTIONS]
                    .into_iter()
                    .enumerate()
                {
                    put(id, x + i as i32 * 100, 16, 96, 35, true);
                }
            }
            if let Some(back) = self.tool_back_target() {
                self.name(LEGAL_BACK, &format!("Back to {}  (Alt+Left)", back.title()));
                put(LEGAL_BACK, w - MARGIN - 82 - 8 - 82, 16, 82, 35, true);
            }
            match self.drawer {
                Drawer::Queue => {
                    let col = (a - 8) / 2;
                    put(OPEN_SAVED, x, 82, col, 34, true);
                    put(
                        SAVE_SAVED,
                        x + col + 8,
                        82,
                        a - col - 8,
                        34,
                        !self.queue.files.is_empty(),
                    );
                    let many = self.queue.files.len() > 1;
                    self.name(
                        QUEUE_SHUFFLE,
                        if self.queue.shuffled() {
                            "Shuffle: On"
                        } else {
                            "Shuffle: Off"
                        },
                    );
                    self.name(
                        QUEUE_REPEAT,
                        if self.queue_repeat {
                            "Repeat queue: On"
                        } else {
                            "Repeat queue: Off"
                        },
                    );
                    put(QUEUE_SHUFFLE, x, 120, col, 32, many);
                    put(QUEUE_REPEAT, x + col + 8, 120, a - col - 8, 32, many);
                    let next = self.queue_neighbor(1).and_then(|i| self.queue.files.get(i));
                    self.name(
                        QUEUE_UP_NEXT_TEXT,
                        &next.map(|path| title(path)).unwrap_or_else(|| {
                            if self.queue.files.is_empty() {
                                "Add files to get started".into()
                            } else if self.queue.current.is_none() {
                                "Pick any file to start".into()
                            } else {
                                "End of queue".into()
                            }
                        }),
                    );
                    put(QUEUE_UP_NEXT_TEXT, x + 12, 182, a - 132, 24, true);
                    put(QUEUE_PLAY_NEXT, x + a - 105, 171, 92, 31, next.is_some());
                    put(SEARCH, x, 236, a, 32, true);
                    if !self.queue.filtered.is_empty() {
                        put(LIST, x + 1, 277, a - 2, (y - 289).max(36), true);
                    }
                    put(ADD, x, y, 99, 34, true);
                    let row = self.selected(LIST);
                    let selected = self.queue.selected(row);
                    let target = self.queue.play_target(row);
                    let retry =
                        self.fail.is_some() && selected.is_some() && selected == self.queue.current;
                    self.name(
                        QUEUE_PLAY_SELECTED,
                        if retry {
                            "Retry selected"
                        } else if selected.is_none() && target.is_some() {
                            "Play first"
                        } else {
                            "Play selected"
                        },
                    );
                    put(QUEUE_PLAY_SELECTED, x + 105, y, 107, 34, target.is_some());
                    let unfiltered = self.queue.query.trim().is_empty();
                    for (id, delta, enabled) in [
                        (UP, 124, unfiltered && selected.is_some_and(|i| i > 0)),
                        (
                            DOWN,
                            82,
                            unfiltered && selected.is_some_and(|i| i + 1 < self.queue.files.len()),
                        ),
                        (
                            REMOVE,
                            40,
                            selected.is_some_and(|i| {
                                Some(i) != self.queue.current
                                    || self.can_remove_failed_queue_item(i)
                            }),
                        ),
                    ] {
                        put(id, w - x - delta, y, 40, 34, enabled);
                    }
                }
                Drawer::Lab => {
                    let can_edit = self.loaded && !self.loading && self.stream.is_none();
                    put(TIME, x, 200, a - 75, 32, can_edit);
                    put(JUMP, x + a - 67, 200, 67, 32, can_edit);
                    put(ENTRY, x, 261, a - 75, 32, can_edit);
                    put(NOTE, x + a - 67, 261, 67, 32, can_edit);
                    let rows = self.journal.get(self.queue.playing());
                    if !rows.is_empty() {
                        put(NOTES, x + 1, 302, a - 2, (y - 361).max(36), true);
                    }
                    let col = (a - 8) / 2;
                    put(EXPORT, x, y, col, 34, !rows.is_empty());
                    if self.compare.is_some() {
                        self.name(COMPARE, "End comparison");
                        self.name(
                            PAIR_PLAY,
                            if self.pair_playing() {
                                "Pause both"
                            } else {
                                "Play both"
                            },
                        );
                        self.name(
                            PAIR_VIEW,
                            if self.wiping() {
                                "Split view"
                            } else {
                                "Wipe view"
                            },
                        );
                        put(PAIR_PLAY, x, y - 47, 114, 34, true);
                        put(PAIR_VIEW, x + 122, y - 47, 94, 34, true);
                        put(COMPARE, x + 224, y - 47, a - 224, 34, true);
                    } else {
                        self.name(
                            COMPARE,
                            if self.info.motion_video() {
                                "Compare files"
                            } else {
                                "Open a video or drop two clips here"
                            },
                        );
                        put(
                            COMPARE,
                            x,
                            y - 47,
                            a,
                            34,
                            self.loaded && self.info.motion_video() && self.stream.is_none(),
                        );
                    }
                    put(DETAILS, x + col + 8, y, a - col - 8, 34, self.loaded);
                }
                Drawer::Doctor => put(COPY, x, y, a, 34, self.loaded),
                Drawer::Preferences => {
                    let prefs = prefs_geometry(h);
                    let query = self.pref_query();
                    if h >= PREF_SEARCH_H {
                        put(PREF_SEARCH, x, 80, a, 32, true);
                    }
                    // Searching: the matches in one card, no groups.
                    let hits = pref_hits(&query);
                    let shown = hits_shown(&prefs, hits.len());
                    let row_y = |card: usize, at: usize| {
                        prefs.cards[card] + CARD_PAD + at as i32 * prefs.row
                    };
                    for (i, (id, label)) in mini::PREF_ROWS.iter().enumerate() {
                        let y = if query.is_empty() {
                            match i {
                                0..=1 => row_y(0, i),
                                2..=4 => row_y(1, i - 2),
                                _ => row_y(2, i - 5),
                            }
                        } else if let Some(at) = hits[..shown].iter().position(|h| h == id) {
                            row_y(0, at)
                        } else {
                            continue;
                        };
                        self.name(
                            *id,
                            &if *id == PREF_CLEAR {
                                (*label).to_string()
                            } else {
                                format!(
                                    "{label}    {}",
                                    if self.pref_value(*id) { "On" } else { "Off" }
                                )
                            },
                        );
                        put(
                            *id,
                            x + CARD_PAD + 1,
                            y,
                            a - 2 * CARD_PAD - 2,
                            prefs.row - 1,
                            (!self.private
                                || !matches!(
                                    *id,
                                    PREF_HISTORY | PREF_RESUME | PREF_CLEAR | PREF_AUTO_INTRO
                                ))
                                && (*id != PREF_RESUME || self.settings.history)
                                && (*id != PREF_CLEAR || !self.settings.recent.is_empty()),
                        );
                    }
                    for (at, &id) in hits[..shown].iter().enumerate() {
                        if ADVANCED_ROWS.contains(&id) {
                            let active = self.name_advanced(id);
                            put(
                                id,
                                x + CARD_PAD + 1,
                                row_y(0, at),
                                a - 2 * CARD_PAD - 2,
                                prefs.row - 1,
                                active,
                            );
                        }
                    }
                    // Two cards side by side: Advanced, and Help and guides.
                    let col = (a - 10) / 2;
                    self.name(
                        HELP_CENTER_BUTTON,
                        if col < 200 { "Help" } else { "Help and guides" },
                    );
                    for (i, id) in [PREF_ADVANCED, HELP_CENTER_BUTTON].into_iter().enumerate() {
                        put(
                            id,
                            x + i as i32 * (col + 10) + CARD_PAD + 1,
                            prefs.footer + CARD_PAD,
                            col - 2 * CARD_PAD - 2,
                            prefs.footer_h - 2 * CARD_PAD,
                            true,
                        );
                    }
                }
                Drawer::Help => {
                    for (i, id) in [HELP_SHORTCUTS, HELP_DOCTOR, HELP_ABOUT]
                        .into_iter()
                        .enumerate()
                    {
                        let y = HELP_LINKS_Y + CARD_PAD + i as i32 * LINK_ROW;
                        let width = a - 2 * CARD_PAD - 2;
                        put(id, x + CARD_PAD + 1, y, width, LINK_ROW - 2, true);
                    }
                }
                Drawer::About => {
                    self.name(HELP_CENTER_BUTTON, "Help and guides");
                    for (i, id) in [OPEN_LICENSES, ABOUT_UPDATES, HELP_CENTER_BUTTON]
                        .into_iter()
                        .enumerate()
                    {
                        let y = ABOUT_LINKS_Y + CARD_PAD + i as i32 * LINK_ROW;
                        let width = a - 2 * CARD_PAD - 2;
                        put(id, x + CARD_PAD + 1, y, width, LINK_ROW - 2, true);
                    }
                }
                Drawer::Licenses => {
                    let col = (a - 8) / 2;
                    put(ABOUT_LICENSE, x, 83, col, 36, true);
                    put(ABOUT_NOTICES, x + col + 8, 83, a - col - 8, 36, true);
                    put(LEGAL_TEXT, x, 131, a, h - 175, true);
                }
                Drawer::ReviewExit => {
                    self.name(
                        REVIEW_DISCARD,
                        if self.lab_drop.reviewing() {
                            "Continue"
                        } else {
                            "Discard"
                        },
                    );
                    let save = (a / 3).min(131);
                    let keep = (a / 3).min(139);
                    put(REVIEW_KEEP, x, h - 61, keep, 39, true);
                    put(
                        REVIEW_DISCARD,
                        x + keep + 8,
                        h - 61,
                        (a - keep - save - 16).min(112),
                        39,
                        true,
                    );
                    put(REVIEW_SAVE, w - x - save, h - 61, save, 39, true);
                }
                Drawer::Network => {
                    put(URL_FIELD, x, 110, a, 32, true);
                    put(CONNECT_STREAM, x, 161, a, 38, !self.dead);
                }
                Drawer::Updates => {
                    use crate::update::Channel;
                    // Also expose the outcome through the native window caption.
                    // The title stays short on screen; assistive tools can read it.
                    let idle = self.update_task.is_none();
                    let caption = if self.update_message.is_empty() {
                        "Updates · Fio".into()
                    } else {
                        format!("Updates · Fio: {}", self.update_message)
                    };
                    if text(self.tool.hwnd) != caption {
                        SetWindowTextW(self.tool.hwnd, wide(&caption).as_ptr());
                    }
                    let split = (a - 8) / 2;
                    for (id, channel, xx, ww) in [
                        (UPDATE_TRACK_STABLE, Channel::Stable, x, split),
                        (
                            UPDATE_TRACK_NIGHTLY,
                            Channel::Nightly,
                            x + split + 8,
                            a - split - 8,
                        ),
                    ] {
                        self.name(
                            id,
                            &if self.settings.update_channel == channel {
                                format!("{} (selected)", channel.label())
                            } else {
                                channel.label().to_owned()
                            },
                        );
                        put(id, xx, 142, ww, 35, idle);
                    }
                    self.name(
                        UPDATE_CHECK_BUTTON,
                        if self.private {
                            "Disabled in private mode"
                        } else {
                            "Check for updates"
                        },
                    );
                    put(UPDATE_CHECK_BUTTON, x, 220, a, 37, !self.private && idle);
                    if let Some(status) = &self.update_progress {
                        self.name(UPDATE_DOWNLOAD, "Cancel download");
                        put(
                            UPDATE_DOWNLOAD,
                            x,
                            y,
                            a,
                            34,
                            !status.cancelled.load(std::sync::atomic::Ordering::Relaxed),
                        );
                    } else if self.update_ready.is_some() {
                        self.name(UPDATE_FOLDER, "Install and close Fio");
                        put(UPDATE_FOLDER, x, y, a, 34, idle);
                    } else if let Some(offer) = &self.update_offer {
                        self.name(
                            UPDATE_DOWNLOAD,
                            &if !crate::update::install::is_installed() {
                                "Open release on GitHub".into()
                            } else if offer.switch_track {
                                format!("Download {} installer", offer.channel.label())
                            } else {
                                "Download verified installer".into()
                            },
                        );
                        put(UPDATE_DOWNLOAD, x, y, a, 34, idle);
                    } else if self.update_page.is_some() {
                        self.name(UPDATE_DOWNLOAD, "Open release on GitHub");
                        put(UPDATE_DOWNLOAD, x, y, a, 34, idle);
                    }
                }
                Drawer::Shortcuts => put(SHORTCUT_LIST, x + 1, 88, a - 2, (h - 125).max(38), true),
                Drawer::Picture => {
                    let enabled = self.picture_available().is_ok();
                    let half = (a - 8) / 2;
                    let recipe = self.picture_effect();
                    put(PICTURE_ORIGINAL, x, 113, half, 38, true);
                    put(PICTURE_CINEMA, x + half + 8, 113, a - half - 8, 38, enabled);
                    put(BRIGHTNESS, x, 210, a, 36, enabled);
                    if SendMessageW(self.ctrl(BRIGHTNESS), TBM_GETPOS, 0, 0)
                        != recipe.brightness as isize
                    {
                        SendMessageW(
                            self.ctrl(BRIGHTNESS),
                            TBM_SETPOS,
                            1,
                            recipe.brightness as isize,
                        );
                    }
                    put(
                        PICTURE_RESET,
                        x,
                        y,
                        half,
                        35,
                        enabled && recipe != crate::picture::Recipe::default(),
                    );
                    put(FRAME_FROM_PICTURE, x + half + 8, y, a - half - 8, 35, true);
                }
                Drawer::Sound => {
                    self.name(
                        SOUND_MUTE,
                        if self.state.muted {
                            "Unmute Fio"
                        } else {
                            "Mute Fio"
                        },
                    );
                    put(VOLUME_SLIDER, x, 111, a, 37, true);
                    let half = (a - 8) / 2;
                    put(
                        SOUND_RESET,
                        x,
                        176,
                        half,
                        35,
                        (self.state.volume - 100.).abs() >= 0.5,
                    );
                    put(SOUND_MUTE, x + half + 8, 176, a - half - 8, 35, true);
                    self.name(
                        SOUND_DIALOGUE,
                        &format!(
                            "Dialogue boost    {}",
                            if self.settings.dialogue_boost {
                                "On"
                            } else {
                                "Off"
                            }
                        ),
                    );
                    put(SOUND_DIALOGUE, x + 4, 248, a - 8, 38, true);
                    self.name(
                        SOUND_RECONNECT,
                        if self.audio_reconnect == Some(self.source_generation) {
                            "Reconnecting audio…"
                        } else {
                            "Reconnect audio output"
                        },
                    );
                    self.name(
                        SOUND_OUTPUT,
                        &format!("Sound output: {}  ›", self.device_name()),
                    );
                    let choice = self.audio_devices.len() > 1;
                    put(SOUND_OUTPUT, x + 4, y - 41, a - 8, 29, choice);
                    put(SOUND_RECONNECT, x, y, a, 35, self.can_reconnect_audio());
                    let slider = self.ctrl(VOLUME_SLIDER);
                    let ceiling = self.volume_ceiling() as isize;
                    let chosen =
                        self.state.volume.round().clamp(0., self.volume_ceiling()) as isize;
                    if SendMessageW(slider, TBM_GETRANGEMAX, 0, 0) != ceiling {
                        SendMessageW(slider, TBM_SETRANGEMAX, 1, ceiling);
                    }
                    if SendMessageW(slider, TBM_GETPOS, 0, 0) != chosen {
                        SendMessageW(slider, TBM_SETPOS, 1, chosen);
                    }
                }
                Drawer::Scopes => {
                    let step = (a + 6) / 5;
                    for i in 0..5 {
                        put(
                            SCOPE_QUAD + i as usize,
                            x + i * step,
                            80,
                            step - 6,
                            32,
                            true,
                        );
                    }
                    if let Some((label, enabled)) = self.hdr_measure_button() {
                        self.name(HDR_MEASURE, label);
                        put(
                            HDR_MEASURE,
                            x + a - 162,
                            h - pq_ui::FOOTER + 24,
                            162,
                            30,
                            enabled,
                        );
                    }
                    let source = self.hdr_frame().is_some();
                    self.name(SCOPE_WAVE, if source { "PQ wave" } else { "Wave" });
                    self.name(SCOPE_HIST, if source { "PQ hist" } else { "RGB" });
                }
                Drawer::Decode => {
                    let width = (a - 16) / 3;
                    self.name(
                        DECODE_OVERLAY,
                        if self.decode.overlay {
                            "Hide overlay"
                        } else {
                            "Show overlay"
                        },
                    );
                    self.name(
                        DECODE_GPU,
                        if self.effective_hwdec() {
                            "GPU preferred"
                        } else {
                            "Prefer GPU"
                        },
                    );
                    self.name(
                        DECODE_CPU,
                        if self.effective_hwdec() {
                            "Use CPU"
                        } else {
                            "CPU requested"
                        },
                    );
                    put(DECODE_GPU, x, 118, width, 34, self.can_switch_decode());
                    put(
                        DECODE_CPU,
                        x + width + 8,
                        118,
                        width,
                        34,
                        self.can_switch_decode(),
                    );
                    put(
                        DECODE_OVERLAY,
                        x + 2 * width + 16,
                        118,
                        a - 2 * width - 16,
                        34,
                        true,
                    );
                }
                Drawer::Scenes => {
                    let shift = scene_shift(h);
                    let half = (a - 14) / 2;
                    let editing = self.scene_editing();
                    let dirty = self.scene_dirty();
                    let removing = self.scene_removing();
                    let active = self.local_viewing();
                    let action = self.scene_kind() == crate::viewing::Kind::Action;
                    self.name(SCENE_NEW, "New marker");
                    self.name(SCENE_START_NOW, "Use now");
                    self.name(SCENE_END_NOW, "Use now");
                    self.name(SCENE_TARGET_NOW, "Use now");
                    self.name(SCENE_TYPE, &format!("{}…", self.scene_kind().label()));
                    self.name(
                        SCENE_SAVE_MARKER,
                        if editing {
                            "Save changes"
                        } else {
                            "Add marker"
                        },
                    );
                    self.name(
                        SCENE_REMOVE_MARKER,
                        if removing {
                            "Remove marker"
                        } else {
                            "Remove…"
                        },
                    );
                    self.name(
                        SCENE_REVERT_DRAFT,
                        if removing {
                            "Cancel removal"
                        } else {
                            "Revert edits"
                        },
                    );
                    self.name(SCENE_IMPORT_BUTTON, "Import JSON");
                    self.name(SCENE_EXPORT_BUTTON, "Export JSON");
                    if self.has_scene_ranges() {
                        put(SCENE_ROWS, x, 118, a, scene_list_height(h), active);
                    }
                    put(SCENE_NEW, x + a - 119, 80, 119, 32, active);
                    put(SCENE_LABEL, x, SCENE_NAME_Y + shift, a - 154, 32, active);
                    put(
                        SCENE_TYPE,
                        x + a - 144,
                        SCENE_NAME_Y + shift,
                        144,
                        32,
                        active,
                    );
                    put(SCENE_FROM, x, SCENE_RANGE_Y + shift, half - 82, 32, active);
                    put(
                        SCENE_START_NOW,
                        x + half - 74,
                        SCENE_RANGE_Y + shift,
                        74,
                        32,
                        active,
                    );
                    put(
                        SCENE_UNTIL,
                        x + half + 14,
                        SCENE_RANGE_Y + shift,
                        a - half - 96,
                        32,
                        active,
                    );
                    put(
                        SCENE_END_NOW,
                        x + a - 74,
                        SCENE_RANGE_Y + shift,
                        74,
                        32,
                        active,
                    );
                    if action {
                        put(
                            SCENE_TARGET,
                            x + 90,
                            SCENE_TARGET_Y + shift,
                            157,
                            32,
                            active,
                        );
                        put(
                            SCENE_TARGET_NOW,
                            x + 255,
                            SCENE_TARGET_Y + shift,
                            74,
                            32,
                            active,
                        );
                        put(
                            SCENE_PREVIEW_TARGET,
                            x + 126,
                            SCENE_PREVIEW_Y + shift,
                            116,
                            32,
                            active,
                        );
                    }
                    put(
                        SCENE_PREVIEW_START,
                        x,
                        SCENE_PREVIEW_Y + shift,
                        116,
                        32,
                        active,
                    );
                    put(
                        SCENE_REVERT_DRAFT,
                        x + a - 124,
                        SCENE_PREVIEW_Y + shift,
                        124,
                        32,
                        active && (dirty || removing),
                    );
                    let feedback = self.ctrl(SCENE_EDIT_FEEDBACK);
                    let (message, _) = self.scene_status();
                    if text(feedback) != message {
                        SetWindowTextW(feedback, wide(message).as_ptr());
                    }
                    put(
                        SCENE_EDIT_FEEDBACK,
                        x + 3,
                        SCENE_STATUS_Y + shift,
                        a - 6,
                        25,
                        true,
                    );
                    put(SCENE_IMPORT_BUTTON, x, SCENE_SAVE_Y + shift, 93, 35, active);
                    put(
                        SCENE_EXPORT_BUTTON,
                        x + 100,
                        SCENE_SAVE_Y + shift,
                        93,
                        35,
                        active && self.has_scene_ranges(),
                    );
                    put(
                        SCENE_REMOVE_MARKER,
                        x + a - 279,
                        SCENE_SAVE_Y + shift,
                        123,
                        35,
                        active && editing,
                    );
                    put(
                        SCENE_SAVE_MARKER,
                        x + a - 146,
                        SCENE_SAVE_Y + shift,
                        146,
                        35,
                        active && (!editing || dirty),
                    );
                }
                Drawer::Captions => {
                    let c = self.settings.captions;
                    for (id, y, value) in [
                        (CAPTION_SIZE, 113, c.size as isize),
                        (CAPTION_POSITION, 182, c.primary as isize),
                        (CAPTION_SECOND_POSITION, 251, c.secondary as isize),
                    ] {
                        put(id, x, y, a, 34, true);
                        let h = self.ctrl(id);
                        if SendMessageW(h, TBM_GETPOS, 0, 0) != value {
                            SendMessageW(h, TBM_SETPOS, 1, value);
                        }
                    }
                    let half = (a - 8) / 2;
                    self.name(
                        CAPTION_COLOR_CHOICE,
                        &format!("Color: {}…", c.color.label()),
                    );
                    put(CAPTION_COLOR_CHOICE, x, 327, half, 34, true);
                    put(
                        CAPTIONS_RESET,
                        x + half + 8,
                        327,
                        a - half - 8,
                        34,
                        c != core::Captions::default(),
                    );
                }
                Drawer::Framing => {
                    let enabled = self.loaded
                        && self.info.width > 0
                        && !self.info.cover
                        && self.compare.is_none();
                    let half = (a - 8) / 2;
                    put(FRAME_ORIGINAL, x, 107, a, 37, enabled);
                    for (id, xx, yy, ww) in [
                        (FRAME_CLASSIC, x, 162, half),
                        (FRAME_WIDE, x + half + 8, 162, a - half - 8),
                        (FRAME_SCOPE, x, 207, half),
                        (FRAME_SQUARE, x + half + 8, 207, a - half - 8),
                    ] {
                        put(id, xx, yy, ww, 36, enabled);
                    }
                }
                Drawer::Transcript => self.layout_cue_tool(&mut put),
                Drawer::Crop => self.layout_crop_tool(&mut put),
                Drawer::Advanced => {
                    let (row, second) = advanced_geometry(h);
                    for (i, &id) in ADVANCED_ROWS.iter().enumerate() {
                        let active = self.name_advanced(id);
                        let (top, at) = match i.checked_sub(ADVANCED_PLAYBACK) {
                            None => (ADVANCED_TOP, i),
                            Some(at) => (second, at),
                        };
                        put(
                            id,
                            x + CARD_PAD + 1,
                            top + CARD_HEAD + CARD_PAD + at as i32 * row,
                            a - 2 * CARD_PAD - 2,
                            row - 1,
                            active,
                        );
                    }
                }
                Drawer::None => {}
            }
            for id in (OPEN..=LAST_BUTTON)
                .chain(SEARCH..=LAST_TOOL_CONTROL)
                .filter(|&id| is_control(id))
            {
                if !seen[id] {
                    ShowWindow(self.ctrl(id), SW_HIDE);
                }
            }
            InvalidateRect(hwnd, null(), 0);
        }
    }

    fn paint_tool(&self, p: &Canvas) {
        let w = self.tool.width;
        let h = self.tool.height;
        let a = w - MARGIN * 2;
        let x = MARGIN;
        p.fill(0, 0, w + 2, h + 2, PANEL_BASE);
        p.fill(0, 0, w + 2, HEADER_H, HEADER);
        p.fill(x, HEADER_H - 1, a, 1, LINE);
        let eyebrow = if self.drawer == Drawer::ReviewExit && self.lab_drop.reviewing() {
            "Before changing clips"
        } else {
            self.drawer.eyebrow()
        };
        let tabs = matches!(
            self.drawer,
            Drawer::Picture | Drawer::Sound | Drawer::Captions
        );
        // The tab row replaces the eyebrow and title, level with Close.
        let plain = matches!(self.drawer, Drawer::Preferences | Drawer::Advanced);
        if !tabs && !plain {
            p.eyebrow([x, 8, a - 38, 23], eyebrow, ACCENT, LEFT);
        }
        p.label(
            [
                x,
                if plain { 17 } else { 28 },
                if tabs {
                    0
                } else if self.drawer == Drawer::ReviewExit {
                    a
                } else if self.tool_back_target().is_some() {
                    a - 184
                } else {
                    a - 94
                },
                31,
            ],
            self.drawer.title(),
            23,
            650,
            TEXT,
            LEFT,
        );
        let section = |y, label| p.label([x, y, a, 20], label, 13, 550, MUTED, LEFT);
        let text = |y, label| p.label([x, y, a, 21], label, 13, 400, MUTED, LEFT);
        // A heading and the box its rows sit in, with hairlines between them.
        let group = |head: i32, top: i32, label: &str, rows: i32, row: i32| {
            p.label([x + 2, head, a - 4, 18], label, 12, 650, ACCENT, LEFT);
            p.card(x, top, a, rows * row + 2 * CARD_PAD);
            for i in 1..rows {
                p.fill(
                    x + 48,
                    top + CARD_PAD + i * row - 1,
                    a - 62,
                    1,
                    menu_art::CARD_EDGE,
                );
            }
        };
        // The box behind the three links of Help and About.
        let links = |top: i32| {
            p.card(x, top, a, 3 * LINK_ROW + 2 * CARD_PAD);
            for i in 1..3 {
                let y = top + CARD_PAD + i * LINK_ROW - 1;
                p.fill(x + 48, y, a - 62, 1, menu_art::CARD_EDGE);
            }
        };
        for id in EDITS {
            if let Some((left, y, width)) = self.tool_field(id) {
                p.field(left, y, width, unsafe { GetFocus() == self.ctrl(id) });
            }
        }
        match self.drawer {
            Drawer::Queue => {
                let count = self.queue.files.len();
                let files = if count == 1 { "file" } else { "files" };
                p.eyebrow(
                    [w - x - 179, 30, 88, 25],
                    &format!("{count} {files}"),
                    ACCENT,
                    RIGHT,
                );
                p.card(x, 162, a, 51);
                p.fill(x + 1, 172, 3, 31, ACCENT);
                let next_label = if self.repeat && self.loaded && !self.info.still {
                    "Next file · repeat file is on"
                } else if !self.settings.auto_next || self.info.still {
                    "Next file · started by you"
                } else {
                    "Up next"
                };
                p.eyebrow([x + 12, 166, a - 130, 17], next_label, ACCENT, LEFT);

                let filter = if self.queue.query.trim().is_empty() {
                    "Filter by filename".into()
                } else {
                    format!("{} of {count} files match", self.queue.filtered.len())
                };
                section(216, &filter);
                p.fill(x, 276, a, (h - 349).max(39), ROW_BASE);
                if self.queue.filtered.is_empty() {
                    let empty = self.queue.files.is_empty();
                    p.label(
                        [x + 12, 290, a - 24, 28],
                        if empty {
                            "The queue is empty"
                        } else {
                            "No matching files"
                        },
                        16,
                        600,
                        TEXT,
                        LEFT,
                    );
                    p.label(
                        [x + 12, 321, a - 24, 23],
                        if empty {
                            "Add files to line up what plays next."
                        } else {
                            "Clear the filter to see all files."
                        },
                        13,
                        400,
                        MUTED,
                        LEFT,
                    );
                }
            }
            Drawer::Lab => {
                p.mono(
                    [x, HEADER_H + 4, a, 31],
                    &format!(
                        "{}   ·   ZOOM {:.0}%",
                        stamp(self.state.position, true),
                        100.0 * 2f64.powf(self.state.zoom)
                    ),
                    17,
                    ACCENT,
                    LEFT,
                );
                let col = (a - 8) / 2;
                let current = self
                    .queue
                    .playing()
                    .filter(|_| self.stream.is_none() && self.loaded && self.info.motion_video());
                for (left, letter, file, tint) in [
                    (x, "A", current, ACCENT),
                    (
                        x + col + 8,
                        "B",
                        self.compare.as_ref().map(|b| b.path.as_path()),
                        0xa6baff,
                    ),
                ] {
                    p.fill(left, 108, col, 35, ROW_ALT);
                    p.fill(left, 108, 2, 35, tint);
                    p.mono([left + 10, 108, 17, 35], letter, 13, tint, LEFT);
                    p.label(
                        [left + 30, 108, col - 39, 35],
                        &file.map(title).unwrap_or_else(|| {
                            if current.is_none() {
                                if letter == "A" {
                                    "First video".into()
                                } else {
                                    "Second video".into()
                                }
                            } else {
                                "Drop video here".into()
                            }
                        }),
                        13,
                        550,
                        if file.is_some() { TEXT } else { MUTED },
                        LEFT,
                    );
                }
                p.label(
                    [x, 146, a, 23],
                    self.lab_drop
                        .hint(current.is_some(), self.compare.is_some()),
                    13,
                    550,
                    if self.lab_drop.error.is_some() {
                        CORAL
                    } else {
                        ACCENT
                    },
                    LEFT,
                );
                section(176, "Jump to time   ·   mm:ss.sss");
                if let Some(draft) = self.journal.draft(self.queue.playing()) {
                    section(238, "Note started at");
                    p.mono(
                        [x + 108, 238, a - 108, 20],
                        &stamp(draft.at, true),
                        13,
                        ACCENT,
                        LEFT,
                    );
                } else {
                    section(238, "Note at this frame");
                }
                p.fill(x, 301, a, (h - 421).max(39), ROW_BASE);
                if self.journal.get(self.queue.playing()).is_empty() {
                    p.label(
                        [x + 11, 309, a - 22, 25],
                        "Your timestamped notes appear here.",
                        13,
                        400,
                        MUTED,
                        LEFT,
                    );
                }
            }
            Drawer::Doctor => {
                let rows = workspace::doctor(&self.info, &self.state, self.effective_hwdec());
                let count = rows.len().max(1) as i32;
                let step = ((h - 170) / count).clamp(16, 29);
                let shown = count.min((h - 160) / step);
                p.card(x, 80, a, shown * step + 4);
                for (i, (label, value)) in rows.iter().enumerate() {
                    let y = 82 + i as i32 * step;
                    if i as i32 >= shown {
                        break;
                    }
                    if i > 0 {
                        p.fill(x + 12, y - 1, a - 24, 1, menu_art::CARD_EDGE);
                    }
                    p.label([x + 12, y, 123, step], label, 13, 400, MUTED, LEFT);
                    p.label([x + 132, y, a - 144, step], value, 13, 600, TEXT, RIGHT);
                }
                text(
                    h - 85,
                    "Target signal is not a measurement of the physical screen.",
                );
            }
            Drawer::Preferences => {
                let prefs = prefs_geometry(h);
                let query = self.pref_query();
                if query.is_empty() {
                    for (i, label) in ["Player window", "Playback", "History and privacy"]
                        .into_iter()
                        .enumerate()
                    {
                        let (head, top) = (prefs.heads[i], prefs.cards[i]);
                        group(head, top, label, PREF_GROUPS[i], prefs.row);
                    }
                } else {
                    let (head, top) = (prefs.heads[0], prefs.cards[0]);
                    let hits = pref_hits(&query).len();
                    let shown = hits_shown(&prefs, hits);
                    if shown > 0 {
                        let label = if shown < hits {
                            format!("Matches: {shown} of {hits}. Type more to narrow them down.")
                        } else {
                            "Matches".into()
                        };
                        group(head, top, &label, shown as i32, prefs.row);
                    } else {
                        p.label(
                            [x + 2, top, a - 4, 24],
                            "No preference matches. Clear the search to see all.",
                            13,
                            450,
                            MUTED,
                            LEFT,
                        );
                    }
                }
                let col = (a - 10) / 2;
                for left in [x, x + col + 10] {
                    p.card(left, prefs.footer, col, prefs.footer_h);
                }
                if h >= 495 && self.toast.is_none() {
                    let message = if self.private {
                        "Private session: changes last until Fio closes."
                    } else {
                        "Preferences stay on this PC.  ·  Esc closes."
                    };
                    p.label([x + 2, h - 26, a - 4, 19], message, 12, 400, MUTED, LEFT);
                }
            }
            Drawer::Help => {
                links(HELP_LINKS_Y);
                text(82, "Open a file with Ctrl+O, or drop it onto the player.");
                if h >= HELP_LINKS_Y + 3 * 62 + 30 {
                    text(
                        HELP_LINKS_Y + 3 * 62 + 4,
                        "Press F1 anywhere for the shortcut list.",
                    );
                }
            }
            Drawer::About => {
                let version = env!("FIO_BUILD_VERSION");
                let track = crate::update::Channel::installed().label();
                links(ABOUT_LINKS_Y);
                p.card(x, 84, a, 104);
                p.logo(x + 18, 108, 56, menu_art::CARD);
                p.label(
                    [x + 92, 104, a - 104, 38],
                    "Fio Player",
                    25,
                    650,
                    TEXT,
                    LEFT,
                );
                p.label(
                    [x + 92, 142, a - 104, 22],
                    &format!("Version {version} · {track} · Windows x64"),
                    13,
                    450,
                    MUTED,
                    LEFT,
                );
                text(197, "GPL-3.0-or-later · Playback powered by libmpv.");
            }
            Drawer::Licenses => {
                let show = format!("Packaged file: {}", self.legal_tab.file());
                p.mono([x, h - 36, a, 21], &show, 11, MUTED, LEFT);
                if a >= 415 {
                    p.mono(
                        [x + 200, h - 36, a - 200, 21],
                        "Select text with your mouse or Ctrl+A.",
                        11,
                        MUTED,
                        RIGHT,
                    );
                }
            }
            Drawer::ReviewExit => {
                let (notes, drafts) = self.review_counts();
                p.card(x, 86, a, 38);
                p.label(
                    [x + 12, 86, a - 24, 38],
                    &format!(
                        "{notes} unsaved {} · {drafts} {}",
                        if notes == 1 { "note" } else { "notes" },
                        if drafts == 1 { "draft" } else { "drafts" }
                    ),
                    15,
                    600,
                    TEXT,
                    LEFT,
                );
                text(
                    135,
                    "Save all writes your review and drafts to Fio Exports.",
                );
                if let Some(error) = self.review_exit_error {
                    p.label([x, 161, a, 28], error, 12, 600, CORAL, LEFT);
                } else {
                    text(
                        161,
                        if self.lab_drop.reviewing() {
                            "Continue keeps notes. Keep editing cancels the drop."
                        } else {
                            "Keep editing leaves the player and every note open."
                        },
                    );
                }
            }
            Drawer::Network => {
                section(84, "Media URL");
                p.card(x, 208, a, 78);
                for (y, line) in [
                    (213, "Direct HTTP and HTTPS media only. Prefer HTTPS."),
                    (237, "Addresses aren’t stored in your playback history."),
                    (261, "HLS, DASH and web pages aren’t supported."),
                ] {
                    p.label([x + 12, y, a - 24, 21], line, 13, 400, MUTED, LEFT);
                }
            }
            Drawer::Updates => {
                use crate::update::Channel;
                let info = format!(
                    "Installed: {} · {}",
                    env!("FIO_BUILD_VERSION"),
                    Channel::installed().label()
                );
                p.label([x, 85, a, 22], &info, 13, 500, MUTED, LEFT);
                section(114, "Release channel");
                text(
                    185,
                    if self.private {
                        "This choice is for this private session only."
                    } else if self.settings.update_channel == Channel::Nightly {
                        "Preview builds can be unstable."
                    } else {
                        "Recommended for everyday use."
                    },
                );
                let line = if !self.update_message.is_empty() {
                    &self.update_message
                } else if self.private {
                    "Fio won't check for updates in a private session."
                } else if crate::update::configured() {
                    "Fio checks only when asked and never installs automatically."
                } else {
                    "Checks GitHub only when you ask. Download and install are separate choices."
                };
                let max = if self.update_offer.is_some()
                    || self.update_page.is_some()
                    || self.update_ready.is_some()
                    || self.update_progress.is_some()
                {
                    (h - 330) / 19
                } else {
                    (h - 281) / 19
                };
                let mut lines = vec![String::new()];
                let limit = (a / 7).max(30) as usize;
                for word in line.split_whitespace() {
                    let last = lines.last_mut().expect("one status row");
                    if !last.is_empty() && last.chars().count() + word.chars().count() + 1 > limit {
                        if lines.len() >= max.max(1) as usize {
                            break;
                        }
                        lines.push(word.to_string());
                    } else {
                        if !last.is_empty() {
                            last.push(' ');
                        }
                        last.push_str(word);
                    }
                }
                for (i, l) in lines.iter().enumerate() {
                    text(272 + 20 * i as i32, l);
                }
            }
            Drawer::Picture => {
                let recipe = self.picture_effect();
                section(86, "Viewing look");
                text(
                    154,
                    if recipe.cinema {
                        "Soft contrast, cooler shadows, warmer highlights."
                    } else {
                        "No color look applied."
                    },
                );
                section(187, "Video brightness");
                p.mono(
                    [x, 187, a, 23],
                    &format!("{:+}", recipe.brightness),
                    13,
                    ACCENT,
                    RIGHT,
                );
                p.mono([x, 249, a, 18], "−30", 11, MUTED, LEFT);
                p.mono([x, 249, a, 18], "0", 11, MUTED, CENTER);
                p.mono([x, 249, a, 18], "+30", 11, MUTED, RIGHT);
                if let Some(reason) = self.picture_problem.or(self.picture_available().err()) {
                    let mut split = reason.rsplit_once(". ");
                    if reason.chars().count() < 56 {
                        split = None;
                    }
                    if let Some((first, second)) = split {
                        text(278, first);
                        text(298, second);
                    } else {
                        text(284, reason);
                    }
                } else {
                    text(284, "A viewing adjustment only. Your files stay unchanged.");
                }
            }
            Drawer::Sound => {
                section(84, "Playback volume");
                let shown = format!(
                    "{:.0}%{}",
                    self.state.volume,
                    if self.state.muted { " · muted" } else { "" }
                );
                p.mono(
                    [x, 80, a, 29],
                    &shown,
                    16,
                    if self.state.muted {
                        MUTED
                    } else if self.state.volume > 100. {
                        CORAL
                    } else {
                        ACCENT
                    },
                    RIGHT,
                );
                p.mono([x, 150, a, 19], "0%", 11, MUTED, LEFT);
                p.mono([x + a * 2 / 3 - 21, 150, 40, 19], "100%", 11, TEXT, CENTER);
                p.mono([x, 150, a, 19], "150%", 11, CORAL, RIGHT);
                text(213, "Fio only. Over 100% can be loud or clip.");
                p.label(
                    [x + 2, 299, a - 4, 18],
                    "Audio signal",
                    12,
                    650,
                    ACCENT,
                    LEFT,
                );
                p.card(x, 320, a, 50);
                p.card(x, 245, a, 44);
                p.card(x, h - 61 - 44, a, 35);
                let source = crate::audio_output::Format::describe(
                    &self.info.audio_layout,
                    self.info.audio_channels,
                    self.info.audio_hz,
                );
                let output = self.info.output_audio.summary(&self.info.audio_out);
                p.label(
                    [x + 12, 324, a - 24, 21],
                    &format!("Source: {source}"),
                    13,
                    400,
                    MUTED,
                    LEFT,
                );
                p.label(
                    [x + 12, 345, a - 24, 21],
                    &format!("Output: {output}"),
                    13,
                    400,
                    MUTED,
                    LEFT,
                );
            }
            Drawer::Scopes => {
                self.paint_scopes(p, x, a, h - pq_ui::FOOTER);
                self.paint_hdr_source(p, x, h - pq_ui::FOOTER, a);
            }
            Drawer::Decode => self.paint_decode_tool(p, x, a),
            Drawer::Transcript => self.paint_cue_tool(p, x, a),
            Drawer::Crop => self.paint_crop_tool(p, x, a),
            Drawer::Advanced => {
                let (row, second) = advanced_geometry(h);
                let rest = ADVANCED_ROWS.len() - ADVANCED_PLAYBACK;
                for (head, label, rows) in [
                    (ADVANCED_TOP, "Playback", ADVANCED_PLAYBACK),
                    (second, "Languages, sound and updates", rest),
                ] {
                    group(head, head + CARD_HEAD, label, rows as i32, row);
                }
            }
            Drawer::Scenes => {
                let shift = scene_shift(h);
                let half = (a - 14) / 2;
                let count = self.scene_rows().len();
                let count_label = if count == 1 { "marker" } else { "markers" };
                p.eyebrow(
                    [x, 82, a - 130, 28],
                    &format!("{count} {count_label}"),
                    ACCENT,
                    LEFT,
                );
                p.fill(x, 117, a, scene_list_height(h) + 2, LINE);
                p.fill(x + 1, 118, a - 2, scene_list_height(h), ROW_BASE);
                let short = scene_list_height(h) < 74;
                if count == 0 {
                    p.label(
                        [x + 12, if short { 124 } else { 130 }, a - 24, 26],
                        "No scene markers yet",
                        15,
                        620,
                        TEXT,
                        LEFT,
                    );
                }
                if count == 0 && !short {
                    p.label(
                        [x + 12, 158, a - 24, 24],
                        "Name a scene and mark where it starts and ends.",
                        13,
                        450,
                        MUTED,
                        LEFT,
                    );
                }
                p.eyebrow(
                    [x, 235 + shift, a, 24],
                    if self.scene_editing() {
                        "Edit marker"
                    } else {
                        "New marker"
                    },
                    ACCENT,
                    LEFT,
                );
                section(262 + shift, "Name");
                p.label(
                    [x + a - 144, 262 + shift, 144, 20],
                    "Type",
                    13,
                    550,
                    MUTED,
                    LEFT,
                );
                section(326 + shift, "Start");
                p.label(
                    [x + half + 14, 326 + shift, half, 20],
                    "End",
                    13,
                    550,
                    MUTED,
                    LEFT,
                );
                match self.scene_kind() {
                    crate::viewing::Kind::Action => {
                        section(397 + shift, "Jump to");
                        p.label(
                            [x + 340, 398 + shift, a - 340, 21],
                            "On click only",
                            13,
                            600,
                            ACCENT,
                            LEFT,
                        );
                    }
                    crate::viewing::Kind::Warning => text(
                        397 + shift,
                        "Use the Scene markers menu to enable warnings.",
                    ),
                    crate::viewing::Kind::Intro => {
                        text(397 + shift, "Offers a Skip intro button during this range.")
                    }
                }
                p.fill(x, 501 + shift, a, 1, LINE);
            }
            Drawer::Captions => {
                let c = self.settings.captions;
                for (y, label, value) in [
                    (84, "Text size", c.size),
                    (153, "Primary position", c.primary as u16),
                    (222, "Second subtitle position", c.secondary as u16),
                ] {
                    section(y, label);
                    p.mono(
                        [x + a - 100, y - 1, 100, 23],
                        &format!("{value}%"),
                        13,
                        ACCENT,
                        RIGHT,
                    );
                }
                section(297, "Text color");
                p.fill(x + a - 13, 301, 12, 12, c.color.rgb());
                text(371, "Position: 0% at the top, 100% at the bottom.");
                text(
                    393,
                    "Unstyled text only. Authored and image styles stay intact.",
                );
            }
            Drawer::Framing => {
                section(82, "Fit the picture inside an aspect frame");
                text(264, "A matte never stretches or crops the picture.");
                text(
                    286,
                    if self.compare.is_some() {
                        "Comparison keeps Original framing on both sides."
                    } else if !self.loaded || self.info.width <= 0 || self.info.cover {
                        "Open a video or still image to choose its frame."
                    } else {
                        "For true aspect correction, right-click video → Aspect ratio."
                    },
                );
            }
            Drawer::Shortcuts => {
                p.fill(x, 87, a, h - 123, ROW_BASE);
                p.label(
                    [x, h - 31, a, 23],
                    "↑ ↓ or Page Up / Down to browse   ·   Esc to close",
                    12,
                    400,
                    MUTED,
                    LEFT,
                );
            }
            Drawer::None => {}
        }
        if self.drawer != Drawer::Shortcuts {
            let msg = self.toast.as_deref().unwrap_or(match self.drawer {
                Drawer::Scenes if self.private => {
                    "Private: edits last for this clip. Export explicitly to keep them."
                }
                Drawer::Scenes => "Save for this video. Import/export uses Fio scene marker JSON.",
                Drawer::Decode => {
                    "Decode choices apply to this session. The active decoder is shown above."
                }
                Drawer::Queue => "Enter plays the selection or first match   ·   Esc closes",
                Drawer::Transcript => "↓ Results   ·   Enter Jump   ·   Ctrl+C Copy selected line",
                Drawer::Lab if self.compare.is_some() => {
                    "A is the audio source   ·   Space toggles both clips"
                }
                Drawer::Lab => "Notes stay in this session until exported.",
                Drawer::Doctor => "Esc closes this panel",
                Drawer::Preferences
                | Drawer::Network
                | Drawer::Help
                | Drawer::About
                | Drawer::Licenses
                | Drawer::ReviewExit
                | Drawer::Updates
                | Drawer::Picture
                | Drawer::Sound
                | Drawer::Framing
                | Drawer::Captions
                | Drawer::Scopes
                | Drawer::Crop
                | Drawer::Advanced
                | Drawer::None => "",
                Drawer::Shortcuts => unreachable!(),
            });
            if !msg.is_empty() && self.drawer != Drawer::Scopes {
                p.label([x, h - 23, a, 19], msg, 12, 400, MUTED, LEFT);
            }
        }
    }

    unsafe fn tool_row(&self, item: &DRAWITEMSTRUCT) {
        let i = item.itemID as usize;
        let id = item.CtlID as usize;
        let pick = item.itemState & ODS_SELECTED != 0;
        let scale = self.tool.dpi.max(96);
        let y = dp(item.rcItem.top, scale);
        let h = dp(item.rcItem.bottom - item.rcItem.top, scale);
        let w = dp(item.rcItem.right, scale);
        buffered(item.hDC, scale, item.rcItem, |p| {
            p.fill(
                0,
                y - 1,
                w + 2,
                h + 3,
                if pick {
                    0x25403f
                } else if i.is_multiple_of(2) {
                    ROW_BASE
                } else {
                    ROW_ALT
                },
            );
            if id == LIST {
                if let Some(&idx) = self.queue.filtered.get(i) {
                    let active = self.queue.current == Some(idx);
                    let failed = active && self.fail.is_some();
                    if failed {
                        p.label([17, y, 22, h], "!", 17, 700, CORAL, CENTER);
                    } else if active {
                        p.glyph([8, y, 33, h], "\u{e768}", 14, ACCENT);
                    } else {
                        p.mono([2, y, 35, h], &(idx + 1).to_string(), 12, MUTED, RIGHT);
                    }
                    let title_width = if failed { w - 137 } else { w - 59 };
                    p.label(
                        [48, y, title_width, h],
                        &title(&self.queue.files[idx]),
                        14,
                        if active { 600 } else { 400 },
                        if failed {
                            CORAL
                        } else if active {
                            ACCENT
                        } else {
                            TEXT
                        },
                        LEFT,
                    );
                    if failed {
                        p.eyebrow([w - 91, y, 80, h], "Unavailable", CORAL, RIGHT);
                    }
                }
            } else if id == SCENE_ROWS {
                if let Some(marker) = self.scene_rows().get(i) {
                    p.mono([10, y, 94, h], &stamp(marker.start, true), 11, ACCENT, LEFT);
                    p.label([108, y, w - 234, h], &marker.label, 14, 550, TEXT, LEFT);
                    p.label(
                        [w - 118, y, 105, h],
                        marker.kind.label(),
                        12,
                        550,
                        if marker.kind == crate::viewing::Kind::Action {
                            ACCENT
                        } else {
                            MUTED
                        },
                        RIGHT,
                    );
                }
            } else if id == CUE_ROWS {
                if let Some((cue, active)) = self.cue_row(i) {
                    if active {
                        p.fill(0, y, 3, h, ACCENT);
                    }
                    p.mono([10, y, 94, h], &self.cue_stamp(cue.start), 12, ACCENT, LEFT);
                    p.label(
                        [106, y, w - 116, h],
                        &cue.text,
                        14,
                        if active { 650 } else { 400 },
                        TEXT,
                        LEFT,
                    );
                }
            } else if id == NOTES {
                if let Some(n) = self.journal.get(self.queue.playing()).get(i) {
                    p.mono([8, y, 94, h], &stamp(n.at, true), 12, ACCENT, LEFT);
                    p.label([106, y, w - 118, h], &n.text, 14, 400, TEXT, LEFT);
                }
            } else if let Some(&(keys, label)) = SHORTCUTS.get(i) {
                if keys.is_empty() {
                    p.fill(0, y, w + 2, h, HEADER);
                    p.eyebrow([12, y, w - 26, h], label, ACCENT, LEFT);
                } else {
                    let size = w.min(182);
                    p.label([12, y, w - size - 26, h], label, 14, 500, TEXT, LEFT);
                    p.fill(w - size - 10, y + 6, size, h - 12, 0x222e3c);
                    p.mono([w - size - 7, y, size - 6, h], keys, 12, ACCENT, CENTER);
                }
            }
            if item.itemState & ODS_FOCUS != 0 {
                p.fill(0, y, 2, h, ACCENT);
            }
        });
    }
}

// The real command implementations live in platform::key and actions::menu.
// Group headings are rows so the same high-contrast list scrolls by keyboard.
const SHORTCUTS: &[(&str, &str)] = &[
    ("", "Media and windows"),
    ("Ctrl+O", "Open media"),
    ("Ctrl+Shift+O", "Open a folder"),
    ("Ctrl+L", "Add files to the queue"),
    ("Ctrl+U", "Open a network stream"),
    ("Q  /  L  /  I", "Queue / Frame Lab / Playback Doctor"),
    ("Ctrl+,", "Preferences"),
    ("P", "Picture and viewing look"),
    ("V", "Sound and volume"),
    ("X", "Matte framing (no stretching)"),
    ("C", "Crop black bars (review first)"),
    ("Z", "Sleep timer"),
    ("Ctrl+B", "Bookmark the current local video time"),
    ("Ctrl+K", "Open bookmarks for the current video"),
    ("Alt+M", "More commands"),
    ("Shift+F10", "Context menu"),
    ("F6", "Switch between the player and an open panel"),
    ("Alt+←  /  Backspace", "Back to the previous panel page"),
    ("F1  /  ?", "Keyboard shortcuts"),
    ("Ctrl+Q", "Close Fio"),
    ("", "Playback"),
    ("Space", "Play or pause (both in a comparison)"),
    ("F  /  F11  /  Alt+Enter", "Toggle fullscreen"),
    ("←  /  →", "Seek 5 seconds (or 10, see Advanced)"),
    ("Shift+←  /  →", "Seek 30 seconds"),
    ("Ctrl+←  /  →", "Previous or next subtitle line"),
    ("Home", "Restart from the beginning"),
    ("↑  /  ↓  /  M", "Volume up / down / mute"),
    ("Page Up  /  Down", "Previous or next file"),
    ("Shift+Page Up  /  Down", "Previous or next chapter"),
    ("1  …  9", "Jump to 10% … 90%"),
    ("[  /  ]", "Decrease or increase speed"),
    ("Ctrl+[  /  ]", "Subtitles 100 ms earlier or later"),
    ("R", "Repeat this file"),
    ("Ctrl+I", "Video scopes and HDR inspector"),
    ("A  /  S  /  Ctrl+J", "Audio / subtitles / chapters"),
    ("Ctrl+F", "Search subtitle files and embedded text"),
    ("", "Timeline and Frame Lab"),
    ("Alt+T", "Timeline commands"),
    ("Scroll  /  Shift+Scroll", "Zoom or pan the timeline"),
    ("Ctrl+0", "Reset timeline zoom"),
    (",  /  .", "Previous or next frame"),
    ("Hold D", "Play at 2× while held"),
    ("G  /  N", "Go to a time / add a timed note"),
    ("B", "Compare with another video"),
    ("−  /  =", "Shift comparison B by 10 ms"),
    ("Shift+−  /  Shift+=", "Shift comparison B by one frame"),
    ("W  /  Shift+←  /  →", "Toggle or move the wipe"),
    ("H", "Temporarily hide or restore subtitles"),
    ("Ctrl+Scroll  /  0", "Zoom the picture / reset"),
    ("Ctrl+S", "Save a PNG snapshot"),
    ("Ctrl+C", "Copy the frame to the clipboard"),
    ("Ctrl+V", "Open a copied file, path or web address"),
    ("", "Accessibility"),
    ("Tab  /  Shift+Tab", "Next or previous control"),
    ("Enter", "Activate a control or current row"),
    ("Esc", "Close a panel or leave fullscreen"),
];

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let dc = w as HDC;
            SetDCBrushColor(dc, rgb(PANEL_BASE));
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            return 1;
        }
        WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORSTATIC => {
            let dc = w as HDC;
            let color = rgb(match msg {
                WM_CTLCOLOREDIT => RAISED,
                WM_CTLCOLORLISTBOX => ROW_BASE,
                WM_CTLCOLORSTATIC if GetDlgCtrlID(l as HWND) as usize == QUEUE_UP_NEXT_TEXT => {
                    menu_art::CARD
                }
                _ => PANEL_BASE,
            });
            let ink = if msg == WM_CTLCOLORSTATIC
                && GetDlgCtrlID(l as HWND) as usize == SCENE_EDIT_FEEDBACK
            {
                if inspect(|a| a.scene_status().1).unwrap_or(false) {
                    CORAL
                } else {
                    MUTED
                }
            } else {
                TEXT
            };
            SetTextColor(dc, rgb(ink));
            SetBkColor(dc, color);
            SetDCBrushColor(dc, color);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DRAWITEM if l != 0 => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            if item.CtlType == ODT_BUTTON {
                draw_button(item);
            } else {
                inspect(|a| a.tool_row(item));
            }
            return 1;
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if inspect(|a| buffered(dc, a.tool.dpi.max(96), ps.rcPaint, |p| a.paint_tool(p)))
                .is_none()
            {
                SetDCBrushColor(dc, rgb(PANEL_BASE));
                FillRect(dc, &ps.rcPaint, GetStockObject(DC_BRUSH));
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            inspect(|a| {
                a.paint_tool(&Canvas {
                    dc: w as _,
                    dpi: a.tool.dpi.max(96),
                })
            });
            return 0;
        }
        WM_GETMINMAXINFO if l != 0 => {
            let m = &mut *(l as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let selected = inspect(|a| a.drawer).unwrap_or(Drawer::None);
            let client_min = selected.min_size();
            let r = rect(dpi, 0, 0, client_min.0, client_min.1);
            let size = (r.right - r.left, r.bottom - r.top);
            let work = screen_work(hwnd, None);
            m.ptMinTrackSize = POINT {
                x: work.map_or(size.0, |r| size.0.min(r.right - r.left)),
                y: work.map_or(size.1, |r| size.1.min(r.bottom - r.top)),
            };
            return 0;
        }
        WM_DPICHANGED if l != 0 => {
            let suggested = *(l as *const RECT);
            let frame = screen_work(hwnd, Some(&suggested))
                .map_or(suggested, |work| fit_suggested(suggested, work));
            place(hwnd, frame);
            PostMessageW(hwnd, RELAYOUT, 0, 0);
            mutate(App::follow_player);
            return 0;
        }
        WM_SIZE => {
            PostMessageW(hwnd, RELAYOUT, 0, 0);
            return 0;
        }
        RELAYOUT => {
            mutate(App::layout_tool);
            return 0;
        }
        WM_NCCALCSIZE if w != 0 => {
            // The client covers the whole window; `hit` keeps the edges
            // resizable and the header draggable.
            return 0;
        }
        WM_NCACTIVATE => {
            // Nothing non-client to repaint; -1 stops Windows 10 flashing
            // a frame on activation.
            return DefWindowProcW(hwnd, msg, w, -1);
        }
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            return hit(pt.x, pt.y, r.right, r.bottom, dpi) as isize;
        }
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize => {
            mutate(App::redock_tool);
            return 0;
        }
        WM_EXITSIZEMOVE => {
            mutate(|a| {
                // Dragged or resized by hand: it stays where it was put, for
                // this page, until the header is double-clicked.
                let mut now = RECT::default();
                GetWindowRect(a.tool.hwnd, &mut now);
                let dpi = GetDpiForWindow(a.hwnd).max(96) as i32;
                let (width, height) = a.drawer.size();
                let home = a.dock_frame(dpi, width, height);
                if !home.is_some_and(|h| {
                    (h.left, h.top, h.right, h.bottom) == (now.left, now.top, now.right, now.bottom)
                }) {
                    a.tool.docked = false;
                }
                a.fit_tool(true);
                a.remember_tool_position();
            });
        }
        WM_DISPLAYCHANGE => {
            mutate(|a| a.fit_tool(true));
        }
        // The mouse's Back button (APPCOMMAND_BROWSER_BACKWARD).
        WM_APPCOMMAND if ((l >> 16) as u16 & 0x0fff) == 1 => {
            if mutate(|a| {
                let back = a.tool_back_target().is_some();
                if back {
                    a.tool_back();
                }
                back
            })
            .unwrap_or(false)
            {
                return 1;
            }
        }
        WM_LBUTTONDOWN => {
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let (x, y) = (dp(l as i16 as i32, dpi), dp((l >> 16) as i16 as i32, dpi));
            if let Some(h) = inspect(|a| {
                EDITS.iter().find_map(|&id| {
                    a.tool_field(id)
                        .filter(|&(left, top, width)| {
                            x >= left && x < left + width && y >= top && y < top + 32
                        })
                        .map(|_| a.ctrl(id))
                })
            })
            .flatten()
            {
                SetFocus(h);
                return 0;
            }
        }
        WM_HSCROLL
            if l != 0
                && matches!(
                    GetDlgCtrlID(l as HWND) as usize,
                    CAPTION_SIZE | CAPTION_POSITION | CAPTION_SECOND_POSITION
                ) =>
        {
            if w as u16 != TB_ENDTRACK as u16 {
                mutate(|a| {
                    if a.drawer == Drawer::Captions {
                        a.adjust_caption(
                            GetDlgCtrlID(l as HWND) as usize,
                            SendMessageW(l as HWND, TBM_GETPOS, 0, 0) as u16,
                        );
                    }
                });
            }
            return 0;
        }
        WM_HSCROLL if l != 0 && GetDlgCtrlID(l as HWND) == VOLUME_SLIDER as i32 => {
            if w as u16 != TB_ENDTRACK as u16 {
                mutate(|a| {
                    if a.drawer == Drawer::Sound {
                        a.volume_to(SendMessageW(l as HWND, TBM_GETPOS, 0, 0) as f64);
                    }
                });
            }
            return 0;
        }
        WM_HSCROLL if l != 0 && GetDlgCtrlID(l as HWND) == BRIGHTNESS as i32 => {
            if w as u16 != TB_ENDTRACK as u16 {
                mutate(|a| {
                    if a.drawer == Drawer::Picture && a.picture_available().is_ok() {
                        let magnitude = SendMessageW(l as HWND, TBM_GETPOS, 0, 0) as i32;
                        a.set_picture(crate::picture::Recipe {
                            brightness: magnitude,
                            ..a.picture
                        });
                    }
                });
            }
            return 0;
        }
        WM_DROPFILES => {
            lab_drop::handle(w as HDROP, true, false);
            return 0;
        }
        WM_COMMAND => {
            let id = w & 0xffff;
            let note = (w >> 16) as u32;
            if id == SCENE_ROWS {
                if note == LBN_SELCHANGE {
                    mutate(|a| a.scene_select(usize::try_from(a.selected(SCENE_ROWS)).ok()));
                }
                return 0;
            }
            if id == PREF_SEARCH && note == EN_CHANGE {
                mutate(App::layout_tool);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            if matches!(id, SCENE_LABEL | SCENE_FROM | SCENE_UNTIL | SCENE_TARGET)
                && note == EN_CHANGE
            {
                mutate(|a| a.scene_changed());
                return 0;
            }
            if note == BN_CLICKED
                && l != 0
                && matches!(
                    id,
                    SCENE_NEW | SCENE_IMPORT_BUTTON | SCENE_REVERT_DRAFT..=SCENE_PREVIEW_TARGET
                )
                && mutate(|a| a.scene_local_action(id)).unwrap_or(false)
            {
                return 0;
            }
            if id == SHORTCUT_LIST || id == LEGAL_TEXT {
                return 0;
            }
            if EDITS.contains(&id) && matches!(note, EN_SETFOCUS | EN_KILLFOCUS) {
                InvalidateRect(hwnd, null(), 0);
            }
            // Run actions through the player's one command router; no UI
            // references are stored in HWND data or held across COM dialogs.
            let owner = GetWindow(hwnd, GW_OWNER);
            if !owner.is_null() {
                SendMessageW(owner, msg, w, l);
            }
            return 0;
        }
        WM_CLOSE => {
            mutate(|a| a.close_tool(true));
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, w, l)
}

/// A button's title without the state painted after it.
fn button_title(id: usize) -> &'static str {
    BUTTONS
        .iter()
        .find(|(b, _)| *b == id)
        .and_then(|(_, l)| l.split("    ").next())
        .unwrap_or_default()
}

/// Rows a Preferences search shows, those on the Advanced page last.
fn pref_hits(query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    mini::PREF_ROWS
        .iter()
        .copied()
        .chain(ADVANCED_ROWS.iter().map(|&id| (id, button_title(id))))
        .filter(|(id, label)| pref_matches(*id, label, query))
        .map(|(id, _)| id)
        .collect()
}

/// Words people may search Preferences with, beyond each row's title.
fn pref_matches(id: usize, label: &str, query: &str) -> bool {
    let extra = match id {
        PREF_COMPACT => "mini player music audio small",
        PREF_DARK => "theme dark menus light colours colors",
        PREF_NEXT => "queue auto advance continue playlist",
        PREF_HW => "gpu hardware decoding performance speed battery",
        PREF_AUTO_INTRO => "intro skip opening episodes",
        PREF_HISTORY => "history recent privacy",
        PREF_RESUME => "resume continue position history",
        PREF_CLEAR => "history privacy delete erase forget",
        PREF_SKIP_INTROS => "opening episodes automatic",
        PREF_SKIP_CREDITS => "ending outro next episode",
        PREF_PREVIEWS => "thumbnail hover seek bar",
        PREF_PAUSE_MIN => "minimize background",
        PREF_SEEK_STEP => "arrows 10 seconds skip step",
        PREF_ALANG => "track dub preferred",
        PREF_SLANG => "captions track preferred",
        SOUND_OUTPUT => "audio device speakers headphones hdmi",
        ABOUT_UPDATES => "version nightly stable channel",
        _ => "",
    };
    let hay = format!("{label} {extra}").to_lowercase();
    query
        .split_whitespace()
        .all(|word| hay.contains(&word.to_lowercase()))
}

/// Edges resize, the header drags, everything else is client.
fn hit(x: i32, y: i32, w: i32, h: i32, dpi: i32) -> u32 {
    let edge = px(6, dpi);
    let (left, right, top, bottom) = (x < edge, x >= w - edge, y < edge, y >= h - edge);
    match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (.., true) => HTBOTTOM,
        _ if y < px(HEADER_H, dpi) => HTCAPTION,
        _ => HTCLIENT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_search_matches_titles_and_plain_words() {
        assert!(pref_matches(PREF_HW, "Hardware decoding", "gpu"));
        assert!(pref_matches(PREF_HW, "Hardware decoding", "Hardware DEC"));
        assert!(pref_matches(
            PREF_RESUME,
            "Resume from saved time",
            "saved time"
        ));
        assert!(!pref_matches(PREF_DARK, "Dark menus", "gpu"));
        // Settings on the Advanced page are found too.
        assert_eq!(pref_hits("sound output"), [SOUND_OUTPUT]);
        assert_eq!(pref_hits("clear recent"), [PREF_CLEAR]);
        assert_eq!(pref_hits("language"), [PREF_ALANG, PREF_SLANG]);
        assert_eq!(pref_hits("intros"), [PREF_AUTO_INTRO, PREF_SKIP_INTROS]);
        assert!(pref_hits("").is_empty());
        assert!(!pref_matches(
            PREF_NEXT,
            "Play next automatically",
            "next gpu"
        ));
    }

    #[test]
    fn header_drags_and_edges_resize() {
        assert_eq!(hit(200, 30, 500, 600, 96), HTCAPTION);
        assert_eq!(hit(200, 300, 500, 600, 96), HTCLIENT);
        assert_eq!(hit(2, 300, 500, 600, 96), HTLEFT);
        assert_eq!(hit(498, 598, 500, 600, 96), HTBOTTOMRIGHT);
        assert_eq!(hit(2, 2, 500, 600, 96), HTTOPLEFT);
        assert_eq!(hit(200, 2, 500, 600, 96), HTTOP);
    }

    #[test]
    fn preferences_fit_every_row_and_the_status_line() {
        for h in 399..=720 {
            let p = prefs_geometry(h);
            let end = |i: usize| p.cards[i] + PREF_GROUPS[i] * p.row + 2 * CARD_PAD;
            assert!(end(0) < p.heads[1] && end(1) < p.heads[2]);
            assert!(end(2) < p.footer, "history reaches the links at {h}");
            assert!(p.footer + p.footer_h <= h - if h >= 495 { 26 } else { 8 });
            let most = hits_shown(&p, 99) as i32;
            assert!(p.cards[0] + most * p.row + 2 * CARD_PAD < p.footer);
        }
        for h in 464..=720 {
            let (row, second) = advanced_geometry(h);
            let rest = (ADVANCED_ROWS.len() - ADVANCED_PLAYBACK) as i32;
            let end = second + CARD_HEAD + rest * row + 2 * CARD_PAD;
            assert!(end <= h - 2, "Advanced ends at {end} of {h}");
        }
        assert_eq!(advanced_geometry(Drawer::Advanced.min_size().1).0, 44);
        // At the usual size every row has room for its explanation.
        assert!(prefs_geometry(660).row > 36);
    }

    #[test]
    fn tabs_never_reach_close() {
        for page in [Drawer::Picture, Drawer::Sound, Drawer::Captions] {
            let tabs_end = MARGIN + 2 * 100 + 96;
            assert!(tabs_end < page.min_size().0 - MARGIN - 82);
        }
    }

    #[test]
    fn scene_editor_shrinks_marker_list_before_overlapping_footer() {
        assert_eq!(scene_list_height(583), 112);
        assert_eq!(scene_list_height(552), 86);
        // Short screens: the buttons stay on the panel.
        for height in [464, 492] {
            assert!(SCENE_SAVE_Y + scene_shift(height) + 35 <= height);
        }
        for height in [548, 552, 583, 720] {
            let shift = scene_shift(height);
            assert!(118 + scene_list_height(height) < 235 + shift);
            assert!(SCENE_STATUS_Y + shift + 25 < SCENE_SAVE_Y + shift);
            assert!(SCENE_SAVE_Y + shift + 35 < height - 30);
        }
    }

    #[test]
    fn floating_placement_keeps_all_corners_visible_on_left_monitor() {
        let work = RECT {
            left: -900,
            top: 4,
            right: 0,
            bottom: 690,
        };
        let r = fit(-1500, 687, 450, 520, work);
        assert_eq!((r.left, r.top, r.right, r.bottom), (-900, 170, -450, 690));
        let oversized = fit(-120, 0, 1024, 770, work);
        assert_eq!(
            (
                oversized.left,
                oversized.top,
                oversized.right,
                oversized.bottom
            ),
            (-900, 4, 0, 690)
        );
    }
}

#[cfg(test)]
#[test]
fn rejoin_live_belongs_to_the_player_not_the_utility_panel() {
    assert!(!is_control(REJOIN_LIVE));
    assert!(is_control(QUEUE_PLAY_SELECTED));
    assert!(!is_control(SLEEP_BADGE));
    assert!(is_control(CUE_COPY));
}
