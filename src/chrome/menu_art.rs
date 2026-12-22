//! What a dark menu row looks like, apart from its text.
use crate::art::{color, fill, flat, rounded};
pub use crate::glyphs::*;
use tiny_skia::Pixmap;

pub const SELECTED: u32 = 0x25403f;
const RESTING: u32 = 0x1d2733;

/// One menu row in real pixels. The caller adds the label and shortcut.
#[derive(Default)]
pub struct Row {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
    pub icon: Option<&'static str>,
    pub separator: bool,
    pub enabled: bool,
    pub selected: bool,
    pub checked: bool,
    pub branch: bool,
}

impl Row {
    pub fn render(&self) -> Option<Pixmap> {
        let (w, h) = (self.width as f32, self.height as f32);
        let s = self.dpi as f32 / 96.;
        let mut img = Pixmap::new(self.width.try_into().ok()?, self.height.try_into().ok()?)?;
        img.fill(color(super::PANEL));
        if self.separator {
            let line = s.round().max(1.);
            let y = ((h - line) / 2.).round();
            fill(
                &mut img,
                &rounded(12. * s, y, (w - 24. * s).max(1.), line, 0.),
                &flat(super::LINE),
            );
            return Some(img);
        }
        if self.selected {
            // Arrow keys also stop on unavailable rows; show where they are.
            let tone = if self.enabled { SELECTED } else { RESTING };
            let (x, y) = ((5. * s).round(), s.round());
            let pill = rounded(x, y, (w - 2. * x).max(1.), (h - 2. * y).max(1.), 7. * s);
            fill(&mut img, &pill, &flat(tone));
        }
        let ink = match (self.enabled, self.checked || self.selected) {
            (false, _) => 0x5d6b7e,
            (_, true) => super::ACCENT,
            _ => super::MUTED,
        };
        // A tick replaces the icon, so on and off never differ by hue alone.
        let mark = if self.checked { Some(CHECK) } else { self.icon };
        if let Some(shape) = mark {
            draw(&mut img, shape, 23. * s, h / 2., 17. * s, ink);
        }
        if self.branch {
            let ink = if self.selected && self.enabled {
                super::ACCENT
            } else {
                0x7d8da2
            };
            draw(&mut img, CHEVRON, w - 18. * s, h / 2., 14. * s, ink);
        }
        Some(img)
    }
}

pub const CARD: u32 = 0x1a2330;
pub const CARD_EDGE: u32 = 0x2a3645;

/// A rounded box that groups related settings; rows sit inside it.
pub fn card(width: i32, height: i32, dpi: i32) -> Option<Pixmap> {
    let (w, h, s) = (width as f32, height as f32, dpi as f32 / 96.);
    let mut img = Pixmap::new(width.try_into().ok()?, height.try_into().ok()?)?;
    img.fill(color(super::PANEL));
    let edge = s.round().max(1.);
    fill(&mut img, &rounded(0., 0., w, h, 10. * s), &flat(CARD_EDGE));
    fill(
        &mut img,
        &rounded(edge, edge, w - 2. * edge, h - 2. * edge, 10. * s - edge),
        &flat(CARD),
    );
    Some(img)
}

/// One setting inside a card, in real pixels. The caller adds the text.
#[derive(Default)]
pub struct Setting {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
    pub icon: Option<&'static str>,
    /// The switch at the right; `None` for rows that open something.
    pub on: Option<bool>,
    pub link: bool,
    pub enabled: bool,
    pub hover: bool,
    pub pressed: bool,
    pub focus: bool,
}

impl Setting {
    pub fn render(&self) -> Option<Pixmap> {
        let (w, h) = (self.width as f32, self.height as f32);
        let s = self.dpi as f32 / 96.;
        let mut img = Pixmap::new(self.width.try_into().ok()?, self.height.try_into().ok()?)?;
        img.fill(color(CARD));
        let back = match (self.enabled, self.pressed, self.hover) {
            (true, true, _) => SELECTED,
            (true, _, true) => 0x243040,
            _ => CARD,
        };
        let mut inset = 0.;
        if self.focus && self.enabled {
            // A neutral ring, never just a change of hue.
            fill(&mut img, &rounded(0., 0., w, h, 7. * s), &flat(super::TEXT));
            inset = (1.6 * s).round();
        }
        if inset > 0. || back != CARD {
            let (ww, hh) = (w - 2. * inset, h - 2. * inset);
            let shape = rounded(inset, inset, ww.max(1.), hh.max(1.), 7. * s - inset);
            fill(&mut img, &shape, &flat(back));
        }
        if let Some(shape) = self.icon {
            let ink = match (self.enabled, self.on == Some(true)) {
                (false, _) => 0x55637a,
                (_, true) => super::ACCENT,
                _ => super::MUTED,
            };
            draw(&mut img, shape, 22. * s, h / 2., 18. * s, ink);
        }
        if let Some(on) = self.on {
            let (x, y) = ((w - 46. * s).round(), ((h - 18. * s) / 2.).round());
            switch(&mut img, x, y, s, on, self.enabled);
        }
        if self.link {
            let ink = if self.enabled { 0x8d9bae } else { 0x55637a };
            draw(&mut img, CHEVRON, w - 19. * s, h / 2., 15. * s, ink);
        }
        Some(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_differ_by_state_and_stay_opaque() {
        let row = |on, enabled, hover| {
            let row = Setting {
                width: 300,
                height: 40,
                dpi: 120,
                on: Some(on),
                enabled,
                hover,
                ..Default::default()
            };
            row.render().unwrap()
        };
        let on = row(true, true, false);
        assert!(on.pixels().iter().all(|p| p.alpha() == 255));
        assert_ne!(on.data(), row(false, true, false).data());
        assert_ne!(on.data(), row(true, false, false).data());
        assert_ne!(
            row(true, false, false).data(),
            row(false, false, false).data()
        );
        // A disabled row never looks clickable.
        assert_eq!(
            row(false, false, true).data(),
            row(false, false, false).data()
        );
    }
}
