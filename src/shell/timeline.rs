//! A duration-normalized timeline view. Timeline magnification is separate
//! from picture magnification and never changes the source or player clock.
use super::*;

const MIN_SECONDS: f64 = 0.25;
const MAX_ZOOM: f64 = 256.;
const WHEEL_FACTOR: f64 = 1.65;
const MARK_INK: u32 = 0xb6acff;
const RANGE_INK: u32 = 0x6f61a5;

#[derive(Clone, Copy, Debug)]
pub(super) struct Timeline {
    left: f64,
    span: f64,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { left: 0., span: 1. }
    }
}

impl Timeline {
    pub(super) fn zoomed(self) -> bool {
        self.span < 1.
    }
    fn limits(self, duration: f64) -> (f64, f64) {
        (duration * self.left, duration * (self.left + self.span))
    }
    fn at(self, fraction: f64, duration: f64) -> f64 {
        (self.left + self.span * fraction.clamp(0., 1.)) * duration
    }
    fn fraction(self, seconds: f64, duration: f64) -> f64 {
        if duration > 0. {
            (seconds / duration - self.left) / self.span
        } else {
            0.
        }
    }
    fn minimum(duration: f64) -> f64 {
        (MIN_SECONDS / duration).clamp(1. / MAX_ZOOM, 1.)
    }
    fn zoom(&mut self, anchor: f64, ticks: f64, duration: f64) -> bool {
        if !(duration > 0. && duration.is_finite() && ticks.is_finite() && anchor.is_finite()) {
            return false;
        }
        let amount = ticks.clamp(-16., 16.);
        let span = (self.span / WHEEL_FACTOR.powf(amount)).clamp(Self::minimum(duration), 1.);
        if (span - self.span).abs() < 0.00000001 {
            return false;
        }
        let anchor = anchor.clamp(0., 1.);
        self.left = (self.left + (self.span - span) * anchor).clamp(0., 1. - span);
        self.span = span;
        true
    }
    fn shift(&mut self, ticks: f64) -> bool {
        if !ticks.is_finite() || !self.zoomed() {
            return false;
        }
        let left =
            (self.left + self.span * ticks.clamp(-16., 16.) * 0.25).clamp(0., 1. - self.span);
        let changed = (self.left - left).abs() > 0.00000001;
        self.left = left;
        changed
    }
}

/// Display time is derived from media advances, not cache length or wall time.
/// A timestamp reset starts a new input epoch without sending the display back.
#[derive(Default)]
pub(super) struct LiveClock {
    last: Option<f64>,
    played: f64,
}
impl LiveClock {
    pub(super) fn observe(&mut self, position: f64, running: bool) -> bool {
        if !position.is_finite() || position < 0. {
            return false;
        }
        let shown = self.played as u64;
        match self.last {
            None => self.last = Some(position),
            Some(last) => {
                let advance = position - last;
                if running && (0. ..=2.).contains(&advance) {
                    self.played += advance;
                }
                // Ignore small backwards timestamp jitter rather than count
                // it again on recovery. Rebase on a true discontinuity.
                if !running || advance >= 0. || advance < -0.5 {
                    self.last = Some(position);
                }
            }
        }
        self.played as u64 != shown
    }
    pub(super) fn played(&self) -> f64 {
        self.played
    }
    fn label(&self) -> String {
        format!("{} elapsed", stamp(self.played, false))
    }
}

impl App {
    pub(super) fn seek_span(&self) -> Option<f64> {
        let d = self.state.duration;
        (d.is_finite()
            && d > 0.
            && (self.stream.is_none() || self.state.network.is_some_and(|n| n.can_scrub())))
        .then_some(d)
    }
    pub(super) fn live_timeline(&self) -> bool {
        self.loaded
            && self.stream.is_some()
            && self.state.network.is_some()
            && self.seek_span().is_none()
    }
    pub(super) fn rejoining_live(&self) -> bool {
        self.loading && self.stream.is_some() && self.rejoin_pause.is_some()
    }
    pub(super) fn can_rejoin_live(&self) -> bool {
        self.live_timeline() && !self.loading && !self.dead && !self.closing
    }
    pub(super) fn live_action_rect(&self) -> Option<(i32, i32, i32, i32, bool)> {
        let (x, y, span) = self.timeline();
        if span < 275 || !(self.live_timeline() || self.rejoining_live()) {
            return None;
        }
        Some((x + span - 111, y - 13, 111, 26, self.can_rejoin_live()))
    }
    pub(super) fn live_time_label(&self) -> String {
        self.live_clock.label()
    }
    pub(super) fn timeline_enabled(&self) -> bool {
        self.loaded && !self.info.still && self.seek_span().is_some()
    }
    pub(super) fn timeline_hit(&self, x: i32, y: i32) -> bool {
        let (tx, ty, tw) = self.timeline();
        self.timeline_enabled()
            && (self.full.is_none() || self.hud_contains(x, y))
            && (tx - 6..=tx + tw + 6).contains(&x)
            && (y - ty).abs() <= 15
    }
    pub(super) fn timeline_at(&self, x: i32) -> f64 {
        let (left, _, len) = self.timeline();
        let fraction = f64::from(x - left) / f64::from(len.max(1));
        self.time_view.at(fraction, self.state.duration)
    }
    pub(super) fn timeline_target(&self, point: Option<POINT>) -> f64 {
        if let Some(mut pt) = point {
            unsafe {
                ScreenToClient(self.hwnd, &mut pt);
            }
            let (x, y) = (dp(pt.x, self.dpi), dp(pt.y, self.dpi));
            if self.timeline_hit(x, y) {
                return self.timeline_at(x);
            }
        }
        self.state.position
    }
    pub(super) fn timeline_wheel(&mut self, x: i32, delta: f64, pan: bool) {
        if self.drag.is_some() {
            return;
        }
        let (left, _, len) = self.timeline();
        let anchor = f64::from(x - left) / f64::from(len.max(1));
        if self.change_timeline(|v, duration| {
            if pan {
                v.shift(-delta)
            } else {
                v.zoom(anchor, delta, duration)
            }
        }) {
            let t = self.timeline_at(x);
            self.preview_hover(x, t);
            self.hover = Some(t);
            self.footer();
        }
    }
    fn change_timeline(&mut self, f: impl FnOnce(&mut Timeline, f64) -> bool) -> bool {
        self.timeline_enabled() && f(&mut self.time_view, self.state.duration)
    }
    pub(super) fn timeline_reset(&mut self) {
        self.preview_cancel(false);
        self.time_view = Timeline::default();
        self.hover = None;
        self.footer();
    }
    pub(super) fn timeline_loop_start(&mut self, at: f64) {
        if self.timeline_enabled() && at.is_finite() {
            let at = at.clamp(0., self.state.duration);
            self.mark = (Some(at), None);
            self.set("ab-loop-b", "no");
            self.set("ab-loop-a", &format!("{at:.7}"));
            self.notify(format!("Loop start set at {}", stamp(at, true)));
            self.footer();
        }
    }
    fn min_loop_span(&self) -> f64 {
        if self.info.fps > 0. && self.info.motion_video() {
            (1. / self.info.fps).clamp(0.004, self.state.duration.max(0.004))
        } else {
            0.02
        }
    }
    pub(super) fn timeline_loop_end(&mut self, at: f64) {
        if !self.timeline_enabled() || !at.is_finite() {
            return;
        }
        let at = at.clamp(0., self.state.duration);
        if self
            .mark
            .0
            .is_some_and(|start| at - start + 0.00001 >= self.min_loop_span())
        {
            self.mark.1 = Some(at);
            self.set("ab-loop-b", &format!("{at:.7}"));
            self.notify(format!("Loop end set at {}", stamp(at, true)));
            self.footer();
        } else {
            self.notify("Choose an end farther after the loop start.");
        }
    }
    pub(super) fn timeline_clear_loop(&mut self) {
        self.mark = (None, None);
        self.set("ab-loop-a", "no");
        self.set("ab-loop-b", "no");
        self.footer();
    }
    pub(super) fn timeline_commands(&self, target: f64) -> Vec<popup::Item> {
        let ready = self.timeline_enabled();
        let d = self.state.duration;
        let zoomed = self.time_view.zoomed();
        let in_ok = self
            .mark
            .0
            .is_some_and(|from| target - from + 0.00001 >= self.min_loop_span());
        let row = |id, label: &str, active| (id, label.into(), active, false);
        let sep = || (0, String::new(), false, false);
        vec![
            row(TL_GO, &format!("Jump to {}", stamp(target, true)), ready),
            row(
                CHAPTERS,
                "Chapters  >\tCtrl+J",
                !self.info.chapters.is_empty(),
            ),
            row(
                BOOKMARK_ADD,
                "Bookmark this time",
                self.local_viewing() && !self.private,
            ),
            row(
                BOOKMARKS_MENU,
                "Saved bookmarks  ›",
                self.local_viewing() && !self.private,
            ),
            sep(),
            row(
                TL_ZOOM_IN,
                "Zoom in around this time",
                ready && self.time_view.span > Timeline::minimum(d),
            ),
            row(TL_ZOOM_OUT, "Zoom out", ready && zoomed),
            row(
                TL_PAN_BACK,
                "Pan earlier",
                ready && self.time_view.left > 0.,
            ),
            row(
                TL_PAN_FWD,
                "Pan later",
                ready && self.time_view.left + self.time_view.span < 0.99999999,
            ),
            row(TL_RESET, "Reset timeline zoom\tCtrl+0", ready && zoomed),
            sep(),
            row(TL_MARK_START, "Set loop start here", ready),
            row(TL_MARK_END, "Set loop end here", ready && in_ok),
            row(
                TL_PLAY_LOOP,
                "Play selected loop",
                ready && self.mark.1.is_some() && self.compare.is_none(),
            ),
            row(REMOVE_LOOP, "Clear loop markers", self.mark.0.is_some()),
            sep(),
            (
                PREVIEW_TOGGLE,
                "Show thumbnail previews".into(),
                true,
                self.settings.timeline_previews,
            ),
        ]
    }
    pub(super) fn timeline_command(&mut self, id: usize, t: f64) {
        if !self.timeline_enabled() {
            return;
        }
        self.hud_reveal(false);
        match id {
            TL_GO => self.seek(t),
            BOOKMARK_ADD => self.bookmark_now(t),
            TL_MARK_START => self.timeline_loop_start(t),
            TL_MARK_END => self.timeline_loop_end(t),
            TL_PLAY_LOOP if self.compare.is_none() => {
                if let (Some(a), Some(_)) = self.mark {
                    self.seek(a);
                    self.set("pause", "no");
                }
            }
            TL_ZOOM_IN | TL_ZOOM_OUT => {
                self.change_timeline(|v, d| {
                    let at = v.fraction(t, d);
                    v.zoom(at, if id == TL_ZOOM_IN { 1. } else { -1. }, d)
                });
                self.hover = None;
                self.footer();
            }
            TL_PAN_BACK | TL_PAN_FWD => {
                self.change_timeline(|v, _| v.shift(if id == TL_PAN_FWD { 2. } else { -2. }));
                self.hover = None;
                self.footer();
            }
            TL_RESET => self.timeline_reset(),
            PREVIEW_TOGGLE => {
                self.settings.timeline_previews = !self.settings.timeline_previews;
                self.preview_cancel(true);
                if !self.private && self.settings.write().is_err() {
                    self.notify("Could not persist thumbnail preferences.");
                } else if self.settings.timeline_previews {
                    self.notify("Thumbnail previews on for supported local videos.");
                } else {
                    self.notify("Thumbnail previews off. The time remains visible.");
                }
            }
            _ => self.action(id),
        }
    }
    /// Everything a playback tick can change in the transport: the playhead
    /// pixel and the displayed elapsed/remaining seconds. Ticks that leave
    /// this unchanged need no repaint (about 14 per second while playing).
    pub(super) fn transport_key(&self) -> [i64; 4] {
        let (x, _, len) = self.timeline();
        let (t, d) = (self.state.position, self.state.duration);
        let f = self.time_view.fraction(t, d);
        let playhead = if self.timeline_enabled() && (-0.00000001..=1.00000001).contains(&f) {
            i64::from(x) + (f64::from(len) * f.clamp(0., 1.)).round() as i64
        } else {
            i64::MIN
        };
        let shown = |s: f64| (s.max(0.) * 1000.).round() as i64 / 1000;
        [playhead, shown(t), shown(d - t), (d * 1000.).round() as i64]
    }

    pub(super) fn paint_timeline(&self, p: &Canvas, (x, y, len): (i32, i32, i32), width: i32) {
        if len < 20 {
            return;
        }
        if self.rejoining_live() {
            p.label(
                [x, y - 10, (len - 118).max(25), 20],
                "Connecting to the live stream.",
                12,
                500,
                MUTED,
                LEFT,
            );
            return;
        }
        if self.live_timeline() {
            if len >= 74 {
                p.tooltip(x, y - 10, 54, 20);
                p.fill(x + 9, y - 2, 5, 5, ACCENT);
                p.mono([x + 18, y - 10, 31, 20], "LIVE", 11, ACCENT, CENTER);
            }
            if len >= 210 {
                p.label(
                    [x + 63, y - 10, len - 68, 20],
                    "Live stream",
                    12,
                    500,
                    MUTED,
                    LEFT,
                );
            }
            return;
        }
        let d = self.state.duration;
        let drag = match self.drag {
            Some(Drag::Time(t)) => Some(t),
            _ => None,
        };
        let progress = drag.unwrap_or(self.state.position);
        let view = self.time_view;
        let mapped = |time: f64| view.fraction(time, d);
        let x_of = |v: f64| x + (len as f64 * v).round() as i32;
        let shown = |time: f64| {
            let f = mapped(time);
            (-0.00000001..=1.00000001)
                .contains(&f)
                .then(|| x_of(f.clamp(0., 1.)))
        };
        let available = self.timeline_enabled();
        let playhead = if available {
            shown(progress).map(|at| at - x)
        } else {
            None
        };
        p.track(
            (x, y, len),
            playhead,
            ACCENT,
            ACCENT,
            if drag.is_some() || self.hover.is_some() {
                6
            } else {
                5
            },
        );
        if !available {
            return;
        }
        if let (Some(a), Some(b)) = self.mark {
            let (from, to) = (mapped(a).max(0.), mapped(b).min(1.));
            if from < to {
                let start = x_of(from);
                p.fill(start, y + 6, (x_of(to) - start).max(1), 3, RANGE_INK);
            }
        }
        for (sec, _) in &self.info.chapters {
            if let Some(at) = shown(*sec) {
                p.fill(at, y - 5, 2, 7, 0x8597ab);
            }
        }
        for b in self.bookmarks() {
            if let Some(at) = shown(b.at()) {
                p.fill(at - 1, y - 10, 3, 5, ACCENT);
            }
        }
        for note in self.journal.get(self.queue.playing()) {
            if let Some(at) = shown(note.at) {
                p.fill(at, y - 7, 2, 5, CORAL);
            }
        }
        for t in [self.mark.0, self.mark.1].into_iter().flatten() {
            if let Some(at) = shown(t) {
                p.fill(at - 1, y - 6, 3, 14, MARK_INK);
            }
        }
        let loop_label = self.mark.0.map(|a| match self.mark.1 {
            Some(b) => format!("Loop {} – {}", stamp(a, true), stamp(b, true)),
            None => format!("Loop start {}", stamp(a, true)),
        });
        if view.zoomed() {
            let (left, right) = view.limits(d);
            let range_size = if width < 650 { 96 } else { 131 };
            p.mono(
                [x, y - 18, range_size, 14],
                &stamp(left, true),
                10,
                MUTED,
                LEFT,
            );
            p.mono(
                [x + len - range_size, y - 18, range_size, 14],
                &stamp(right, true),
                10,
                MUTED,
                RIGHT,
            );
            let label = if width < 680 {
                format!("{:.1}× timeline", 1. / view.span)
            } else if let Some(label) = &loop_label {
                format!("{:.1}× timeline  ·  {label}", 1. / view.span)
            } else if playhead.is_none() {
                format!(
                    "{:.1}× timeline  ·  playhead outside view  ·  Ctrl+0 resets",
                    1. / view.span
                )
            } else {
                format!("{:.1}× timeline  ·  Ctrl+0 resets", 1. / view.span)
            };
            p.mono(
                [x + range_size, y - 18, len - 2 * range_size, 14],
                &label,
                11,
                if loop_label.is_some() {
                    MARK_INK
                } else {
                    ACCENT
                },
                CENTER,
            );
        } else if let Some(label) = loop_label {
            p.mono([x, y - 18, len, 14], &label, 11, MARK_INK, CENTER);
        }
        if let Some(time) = drag.or(self.hover) {
            let caption = if width >= 585 {
                self.info
                    .chapters
                    .iter()
                    .rev()
                    .find(|(start, name)| *start <= time && !name.trim().is_empty())
                    .map(|(_, name)| format!("{}   ·   {name}", stamp(time, true)))
                    .unwrap_or_else(|| stamp(time, true))
            } else {
                stamp(time, true)
            };
            let bubble = (caption.chars().count() as i32 * 7 + 18).clamp(103, 216);
            if let Some(at) = shown(time) {
                let left = (at - bubble / 2).clamp(2, (width - bubble - 2).max(2));
                p.tooltip(left, y - 19, bubble, 21);
                p.mono(
                    [left + 6, y - 19, bubble - 12, 21],
                    &caption,
                    11,
                    TEXT,
                    CENTER,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 0.0000001, "{a} != {b}");
    }
    #[test]
    fn zoom_keeps_cursor_time_and_domains_are_inverse() {
        let mut v = Timeline::default();
        let anchor = 0.3125;
        let before = v.at(anchor, 8.);
        assert!(v.zoom(anchor, 3., 8.));
        near(v.at(anchor, 8.), before);
        near(v.fraction(before, 8.), anchor);
        assert!(v.zoom(anchor, -3., 8.));
        near(v.left, 0.);
        near(v.span, 1.);
    }
    #[test]
    fn pan_clamps_at_both_ends_and_cannot_move_full_range() {
        let mut v = Timeline::default();
        assert!(!v.shift(10.));
        assert!(v.zoom(0.5, 4., 20.));
        let span = v.span;
        assert!(v.shift(16.));
        near(v.at(1., 20.), 20.);
        assert!(v.shift(-16.));
        assert!(v.shift(-16.));
        near(v.at(0., 20.), 0.);
        assert!(!v.shift(-1.));
        near(v.span, span);
    }
    #[test]
    fn bounds_keep_minimum_span_and_reject_invalid_input() {
        let mut v = Timeline::default();
        assert!(!v.zoom(0.5, 1., f64::NAN));
        assert!(!v.zoom(0.5, 1., 0.10));
        assert!(!v.zoom(0.5, f64::INFINITY, 60.));
        assert!(v.zoom(1., 15., 10.));
        let (start, end) = v.limits(10.);
        near(end, 10.);
        near(end - start, 0.25);
        near(v.at(-10., 10.), start);
        near(v.at(10., 10.), end);
    }
}

#[cfg(test)]
#[test]
fn live_clock_keeps_elapsed_across_jitter_pause_and_timestamp_resets() {
    let mut clock = LiveClock::default();
    assert!(!clock.observe(36., true));
    assert!(clock.observe(37.2, true));
    assert!(!clock.observe(37.1, true));
    assert!(!clock.observe(37.4, true));
    assert!((clock.played() - 1.4).abs() < 0.001);
    assert!(!clock.observe(38.8, false));
    assert!(!clock.observe(f64::NAN, true));
    assert!(!clock.observe(0.25, true));
    assert!(clock.observe(1.0, true));
    assert!(!clock.observe(1000., true));
    assert!((clock.played() - 2.15).abs() < 0.001);
    assert_eq!(clock.label(), "00:02 elapsed");
    assert_eq!(LiveClock::default().label(), "00:00 elapsed");
}
