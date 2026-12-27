//! Looks that GTK Builder can't describe: Fio's own line icons, menu rows
//! with an icon, a title and a one-line explanation, and the queue's list.
use super::ffi::*;
use crate::glyphs;
use std::{cell::RefCell, collections::HashMap, ffi::CString, ptr::null_mut};

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap()
}

const RESTING: u32 = 0xa9b9c7;
const LIT: u32 = 0x8dfcdd;
/// On the bright play button.
const DARK: u32 = 0x092328;

/// (button id, icon, one-line explanation). Titles come from player.ui.
const ROWS: &[(&str, &str, &str)] = &[
    (
        "deinterlace",
        glyphs::LINES,
        "Smooths comb lines, for this file only",
    ),
    (
        "dialogue",
        glyphs::SPEECH,
        "Lifts voices, evens out loud scenes",
    ),
    (
        "replay_gain",
        glyphs::AUDIO,
        "Plays tagged music at an even level",
    ),
    (
        "stereo",
        glyphs::AUDIO,
        "Mixes surround sound for two speakers",
    ),
    (
        "compare",
        glyphs::LAB,
        "Compares this video with another  ·  L",
    ),
    (
        "scopes",
        glyphs::SCOPES,
        "Parade, waveform and more  ·  Ctrl+I",
    ),
    (
        "decode",
        glyphs::SPEED,
        "Decoder, bitrate, frame rate  ·  I",
    ),
    (
        "screenshot",
        glyphs::CAMERA,
        "Saves the picture you see  ·  Ctrl+S",
    ),
    (
        "copy_frame",
        glyphs::COPY,
        "Puts the picture on the clipboard  ·  Ctrl+C",
    ),
    (
        "copy_time",
        glyphs::CLOCK,
        "Puts the playing time on the clipboard",
    ),
    (
        "reveal",
        glyphs::FOLDER,
        "Opens its folder with the file selected",
    ),
    ("pref_next", glyphs::QUEUE, "Goes on through the queue"),
    (
        "pref_resume",
        glyphs::JUMP,
        "Continues files where you stopped",
    ),
    (
        "pref_history",
        glyphs::CLOCK,
        "Keeps a list on this computer only",
    ),
    (
        "pref_skip_intros",
        glyphs::SKIP,
        "Once per file, when an intro starts",
    ),
    (
        "pref_skip_credits",
        glyphs::FORWARD,
        "Plays the next file when a credits chapter starts",
    ),
    (
        "pref_long_seek",
        glyphs::RIGHT,
        "Left and Right move 10 s, not 5",
    ),
    ("compact", glyphs::MINI, "A small window for music"),
    ("pin", glyphs::PIN, "Stays above other windows"),
    ("hwdec", glyphs::CHIP, HWDEC),
    ("help", glyphs::HELP, "Every key in one list  ·  F1"),
    (
        "update",
        glyphs::DOWNLOAD,
        "Asks GitHub, installs nothing by itself",
    ),
    ("about", glyphs::INFO, "Version, license and components"),
    ("queue_repeat", glyphs::REPEAT, "Starts over after the last"),
    ("about_license", glyphs::TEXT, "GNU GPL, version 3 or later"),
    (
        "about_parts",
        glyphs::CHAPTERS,
        "Libraries and their licenses",
    ),
    ("about_source", glyphs::GLOBE, "github.com/Nowalski/Fio"),
];
const HWDEC: &str = "Uses the graphics card when it can";

/// Images drawn once at startup. The play, mute and fullscreen buttons
/// change theirs later through [`icon`].
const ICONS: &[(&str, &str, i32)] = &[
    ("stream", glyphs::GLOBE, 18),
    ("queue", glyphs::QUEUE, 18),
    ("header_lab", glyphs::LAB, 18),
    ("more", glyphs::MENU, 18),
    ("prev", glyphs::BEGINNING, 18),
    ("back", glyphs::REWIND, 18),
    ("play", glyphs::PLAY, 20),
    ("forward", glyphs::FORWARD, 18),
    ("next", glyphs::SKIP, 18),
    ("repeat", glyphs::REPEAT, 18),
    ("mute", glyphs::SPEAKER, 18),
    ("marks", glyphs::BOOKMARK, 18),
    ("captions", glyphs::SUBTITLES, 18),
    ("full", glyphs::FULLSCREEN, 18),
];

struct Row {
    button: Ptr,
    title: Ptr,
    detail: Ptr,
    usual: String,
    /// The drawn switch; hidden on rows that open something.
    switch: Ptr,
}
#[derive(Default)]
struct Queue {
    rows: Vec<(usize, String)>,
    playing: Option<usize>,
}
thread_local! {
    static DRESSED: RefCell<HashMap<&'static str, Row>> = RefCell::new(HashMap::new());
    /// What the queue's list shows, so an unchanged queue isn't rebuilt.
    static SHOWN: RefCell<Queue> = RefCell::new(Queue::default());
    /// Each toolbar icon as last drawn, so a volume drag redraws nothing.
    static DRAWN: RefCell<HashMap<String, (String, bool)>> = RefCell::new(HashMap::new());
}

/// Shows a glyph in a GtkImage at the screen's real pixel size.
unsafe fn paint(image: Ptr, size: i32, draw: impl FnOnce(u32) -> Option<tiny_skia::Pixmap>) {
    unsafe {
        let scale = gtk_widget_get_scale_factor(image).clamp(1, 4);
        let side = size * scale;
        let Some(art) = draw(side as u32) else { return };
        // CAIRO_FORMAT_ARGB32: premultiplied like tiny-skia, but BGRA.
        let surface = cairo_image_surface_create(0, side, side);
        if cairo_surface_status(surface) != 0 {
            cairo_surface_destroy(surface);
            return;
        }
        cairo_surface_flush(surface);
        let stride = cairo_image_surface_get_stride(surface) as usize;
        let data = cairo_image_surface_get_data(surface).cast::<u8>();
        let row = side as usize * 4;
        for (y, line) in art.data().chunks_exact(row).enumerate() {
            for (x, px) in line.as_chunks::<4>().0.iter().enumerate() {
                let bgra = [px[2], px[1], px[0], px[3]];
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), data.add(y * stride + x * 4), 4);
            }
        }
        cairo_surface_mark_dirty(surface);
        cairo_surface_set_device_scale(surface, scale as f64, scale as f64);
        gtk_image_set_from_surface(image, surface);
        cairo_surface_destroy(surface);
    }
}

unsafe fn glyph(image: Ptr, shape: &str, size: i32, ink: u32) {
    unsafe {
        paint(image, size, |side| {
            let mut img = tiny_skia::Pixmap::new(side, side)?;
            let mid = side as f32 / 2.;
            glyphs::draw(&mut img, shape, mid, mid, side as f32, ink);
            Some(img)
        });
    }
}

/// Changes a toolbar button's picture.
pub unsafe fn icon(image: Ptr, id: &str, shape: &str, size: i32, lit: bool) {
    let ink = match (id, lit) {
        ("play", _) => DARK,
        (_, true) => LIT,
        _ => 0xdbe6ee,
    };
    let now = (shape.to_owned(), lit);
    if DRAWN.with_borrow(|all| all.get(id) == Some(&now)) {
        return;
    }
    DRAWN.with_borrow_mut(|all| all.insert(id.to_owned(), now));
    unsafe { glyph(image, shape, size, ink) }
}

unsafe fn text(parent: Ptr, words: &str, class: &std::ffi::CStr) -> Ptr {
    unsafe {
        let label = gtk_label_new(c(words).as_ptr());
        gtk_label_set_xalign(label, 0.);
        // PANGO_ELLIPSIZE_END
        gtk_label_set_ellipsize(label, 3);
        gtk_style_context_add_class(gtk_widget_get_style_context(label), class.as_ptr());
        gtk_box_pack_start(parent, label, 0, 0, 0);
        label
    }
}

/// Gives every toolbar button its icon and every menu row its full face.
pub unsafe fn start(find: impl Fn(&str) -> Ptr) {
    unsafe {
        for (id, shape, size) in ICONS {
            icon(find(&format!("{id}_icon")), id, shape, *size, false);
        }
        for id in ["about_icon", "start_mark"] {
            paint(find(id), 64, |side| Some(crate::art::mark(side, None)));
        }
        for &(id, shape, usual) in ROWS {
            let mut usual = usual.to_owned();
            if cfg!(target_os = "macos") {
                usual = usual.replace("Ctrl+", "⌘").replace("F1", "?");
            }
            let button = find(id);
            let old = gtk_button_get_label(button);
            let words = if old.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(old).to_string_lossy().into_owned()
            };
            let face = gtk_box_new(0, 11);
            let image = gtk_image_new();
            glyph(image, shape, 18, RESTING);
            gtk_box_pack_start(face, image, 0, 0, 0);
            let lines = gtk_box_new(1, 0);
            gtk_box_pack_start(face, lines, 1, 1, 0);
            let title = text(lines, "", c"rowtitle");
            let detail = text(lines, &usual, c"rowdetail");
            let switch = gtk_image_new();
            gtk_box_pack_start(face, switch, 0, 0, 0);
            // The second line says it already; a tooltip hid the next row.
            gtk_widget_set_tooltip_text(button, std::ptr::null());
            // Drops the button's plain label.
            let plain = gtk_bin_get_child(button);
            if !plain.is_null() {
                gtk_container_remove(button, plain);
            }
            gtk_container_add(button, face);
            gtk_widget_show_all(face);
            gtk_widget_hide(switch);
            let row = Row {
                button,
                title,
                detail,
                usual,
                switch,
            };
            DRESSED.with_borrow_mut(|all| all.insert(id, row));
            label(id, &words);
        }
    }
}

/// Splits "Title: on (detail)" into its parts. `None` when the text carries
/// no switch state.
fn parts(words: &str) -> (&str, Option<bool>, Option<&str>) {
    let Some((title, state)) = words.rsplit_once(": ") else {
        return (words, None, None);
    };
    let (word, more) = match state.split_once(" (") {
        Some((word, more)) => (word, more.strip_suffix(')')),
        None => (state, None),
    };
    match word {
        "on" => (title, Some(true), more),
        "off" => (title, Some(false), more),
        _ => (words, None, None),
    }
}

/// Sets a menu row's text and switch. False if `id` is a plain button.
pub fn label(id: &str, words: &str) -> bool {
    DRESSED.with_borrow(|rows| {
        let Some(row) = rows.get(id) else {
            return false;
        };
        let (title, on, more) = parts(words);
        unsafe {
            gtk_label_set_text(row.title, c(title).as_ptr());
            let detail = more.map_or(row.usual.clone(), |m| {
                let mut line = m.chars();
                let first = line.next().map(|l| l.to_uppercase().to_string());
                format!("{}{}", first.unwrap_or_default(), line.as_str())
            });
            gtk_label_set_text(row.detail, c(&detail).as_ptr());
            // The switch is only drawn, so say its state to screen readers.
            atk_object_set_name(gtk_widget_get_accessible(row.button), c(words).as_ptr());
            if let Some(on) = on {
                paint(row.switch, 34, |side| {
                    let s = side as f32 / 34.;
                    let mut img = tiny_skia::Pixmap::new(side, side)?;
                    glyphs::switch(&mut img, 0., 8. * s, s, on, true);
                    Some(img)
                });
                gtk_widget_show(row.switch);
            }
        }
        true
    })
}

/// Rows drawn at once. A longer queue shows the part around the playing
/// file; its search finds the rest.
const MOST: usize = 400;

/// The slice of `len` rows to draw so that `playing` is among them.
fn window(len: usize, playing: Option<usize>) -> std::ops::Range<usize> {
    let first = playing
        .unwrap_or(0)
        .saturating_sub(MOST / 4)
        .min(len.saturating_sub(MOST));
    first..(first + MOST).min(len)
}

unsafe extern "C" fn chosen(_: Ptr, row: Ptr, _: Ptr) {
    let at = unsafe { gtk_list_box_row_get_index(row) };
    let shown = SHOWN.with_borrow(|q| q.rows.get(at as usize).map(|r| r.0));
    if let Some(i) = shown {
        super::ui::emit_action(super::ui::Action::Select("items", i));
    }
}
unsafe extern "C" fn removed(_: Ptr, i: Ptr) {
    super::ui::emit_action(super::ui::Action::Select("queue_remove", i as usize));
}

pub unsafe fn queue_start(list: Ptr) {
    unsafe {
        gtk_list_box_set_selection_mode(list, 0);
        g_signal_connect_data(
            list,
            c"row-activated".as_ptr(),
            chosen as *const (),
            null_mut(),
            null_mut(),
            0,
        );
    }
}

/// Fills the queue's list. `rows` holds queue positions and titles;
/// `playing` is the queue position of the open file. `empty` is said when
/// there is nothing to list. Returns how many rows didn't fit.
pub unsafe fn queue(
    list: Ptr,
    rows: Vec<(usize, String)>,
    playing: Option<usize>,
    empty: &str,
) -> usize {
    let at = playing.and_then(|p| rows.iter().position(|r| r.0 == p));
    let part = window(rows.len(), at);
    let left = rows.len() - part.len();
    let rows = rows[part].to_vec();
    let same = SHOWN.with_borrow(|q| q.rows == rows && q.playing == playing && !rows.is_empty());
    if same {
        return left;
    }
    unsafe {
        loop {
            let old = gtk_list_box_get_row_at_index(list, 0);
            if old.is_null() {
                break;
            }
            gtk_widget_destroy(old);
        }
        if rows.is_empty() {
            let line = gtk_label_new(c(empty).as_ptr());
            gtk_style_context_add_class(gtk_widget_get_style_context(line), c"none".as_ptr());
            gtk_list_box_insert(list, line, -1);
            let row = gtk_list_box_get_row_at_index(list, 0);
            gtk_list_box_row_set_activatable(row, 0);
            gtk_widget_set_sensitive(row, 0);
        }
        for (i, title) in &rows {
            let here = playing == Some(*i);
            let face = gtk_box_new(0, 9);
            if here {
                let image = gtk_image_new();
                glyph(image, glyphs::PLAY, 13, LIT);
                gtk_widget_set_size_request(image, 24, -1);
                gtk_box_pack_start(face, image, 0, 0, 0);
            } else {
                let number = gtk_label_new(c(&(i + 1).to_string()).as_ptr());
                gtk_label_set_width_chars(number, 3);
                gtk_label_set_xalign(number, 1.);
                gtk_style_context_add_class(gtk_widget_get_style_context(number), c"rank".as_ptr());
                gtk_box_pack_start(face, number, 0, 0, 0);
            }
            let name = gtk_label_new(c(title).as_ptr());
            gtk_label_set_xalign(name, 0.);
            gtk_label_set_ellipsize(name, 2);
            gtk_widget_set_tooltip_text(name, c(title).as_ptr());
            gtk_box_pack_start(face, name, 1, 1, 0);
            let cross = gtk_button_new();
            let image = gtk_image_new();
            glyph(image, glyphs::CROSS, 14, RESTING);
            gtk_container_add(cross, image);
            let tip = "Remove from the queue. The file itself is not deleted.";
            gtk_widget_set_tooltip_text(cross, c(tip).as_ptr());
            atk_object_set_name(
                gtk_widget_get_accessible(cross),
                c(&format!("Remove {title} from the queue")).as_ptr(),
            );
            gtk_style_context_add_class(gtk_widget_get_style_context(cross), c"cross".as_ptr());
            g_signal_connect_data(
                cross,
                c"clicked".as_ptr(),
                removed as *const (),
                *i as Ptr,
                null_mut(),
                0,
            );
            gtk_box_pack_start(face, cross, 0, 0, 0);
            gtk_list_box_insert(list, face, -1);
            if here {
                let row = gtk_widget_get_parent(face);
                atk_object_set_name(
                    gtk_widget_get_accessible(row),
                    c(&format!("Now playing: {title}")).as_ptr(),
                );
                gtk_style_context_add_class(gtk_widget_get_style_context(row), c"here".as_ptr());
            }
        }
        gtk_widget_show_all(list);
    }
    SHOWN.with_borrow_mut(|q| *q = Queue { rows, playing });
    left
}

/// Puts the keyboard on the playing file, which also scrolls to it.
pub unsafe fn queue_focus(list: Ptr, scroll: Ptr) {
    let at = SHOWN.with_borrow(|q| q.rows.iter().position(|r| Some(r.0) == q.playing));
    let Some(at) = at else { return };
    unsafe {
        gtk_container_set_focus_vadjustment(list, gtk_scrolled_window_get_vadjustment(scroll));
        let row = gtk_list_box_get_row_at_index(list, at as i32);
        if !row.is_null() {
            gtk_widget_grab_focus(row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_text_splits_into_title_switch_and_detail() {
        assert_eq!(
            parts("Hardware decoding: on (vaapi-copy)"),
            ("Hardware decoding", Some(true), Some("vaapi-copy"))
        );
        assert_eq!(
            parts("Longer arrow-key seeks (10 s): off"),
            ("Longer arrow-key seeks (10 s)", Some(false), None)
        );
        assert_eq!(parts("Check for updates").1, None);
        // A colon that isn't a switch stays in the title.
        assert_eq!(parts("Note: later").0, "Note: later");
    }

    #[test]
    fn long_queues_draw_the_part_with_the_playing_file() {
        assert_eq!(window(3, Some(2)), 0..3);
        assert_eq!(window(0, None), 0..0);
        assert_eq!(window(5000, None), 0..MOST);
        for at in [0, 99, 101, 2500, 4999] {
            let part = window(5000, Some(at));
            assert!(part.contains(&at) && part.len() == MOST, "{at}: {part:?}");
        }
    }

    #[test]
    fn every_row_and_icon_exists_in_the_layout() {
        let ui = include_str!("player.ui");
        for id in ROWS.iter().map(|r| r.0) {
            assert!(ui.contains(&format!("id=\"{id}\"")), "{id}");
        }
        for id in ICONS.iter().map(|r| r.0) {
            assert!(ui.contains(&format!("id=\"{id}_icon\"")), "{id}");
        }
    }
}
