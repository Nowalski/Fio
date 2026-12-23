//! Video scopes for the GTK shell: RGB parade, waveform, vectorscope and
//! RGB histogram in a separate window (Ctrl+I). Measurement and plotting are
//! the Windows player's (`crate::scopes`); only the presentation differs.
//! Samples come from libmpv's in-memory scaled picture, never the desktop,
//! and nothing is saved.
use super::{Desktop, ffi::*, model::clock};
use crate::scopes::{Frame, SIDE, Worker};
use std::{
    ffi::CStr,
    ptr::null_mut,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Two plots across, two down.
const QUAD: usize = SIDE * 2;
/// At most about seven samples a second; scopes are not meant to keep up
/// with every movie frame.
const INTERVAL: Duration = Duration::from_millis(150);

/// The composed picture painted by the drawing area's `draw` handler.
static IMAGE: Mutex<Option<Vec<u32>>> = Mutex::new(None);

#[derive(Default)]
pub(super) struct ScopeState {
    worker: Option<Worker>,
    waiting: bool,
    last: Option<Instant>,
    /// Paints and position when the paused picture was last sampled.
    still: Option<(u64, u64)>,
    /// When the HDR row was last brought up to date.
    hdr: Option<Instant>,
}

/// Titles, in the order `compose` places the plots.
const TITLES: [&CStr; 4] = [c"RGB parade", c"Waveform", c"Vectorscope", c"RGB histogram"];
/// Space between two plots, and above each for its title.
const GAP: f64 = 14.;
const TITLE: f64 = 22.;

/// Parade and waveform on top, vectorscope and histogram below. Plot
/// pixels are 0x00RRGGBB; Cairo's ARGB32 needs an opaque alpha.
/// With a source measurement of this paused frame, the waveform and
/// histogram show source PQ (0 to 10,000 nits), as on Windows.
pub(super) fn compose(frame: &Frame, source: Option<&crate::source_pq::Frame>) -> Vec<u32> {
    let mut out = vec![0xff00_0000; QUAD * QUAD];
    for (i, plot) in frame.plots.iter().enumerate() {
        let plot = match (i, source) {
            (1, Some(f)) if f.waveform.len() == SIDE * SIDE => &f.waveform,
            (3, Some(f)) if f.histogram.len() == SIDE * SIDE => &f.histogram,
            _ => plot,
        };
        let (ox, oy) = ((i % 2) * SIDE, (i / 2) * SIDE);
        for y in 0..SIDE {
            let row = &plot[y * SIDE..(y + 1) * SIDE];
            let at = (oy + y) * QUAD + ox;
            for (dst, src) in out[at..at + SIDE].iter_mut().zip(row) {
                *dst = 0xff00_0000 | src;
            }
        }
    }
    out
}

fn describe(frame: &Frame) -> String {
    let mut text = format!(
        "At {}   ·   mean luma {}   ·   peak {}",
        clock(frame.at),
        frame.mean,
        frame.peak
    );
    if !frame.decoded_format.is_empty() {
        text.push_str(&format!("   ·   {}", frame.decoded_format));
    }
    let levels: Vec<String> = [
        ("MaxCLL", frame.max_cll),
        ("MaxFALL", frame.max_fall),
        ("Mastering peak", frame.mastering_peak),
    ]
    .into_iter()
    .filter_map(|(name, v)| v.map(|v| format!("{name} {v} cd/m²")))
    .collect();
    if !levels.is_empty() {
        text.push('\n');
        text.push_str(&levels.join("   ·   "));
    }
    text
}

/// GTK `draw` handler for the scopes drawing area.
pub(super) unsafe extern "C" fn draw(area: Ptr, cr: Ptr, _: Ptr) -> i32 {
    let Ok(image) = IMAGE.lock() else {
        return 0;
    };
    let Some(pixels) = image.as_ref() else {
        return 0;
    };
    unsafe {
        let surface = cairo_image_surface_create(0, QUAD as i32, QUAD as i32);
        if cairo_surface_status(surface) != 0 {
            cairo_surface_destroy(surface);
            return 0;
        }
        cairo_surface_flush(surface);
        let stride = cairo_image_surface_get_stride(surface) as usize / 4;
        let data = cairo_image_surface_get_data(surface).cast::<u32>();
        for y in 0..QUAD {
            std::ptr::copy_nonoverlapping(pixels[y * QUAD..].as_ptr(), data.add(y * stride), QUAD);
        }
        cairo_surface_mark_dirty(surface);
        let w = gtk_widget_get_allocated_width(area).max(1) as f64;
        let h = gtk_widget_get_allocated_height(area).max(1) as f64;
        let side = ((w - GAP) / 2.).min((h - GAP) / 2. - TITLE).max(1.);
        let scale = side / SIDE as f64;
        let left = ((w - GAP) / 2. - side).max(0.);
        let top = ((h - GAP) / 2. - TITLE - side).max(0.);
        cairo_select_font_face(cr, c"sans-serif".as_ptr(), 0, 1);
        cairo_set_font_size(cr, 12.);
        for (i, title) in TITLES.iter().enumerate() {
            let (column, row) = ((i % 2) as f64, (i / 2) as f64);
            let x = left + column * (side + GAP);
            let y = top + row * (side + TITLE + GAP) + TITLE;
            cairo_set_source_rgba(cr, 0.55, 0.93, 0.83, 1.);
            cairo_move_to(cr, x + 1., y - 8.);
            cairo_show_text(cr, title.as_ptr());
            cairo_save(cr);
            cairo_rectangle(cr, x, y, side, side);
            cairo_clip(cr);
            cairo_translate(cr, x, y);
            cairo_scale(cr, scale, scale);
            let at = SIDE as f64;
            cairo_set_source_surface(cr, surface, -column * at, -row * at);
            cairo_paint(cr);
            cairo_restore(cr);
        }
        cairo_surface_destroy(surface);
    }
    1
}

impl Desktop {
    pub(super) fn scopes_visible(&self) -> bool {
        unsafe { gtk_widget_get_visible(self.ui.w("scopes_window")) != 0 }
    }

    pub(super) fn scopes_toggle(&mut self) {
        let window = self.ui.w("scopes_window");
        if self.scopes_visible() {
            unsafe { gtk_widget_hide(window) };
            self.scopes_stop();
            return;
        }
        if let Ok(mut image) = IMAGE.lock() {
            *image = None;
        }
        self.ui.label(
            "scopes_info",
            "Waiting for a picture from the playing video…",
        );
        unsafe { gtk_widget_show(window) };
        self.scopes.worker = Worker::start(|| unsafe { g_main_context_wakeup(null_mut()) });
        self.scopes.waiting = false;
        self.scopes.last = None;
        self.scopes.still = None;
    }

    /// The overlay for the paused picture changed: compose it again.
    pub(super) fn scopes_refresh(&mut self) {
        self.scopes.still = None;
    }

    /// Takes old plots off the screen.
    fn scopes_blank(&self) {
        if IMAGE.lock().is_ok_and(|mut image| image.take().is_some()) {
            unsafe { gtk_widget_queue_draw(self.ui.w("scopes_area")) };
        }
    }

    fn scopes_stop(&mut self) {
        self.scopes = ScopeState::default();
        self.hdr_stop();
        if let Ok(mut image) = IMAGE.lock() {
            *image = None;
        }
    }

    /// Polled by the main loop: show finished plots, then ask for the next
    /// sample when the window is open and the picture can be read.
    pub(super) fn scopes_poll(&mut self) {
        if self.scopes.worker.is_none() {
            return;
        }
        if !self.scopes_visible() {
            // Closed with the window's own close button.
            self.scopes_stop();
            return;
        }
        // Every pass of the main loop comes here; mpv is asked at most as
        // often as the clock ticks.
        let due = self.scopes.hdr.is_none_or(|t| t.elapsed() >= super::TICK);
        if due {
            self.scopes.hdr = Some(Instant::now());
        }
        self.hdr_poll(due);
        let worker = self.scopes.worker.as_ref().expect("checked above");
        match worker.results.try_recv() {
            Ok(Some(frame)) => {
                self.scopes.waiting = false;
                let source = self.hdr_current();
                if let Ok(mut image) = IMAGE.lock() {
                    *image = Some(compose(&frame, source));
                }
                let mut text = describe(&frame);
                if source.is_some() {
                    text.push_str(
                        "\nWaveform and histogram: source PQ, 0 to 10,000 nits (log count).",
                    );
                }
                self.ui.label("scopes_info", &text);
                unsafe { gtk_widget_queue_draw(self.ui.w("scopes_area")) };
                worker.recycle(frame);
            }
            Ok(None) => {
                self.scopes.waiting = false;
                // Nothing came back: try a paused picture again.
                self.scopes.still = None;
                let side = |name| self.player.number(name).unwrap_or(0.);
                let (w, h) = (side("osd-width"), side("osd-height"));
                if w * h > crate::scopes::MAX_VIEW_PIXELS as f64 {
                    self.scopes_blank();
                    self.ui.label(
                        "scopes_info",
                        "Reduce the video window to 9 megapixels or less to measure it.",
                    );
                }
            }
            Err(_) => {}
        }
        let readable = self.loaded && self.tracks.video && !self.live;
        if !readable {
            self.scopes_blank();
            self.ui.label(
                "scopes_info",
                "Scopes need a playing local video. Streams, stills and audio aren't measured.",
            );
            return;
        }
        if self.scopes.waiting || self.scopes.last.is_some_and(|t| t.elapsed() < INTERVAL) {
            return;
        }
        // A paused picture is measured again only after it was drawn again
        // (a seek, zoom, look, subtitle or size change).
        let still = self
            .paused
            .then(|| (self.surface.draws(), self.position.to_bits()));
        if still.is_some() && still == self.scopes.still {
            return;
        }
        self.scopes.still = still;
        self.scopes.last = Some(Instant::now());
        self.scopes.waiting = true;
        worker.request().submit(Some(&self.player));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_places_each_plot_in_its_corner_with_opaque_alpha() {
        let plots: [Vec<u32>; 4] =
            std::array::from_fn(|i| vec![0x10_0000 * (i as u32 + 1); SIDE * SIDE]);
        let frame = Frame::for_test(plots);
        let out = compose(&frame, None);
        assert_eq!(out.len(), QUAD * QUAD);
        assert_eq!(out[0], 0xff10_0000);
        assert_eq!(out[SIDE], 0xff20_0000);
        assert_eq!(out[SIDE * QUAD], 0xff30_0000);
        assert_eq!(out[QUAD * QUAD - 1], 0xff40_0000);
    }
}
