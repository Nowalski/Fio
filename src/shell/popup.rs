//! Use Windows' real menus/keyboard loop, but own the background and item paint.
//! Menu labels remain Win32 strings so accessibility and keyboard lookup work.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};

pub(super) type Item = (usize, String, bool, bool);
struct MenuTree(Vec<(Item, MenuTree)>);
impl MenuTree {
    fn build(app: &App, entries: Vec<Item>, depth: usize) -> Self {
        Self(
            entries
                .into_iter()
                .map(|item| {
                    let child = if depth < 4 && is_branch(item.0) && item.2 {
                        Self::build(app, app.menu(item.0), depth + 1)
                    } else {
                        Self(Vec::new())
                    };
                    (item, child)
                })
                .collect(),
        )
    }
    fn width(&self, dpi: i32) -> u32 {
        let ideal = self
            .0
            .iter()
            .map(|(item, child)| {
                let (label, shortcut) = menu_label(&item.1, is_branch(item.0));
                let key = text_width(shortcut, KEY_SIZE, 500, dpi);
                let text = if item.0 == 0 {
                    CAPTION_LEFT + text_width(label, CAPTION_SIZE, 600, dpi)
                } else {
                    LABEL_LEFT + text_width(label, LABEL_SIZE, 500, dpi)
                };
                text + if key > 0 { key + KEY_GAP } else { 0 }
                    + if child.0.is_empty() {
                        EDGE
                    } else {
                        EDGE_BRANCH
                    }
            })
            .max()
            .unwrap_or_default();
        // Long track labels must not expand unrelated menus.
        px(ideal.clamp(232, 450), dpi) as u32
    }
    /// Roomy rows, unless the whole menu would then need to scroll.
    fn row_height(&self, room: i32) -> i32 {
        let gaps = self.0.iter().filter(|(item, _)| is_gap(item)).count() as i32;
        let rows = self.0.len() as i32 - gaps;
        if rows * ROW + gaps * GAP + 12 > room {
            ROW_TIGHT
        } else {
            ROW
        }
    }
}
// One row, in DIPs: icon or tick, label, shortcut, submenu arrow.
const ROW: i32 = 33;
const ROW_TIGHT: i32 = 28;
const GAP: i32 = 9;
const LABEL_LEFT: i32 = 42;
const LABEL_SIZE: i32 = 14;
const CAPTION_LEFT: i32 = 15;
const CAPTION_SIZE: i32 = 12;
const KEY_SIZE: i32 = 12;
const KEY_GAP: i32 = 28;
const EDGE: i32 = 17;
const EDGE_BRANCH: i32 = 32;

fn is_gap(item: &Item) -> bool {
    item.0 == 0 && item.1.is_empty()
}
fn is_branch(id: usize) -> bool {
    matches!(
        id,
        MORE | AUDIO
            | SUB
            | DUAL_MENU
            | CHAPTERS
            | ASPECT_MENU
            | BOOKMARKS_MENU
            | BOOKMARK_REMOVE_MENU
            | SCENE_MENU
            | MEDIA_MENU
            | PLAYBACK_MENU
            | RECENT
            | SPEED
            | REVIEW_MENU
            | QUEUE_ORDER_MENU
            | CAPTION_TUNING
            | AUDIO_SYNC_MENU
            | SLEEP_MENU
            | ALANG_MENU
            | DEVICE_MENU
            | SLANG_MENU
            | SUB_SPEED_MENU
    )
}
fn menu_label(text: &str, branch: bool) -> (&str, &str) {
    let (label, shortcut) = text.split_once('\t').unwrap_or((text, ""));
    let label = label.trim_end();
    (
        if branch {
            label.trim_end_matches(['›', '>']).trim_end()
        } else {
            label
        },
        shortcut,
    )
}
/// Rows that only choose from a list (tracks, speeds, languages) have none.
fn icon(id: usize, label: &str) -> Option<&'static str> {
    use menu_art as art;
    Some(match id {
        PLAY if label.starts_with("Pause") => art::PAUSE,
        PLAY | TL_PLAY_LOOP | AUTONEXT => art::PLAY,
        GO_START => art::BEGINNING,
        LOOP | QUEUE_REPEAT => art::REPEAT,
        QUEUE_SHUFFLE => art::SHUFFLE,
        AUDIO => art::AUDIO,
        VOL if label.starts_with("Unmute") => art::MUTED,
        VOL | SOUND_WINDOW | DEVICE_MENU => art::SPEAKER,
        ALANG_MENU | SLANG_MENU | OPEN_STREAM => art::GLOBE,
        SUB | DUAL_MENU | ADD_CAPTION => art::SUBTITLES,
        AUTOSUB => art::SPEECH,
        TOGGLE_CAPTIONS | SCENE_UNLOAD => art::HIDE,
        CAPTIONS_WINDOW => art::TEXT,
        SUB_SEARCH => art::SEARCH,
        CAPTION_TUNING | AUDIO_SYNC_MENU | RECENT => art::CLOCK,
        CHAPTERS => art::CHAPTERS,
        BOOKMARKS_MENU | BOOKMARK_ADD => art::BOOKMARK,
        BOOKMARK_REMOVE_MENU | CLEAR => art::BIN,
        SCENE_MENU | INTRO_MARK => art::FLAG,
        SCENE_EDITOR | INTRO_FROM_CHAPTER | INTRO_REVIEW => art::EDIT,
        SCENE_IMPORT | CHECK_UPDATES | SAVE_QUEUE => art::DOWNLOAD,
        SCENE_EXPORT_BUTTON | EXPORT_REVIEW => art::UPLOAD,
        INTRO_FIND => art::SEARCH,
        REPLAY_GAIN | STEREO_MIX => art::SLIDERS,
        COPY_TIME => art::CLOCK,
        SAVE_PLAYLIST | EXPORT_SRT => art::DOWNLOAD,
        SUB_SPEED_MENU => art::SPEED,
        COPY_SUB_LINE | COPY_FRAME_SUBS => art::COPY,
        SCREENSHOT_SUBS => art::CAMERA,
        PICTURE_WINDOW | PREVIEW_TOGGLE => art::PICTURE,
        ASPECT_MENU | FRAME_WINDOW => art::ASPECT,
        CROP_WINDOW => art::CROP,
        ROTATE => art::ROTATE,
        RESET_ROTATION | TL_RESET | AUDIO_SYNC_RESET | CAPTION_DELAY_RESET | TOP_DELAY_RESET => {
            art::UNDO
        }
        DEINTERLACE => art::LINES,
        SCOPES_WINDOW => art::SCOPES,
        DECODE_TOOL => art::CHIP,
        SPEED => art::SPEED,
        PLAYBACK_MENU => art::SLIDERS,
        FULL if label.starts_with("Exit") => art::WINDOWED,
        FULL => art::FULLSCREEN,
        PIN_WINDOW => art::PIN,
        SLEEP_MENU | SLEEP_END => art::MOON,
        SLEEP_EXTEND | ADD | ADD_AUDIO | ADD_FOLLOWING => art::PLUS,
        QUEUE | QUEUE_ORDER_MENU | LOAD_QUEUE => art::QUEUE,
        OPEN | OPEN_FOLDER | MEDIA_MENU | EXPORT_FOLDER | SHOW_IN_FOLDER => art::FOLDER,
        PREFERENCES => art::GEAR,
        MORE => art::MORE,
        LAB | COMPARE | REVIEW_MENU | DEMO => art::LAB,
        SCREENSHOT => art::CAMERA,
        COPY_FRAME => art::COPY,
        DETAILS => art::INFO,
        HELP_CENTER => art::HELP,
        QUIT => art::POWER,
        STOP_STREAM => art::STOP,
        STOP_COMPARE | REMOVE_LOOP | INTRO_CANCEL | SLEEP_OFF => art::CROSS,
        TL_GO | REJOIN_LIVE => art::JUMP,
        TL_ZOOM_IN => art::ZOOM_IN,
        TL_ZOOM_OUT => art::ZOOM_OUT,
        TL_PAN_BACK | AUDIO_EARLY | DELAY_DOWN | DUAL_EARLY | SUB_STEP_PREV => art::LEFT,
        TL_PAN_FWD | AUDIO_LATE | DELAY_UP | DUAL_LATE | SUB_STEP_NEXT => art::RIGHT,
        TL_MARK_START | MARK_A => art::LOOP_START,
        TL_MARK_END | MARK_B => art::LOOP_END,
        _ => return None,
    })
}
struct PaintRow {
    item: Item,
    width: u32,
    height: i32,
    branch: bool,
}
struct Paint {
    items: Vec<PaintRow>,
    dpi: i32,
    /// Height of the screen the menu opens on, in DIPs.
    room: i32,
}
thread_local! {
    static OPEN_MENU:RefCell<Option<Paint>>=const {RefCell::new(None)};
    /// The menu windows that already have Fio's frame.
    static FRAMED:RefCell<Vec<HWND>>=const {RefCell::new(Vec::new())};
    static TRACKING:Cell<bool>=const {Cell::new(false)};
}
pub(super) fn tracking() -> bool {
    TRACKING.with(Cell::get)
}

unsafe fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as _,
        ..Default::default()
    };
    SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        hc.cbSize,
        (&mut hc as *mut HIGHCONTRASTW).cast(),
        0,
    ) != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON != 0
}

/// The work area's height on the player's screen, in DIPs.
unsafe fn screen_room(hwnd: HWND, dpi: i32) -> i32 {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
        return i32::MAX;
    }
    dp(info.rcWork.bottom - info.rcWork.top, dpi)
}

/// Windows owns the menu window, but its corners and edge can match Fio.
/// Windows 10 ignores both.
unsafe fn frame_menu(window: HWND) {
    // Listed before the calls below, which may send this window messages.
    let new = FRAMED.with(|x| {
        x.try_borrow_mut().is_ok_and(|mut framed| {
            let new = !framed.contains(&window);
            if new {
                framed.push(window);
            }
            new
        })
    });
    if !new {
        return;
    }
    for (attr, value) in [
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32),
        (DWMWA_BORDER_COLOR, rgb(0x33404f)),
    ] {
        DwmSetWindowAttribute(window, attr as _, &value as *const _ as _, 4);
    }
}

/// Sees each menu window of this thread before it is first shown, so it never
/// appears with square corners and a pale edge.
unsafe extern "system" fn menu_hook(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 && l != 0 {
        let sent = &*(l as *const CWPSTRUCT);
        if matches!(
            sent.message,
            WM_NCCREATE | WM_CREATE | WM_SHOWWINDOW | WM_WINDOWPOSCHANGING
        ) {
            let mut class = [0u16; 8];
            let n = GetClassNameW(sent.hwnd, class.as_mut_ptr(), class.len() as i32);
            if n == 6 && class[..6].iter().copied().eq("#32768".encode_utf16()) {
                if sent.message == WM_NCCREATE {
                    // A new window can get the handle of a closed submenu.
                    FRAMED.with(|x| {
                        if let Ok(mut framed) = x.try_borrow_mut() {
                            framed.retain(|h| *h != sent.hwnd);
                        }
                    });
                } else {
                    frame_menu(sent.hwnd);
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

pub(super) fn show(hwnd: HWND, id: usize, position: Option<POINT>) {
    if tracking() {
        return;
    }
    if matches!(
        id,
        BOOKMARKS_MENU | CONTEXT_MENU | MORE | PLAYBACK_MENU | TIMELINE_MENU
    ) {
        mutate(App::refresh_bookmarks);
    }
    let Some((items, dark, button, dpi, target, generation)) = inspect(|a| {
        let target = (id == TIMELINE_MENU).then(|| a.timeline_target(position));
        let entries = target.map_or_else(|| a.menu(id), |t| a.timeline_commands(t));
        let items = MenuTree::build(a, entries, 0);
        // Menus opened from a panel row appear at that row.
        let button = a.ctrl(match id {
            RECENT => RECENT_HOME,
            ALANG_MENU => PREF_ALANG,
            SLANG_MENU => PREF_SLANG,
            DEVICE_MENU => SOUND_OUTPUT,
            _ => id,
        });
        (
            items,
            a.settings.dark_menus,
            button,
            a.dpi,
            target,
            a.source_generation,
        )
    }) else {
        return;
    };
    if items.0.is_empty() {
        return;
    }
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let dark = dark && !high_contrast();
        let brush = if dark {
            CreateSolidBrush(rgb(PANEL))
        } else {
            null_mut()
        };
        let dark = dark && !brush.is_null();
        let mut painting = Paint {
            items: Vec::new(),
            dpi,
            room: screen_room(hwnd, dpi),
        };
        insert_tree(menu, items, dark, brush, &mut painting);
        if dark {
            OPEN_MENU.with(|x| *x.borrow_mut() = Some(painting));
        }
        let mut flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let point = if let Some(point) = position {
            point
        } else if target.is_some() {
            flags |= TPM_BOTTOMALIGN;
            inspect(|a| {
                let (x, y, width) = a.timeline();
                let mut p = POINT {
                    x: px(x + width / 2, dpi),
                    y: px(y, dpi),
                };
                ClientToScreen(hwnd, &mut p);
                p
            })
            .unwrap_or_default()
        } else if !button.is_null() && IsWindowVisible(button) != 0 {
            let mut r = RECT::default();
            GetWindowRect(button, &mut r);
            flags |= TPM_RIGHTALIGN;
            if matches!(id, MORE | RECENT) {
                POINT {
                    x: r.right,
                    y: r.bottom + 3,
                }
            } else {
                flags |= TPM_BOTTOMALIGN;
                POINT {
                    x: r.right,
                    y: r.top - 3,
                }
            }
        } else {
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r);
            flags |= TPM_CENTERALIGN | TPM_VCENTERALIGN;
            POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            }
        };
        TRACKING.with(|active| active.set(true));
        let hook = if dark {
            FRAMED.with(|x| x.borrow_mut().clear());
            SetWindowsHookExW(
                WH_CALLWNDPROC,
                Some(menu_hook),
                null_mut(),
                GetCurrentThreadId(),
            )
        } else {
            null_mut()
        };
        let selected = TrackPopupMenu(menu, flags, point.x, point.y, 0, hwnd, null());
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        TRACKING.with(|active| active.set(false));
        DestroyMenu(menu);
        if dark {
            OPEN_MENU.with(|x| {
                x.borrow_mut().take();
            });
            DeleteObject(brush);
        }
        if selected > 0 {
            let action = selected as usize;
            // Native menus pump messages while open. A queued video can finish
            // during that time, or the same file can be loaded again.
            mutate(|a| {
                if generation != a.source_generation && (target.is_some() || media_action(action)) {
                    a.notify("The playing file changed. Reopen this menu.");
                } else if let Some(time) = target {
                    a.timeline_command(action, time);
                } else {
                    a.action(action);
                }
            });
        }
    }
}

/// Native submenus retain keyboard arrows, escape, hover and screen placement.
unsafe fn insert_tree(menu: HMENU, tree: MenuTree, dark: bool, brush: HBRUSH, paint: &mut Paint) {
    if dark {
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as _,
            fMask: MIM_BACKGROUND | MIM_STYLE,
            dwStyle: MNS_NOCHECK,
            hbrBack: brush,
            ..Default::default()
        };
        SetMenuInfo(menu, &info);
    }
    let width = tree.width(paint.dpi);
    let height = tree.row_height(paint.room);
    for (index, (item, children)) in tree.0.into_iter().enumerate() {
        let (action, label, enabled, checked) = &item;
        let (clean, shortcut) = menu_label(label, is_branch(*action));
        let native_label = if shortcut.is_empty() {
            clean.to_string()
        } else {
            format!("{clean}\t{shortcut}")
        };
        let mut title = wide(&native_label.replace('&', "&&"));
        let gap = *action == 0 && label.is_empty();
        let sub = if children.0.is_empty() {
            null_mut()
        } else {
            CreatePopupMenu()
        };
        if !sub.is_null() {
            insert_tree(sub, children, dark, brush, paint);
        }
        let row = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as _,
            fMask: MIIM_FTYPE
                | MIIM_ID
                | MIIM_STATE
                | MIIM_STRING
                | MIIM_DATA
                | if sub.is_null() { 0 } else { MIIM_SUBMENU },
            // Arrow keys pass over separators only when they are typed so.
            fType: if dark && gap {
                MFT_OWNERDRAW | MFT_SEPARATOR
            } else if dark {
                MFT_OWNERDRAW
            } else if gap {
                MFT_SEPARATOR
            } else {
                MFT_STRING
            },
            fState: (if *enabled {
                MFS_ENABLED
            } else {
                MFS_DISABLED | MFS_GRAYED
            }) | if *checked { MFS_CHECKED } else { MFS_UNCHECKED },
            wID: *action as _,
            hSubMenu: sub,
            dwTypeData: title.as_mut_ptr(),
            dwItemData: paint.items.len() + 1,
            ..Default::default()
        };
        paint.items.push(PaintRow {
            height: if gap { GAP } else { height },
            item,
            width,
            branch: !sub.is_null(),
        });
        if InsertMenuItemW(menu, index as u32, 1, &row) == 0 && !sub.is_null() {
            DestroyMenu(sub);
        }
    }
}

fn media_action(id: usize) -> bool {
    (AUD..AUD + 128).contains(&id)
        || (CAP..CAP + 128).contains(&id)
        || (CHAP..CHAP + 512).contains(&id)
        || (DUAL_TRACK..DUAL_TRACK + 128).contains(&id)
        || (SUB_SPEED..SUB_SPEED + crate::media::SUBTITLE_SPEEDS.len()).contains(&id)
        || (ASPECT_ORIGINAL..=ASPECT_SQUARE).contains(&id)
        || (SCENE_IMPORT..=SCENE_KIND_ACTION).contains(&id)
        || matches!(
            id,
            SCENE_EXPORT_BUTTON | INTRO_MARK | INTRO_FIND | INTRO_CANCEL | INTRO_REVIEW
        )
        || (BOOKMARK_JUMP..BOOKMARK_REMOVE + crate::viewing::MAX_BOOKMARKS).contains(&id)
        // Closing a file reorders recent history, so its menu rows shift.
        || (FILES..FILES + 50).contains(&id)
        || id == BOOKMARK_ADD
        || id == SLEEP_END
        || matches!(
            id,
            PLAY | GO_START
                | SCREENSHOT
                | SCREENSHOT_SUBS
                | COPY_FRAME
                | COPY_FRAME_SUBS
                | COPY_SUB_LINE
                | SUB_STEP_NEXT
                | SUB_STEP_PREV
                | COPY_TIME
                | COMPARE
                | STOP_COMPARE
                | ADD_AUDIO
                | ADD_CAPTION
                | AUDIO_EARLY
                | AUDIO_LATE
                | AUDIO_SYNC_RESET
                | SUB_OFF
                | DELAY_UP
                | DELAY_DOWN
                | CAPTION_DELAY_RESET
                | CAPTION_SIZE_RESET
                | SCALE_UP
                | SCALE_DOWN
                | DUAL_OFF
                | DUAL_EARLY
                | DUAL_LATE
                | TOP_DELAY_RESET
                | MARK_A
                | MARK_B
                | REMOVE_LOOP
                | ROTATE
                | RESET_ROTATION
                | DEINTERLACE
                | STOP_STREAM
                | REJOIN_LIVE
        )
}

pub(super) fn measure(m: &mut MEASUREITEMSTRUCT) -> bool {
    OPEN_MENU.with(|x| {
        let x = x.borrow();
        let Some(menu) = x.as_ref() else {
            return false;
        };
        let Some(row) = menu.items.get(m.itemData.wrapping_sub(1)) else {
            return false;
        };
        m.itemHeight = px(row.height, menu.dpi) as _;
        m.itemWidth = row.width;
        true
    })
}
pub(super) fn draw(m: &DRAWITEMSTRUCT) -> bool {
    OPEN_MENU.with(|x| {
        let x = x.borrow();
        let Some(menu) = x.as_ref() else {
            return false;
        };
        let Some(row) = menu.items.get(m.itemData.wrapping_sub(1)) else {
            return false;
        };
        let (id, text, enabled, checked) = &row.item;
        let d = menu.dpi;
        let rect = m.rcItem;
        unsafe {
            buffered(m.hDC, d, rect, |p| {
                let left = dp(rect.left, d);
                let top = dp(rect.top, d);
                let w = dp(rect.right - rect.left, d);
                let h = dp(rect.bottom - rect.top, d);
                let (label, shortcut) = menu_label(text, is_branch(*id));
                let selected = m.itemState & ODS_SELECTED != 0;
                let face = menu_art::Row {
                    width: rect.right - rect.left,
                    height: rect.bottom - rect.top,
                    dpi: d,
                    icon: icon(*id, label),
                    separator: is_gap(&row.item),
                    enabled: *enabled,
                    selected,
                    checked: *checked,
                    branch: row.branch,
                };
                if !p.menu_row(rect, &face) {
                    p.fill(left, top, w + 1, h + 1, PANEL);
                }
                if face.separator {
                    return;
                }
                if *id == 0 {
                    // Not a command: a status line or a note about this menu.
                    p.label(
                        [left + CAPTION_LEFT, top, w - CAPTION_LEFT - EDGE + 3, h],
                        label,
                        CAPTION_SIZE,
                        600,
                        MUTED,
                        LEFT,
                    );
                    return;
                }
                let edge = if row.branch { EDGE_BRANCH } else { EDGE };
                let key_w = text_width(shortcut, KEY_SIZE, 500, d);
                let used = if key_w > 0 { key_w + 12 } else { 0 };
                p.label(
                    [left + LABEL_LEFT, top, w - LABEL_LEFT - edge - used + 3, h],
                    label,
                    LABEL_SIZE,
                    500,
                    if *enabled { TEXT } else { 0x8a97a9 },
                    LEFT,
                );
                if key_w > 0 {
                    let ink = if *enabled && selected {
                        0xc3d0df
                    } else {
                        0x8d9bae
                    };
                    p.label(
                        [left + w - edge - key_w - 2, top, key_w + 2, h],
                        shortcut,
                        KEY_SIZE,
                        500,
                        ink,
                        RIGHT,
                    );
                }
            });
            if row.branch {
                // Windows adds its own arrow after this unless it can't paint.
                ExcludeClipRect(m.hDC, rect.left, rect.top, rect.right, rect.bottom);
            }
        }
        true
    })
}
