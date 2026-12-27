//! GTK binding glue. Input callbacks only post user intentions; modal windows
//! and combo notifications cannot re-enter the player or race a file switch.
use super::ffi::*;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::{CStr, CString, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};

#[derive(Debug)]
pub enum Action {
    Click(&'static str),
    Select(&'static str, usize),
    Slide(&'static str, f64),
    Files(&'static str, Vec<PathBuf>),
    Move,
    WideHeader(bool),
    /// Pointer over the seek bar: (fraction of the rail, x in the bar), or None on leave.
    Hover(Option<(f64, i32)>),
    /// Wheel over the seek bar: (fraction of the rail, zoom steps, pan instead).
    Zoom(f64, f64, bool),
    Vol(i32),
    /// Ctrl+wheel over the picture: (zoom steps, x, y, view width, view height).
    Picture(f64, f64, f64, f64, f64),
    /// A left-button drag on a zoomed picture began.
    PanStart,
    /// Drag distance since PanStart: (dx, dy, view width, view height).
    Pan(f64, f64, f64, f64),
    Close,
}
/// Main loop wake-ups in milliseconds.
const FAST: u32 = 120;
const SLOW: u32 = 500;
/// How long the bars stay in fullscreen after the last Tab.
const KEYBOARD_BARS: std::time::Duration = std::time::Duration::from_secs(10);
thread_local! {
    static EVENTS:RefCell<VecDeque<Action>>=const{RefCell::new(VecDeque::new())};
    static QUIET:Cell<bool>=const{Cell::new(false)};
    /// A one-time wake-up is already on its way.
    static WAKING:Cell<bool>=const{Cell::new(false)};
    static WIDE:Cell<bool>=const{Cell::new(false)};
    static POP:Cell<Ptr>=const{Cell::new(null_mut())};
    static NATIVE:Cell<Ptr>=const{Cell::new(null_mut())};
    /// The next "marks" popup puts the cursor in the note field.
    static NOTE_FOCUS:Cell<bool>=const{Cell::new(false)};
    static SLEEP_FOCUS:Cell<bool>=const{Cell::new(false)};
    /// The box that holds the picture, for zoom and pan coordinates.
    static FILMS:Cell<Ptr>=const{Cell::new(null_mut())};
    /// Set while the picture is zoomed, so a left drag pans it.
    static ZOOMED:Cell<bool>=const{Cell::new(false)};
    /// Tab moved the focus, so Space presses the focused button.
    static TABBED:Cell<Option<std::time::Instant>>=const{Cell::new(None)};
    /// H is down; key repeat must not toggle again.
    static H_DOWN:Cell<bool>=const{Cell::new(false)};
    /// Root position where the current pan drag started.
    static PAN_FROM:Cell<Option<(f64, f64)>>=const{Cell::new(None)};
}
pub fn set_zoomed(on: bool) {
    ZOOMED.set(on);
    if !on {
        PAN_FROM.set(None);
    }
}
/// The pointer over the picture box: (x, y, width, height), or None outside.
unsafe fn films_point(e: Ptr) -> Option<(f64, f64, f64, f64)> {
    let films = FILMS.get();
    if films.is_null() {
        return None;
    }
    let (mut rx, mut ry) = (0., 0.);
    let (mut ox, mut oy) = (0, 0);
    let (mut x, mut y) = (0, 0);
    unsafe {
        if gdk_event_get_root_coords(e, &mut rx, &mut ry) == 0 {
            return None;
        }
        let top = gtk_widget_get_toplevel(films);
        let window = gtk_widget_get_window(top);
        if window.is_null() {
            return None;
        }
        gdk_window_get_origin(window, &mut ox, &mut oy);
        if gtk_widget_translate_coordinates(
            top,
            films,
            rx as i32 - ox,
            ry as i32 - oy,
            &mut x,
            &mut y,
        ) == 0
        {
            return None;
        }
        let (w, h) = (
            gtk_widget_get_allocated_width(films),
            gtk_widget_get_allocated_height(films),
        );
        ((0..w).contains(&x) && (0..h).contains(&y)).then_some((
            f64::from(x),
            f64::from(y),
            f64::from(w),
            f64::from(h),
        ))
    }
}
unsafe fn root(e: Ptr) -> Option<(f64, f64)> {
    let (mut x, mut y) = (0., 0.);
    (unsafe { gdk_event_get_root_coords(e, &mut x, &mut y) } != 0).then_some((x, y))
}
/// Queues an action from outside this file (D-Bus, the queue list).
pub fn emit_action(a: Action) {
    emit(a)
}
fn emit(a: Action) {
    EVENTS.with_borrow_mut(|q| {
        if q.len() < 256 || matches!(a, Action::Close) {
            q.push_back(a)
        }
    });
}
pub fn next() -> Option<Action> {
    EVENTS.with_borrow_mut(|q| q.pop_front())
}
fn c(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}
unsafe fn str_copy(p: Str) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}
unsafe fn error(e: *mut Error) -> String {
    if e.is_null() {
        return "Could not create desktop controls.".into();
    }
    unsafe {
        let text = str_copy((*e).message);
        g_error_free(e);
        text
    }
}
/// 1 to 9 jump to 10% to 90%.
const TENTHS: [&str; 9] = [
    "tenth1", "tenth2", "tenth3", "tenth4", "tenth5", "tenth6", "tenth7", "tenth8", "tenth9",
];
const CLICKS: &[&str] = &[
    "goto_go",
    "queue_shuffle",
    "deinterlace",
    "queue_up",
    "queue_down",
    "reveal",
    "copy_frame",
    "queue_repeat",
    "open",
    "start_open",
    "stream",
    "start_stream",
    "start_continue",
    "clear_recent",
    "queue",
    "more",
    "prev",
    "back",
    "play",
    "forward",
    "next",
    "repeat",
    "mute",
    "marks",
    "captions",
    "full",
    "rejoin",
    "skip",
    "folder",
    "append",
    "save",
    "connect",
    "turn",
    "reset",
    "screenshot",
    "help",
    "jump_chapter",
    "scopes",
    "hwdec",
    "dialogue",
    "look_cinema",
    "hdr_measure",
    "decode",
    "compact",
    "pref_next",
    "pref_history",
    "pref_resume",
    "pref_skip_intros",
    "pref_skip_credits",
    "pref_long_seek",
    "update",
    "look_reset",
    "autosub",
    "export_srt",
    "add_note",
    "note_now",
    "note_cancel",
    "edit_note",
    "jump_note",
    "del_note",
    "export_notes",
    "lab_note",
    "add_audio",
    "loop_a",
    "loop_b",
    "loop_clear",
    "compare",
    "lab_mode",
    "lab_b_back",
    "lab_b_fwd",
    "lab_b_minus",
    "lab_b_plus",
    "lab_reset",
    "lab_swap",
    "lab_close",
    "intro_find",
    "intro_chapter",
    "intro_use",
    "intro_clear",
    "intro_cancel",
    "jump_mark",
    "add_mark",
    "del_mark",
    "add_sub",
    "add_following",
    "sub_shift_prev",
    "sub_shift_next",
    "copy_sub",
    "copy_time",
    "stereo",
    "replay_gain",
    "about",
    "about_license",
    "about_parts",
    "about_source",
    "reset_sub",
    "sleep_badge",
    "crop_detect",
    "crop_apply",
    "crop_reset",
    "audio_earlier",
    "audio_later",
    "pin",
    "search_subs",
    "sub_earlier",
    "sub_later",
    "cue_play",
    "cue_copy",
    "scene_go",
    "scene_replace",
    "scene_cancel",
    "scene_remove",
    "scene_start",
    "scene_end",
    "scene_import",
    "scene_export",
];
const COMBOS: &[&str] = &[
    "aspect",
    "speed",
    "chapters",
    "bookmarks",
    "audio",
    "subs",
    "subs2",
    "caption_color",
    "alang",
    "audio_device",
    "recent",
    "slang",
    "sub_speed",
    "sleep",
    "cue_results",
    "scene_warnings",
];
const RANGES: &[&str] = &["seek", "volume", "size", "subpos", "lab_divider", "bright"];
const FILES: &[&str] = &[
    "open",
    "folder",
    "append",
    "save",
    "screenshot",
    "add_sub",
    "compare",
    "scene_import",
    "scene_export",
    "whisper_cli",
    "whisper_model",
    "export_srt",
    "export_notes",
    "add_audio",
];
unsafe extern "C" fn clicked(_: Ptr, d: Ptr) {
    emit(Action::Click(CLICKS[d as usize]));
}
unsafe extern "C" fn connect(_: Ptr, _: Ptr) {
    emit(Action::Click("connect"));
}
unsafe extern "C" fn query_changed(_: Ptr, _: Ptr) {
    if !QUIET.get() {
        emit(Action::Click("cue_filter"));
    }
}
unsafe extern "C" fn queue_changed(_: Ptr, _: Ptr) {
    if !QUIET.get() {
        emit(Action::Click("queue_filter"));
    }
}
/// GTK gives screen readers no name for icon-only buttons, sliders and
/// lists. Name them after the first phrase of their tooltip, as the
/// Windows shell names its controls.
unsafe fn name_controls(builder: Ptr) {
    unsafe {
        let list = gtk_builder_get_objects(builder);
        let mut node = list;
        while !node.is_null() {
            let o = (*node).data;
            node = (*node).next;
            let button = g_type_check_instance_is_a(o, gtk_button_get_type()) != 0;
            if !button
                && g_type_check_instance_is_a(o, gtk_range_get_type()) == 0
                && g_type_check_instance_is_a(o, gtk_combo_box_get_type()) == 0
            {
                continue;
            }
            if button {
                let label = gtk_button_get_label(o);
                if !label.is_null() && *label != 0 {
                    continue;
                }
            }
            let acc = gtk_widget_get_accessible(o);
            if acc.is_null() {
                continue;
            }
            let current = atk_object_get_name(acc);
            if !current.is_null() && *current != 0 {
                continue;
            }
            let tip = gtk_widget_get_tooltip_text(o);
            if tip.is_null() {
                continue;
            }
            let text = std::ffi::CStr::from_ptr(tip).to_string_lossy().into_owned();
            g_free(tip.cast());
            let name = text
                .split("  ·  ")
                .next()
                .and_then(|first| first.split(". ").next())
                .unwrap_or_default()
                .trim_end_matches('.')
                .trim();
            if !name.is_empty() {
                atk_object_set_name(acc, c(name).as_ptr());
            }
        }
        g_slist_free(list);
    }
}
unsafe extern "C" fn position_click(_: Ptr, _: Ptr, _: Ptr) -> i32 {
    emit(Action::Click("time_mode"));
    1
}
unsafe extern "C" fn to_top(_: Ptr, _: Ptr, scroll: Ptr) {
    unsafe { gtk_adjustment_set_value(scroll, 0.) }
}
unsafe extern "C" fn follow_tab(tab: Ptr, _: Ptr) {
    unsafe {
        if gtk_toggle_button_get_active(tab) != 0 {
            gtk_widget_grab_focus(tab);
        }
    }
}
unsafe extern "C" fn goto_activate(_: Ptr, _: Ptr) {
    emit(Action::Click("goto_go"));
}
unsafe extern "C" fn note_activate(_: Ptr, _: Ptr) {
    emit(Action::Click("add_note"));
}
unsafe extern "C" fn note_changed(_: Ptr, _: Ptr) {
    // Fio filling or clearing the field is not typing.
    if !QUIET.get() {
        emit(Action::Click("note_changed"));
    }
}
unsafe extern "C" fn query_activate(_: Ptr, _: Ptr) {
    emit(Action::Click("cue_play"));
}
unsafe extern "C" fn changed(w: Ptr, d: Ptr) {
    if !QUIET.get() {
        let index = unsafe { gtk_combo_box_get_active(w) };
        if index >= 0 {
            emit(Action::Select(COMBOS[d as usize], index as usize));
        }
    }
}
unsafe extern "C" fn slide(_: Ptr, _: i32, v: f64, d: Ptr) -> i32 {
    if v.is_finite() {
        emit(Action::Slide(RANGES[d as usize], v));
    }
    0
}
unsafe extern "C" fn close(_: Ptr, _: Ptr, _: Ptr) -> i32 {
    emit(Action::Close);
    1
}
unsafe extern "C" fn timer(_: Ptr) -> i32 {
    1
}
unsafe extern "C" fn one_wake(_: Ptr) -> i32 {
    WAKING.set(false);
    0
}
/// Logging out, `kill` or Ctrl+C closes Fio as its own Quit does, so review
/// notes and the resume point are kept. A second one ends it at once.
unsafe extern "C" fn asked_to_stop(_: Ptr) -> i32 {
    emit(Action::Close);
    0
}
unsafe extern "C" fn dismissed(w: Ptr, _: Ptr) {
    if POP.get() == w {
        POP.set(null_mut());
    }
}
unsafe extern "C" fn mouse(_: Ptr, e: Ptr, _: Ptr) -> i32 {
    TABBED.set(None);
    // GTK passes a press on a menu's empty parts on to the window; it must
    // not reach the picture below.
    if !POP.get().is_null() {
        return 0;
    }
    let mut b = 0;
    unsafe {
        gdk_event_get_button(e, &mut b);
    }
    if b == 3 {
        emit(Action::Click("more"));
        return 1;
    }
    // The mouse's back and forward buttons.
    if matches!(b, 8 | 9) {
        if unsafe { gdk_event_get_event_type(e) } == 4 {
            emit(Action::Click(if b == 8 { "prev" } else { "next" }));
        }
        return 1;
    }
    let kind = unsafe { gdk_event_get_event_type(e) };
    // The picture only: GTK also hands a double-click on a button, slider or
    // bar on to the window, and Skip intro sits over the picture.
    let button = unsafe { gtk_get_event_widget(e) };
    let button = !button.is_null()
        && unsafe { g_type_check_instance_is_a(button, gtk_button_get_type()) } != 0;
    if button {
        return 0;
    }
    if b == 1 && kind == 5 && unsafe { films_point(e) }.is_some() {
        PAN_FROM.set(None);
        emit(Action::Click("full"));
        return 1;
    }
    // GDK_BUTTON_PRESS on the picture: a zoomed picture starts a pan drag,
    // otherwise a click plays or pauses, as on Windows. The two presses of
    // a double-click cancel out before it toggles fullscreen.
    if b == 1 && kind == 4 && unsafe { films_point(e) }.is_some() {
        if ZOOMED.get() {
            PAN_FROM.set(unsafe { root(e) });
            emit(Action::PanStart);
        } else {
            emit(Action::Click("picture_click"));
        }
        return 1;
    }
    0
}
unsafe extern "C" fn release(_: Ptr, _: Ptr, _: Ptr) -> i32 {
    PAN_FROM.set(None);
    0
}
unsafe extern "C" fn motion(_: Ptr, e: Ptr, _: Ptr) -> i32 {
    emit(Action::Move);
    if let (Some((sx, sy)), Some((x, y))) = (PAN_FROM.get(), unsafe { root(e) }) {
        let films = FILMS.get();
        let (w, h) = unsafe {
            (
                gtk_widget_get_allocated_width(films),
                gtk_widget_get_allocated_height(films),
            )
        };
        emit(Action::Pan(x - sx, y - sy, f64::from(w), f64::from(h)));
        return 1;
    }
    0
}
unsafe extern "C" fn seek_motion(w: Ptr, e: Ptr, _: Ptr) -> i32 {
    let (mut x, mut y) = (0., 0.);
    unsafe {
        if gdk_event_get_coords(e, &mut x, &mut y) == 0 {
            return 0;
        }
        emit(Action::Hover(Some((rail_fraction(w, x), x as i32))));
    }
    0
}
/// The pointer's place along the seek bar's rail, 0 to 1.
unsafe fn rail_fraction(w: Ptr, x: f64) -> f64 {
    let mut rail = Rect::default();
    unsafe { gtk_range_get_range_rect(w, &mut rail) };
    // The slider knob's half width pads each end of the trough.
    let pad = (rail.height / 2).max(1);
    let span = f64::from((rail.width - 2 * pad).max(1));
    ((x - f64::from(rail.x + pad)) / span).clamp(0., 1.)
}
/// The wheel over the seek bar zooms the timeline instead of seeking.
unsafe extern "C" fn seek_scroll(w: Ptr, e: Ptr, _: Ptr) -> i32 {
    let (mut x, mut y) = (0., 0.);
    let (mut dx, mut dy) = (0., 0.);
    let mut d = 0;
    let mut mods = 0;
    unsafe {
        gdk_event_get_coords(e, &mut x, &mut y);
        gdk_event_get_state(e, &mut mods);
        let ticks = if gdk_event_get_scroll_direction(e, &mut d) != 0 {
            match d {
                0 => 1.,
                1 => -1.,
                _ => 0.,
            }
        } else if gdk_event_get_scroll_deltas(e, &mut dx, &mut dy) != 0 {
            -dy.clamp(-4., 4.)
        } else {
            0.
        };
        if ticks != 0. {
            emit(Action::Zoom(rail_fraction(w, x), ticks, mods & 1 != 0));
        }
    }
    1
}
/// Middle-click on the seek bar shows the whole file again, as on Windows.
unsafe extern "C" fn seek_press(_: Ptr, e: Ptr, _: Ptr) -> i32 {
    let mut b = 0;
    unsafe { gdk_event_get_button(e, &mut b) };
    if b == 2 {
        emit(Action::Click("zoom_reset"));
        return 1;
    }
    0
}
unsafe extern "C" fn seek_leave(_: Ptr, _: Ptr, _: Ptr) -> i32 {
    emit(Action::Hover(None));
    0
}
/// Whole wheel notches from smooth scrolling. Touchpads send many small
/// deltas per swipe; a notch of a mouse wheel is 1.0.
fn smooth_notches(y: f64) -> i32 {
    thread_local! {
        static ACC: Cell<f64> = const { Cell::new(0.) };
    }
    ACC.with(|acc| {
        // A turn the other way starts over.
        let mut total = if acc.get() * y < 0. { y } else { acc.get() + y };
        let whole = total.trunc();
        total -= whole;
        acc.set(total);
        -(whole as i32)
    })
}
unsafe extern "C" fn scroll(_: Ptr, e: Ptr, _: Ptr) -> i32 {
    if !POP.get().is_null() {
        return 0;
    }
    let mut d = 0;
    let (mut x, mut y) = (0., 0.);
    let mut mods = 0;
    unsafe { gdk_event_get_state(e, &mut mods) };
    // ⌘ on a Mac, as the help says (the same mask as `key`).
    let zoom = mods & 4 != 0
        || (cfg!(target_os = "macos") && mods & ((1 << 4) | (1 << 26) | (1 << 28)) != 0);
    if zoom {
        // Ctrl+wheel zooms the picture around the pointer, as on Windows.
        let steps = unsafe {
            if gdk_event_get_scroll_direction(e, &mut d) != 0 {
                match d {
                    0 => 0.25,
                    1 => -0.25,
                    _ => 0.,
                }
            } else if gdk_event_get_scroll_deltas(e, &mut x, &mut y) != 0 {
                f64::from(smooth_notches(y)) * 0.25
            } else {
                0.
            }
        };
        if steps != 0.
            && let Some((px, py, w, h)) = unsafe { films_point(e) }
        {
            emit(Action::Picture(steps, px, py, w, h));
        }
        return 1;
    }
    let delta = unsafe {
        if gdk_event_get_scroll_direction(e, &mut d) != 0 {
            match d {
                0 => 5,
                1 => -5,
                _ => 0,
            }
        } else if gdk_event_get_scroll_deltas(e, &mut x, &mut y) != 0 {
            smooth_notches(y) * 5
        } else {
            0
        }
    };
    if delta != 0 {
        emit(Action::Vol(delta));
        return 1;
    }
    0
}
/// Another alphabet's letter (Cyrillic, Greek, Hebrew, …), which no
/// shortcut uses. Function, media and Latin keys stay as they are.
fn foreign(k: u32) -> bool {
    (0x100..0xfd00).contains(&k) || (0x0100_0100..0x0200_0000).contains(&k)
}
/// The key of an event. With a non-Latin layout active, the same physical
/// key in the person's Latin layout, so the letter shortcuts keep working.
unsafe fn event_key(e: Ptr) -> u32 {
    let mut k = 0;
    unsafe {
        gdk_event_get_keyval(e, &mut k);
        let mut code = 0u16;
        if !foreign(k) || gdk_event_get_keycode(e, &mut code) == 0 {
            return k;
        }
        let (mut keys, mut vals, mut n) = (null_mut::<KeymapKey>(), null_mut::<u32>(), 0);
        let map = gdk_keymap_get_for_display(gdk_display_get_default());
        if gdk_keymap_get_entries_for_keycode(map, code.into(), &mut keys, &mut vals, &mut n) != 0 {
            let latin = (0..n.max(0) as usize)
                .filter(|&i| (*keys.add(i)).level == 0)
                .map(|i| *vals.add(i))
                .find(|v| (0x21..0x7f).contains(v));
            k = latin.unwrap_or(k);
        }
        g_free(keys.cast());
        g_free(vals.cast());
    }
    k
}
/// A button reached with Tab: Space presses it, as everywhere else.
unsafe fn button_has_ring(window: Ptr) -> bool {
    unsafe {
        let focus = gtk_window_get_focus(window);
        TABBED.get().is_some()
            && !focus.is_null()
            && gtk_window_get_focus_visible(window) != 0
            && g_type_check_instance_is_a(focus, gtk_button_get_type()) != 0
    }
}
/// ⌘ keys GTK doesn't handle by itself on a Mac: editing in text fields,
/// minimizing, and closing the scopes window without quitting Fio.
unsafe fn mac_key(window: Ptr, k: u32) -> bool {
    unsafe {
        let focus = gtk_window_get_focus(window);
        if !focus.is_null() && g_type_check_instance_is_a(focus, gtk_entry_get_type()) != 0 {
            match k | 32 {
                118 => gtk_editable_paste_clipboard(focus),
                99 => gtk_editable_copy_clipboard(focus),
                120 => gtk_editable_cut_clipboard(focus),
                97 => gtk_editable_select_region(focus, 0, -1),
                _ => return false,
            }
            return true;
        }
        match k | 32 {
            109 => gtk_window_iconify(window),
            119 if gtk_widget_get_toplevel(FILMS.get()) == window => return false,
            119 => gtk_widget_hide(window),
            _ => return false,
        }
    }
    true
}
unsafe extern "C" fn key(window: Ptr, e: Ptr, builder: Ptr) -> i32 {
    if !NATIVE.get().is_null() {
        return 0;
    }
    let mut mods = 0;
    let k = unsafe {
        gdk_event_get_state(e, &mut mods);
        event_key(e)
    };
    let command = cfg!(target_os = "macos") && mods & ((1 << 4) | (1 << 26) | (1 << 28)) != 0;
    if command && unsafe { mac_key(window, k) } {
        return 1;
    }
    if !POP.get().is_null() {
        return 0;
    }
    // Tab and Shift+Tab.
    if matches!(k, 0xff09 | 0xfe20) {
        // Reveal the main window's bars before GTK chooses the next widget.
        // The scopes window passes no builder and has no player controls.
        if !builder.is_null() {
            TABBED.set(Some(std::time::Instant::now()));
            for id in [c"top", c"bottom"] {
                unsafe { gtk_widget_show(gtk_builder_get_object(builder, id.as_ptr())) };
            }
            emit(Action::Move);
        }
        return 0;
    }
    if k == 0x20 && unsafe { button_has_ring(window) } {
        return 0;
    }
    // Escape closes the scopes window, not the player's fullscreen.
    if k == 0xff1b && unsafe { gtk_widget_get_toplevel(FILMS.get()) } != window {
        unsafe { gtk_widget_hide(window) };
        return 1;
    }
    let shift = mods & 1 != 0;
    let ctrl = mods & 4 != 0
        || (cfg!(target_os = "macos") && mods & ((1 << 4) | (1 << 26) | (1 << 28)) != 0);
    let lower = if (65..=90).contains(&k) { k + 32 } else { k };
    let op = match lower {
        // ⌘W closes the window and ⌃⌘F is the Mac fullscreen shortcut.
        119 if ctrl && cfg!(target_os = "macos") => "quit",
        102 if cfg!(target_os = "macos")
            && mods & 4 != 0
            && mods & ((1 << 4) | (1 << 26) | (1 << 28)) != 0 =>
        {
            "full"
        }
        111 if ctrl && shift => "folder",
        111 if ctrl => "open",
        108 if ctrl => "append",
        115 if ctrl => "screenshot",
        99 if ctrl => "copy_frame",
        118 if ctrl => "paste",
        98 if ctrl => "add_mark",
        107 if ctrl => "chapters_menu",
        // Ctrl+J (chapters) and A (audio) open the same popovers as on Windows.
        106 if ctrl => "chapters_menu",
        117 if ctrl => "stream",
        113 if ctrl => "quit",
        102 if ctrl => "search_subs",
        105 if ctrl => "scopes",
        108 if !ctrl && mods & 8 == 0 => "compare",
        119 if !ctrl && mods & 8 == 0 => "lab_mode",
        0xff1b => "escape",
        0xffbe | 47 | 63 => "help",
        0xffc8 => "full",
        48 | 0xffb0 if ctrl => "zoom_reset",
        91 if ctrl => "sub_key_earlier",
        93 if ctrl => "sub_key_later",
        0xff51 if ctrl && !shift => "sub_prev",
        0xff53 if ctrl && !shift => "sub_next",
        // Ctrl+, Alt+M, Shift+F10 and the Menu key open the menu, as the
        // Windows build's Preferences, More and context menus do.
        44 if ctrl => "settings_menu",
        109 if mods & 8 != 0 && !ctrl => "more",
        // ⌥M types µ on a Mac keyboard.
        0xb5 if cfg!(target_os = "macos") && mods & 8 != 0 => "more",
        0xffc7 if shift && !ctrl => "more",
        0xff67 => "more",
        _ if ctrl || mods & 8 != 0 => return 0,
        0x20 | 0x1008ff14 | 0x1008ff31 => "play",
        0xff51 if shift => "shift_left",
        0xff53 if shift => "shift_right",
        45 | 95 | 0xffad if shift => "lab_b_back",
        45 | 95 | 0xffad => "lab_b_minus",
        61 | 43 | 0xffab if shift => "lab_b_fwd",
        61 | 43 | 0xffab => "lab_b_plus",
        0xff51 => "back",
        0xff53 => "forward",
        0xff50 => "home",
        0xff52 => {
            emit(Action::Vol(5));
            return 1;
        }
        0xff54 => {
            emit(Action::Vol(-5));
            return 1;
        }
        48 | 0xffb0 => "zero",
        100 if !shift => "hold_start",
        44 => "frame_back",
        46 => "frame_forward",
        104 if H_DOWN.replace(true) => return 1,
        104 => "hide_subs",
        109 => "mute",
        102 => "full",
        113 => "queue",
        // B compares files and I shows the decode readout, as on Windows
        // (Ctrl+B still bookmarks).
        98 => "compare",
        105 => "decode",
        110 => "lab_note",
        99 => "chapters_menu",
        115 => "subs_menu",
        97 => "audio_menu",
        114 => "repeat",
        122 => "sleep_menu",
        103 => "goto",
        91 => "speed_down",
        93 => "speed_up",
        0xff55 if shift => "chapter_prev",
        0xff56 if shift => "chapter_next",
        // Also with Shift, which French keyboards need for digits.
        49..=57 => TENTHS[(lower - 49) as usize],
        0x1008ff16 | 0xff55 => "prev",
        0x1008ff17 | 0xff56 => "next",
        _ => return 0,
    };
    emit(Action::Click(op));
    1
}
/// Releasing D (or leaving the window) ends hold-for-2x.
unsafe extern "C" fn key_up(_: Ptr, e: Ptr, _: Ptr) -> i32 {
    match unsafe { event_key(e) } {
        100 | 68 => emit(Action::Click("hold_end")),
        104 | 72 => H_DOWN.set(false),
        _ => (),
    }
    0
}
unsafe extern "C" fn focus_out(_: Ptr, _: Ptr, _: Ptr) -> i32 {
    TABBED.set(None);
    H_DOWN.set(false);
    emit(Action::Click("hold_end"));
    0
}
/// The local path GIO maps a mounted remote URI to, such as
/// `/run/user/1000/gvfs/smb-share:...` for `smb://`. None when not mounted.
unsafe fn gvfs_path(uri: *const std::ffi::c_char) -> Option<PathBuf> {
    unsafe {
        let file = g_file_new_for_uri(uri);
        if file.is_null() {
            return None;
        }
        let raw = g_file_get_path(file);
        g_object_unref(file);
        if raw.is_null() {
            return None;
        }
        let path = std::ffi::CStr::from_ptr(raw).to_bytes().to_vec();
        g_free(raw.cast());
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(path));
        path.is_absolute().then_some(path)
    }
}
unsafe extern "C" fn dropped(_: Ptr, _: Ptr, _: i32, _: i32, s: Ptr, _: u32, _: u32, _: Ptr) {
    unsafe {
        let files = local_files(gtk_selection_data_get_uris(s));
        if !files.is_empty() {
            emit(Action::Files("open", files));
        }
    }
}
/// The local files in a list of URIs, which this frees.
unsafe fn local_files(uris: *mut *mut std::ffi::c_char) -> Vec<PathBuf> {
    let mut files = vec![];
    if uris.is_null() {
        return files;
    }
    unsafe {
        for i in 0..20_000 {
            let item = *uris.add(i);
            if item.is_null() {
                break;
            }
            if let Ok(u) = url::Url::parse(&str_copy(item))
                && u.scheme() == "file"
                && u.host_str().is_none()
                && let Ok(p) = u.to_file_path()
            {
                files.push(p);
            } else if let Some(p) = gvfs_path(item) {
                // smb://, sftp:// and other GVFS mounts from the file
                // manager: use the local FUSE path GVFS provides, if any.
                files.push(p);
            }
        }
        g_strfreev(uris);
    }
    files
}
/// What Ctrl+V can open.
pub enum Pasted {
    Files(Vec<PathBuf>),
    Text(String),
}
/// Files copied in a file manager, or copied text.
pub fn pasted() -> Option<Pasted> {
    unsafe {
        let clipboard = gtk_clipboard_get(gdk_atom_intern(c"CLIPBOARD".as_ptr(), 0));
        let files = local_files(gtk_clipboard_wait_for_uris(clipboard));
        if !files.is_empty() {
            return Some(Pasted::Files(files));
        }
        let raw = gtk_clipboard_wait_for_text(clipboard);
        if raw.is_null() {
            return None;
        }
        let text = str_copy(raw).trim().to_owned();
        g_free(raw.cast());
        (!text.is_empty()).then_some(Pasted::Text(text))
    }
}
unsafe extern "C" fn response(w: Ptr, code: i32, d: Ptr) {
    unsafe {
        if code == -3 {
            let mut files = vec![];
            let list = gtk_file_chooser_get_filenames(w);
            let mut ptr = list;
            while !ptr.is_null() {
                let path = (*ptr).data;
                if !path.is_null() {
                    let bytes = CStr::from_ptr(path.cast()).to_bytes().to_owned();
                    files.push(PathBuf::from(OsString::from_vec(bytes)));
                    g_free(path);
                }
                ptr = (*ptr).next;
            }
            g_slist_free(list);
            emit(Action::Files(FILES[d as usize], files));
        }
        NATIVE.set(null_mut());
        gtk_native_dialog_destroy(w);
        g_object_unref(w);
    }
}
/// Logical GTK pixels. Keep the original compact toolbar for small windows.
unsafe extern "C" fn header_size(_: Ptr, allocation: *const Rect, _: Ptr) {
    // Changing visibility inside allocation leaves children at stale
    // coordinates when the full window is restored after playing music.
    let wide = unsafe { (*allocation).width >= 880 };
    if WIDE.replace(wide) != wide {
        emit(Action::WideHeader(wide));
    }
}

fn signal(w: Ptr, name: &CStr, cb: *const (), data: usize) {
    unsafe {
        g_signal_connect_data(w, name.as_ptr(), cb, data as Ptr, null_mut(), 0);
    }
}
pub struct Ui {
    builder: Ptr,
    timer: Cell<(u32, u32)>,
}
impl Drop for Ui {
    fn drop(&mut self) {
        unsafe {
            let dialog = NATIVE.replace(null_mut());
            if !dialog.is_null() {
                gtk_native_dialog_destroy(dialog);
                g_object_unref(dialog);
            }
            self.dismiss();
            if self.timer.get().0 != 0 {
                g_source_remove(self.timer.get().0);
            }
            gtk_widget_destroy(self.w("window"));
            g_object_unref(self.builder);
        }
    }
}
impl Ui {
    pub fn new() -> Result<Self, String> {
        unsafe {
            gtk_disable_setlocale();
            g_set_prgname(c"fio-player".as_ptr());
            g_set_application_name(c"Fio Player".as_ptr());
            if gtk_init_check(null_mut(), null_mut()) == 0 {
                return Err("Open Fio in a graphical desktop session.".into());
            }
            let settings = gtk_settings_get_default();
            if !settings.is_null() {
                g_object_set(
                    settings,
                    c"gtk-application-prefer-dark-theme".as_ptr(),
                    1i32,
                    c"gtk-recent-files-enabled".as_ptr(),
                    0i32,
                    null::<i8>(),
                );
            }
            let provider = gtk_css_provider_new();
            let css = include_str!("player.css");
            let mut err = null_mut();
            let loaded = gtk_css_provider_load_from_data(
                provider,
                css.as_ptr().cast(),
                css.len() as isize,
                &mut err,
            );
            if loaded != 0 {
                gtk_style_context_add_provider_for_screen(gdk_screen_get_default(), provider, 600);
            }
            g_object_unref(provider);
            if loaded == 0 {
                // A theme incompatibility should never make the player unusable.
                eprintln!("Fio: couldn't apply the desktop theme: {}", error(err));
                err = null_mut();
            }
            let builder = gtk_builder_new();
            let layout = include_str!("player.ui");
            #[cfg(target_os = "macos")]
            let layout = layout
                .replace("Alt+M or Shift+F10", "⌘, or ⌥M")
                // F1 and F11 are brightness and Show Desktop on a Mac.
                .replace("F1 for shortcuts", "? for shortcuts")
                .replace(">F or F11<", ">F or ⌃⌘F<")
                .replace("Ctrl+Shift+", "⇧⌘")
                .replace("Ctrl+wheel", "⌘+scroll")
                .replace("Ctrl+", "⌘");
            if gtk_builder_add_from_string(
                builder,
                layout.as_ptr().cast(),
                layout.len() as isize,
                &mut err,
            ) == 0
            {
                g_object_unref(builder);
                return Err(error(err));
            }
            name_controls(builder);
            let ui = Self {
                builder,
                timer: Cell::new((g_timeout_add(FAST, timer, null_mut()), FAST)),
            };
            super::dress::start(|id| ui.w(id));
            super::dress::queue_start(ui.w("queue_list"));
            for id in ["more", "marks", "captions"] {
                let scroll = gtk_scrolled_window_get_vadjustment(ui.w(&format!("{id}_scroll")));
                let stack = ui.w(&format!("{id}_stack"));
                // Tab keeps the focused control in view, and a new page
                // starts at its top.
                gtk_container_set_focus_vadjustment(stack, scroll);
                signal(
                    stack,
                    c"notify::visible-child",
                    to_top as *const (),
                    scroll as usize,
                );
                // The keyboard ring follows the tab that was clicked.
                let tabs = gtk_container_get_children(ui.w(&format!("{id}_tabs")));
                let mut node = tabs;
                while !node.is_null() {
                    signal((*node).data, c"toggled", follow_tab as *const (), 0);
                    node = (*node).next;
                }
                g_list_free(tabs);
            }
            let win = ui.w("window");
            gtk_window_set_icon_name(win, c"io.github.Nowalski.Fio".as_ptr());
            for (i, name) in CLICKS.iter().enumerate() {
                signal(ui.w(name), c"clicked", clicked as *const (), i);
                if *name == "compare" {
                    signal(ui.w("header_lab"), c"clicked", clicked as *const (), i);
                }
            }
            for (i, name) in COMBOS.iter().enumerate() {
                let w = ui.w(name);
                signal(w, c"changed", changed as *const (), i);
                let cells = gtk_cell_layout_get_cells(w);
                if !cells.is_null() {
                    g_object_set(
                        (*cells).data,
                        c"ellipsize".as_ptr(),
                        3i32,
                        c"max-width-chars".as_ptr(),
                        32i32,
                        null::<i8>(),
                    );
                    g_list_free(cells);
                }
            }
            for (i, name) in RANGES.iter().enumerate() {
                signal(ui.w(name), c"change-value", slide as *const (), i);
            }
            for name in [
                "queue", "more", "stream", "marks", "captions", "help", "search", "goto", "about",
            ] {
                let pop = ui.w(&format!("{name}_popup"));
                let anchor = match name {
                    "help" | "about" => "more",
                    "search" => "captions",
                    "goto" => "position",
                    _ => name,
                };
                gtk_popover_set_relative_to(pop, ui.w(anchor));
                signal(pop, c"closed", dismissed as *const (), 0);
            }
            signal(ui.w("address"), c"activate", connect as *const (), 0);
            signal(
                ui.w("goto_text"),
                c"activate",
                goto_activate as *const (),
                0,
            );
            signal(
                ui.w("position_box"),
                c"button-press-event",
                position_click as *const (),
                0,
            );
            signal(
                ui.w("note_text"),
                c"activate",
                note_activate as *const (),
                0,
            );
            signal(ui.w("note_text"), c"changed", note_changed as *const (), 0);
            signal(ui.w("cue_query"), c"changed", query_changed as *const (), 0);
            {
                let seek = ui.w("seek");
                // Pointer motion, leave and (smooth) scroll notifications.
                gtk_widget_add_events(seek, (1 << 2) | (1 << 13) | (1 << 21) | (1 << 23));
                signal(seek, c"motion-notify-event", seek_motion as *const (), 0);
                signal(seek, c"scroll-event", seek_scroll as *const (), 0);
                signal(seek, c"button-press-event", seek_press as *const (), 0);
                signal(seek, c"leave-notify-event", seek_leave as *const (), 0);
                let pop = ui.w("preview_popup");
                gtk_popover_set_relative_to(pop, seek);
                gtk_popover_set_modal(pop, 0);
            }
            signal(
                ui.w("queue_find"),
                c"changed",
                queue_changed as *const (),
                0,
            );
            signal(
                ui.w("cue_query"),
                c"activate",
                query_activate as *const (),
                0,
            );
            signal(win, c"delete-event", close as *const (), 0);
            {
                let scopes = ui.w("scopes_window");
                signal(
                    scopes,
                    c"delete-event",
                    gtk_widget_hide_on_delete as *const (),
                    0,
                );
                signal(scopes, c"key-press-event", key as *const (), 0);
                signal(scopes, c"key-release-event", key_up as *const (), 0);
                signal(scopes, c"focus-out-event", focus_out as *const (), 0);
                signal(
                    ui.w("scopes_area"),
                    c"draw",
                    super::scopes::draw as *const (),
                    0,
                );
            }
            signal(win, c"key-press-event", key as *const (), builder as usize);
            signal(win, c"size-allocate", header_size as *const (), 0);
            {
                signal(win, c"key-release-event", key_up as *const (), 0);
                signal(win, c"focus-out-event", focus_out as *const (), 0);
            }
            gtk_widget_add_events(win, (1 << 2) | (1 << 8) | (1 << 9) | (1 << 21) | (1 << 23));
            signal(win, c"motion-notify-event", motion as *const (), 0);
            signal(win, c"button-press-event", mouse as *const (), 0);
            signal(win, c"button-release-event", release as *const (), 0);
            FILMS.set(ui.w("films"));
            signal(win, c"scroll-event", scroll as *const (), 0);
            gtk_drag_dest_set(win, 7, null_mut(), 0, 2);
            gtk_drag_dest_add_uri_targets(win);
            signal(win, c"drag-data-received", dropped as *const (), 0);
            ui.bounds("volume", 0., 150., 1., 5.);
            ui.bounds("size", 50., 220., 5., 10.);
            ui.bounds("subpos", 10., 100., 1., 5.);
            ui.bounds("seek", 0., 1., 0.1, 0.5);
            ui.bounds("lab_divider", 0., 1., 0.01, 0.1);
            ui.bounds("bright", -30., 30., 1., 5.);
            gtk_scale_add_mark(ui.w("bright"), 0., 3, null());
            gtk_range_set_value(ui.w("lab_divider"), 0.5);
            gtk_scale_add_mark(ui.w("volume"), 100., 3, null());
            ui.choices(
                "aspect",
                &["Original", "16:9", "4:3", "2.39:1", "1:1", "9:16"],
                Some(0),
            );
            ui.choices(
                "speed",
                &[
                    "0.25×",
                    "0.5×",
                    "0.75×",
                    "Normal · 1×",
                    "1.25×",
                    "1.5×",
                    "1.75×",
                    "2×",
                    "3×",
                    "4×",
                ],
                Some(3),
            );
            gtk_widget_show(win);
            for signal in [1, 2, 15] {
                g_unix_signal_add(signal, asked_to_stop, null_mut());
            }
            // Nothing is preselected; Tab starts at the first control.
            gtk_window_set_focus(win, null_mut());
            Ok(ui)
        }
    }
    /// Shows or hides the mouse pointer over the player.
    pub fn pointer(&self, show: bool) {
        unsafe {
            let window = gtk_widget_get_window(self.w("window"));
            if window.is_null() {
                return;
            }
            let blank = if show {
                null_mut()
            } else {
                gdk_cursor_new_from_name(gdk_display_get_default(), c"none".as_ptr())
            };
            gdk_window_set_cursor(window, blank);
            if !blank.is_null() {
                g_object_unref(blank);
            }
        }
    }
    pub fn tooltip(&self, id: &str, text: &str) {
        unsafe { gtk_widget_set_tooltip_text(self.w(id), c(text).as_ptr()) }
    }
    pub fn w(&self, id: &str) -> Ptr {
        let item = unsafe { gtk_builder_get_object(self.builder, c(id).as_ptr()) };
        assert!(!item.is_null(), "missing GTK control: {id}");
        item
    }
    pub fn show(&self, id: &str, v: bool) {
        unsafe {
            gtk_widget_set_visible(self.w(id), v as i32);
        }
    }
    pub fn enable(&self, id: &str, v: bool) {
        // GTK closes a panel whose button is switched off, as happens for a
        // moment between two files. Not while someone types in it.
        let holds =
            || self.typing() && unsafe { gtk_popover_get_relative_to(POP.get()) } == self.w(id);
        if !v && holds() {
            return;
        }
        unsafe {
            gtk_widget_set_sensitive(self.w(id), v as i32);
        }
    }
    pub fn label(&self, id: &str, text: &str) {
        unsafe {
            let w = self.w(id);
            let val = c(text);
            if CStr::from_ptr(gtk_label_get_text(w)) != val.as_c_str() {
                gtk_label_set_text(w, val.as_ptr());
            }
        }
    }
    /// Screen readers present an alert when it shows, as Windows' live
    /// region announces Fio's notices.
    pub fn announce(&self, id: &str, text: &str) {
        unsafe {
            let acc = gtk_widget_get_accessible(self.w(id));
            if acc.is_null() {
                return;
            }
            const ATK_ROLE_ALERT: i32 = 2;
            const ATK_STATE_SHOWING: u64 = 23;
            atk_object_set_role(acc, ATK_ROLE_ALERT);
            atk_object_set_name(acc, c(text).as_ptr());
            atk_object_notify_state_change(acc, ATK_STATE_SHOWING, 1);
        }
    }
    /// Only when the text changes: GTK3 rebuilds the button's label (and
    /// relayouts the window) on every set, even with the same text.
    pub fn button_label(&self, id: &str, text: &str) {
        if super::dress::label(id, text) {
            return;
        }
        unsafe {
            let w = self.w(id);
            let val = c(text);
            let cur = gtk_button_get_label(w);
            if cur.is_null() || CStr::from_ptr(cur) != val.as_c_str() {
                gtk_button_set_label(w, val.as_ptr());
            }
            // Buttons that end in their state are drawn lit while it is on.
            let style = gtk_widget_get_style_context(w);
            let lit = text
                .rsplit_once(": ")
                .is_some_and(|(_, state)| state == "on" || state.starts_with("on ("));
            if lit {
                gtk_style_context_add_class(style, c"on".as_ptr());
            } else {
                gtk_style_context_remove_class(style, c"on".as_ptr());
            }
        }
    }
    /// Brings the window to the front (MPRIS Raise).
    pub fn present(&self) {
        unsafe { gtk_window_present(self.w("window")) }
    }
    pub fn title(&self, text: &str) {
        self.label("title", text);
        unsafe {
            gtk_window_set_title(self.w("window"), c(&format!("{text} · Fio")).as_ptr());
        }
    }
    pub fn icon(&self, id: &str, shape: &str, size: i32) {
        let image = self.w(&format!("{id}_icon"));
        unsafe { super::dress::icon(image, id, shape, size, false) }
    }
    /// Fills the queue's list and returns how many rows were left out.
    pub fn queue_list(
        &self,
        rows: Vec<(usize, String)>,
        playing: Option<usize>,
        empty: &str,
    ) -> usize {
        unsafe { super::dress::queue(self.w("queue_list"), rows, playing, empty) }
    }
    pub fn value(&self, id: &str, value: f64) {
        unsafe {
            gtk_range_set_value(self.w(id), value);
        }
    }
    pub fn bounds(&self, id: &str, lo: f64, hi: f64, step: f64, page: f64) {
        unsafe {
            let w = self.w(id);
            gtk_range_set_range(w, lo, hi);
            gtk_range_set_increments(w, step, page);
        }
    }
    pub fn marks(&self, at: impl Iterator<Item = f64>) {
        unsafe {
            let w = self.w("seek");
            gtk_scale_clear_marks(w);
            for s in at.take(100) {
                gtk_scale_add_mark(w, s, 2, null());
            }
        }
    }
    pub fn choices(&self, id: &str, items: &[impl AsRef<str>], active: Option<usize>) {
        let w = self.w(id);
        QUIET.set(true);
        unsafe {
            gtk_combo_box_text_remove_all(w);
            for s in items {
                gtk_combo_box_text_append_text(w, c(s.as_ref()).as_ptr());
            }
            gtk_combo_box_set_active(w, active.map_or(-1, |i| i as i32));
        }
        QUIET.set(false);
    }
    pub fn choose(&self, id: &str, i: usize) {
        QUIET.set(true);
        unsafe {
            gtk_combo_box_set_active(self.w(id), i as i32);
        }
        QUIET.set(false);
    }
    pub fn selection(&self, id: &str) -> Option<usize> {
        unsafe { gtk_combo_box_get_active(self.w(id)).try_into().ok() }
    }
    pub fn searching(&self) -> bool {
        let popup = POP.get();
        !popup.is_null() && popup == self.w("search_popup")
    }
    pub fn pop(&self, id: &str) {
        let target = self.w(&format!("{id}_popup"));
        self.dismiss();
        POP.set(target);
        self.toast_aside();
        unsafe {
            if matches!(id, "more" | "marks" | "captions" | "help") {
                // Menus under the title bar end above the playback bar; those
                // that grow up from it may cover the title. What doesn't fit
                // in a short window scrolls.
                let bars = if matches!(id, "more" | "help") {
                    205
                } else {
                    160
                };
                let room = gtk_widget_get_allocated_height(self.w("window")) - bars;
                gtk_scrolled_window_set_max_content_height(
                    self.w(&format!("{id}_scroll")),
                    room.max(180),
                );
            }
            if matches!(id, "queue" | "about") {
                // In the small music window GTK puts these beside their
                // button, where they may be as tall as the window.
                let tall = gtk_widget_get_allocated_height(self.w("window"));
                gtk_scrolled_window_set_max_content_height(
                    self.w(&format!("{id}_page")),
                    (tall - 165).max((tall - 40).min(260)),
                );
            }
            gtk_popover_popup(target);
            if id == "stream" {
                gtk_widget_grab_focus(self.w("address"));
            } else if id == "goto" {
                gtk_widget_grab_focus(self.w("goto_text"));
            } else if id == "search" {
                gtk_widget_grab_focus(self.w("cue_query"));
            } else if id == "queue" {
                super::dress::queue_focus(self.w("queue_list"), self.w("queue_scroll"));
            } else if id == "marks" && NOTE_FOCUS.replace(false) {
                gtk_widget_grab_focus(self.w("note_text"));
            } else if id == "more" && SLEEP_FOCUS.replace(false) {
                gtk_widget_grab_focus(self.w("sleep"));
            } else if matches!(id, "more" | "marks" | "captions") {
                // On the open tab; GTK would mark the first one.
                let list = gtk_container_get_children(self.w(&format!("{id}_tabs")));
                let mut node = list;
                while !node.is_null() {
                    if gtk_toggle_button_get_active((*node).data) != 0 {
                        gtk_widget_grab_focus((*node).data);
                    }
                    node = (*node).next;
                }
                g_list_free(list);
            }
        }
    }
    pub fn pop_note(&self) {
        NOTE_FOCUS.set(true);
        self.page("marks", "notes");
        self.pop("marks");
    }
    pub fn showing_marks(&self) -> bool {
        POP.get() == self.w("marks_popup")
    }
    pub fn focus_note(&self) {
        unsafe { gtk_widget_grab_focus(self.w("note_text")) }
    }
    /// How often the main loop wakes on its own: fast while a picture or
    /// sound moves, slow while the window only waits.
    pub fn pace(&self, busy: bool) {
        let ms = if busy { FAST } else { SLOW };
        let (old, now) = self.timer.get();
        if now != ms {
            unsafe {
                g_source_remove(old);
                self.timer.set((g_timeout_add(ms, timer, null_mut()), ms));
            }
        }
    }
    /// Wakes the main loop once more, after `wait`.
    pub fn wake_after(&self, wait: std::time::Duration) {
        if !WAKING.replace(true) {
            unsafe { g_timeout_add(wait.as_millis() as u32 + 1, one_wake, null_mut()) };
        }
    }
    /// The menu, with the Sleep timer focused (Z).
    pub fn pop_sleep(&self) {
        SLEEP_FOCUS.set(true);
        self.page("more", "playback");
        self.pop("more");
    }
    /// Chooses the tab a menu opens on.
    pub fn page(&self, id: &str, name: &str) {
        let stack = self.w(&format!("{id}_stack"));
        unsafe { gtk_stack_set_visible_child_name(stack, c(name).as_ptr()) }
    }
    /// Panels open over the middle and the right of the picture; a message
    /// moves to the left edge so the panel doesn't cover it.
    pub fn toast_aside(&self) {
        let aside = !POP.get().is_null();
        // GTK_ALIGN_START or GTK_ALIGN_CENTER.
        unsafe { gtk_widget_set_halign(self.w("toast"), if aside { 1 } else { 3 }) }
    }
    /// Keeps the decode readout below Frame Lab's A.
    pub fn decode_below(&self, tag: bool) {
        unsafe { gtk_widget_set_margin_top(self.w("decode_badge"), if tag { 52 } else { 14 }) }
    }
    pub fn dismiss(&self) {
        let p = POP.replace(null_mut());
        if !p.is_null() {
            unsafe {
                gtk_popover_popdown(p);
            }
        }
    }
    /// Shows a BGR0 timeline preview above the seek bar at `x`.
    pub fn preview_show(&self, w: i32, h: i32, bgr0: &[u8], time: &str, x: i32) {
        let row = w as usize * 4;
        if w < 2 || h < 2 || bgr0.len() < row * h as usize {
            return;
        }
        unsafe {
            // CAIRO_FORMAT_RGB24 is 32-bit BGRx on little-endian, like bgr0.
            let surface = cairo_image_surface_create(1, w, h);
            if cairo_surface_status(surface) != 0 {
                cairo_surface_destroy(surface);
                return;
            }
            cairo_surface_flush(surface);
            let stride = cairo_image_surface_get_stride(surface) as usize;
            let data = cairo_image_surface_get_data(surface).cast::<u8>();
            for (y, src) in bgr0.chunks_exact(row).take(h as usize).enumerate() {
                std::ptr::copy_nonoverlapping(src.as_ptr(), data.add(y * stride), row);
            }
            cairo_surface_mark_dirty(surface);
            gtk_image_set_from_surface(self.w("preview_image"), surface);
            cairo_surface_destroy(surface);
            let rect = Rect {
                x,
                y: 0,
                width: 1,
                height: 1,
            };
            let pop = self.w("preview_popup");
            gtk_popover_set_pointing_to(pop, &rect);
            // The frame replaces the seek bar's tooltip while it shows.
            gtk_widget_set_has_tooltip(self.w("seek"), 0);
            gtk_widget_show(pop);
        }
        self.label("preview_time", time);
    }
    /// The seek bar's tooltip names the time (and chapter) under the
    /// pointer when no frame preview covers it.
    pub fn seek_tip(&self, text: &str) {
        unsafe {
            let w = self.w("seek");
            let val = c(text);
            let old = gtk_widget_get_tooltip_text(w);
            let same = !old.is_null() && CStr::from_ptr(old) == val.as_c_str();
            g_free(old.cast());
            if !same {
                gtk_widget_set_tooltip_text(w, val.as_ptr());
                gtk_widget_trigger_tooltip_query(w);
            }
        }
    }
    pub fn preview_move(&self, x: i32, time: &str) {
        let rect = Rect {
            x,
            y: 0,
            width: 1,
            height: 1,
        };
        unsafe { gtk_popover_set_pointing_to(self.w("preview_popup"), &rect) };
        self.label("preview_time", time);
    }
    pub fn preview_hide(&self) {
        unsafe {
            gtk_widget_hide(self.w("preview_popup"));
            gtk_widget_set_has_tooltip(self.w("seek"), 1);
        }
    }
    pub fn busy(&self) -> bool {
        !POP.get().is_null()
            || !NATIVE.get().is_null()
            // Reaching a control by keyboard keeps the bars for a while, not
            // for the rest of the film.
            || (TABBED.get().is_some_and(|at| at.elapsed() < KEYBOARD_BARS)
                && unsafe {
                    let w = gtk_widget_get_toplevel(FILMS.get());
                    !gtk_window_get_focus(w).is_null() && gtk_window_get_focus_visible(w) != 0
                })
    }
    pub fn address(&self) -> String {
        self.entry("address")
    }
    pub fn entry(&self, id: &str) -> String {
        unsafe { str_copy(gtk_entry_get_text(self.w(id))) }
    }
    pub fn toggled(&self, id: &str) -> bool {
        unsafe { gtk_toggle_button_get_active(self.w(id)) != 0 }
    }
    pub fn keep_above(&self, above: bool) {
        unsafe {
            gtk_window_set_keep_above(self.w("window"), i32::from(above));
        }
    }
    pub fn clear_entry(&self, id: &str) {
        self.set_entry(id, "");
    }
    pub fn set_entry(&self, id: &str, text: &str) {
        let text = c(text);
        // Only the note field listens to its own changes through QUIET.
        let quiet = QUIET.replace(true);
        unsafe { gtk_entry_set_text(self.w(id), text.as_ptr()) }
        QUIET.set(quiet);
    }
    /// A panel is open and its text field has the keyboard.
    pub fn typing(&self) -> bool {
        !POP.get().is_null()
            && unsafe {
                let focus = gtk_window_get_focus(self.w("window"));
                !focus.is_null() && g_type_check_instance_is_a(focus, gtk_entry_get_type()) != 0
            }
    }
    pub fn clear_address(&self) {
        unsafe {
            gtk_entry_set_text(self.w("address"), c"".as_ptr());
        }
    }
    pub fn fullscreen(&self, on: bool) {
        unsafe {
            let w = self.w("window");
            if on {
                gtk_window_fullscreen(w)
            } else {
                gtk_window_unfullscreen(w)
            }
        }
    }
    /// Whether the window manager shows the window fullscreen now.
    pub fn window_fullscreen(&self) -> bool {
        const FULLSCREEN: i32 = 1 << 4;
        unsafe {
            let window = gtk_widget_get_window(self.w("window"));
            !window.is_null() && gdk_window_get_state(window) & FULLSCREEN != 0
        }
    }
    #[cfg(target_os = "linux")]
    pub fn wayland(&self) -> bool {
        unsafe {
            g_type_check_instance_is_a(gdk_display_get_default(), gdk_wayland_display_get_type())
                != 0
        }
    }
    #[cfg(not(target_os = "linux"))]
    pub fn wayland(&self) -> bool {
        false
    }
    pub fn untoggle(&self, id: &str) {
        unsafe { gtk_toggle_button_set_active(self.w(id), 0) }
    }
    /// An icon button whose meaning changes: its tooltip, and the name
    /// screen readers say (the tooltip without its key).
    pub fn name(&self, id: &str, tip: &str) {
        unsafe {
            let w = self.w(id);
            let val = c(tip);
            let old = gtk_widget_get_tooltip_text(w);
            let same = !old.is_null() && CStr::from_ptr(old) == val.as_c_str();
            g_free(old.cast());
            if same {
                return;
            }
            gtk_widget_set_tooltip_text(w, val.as_ptr());
            let name = tip.split("  ·  ").next().unwrap_or(tip);
            atk_object_set_name(gtk_widget_get_accessible(w), c(name).as_ptr());
        }
    }
    pub fn repeat(&self, on: bool) {
        unsafe {
            gtk_widget_set_name(
                self.w("repeat"),
                if on { c"repeat-on" } else { c"repeat-off" }.as_ptr(),
            );
            let image = self.w("repeat_icon");
            super::dress::icon(image, "repeat", crate::glyphs::REPEAT, 18, on);
            gtk_widget_set_tooltip_text(
                self.w("repeat"),
                if on {
                    c"Repeat on  ·  R to turn off"
                } else {
                    c"Repeat off  ·  R to turn on"
                }
                .as_ptr(),
            );
            // Screen readers keep the name taken at startup; say the state.
            atk_object_set_name(
                gtk_widget_get_accessible(self.w("repeat")),
                if on { c"Repeat on" } else { c"Repeat off" }.as_ptr(),
            );
        }
    }
    /// Starts beside `file`, the playing one, and offers its name for what is
    /// saved from it. `at` is the time on screen, for a frame.
    pub fn file_dialog(&self, op: &str, file: Option<&Path>, at: f64) {
        if !NATIVE.get().is_null() {
            return;
        }
        self.dismiss();
        let Some(i) = FILES.iter().position(|&n| n == op) else {
            return;
        };
        let (title, action, default) = match op {
            "folder" => (c"Open folder", 2, None),
            "append" => (c"Add to queue", 0, None),
            "save" => (c"Save queue", 1, Some(c"Fio.fioqueue")),
            "screenshot" => (c"Save current frame", 1, Some(c"Frame.png")),
            "add_sub" => (c"Open subtitle file", 0, None),
            "compare" => (c"Choose video B for Frame Lab", 0, None),
            "scene_import" => (c"Import scene markers", 0, None),
            "scene_export" => (c"Export scene markers", 1, Some(c"Fio scene markers.json")),
            "whisper_cli" => (c"Choose the whisper-cli program", 0, None),
            "whisper_model" => (c"Choose a whisper.cpp model (ggml-*.bin)", 0, None),
            "export_notes" => (c"Export review notes", 1, Some(c"Fio review notes.md")),
            "export_srt" => (c"Save generated subtitles", 1, Some(c"Subtitles.srt")),
            "add_audio" => (c"Add a separate audio file", 0, None),
            _ => (c"Open media", 0, None),
        };
        unsafe {
            let chooser = gtk_file_chooser_native_new(
                title.as_ptr(),
                self.w("window"),
                action,
                if action == 1 { c"Save" } else { c"Open" }.as_ptr(),
                c"Cancel".as_ptr(),
            );
            if chooser.is_null() {
                return;
            }
            let folder = file
                .filter(|_| !matches!(op, "whisper_cli" | "whisper_model"))
                .and_then(Path::parent)
                .and_then(|p| CString::new(p.as_os_str().as_bytes()).ok());
            if let Some(folder) = &folder {
                gtk_file_chooser_set_current_folder(chooser, folder.as_ptr());
            }
            let named = file
                .and_then(|p| super::model::export_name(op, p, at))
                .and_then(|name| CString::new(name).ok());
            if let Some(s) = named.as_deref().or(default) {
                gtk_file_chooser_set_do_overwrite_confirmation(chooser, 1);
                gtk_file_chooser_set_current_name(chooser, s.as_ptr());
            }
            gtk_file_chooser_set_select_multiple(chooser, matches!(op, "open" | "append") as i32);
            gtk_native_dialog_set_modal(chooser, 1);
            signal(chooser, c"response", response as *const (), i);
            NATIVE.set(chooser);
            gtk_native_dialog_show(chooser);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn dropped_uris_map_to_local_paths_only_when_gio_has_one() {
        let local = unsafe { super::gvfs_path(c"file:///tmp/fio%20clip.mkv".as_ptr()) };
        assert_eq!(
            local.as_deref(),
            Some(std::path::Path::new("/tmp/fio clip.mkv"))
        );
        let remote = unsafe { super::gvfs_path(c"https://example.invalid/clip.mkv".as_ptr()) };
        assert_eq!(remote, None);
    }
}
#[cfg(test)]
mod key_tests {
    #[test]
    fn only_other_alphabets_are_looked_up_again() {
        // Cyrillic shcha and Greek phi, then a Unicode keysym.
        for k in [0x6dd, 0x7f6, 0x0100_0531] {
            assert!(super::foreign(k));
        }
        // o, é, µ, Escape, F1, media Next.
        for k in [0x6f, 0xe9, 0xb5, 0xff1b, 0xffbe, 0x1008_ff17] {
            assert!(!super::foreign(k));
        }
    }
}
#[cfg(test)]
mod scroll_tests {
    #[test]
    fn touchpad_deltas_add_up_to_whole_notches() {
        let steps: i32 = (0..10).map(|_| super::smooth_notches(0.25)).sum();
        assert_eq!(steps, -2);
        // Turning back drops what was left over.
        assert_eq!(super::smooth_notches(-0.75), 0);
        assert_eq!(super::smooth_notches(-0.5), 1);
        assert_eq!(super::smooth_notches(3.0), -3);
    }
}
