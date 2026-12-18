//! Timeline zoom on Linux, sharing `crate::time_view` with Windows. The
//! wheel over the seek bar zooms around the pointer, Shift+wheel pans and
//! Ctrl+0 shows the whole file again. The player clock never changes.
use super::{Desktop, model::clock};
use crate::time_view::Timeline;

impl Desktop {
    /// The seconds shown at `fraction` of the seek bar.
    pub(super) fn view_time(&self, fraction: f64) -> f64 {
        self.time_view.at(fraction, self.duration)
    }

    pub(super) fn zoom_wheel(&mut self, fraction: f64, ticks: f64, pan: bool) {
        if !self.can_seek() || self.duration <= 0. {
            return;
        }
        let duration = self.duration;
        let changed = if pan {
            self.time_view.shift(-ticks)
        } else {
            self.time_view.zoom(fraction, ticks, duration)
        };
        if changed {
            self.zoom_apply();
        }
    }

    pub(super) fn zoom_reset(&mut self) {
        let was = self.time_view.zoomed();
        self.time_view = Timeline::default();
        if was {
            self.zoom_apply();
        }
    }

    /// While zoomed, say so when playback runs out of the visible span (as
    /// Windows does) instead of leaving the knob pinned at an edge silently.
    pub(super) fn zoom_tick(&mut self) {
        if !self.time_view.zoomed() {
            return;
        }
        let (start, end) = self.time_view.limits(self.duration);
        let outside = !(start..=end).contains(&self.position);
        if outside != self.zoom_outside {
            self.zoom_apply();
        }
    }

    /// Point the seek bar, its marks and the end label at the visible span.
    pub(super) fn zoom_apply(&mut self) {
        let (start, end) = self.time_view.limits(self.duration);
        self.ui.bounds("seek", start, end.max(start + 0.01), 1., 5.);
        if self.can_seek() {
            self.ui.value("seek", self.position.clamp(start, end));
        }
        self.zoom_outside = self.time_view.zoomed() && !(start..=end).contains(&self.position);
        let label = if self.time_view.zoomed() {
            format!(
                "{} – {}  ({:.0}×){}",
                clock(start),
                clock(end),
                1. / self.time_view.span,
                if self.zoom_outside {
                    "  ·  playhead outside"
                } else {
                    ""
                }
            )
        } else if self.live {
            "Live".to_owned()
        } else {
            clock(self.duration)
        };
        self.ui.label("duration", &label);
        self.update_marks();
        self.preview_hover(None);
    }
}
