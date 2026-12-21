//! Use Windows' real menus/keyboard loop, but own the background and item paint.
//! Menu labels remain Win32 strings so accessibility and keyboard lookup work.
use super::*;
use std::cell::Cell;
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
                52 + label.chars().count() as i32 * 7
                    + if shortcut.is_empty() {
                        0
                    } else {
                        shortcut.chars().count() as i32 * 7 + 17
                    }
                    + if child.0.is_empty() { 0 } else { 16 }
            })
            .max()
            .unwrap_or_default();
        // Long track labels must not expand unrelated menus.
        px(ideal.clamp(223, 430), dpi) as u32
    }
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
struct PaintRow {
    item: Item,
    width: u32,
    branch: bool,
}
struct Paint {
    items: Vec<PaintRow>,
    dpi: i32,
}
thread_local! {
    static OPEN_MENU:RefCell<Option<Paint>>=const {RefCell::new(None)};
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
        let selected = TrackPopupMenu(menu, flags, point.x, point.y, 0, hwnd, null());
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
            fType: if dark {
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
                | COPY_FRAME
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
        m.itemHeight = px(
            if row.item.0 == 0 && row.item.1.is_empty() {
                9
            } else {
                30
            },
            menu.dpi,
        ) as _;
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
                let selected = *enabled && m.itemState & ODS_SELECTED != 0;
                p.fill(left, top, w + 1, h + 1, PANEL);
                if selected {
                    p.fill(left + 5, top + 1, w - 10, h - 2, 0x25403f);
                    p.fill(left + 5, top + 5, 2, h - 10, ACCENT);
                }
                if *id == 0 && text.is_empty() {
                    p.fill(left + 12, top + h / 2, w - 24, 1, LINE);
                    return;
                }
                let (label, shortcut) = menu_label(text, is_branch(*id));
                let arrow_w = if row.branch { 16 } else { 0 };
                let c = if *enabled { TEXT } else { 0x8a97a9 };
                if *checked {
                    p.label([left + 7, top, 24, h], "✓", 17, 700, ACCENT, CENTER);
                }
                let key_w = if shortcut.is_empty() {
                    0
                } else {
                    (shortcut.chars().count() as i32 * 7 + 10).min(102)
                };
                p.label(
                    [left + 31, top, w - 44 - key_w - arrow_w, h],
                    label,
                    14,
                    500,
                    c,
                    LEFT,
                );
                if row.branch {
                    p.label([left + w - 24, top, 12, h], "›", 17, 600, MUTED, RIGHT);
                }
                if key_w > 0 {
                    p.mono(
                        [left + w - 12 - key_w - arrow_w, top, key_w, h],
                        shortcut,
                        12,
                        MUTED,
                        RIGHT,
                    );
                }
            });
        }
        true
    })
}
