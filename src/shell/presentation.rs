//! Session-scoped listening gain and a non-destructive aspect frame.
use super::*;

pub(super) const NORMAL_CEILING: f64 = 100.;
const BOOST_CEILING: f64 = 150.;

pub(super) fn normal_tick(len: i32) -> i32 {
    (f64::from(len) * NORMAL_CEILING / BOOST_CEILING).round() as i32
}

pub(super) fn volume_at(offset: i32, len: i32) -> f64 {
    let offset = offset.clamp(0, len.max(1));
    let ordinary = core::seek_time(offset, 0, len, BOOST_CEILING);
    let tick = normal_tick(len);
    if tick <= 0 || tick >= len {
        return ordinary;
    }
    match offset.cmp(&tick) {
        std::cmp::Ordering::Equal => NORMAL_CEILING,
        std::cmp::Ordering::Less => ordinary.min(NORMAL_CEILING - 1.),
        std::cmp::Ordering::Greater => ordinary.max(NORMAL_CEILING + 1.),
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Shape {
    #[default]
    Original,
    Classic,
    Wide,
    Scope,
    Square,
}

impl Shape {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Original => "Original (from media)",
            Self::Classic => "4:3 (Classic)",
            Self::Wide => "16:9 (Wide)",
            Self::Scope => "21:9 (Cinema)",
            Self::Square => "1:1 (Square)",
        }
    }

    fn mpv_value(self) -> &'static str {
        match self {
            Self::Original => "no",
            Self::Classic => "4:3",
            Self::Wide => "16:9",
            Self::Scope => "21:9",
            Self::Square => "1:1",
        }
    }

    fn ratio(self) -> Option<(i32, i32)> {
        Some(match self {
            Self::Original => return None,
            Self::Classic => (4, 3),
            Self::Wide => (16, 9),
            Self::Scope => (21, 9),
            Self::Square => (1, 1),
        })
    }
    pub(super) fn fit(self, w: i32, h: i32) -> (i32, i32, i32, i32) {
        if let Some((a, b)) = self.ratio()
            && w > 0
            && h > 0
        {
            let nw = w.min(h.saturating_mul(a) / b).max(1);
            let nh = h.min(w.saturating_mul(b) / a).max(1);
            ((w - nw) / 2, (h - nh) / 2, nw, nh)
        } else {
            (0, 0, w, h)
        }
    }
}

impl App {
    pub(super) fn set_captions_hidden(&mut self, hidden: bool) {
        if self.captions_hidden == hidden {
            return;
        }
        self.captions_hidden = hidden;
        let value = if hidden { "no" } else { "yes" };
        self.set("sub-visibility", value);
        self.set("secondary-sub-visibility", value);
    }

    pub(super) fn apply_captions(&mut self, chosen: core::Captions) {
        let chosen = chosen.bounded();
        self.settings.captions = chosen;
        self.send_captions();
        if self.drawer == Drawer::Captions {
            self.layout_tool();
        }
    }
    pub(super) fn adjust_caption(&mut self, id: usize, position: u16) {
        let mut c = self.settings.captions;
        match id {
            CAPTION_SIZE => c.size = position,
            CAPTION_POSITION => c.primary = position.min(100) as u8,
            CAPTION_SECOND_POSITION => c.secondary = position.min(100) as u8,
            _ => return,
        }
        if c != self.settings.captions {
            self.apply_captions(c);
        }
    }
    pub(super) fn send_captions(&self) {
        let c = self.settings.captions;
        let scale = format!("{:.2}", f64::from(c.size) / 100.);
        self.set("sub-scale", &scale);
        self.set("secondary-sub-scale", &scale);
        self.set("sub-pos", &c.primary.to_string());
        self.set("secondary-sub-pos", &c.secondary.to_string());
        self.set("sub-color", &c.color.option());
    }
    pub(super) fn volume_ceiling(&self) -> f64 {
        BOOST_CEILING
    }
    pub(super) fn paint_volume(&self, p: &Canvas, (x, y, len): (i32, i32, i32)) {
        let fraction = self.state.volume.clamp(0., BOOST_CEILING) / BOOST_CEILING;
        let level = (fraction * f64::from(len)).round() as i32;
        let ink = if self.state.muted {
            MUTED
        } else if self.state.volume > NORMAL_CEILING {
            CORAL
        } else {
            ACCENT
        };
        p.track(
            (x, y, len),
            Some(level),
            ink,
            if self.state.muted { MUTED } else { TEXT },
            4,
        );
        let normal = x + normal_tick(len);
        p.fill(normal, y - 4, 1, 9, MUTED);
        p.mono(
            [x - 1, y - 19, len + 2, 13],
            &format!("{:.0}%", self.state.volume),
            10,
            ink,
            CENTER,
        );
    }
    pub(super) fn reset_sound(&mut self) {
        // Reset is not a slider gesture: keep the current mute state.
        self.state.volume = NORMAL_CEILING;
        self.set("volume", "100");
        self.sync_labels();
        self.footer();
        self.layout_tool();
    }
    pub(super) fn effective_shape(&self) -> Shape {
        if self.compare.is_none() && self.loaded && self.info.width > 0 && !self.info.cover {
            self.shape
        } else {
            Shape::Original
        }
    }
    pub(super) fn available_aspect(&self) -> bool {
        self.loaded
            && !self.loading
            && self.info.width > 0
            && !self.info.cover
            && self.compare.is_none()
    }
    pub(super) fn sync_aspect(&mut self) {
        let value = if self.available_aspect() {
            self.aspect
        } else {
            Shape::Original
        };
        if self.aspect_sent != value {
            self.set("video-aspect-override", value.mpv_value());
            self.aspect_sent = value;
        }
        self.crop_sync();
    }
    pub(super) fn set_aspect(&mut self, selected: Shape) {
        if !self.available_aspect() {
            return;
        }
        self.aspect = selected;
        self.shape = Shape::Original;
        self.sync_aspect();
        self.layout();
    }
    pub(super) fn set_shape(&mut self, selected: Shape) {
        if self.compare.is_some() || !self.loaded || self.info.width <= 0 || self.info.cover {
            return;
        }
        self.shape = selected;
        self.aspect = Shape::Original;
        self.sync_aspect();
        self.layout();
    }
    pub(super) fn picture_frame(&self) -> (i32, i32, i32, i32) {
        let (w, top, h) = self.view();
        let (x, y, w, h) = self.effective_shape().fit(w, h);
        (x, top + y, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visual_normal_tick_is_exact_across_layout_widths() {
        for len in [48, 52, 78, 86, 109, 239] {
            let t = normal_tick(len);
            assert_eq!(volume_at(t, len), 100.);
            assert!(volume_at(t + 1, len).round() > 100.);
            assert_eq!(volume_at(0, len), 0.);
            assert_eq!(volume_at(len + 5, len), 150.);
        }
    }

    #[test]
    fn frames_fit_centered_without_discarding_source() {
        assert_eq!(Shape::Original.fit(1000, 600), (0, 0, 1000, 600));
        assert_eq!(Shape::Classic.fit(1000, 600), (100, 0, 800, 600));
        assert_eq!(Shape::Wide.fit(1000, 600), (0, 19, 1000, 562));
        assert_eq!(Shape::Scope.fit(1000, 600), (0, 86, 1000, 428));
        assert_eq!(Shape::Square.fit(1000, 600), (200, 0, 600, 600));
        assert_eq!(Shape::Scope.fit(600, 900), (0, 321, 600, 257));
    }
}
