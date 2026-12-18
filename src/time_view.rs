//! A duration-normalized timeline view, shared by the Windows and Linux
//! players. Timeline magnification is separate from picture magnification
//! and never changes the source or player clock.

const MIN_SECONDS: f64 = 0.25;
const MAX_ZOOM: f64 = 256.;
const WHEEL_FACTOR: f64 = 1.65;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Timeline {
    pub(crate) left: f64,
    pub(crate) span: f64,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { left: 0., span: 1. }
    }
}

impl Timeline {
    pub(crate) fn zoomed(self) -> bool {
        self.span < 1.
    }
    pub(crate) fn limits(self, duration: f64) -> (f64, f64) {
        (duration * self.left, duration * (self.left + self.span))
    }
    pub(crate) fn at(self, fraction: f64, duration: f64) -> f64 {
        (self.left + self.span * fraction.clamp(0., 1.)) * duration
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn fraction(self, seconds: f64, duration: f64) -> f64 {
        if duration > 0. {
            (seconds / duration - self.left) / self.span
        } else {
            0.
        }
    }
    pub(crate) fn minimum(duration: f64) -> f64 {
        (MIN_SECONDS / duration).clamp(1. / MAX_ZOOM, 1.)
    }
    pub(crate) fn zoom(&mut self, anchor: f64, ticks: f64, duration: f64) -> bool {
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
    pub(crate) fn shift(&mut self, ticks: f64) -> bool {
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
