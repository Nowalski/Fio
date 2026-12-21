//! What a dark menu row looks like, apart from its text, and Fio's own menu
//! glyphs on a 24-unit grid. A glyph is one short path string:
//! `M x y`, `L x y`, `Q cx cy x y`, `Z`, `O cx cy r` (circle),
//! `R x y w h r` (rounded box). Shapes after `F` are filled, not stroked.
use crate::art::{color, fill, flat, rounded};
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

macro_rules! glyphs {
    ($($name:ident = $shape:literal;)+) => {
        $(pub const $name: &str = $shape;)+
        #[cfg(test)]
        const ALL: &[(&str, &str)] = &[$((stringify!($name), $name)),+];
    };
}
glyphs! {
    CHECK = "M5 12.5 L10 17.5 L19.5 7";
    CHEVRON = "M9.5 6 L15.5 12 L9.5 18";
    PLAY = "F M7.5 4.5 L19 12 L7.5 19.5 Z";
    PAUSE = "F R6 5 4.2 14 1.2 R13.8 5 4.2 14 1.2";
    STOP = "F R6 6 12 12 2";
    BEGINNING = "M5.5 5.5 L5.5 18.5 F M19 5 L19 19 L8.5 12 Z";
    REPEAT = "M4 11 L4 9 Q4 6 7 6 L19.5 6 M16.5 3 L19.5 6 L16.5 9 M20 13 L20 15 Q20 18 17 18 L4.5 18 M7.5 15 L4.5 18 L7.5 21";
    SHUFFLE = "M3 7 L7 7 L16 17 L20.5 17 M17.5 14 L20.5 17 L17.5 20 M3 17 L7 17 L9.5 14.2 M13.5 9.8 L16 7 L20.5 7 M17.5 4 L20.5 7 L17.5 10";
    AUDIO = "M3.5 10 L3.5 14 M7.8 6 L7.8 18 M12 9 L12 15 M16.2 4.5 L16.2 19.5 M20.5 10 L20.5 14";
    SPEAKER = "M15.5 8.5 Q18.5 12 15.5 15.5 M18.5 5.8 Q22.9 12 18.5 18.2 F M2.5 9 L6.5 9 L11.5 4.5 L11.5 19.5 L6.5 15 L2.5 15 Z";
    MUTED = "M16 9.5 L21 14.5 M21 9.5 L16 14.5 F M2.5 9 L6.5 9 L11.5 4.5 L11.5 19.5 L6.5 15 L2.5 15 Z";
    SUBTITLES = "R3 5 18 14 3 M7 11 L11.5 11 M15 11 L17 11 M7 15 L9 15 M12.5 15 L17 15";
    HIDE = "M3 12 Q12 2.5 21 12 Q12 21.5 3 12 Z M5.5 19.5 L18.5 4.5";
    TEXT = "M5 8 L5 5.5 L19 5.5 L19 8 M12 5.5 L12 19 M9 19 L15 19";
    CHAPTERS = "M9 6 L20.5 6 M9 12 L20.5 12 M9 18 L20.5 18 F O4.5 6 1.4 O4.5 12 1.4 O4.5 18 1.4";
    BOOKMARK = "M8 4 L16 4 Q18 4 18 6 L18 20 L12 15.5 L6 20 L6 6 Q6 4 8 4 Z";
    FLAG = "M6 21 L6 4 L18.5 4 L15.5 9 L18.5 14 L6 14";
    PICTURE = "R3 5 18 14 3 M3.5 17 L9 12.5 L12.5 15.5 L16.5 11.5 L20.5 15.5 F O8.5 9.2 1.4";
    ASPECT = "R3 5 18 14 3 M7 12 L7 9 L10 9 M17 12 L17 15 L14 15";
    CROP = "M7 2.5 L7 17 L21.5 17 M2.5 7 L17 7 L17 21.5";
    ROTATE = "M19 12 Q19 19 12 19 Q5 19 5 12 Q5 5 12 5 L16.5 5 M14 2 L17 5 L14 8";
    UNDO = "M5 12 Q5 19 12 19 Q19 19 19 12 Q19 5 12 5 L7.5 5 M10 2 L7 5 L10 8";
    LINES = "M4 5 L20 5 M4 9.7 L20 9.7 M4 14.4 L20 14.4 M4 19 L20 19";
    SCOPES = "M4 4 L4 20 L20.5 20 M7.5 15.5 L11 9.5 L14.5 13.5 L19.5 6";
    CHIP = "R6 6 12 12 2 M9.5 2.8 L9.5 6 M14.5 2.8 L14.5 6 M9.5 18 L9.5 21.2 M14.5 18 L14.5 21.2 M2.8 9.5 L6 9.5 M2.8 14.5 L6 14.5 M18 9.5 L21.2 9.5 M18 14.5 L21.2 14.5";
    SPEED = "M5 18 Q3 15.5 3 13 Q3 5 12 5 Q21 5 21 13 Q21 15.5 19 18 M12 14 L16 9.5";
    SLIDERS = "M3.5 7 L13 7 M18 7 L20.5 7 O15.5 7 2.4 M3.5 17 L6 17 M11 17 L20.5 17 O8.5 17 2.4";
    FULLSCREEN = "M4 9 L4 4 L9 4 M15 4 L20 4 L20 9 M20 15 L20 20 L15 20 M9 20 L4 20 L4 15";
    WINDOWED = "M4 9 L9 9 L9 4 M15 4 L15 9 L20 9 M20 15 L15 15 L15 20 M9 20 L9 15 L4 15";
    PIN = "M8 4 L16 4 M9.5 4 L9.5 10 L6.5 14 L17.5 14 L14.5 10 L14.5 4 M12 14 L12 20.5";
    MOON = "M20 14.5 Q13.5 16.5 10 12.5 Q7.5 9 9.5 4 Q3.5 6 3.5 12.5 Q4 20.5 12 20.5 Q18 20.5 20 14.5 Z";
    CLOCK = "O12 12 8.7 M12 7 L12 12 L15.5 14";
    QUEUE = "M3 5 L20 5 M3 12 L11 12 M3 19 L11 19 F M15 10 L22 15 L15 20 Z";
    FOLDER = "M5 4.5 L9 4.5 L11.5 7.5 L19 7.5 Q21 7.5 21 9.5 L21 17 Q21 19 19 19 L5 19 Q3 19 3 17 L3 6.5 Q3 4.5 5 4.5 Z";
    GLOBE = "O12 12 8.7 M3.5 12 L20.5 12 M12 3.3 Q6.5 12 12 20.7 M12 3.3 Q17.5 12 12 20.7";
    GEAR = "O12 12 6.4 O12 12 2.2 M18.8 12 L21 12 M3 12 L5.2 12 M12 18.8 L12 21 M12 3 L12 5.2 M16.8 16.8 L18.4 18.4 M5.6 5.6 L7.2 7.2 M7.2 16.8 L5.6 18.4 M18.4 5.6 L16.8 7.2";
    MORE = "F O5 12 1.8 O12 12 1.8 O19 12 1.8";
    LAB = "R2.5 4.5 19 15 3 M12 4.5 L12 19.5";
    CAMERA = "M5 8 L7.5 8 L9 5.5 L15 5.5 L16.5 8 L19 8 Q21 8 21 10 L21 17 Q21 19 19 19 L5 19 Q3 19 3 17 L3 10 Q3 8 5 8 Z O12 13.2 3.2";
    COPY = "R8.5 8.5 12 12 2.5 M5.5 15.5 Q3.5 15.5 3.5 13.5 L3.5 5.5 Q3.5 3.5 5.5 3.5 L13.5 3.5 Q15.5 3.5 15.5 5.5";
    DOWNLOAD = "M12 3.5 L12 15 M7.5 10.8 L12 15.2 L16.5 10.8 M4 19.5 L20 19.5";
    UPLOAD = "M12 15.5 L12 4 M7.5 8.2 L12 3.8 L16.5 8.2 M4 19.5 L20 19.5";
    PLUS = "M12 5 L12 19 M5 12 L19 12";
    CROSS = "M6.5 6.5 L17.5 17.5 M17.5 6.5 L6.5 17.5";
    BIN = "M4 6.5 L20 6.5 M9 3.5 L15 3.5 M6 6.5 L7.3 20.5 L16.7 20.5 L18 6.5 M10.2 10.5 L10.2 16.5 M13.8 10.5 L13.8 16.5";
    EDIT = "M4 20 L5 15.5 L16 4.5 L19.5 8 L8.5 19 Z";
    SEARCH = "O10.5 10.5 6.2 M15.2 15.2 L20.5 20.5";
    ZOOM_IN = "O10.5 10.5 6.8 M15.6 15.6 L20.5 20.5 M10.5 7.7 L10.5 13.3 M7.7 10.5 L13.3 10.5";
    ZOOM_OUT = "O10.5 10.5 6.8 M15.6 15.6 L20.5 20.5 M7.7 10.5 L13.3 10.5";
    LEFT = "M20 12 L4.5 12 M10 6 L4 12 L10 18";
    RIGHT = "M4 12 L19.5 12 M14 6 L20 12 L14 18";
    JUMP = "O12 12 8.7 F M10 8 L16 12 L10 16 Z";
    LOOP_START = "M10 5 L6 5 L6 19 L10 19 F M12.5 8 L18.5 12 L12.5 16 Z";
    LOOP_END = "M14 5 L18 5 L18 19 L14 19 F M11.5 8 L5.5 12 L11.5 16 Z";
    INFO = "O12 12 8.7 M12 11.5 L12 16.3 F O12 7.9 1.2";
    HELP = "O12 12 8.7 M9.4 9.8 Q9.4 7.2 12 7.2 Q14.6 7.2 14.6 9.5 Q14.6 11 12 12.3 L12 13.4 F O12 16.6 1.15";
    POWER = "M7.5 6 Q4 8.5 4 13 Q4 20.7 12 20.7 Q20 20.7 20 13 Q20 8.5 16.5 6 M12 3 L12 11.5";
    MINI = "R3 5 18 14 3 F R12 12 6.5 4.5 1.2";
    SKIP = "M18.5 5.5 L18.5 18.5 F M5 5 L15.5 12 L5 19 Z";
    SPEECH = "M6 4.5 L18 4.5 Q21 4.5 21 7.5 L21 13 Q21 16 18 16 L12 16 L7.5 20.5 L7.5 16 L6 16 Q3 16 3 13 L3 7.5 Q3 4.5 6 4.5 Z";
}

fn paths(shape: &str) -> Option<[Option<tiny_skia::Path>; 2]> {
    let mut out = [PathBuilder::new(), PathBuilder::new()];
    let mut layer = 0;
    let mut words = shape.split_ascii_whitespace().peekable();
    while let Some(word) = words.next() {
        let (kind, first) = word.split_at(1);
        let mut n = [0f32; 5];
        let wanted = match kind {
            "M" | "L" => 2,
            "Q" => 4,
            "O" => 3,
            "R" => 5,
            _ => 0,
        };
        for (i, slot) in n[..wanted].iter_mut().enumerate() {
            let text = if i == 0 { first } else { words.next()? };
            *slot = text.parse().ok()?;
        }
        let p = &mut out[layer];
        match kind {
            "F" => layer = 1,
            "M" => p.move_to(n[0], n[1]),
            "L" => p.line_to(n[0], n[1]),
            "Q" => p.quad_to(n[0], n[1], n[2], n[3]),
            "O" => p.push_circle(n[0], n[1], n[2]),
            "R" => p.push_path(&rounded(n[0], n[1], n[2], n[3], n[4])),
            "Z" => p.close(),
            _ => return None,
        }
    }
    Some(out.map(PathBuilder::finish))
}

/// Draws a glyph centred on `cx`, `cy` at `size` real pixels.
pub fn draw(img: &mut Pixmap, shape: &str, cx: f32, cy: f32, size: f32, ink: u32) {
    let Some([outline, solid]) = paths(shape) else {
        return;
    };
    let scale = size / 24.;
    let at = Transform::from_row(scale, 0., 0., scale, cx - 12. * scale, cy - 12. * scale);
    let paint = flat(ink);
    if let Some(path) = outline {
        let stroke = Stroke {
            width: 1.9,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        img.stroke_path(&path, &paint, &stroke, at, None);
    }
    if let Some(path) = solid {
        img.fill_path(&path, &paint, FillRule::Winding, at, None);
    }
}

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
            // Off is an outline and on is filled, so shape says it as well.
            let (edge, inside, knob) = match (self.enabled, on) {
                (false, true) => (0x2b4a4b, 0x2b4a4b, 0x6d8a8b),
                (false, false) => (0x364354, 0x1a2330, 0x4d5b6e),
                (true, true) => (super::ACCENT, super::ACCENT, 0x0b2a2b),
                (true, false) => (0x66758a, 0x1a2330, 0x9aa8ba),
            };
            fill(
                &mut img,
                &rounded(x, y, 34. * s, 18. * s, 9. * s),
                &flat(edge),
            );
            let line = (1.3 * s).max(1.);
            fill(
                &mut img,
                &rounded(
                    x + line,
                    y + line,
                    34. * s - 2. * line,
                    18. * s - 2. * line,
                    9. * s - line,
                ),
                &flat(inside),
            );
            let at = x + if on { 25. * s } else { 9. * s };
            if let Some(ball) = PathBuilder::from_circle(at, y + 9. * s, 5.2 * s) {
                fill(&mut img, &ball, &flat(knob));
            }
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

    #[test]
    fn every_glyph_parses_and_stays_inside_its_grid() {
        for (name, shape) in ALL {
            let layers = paths(shape).unwrap_or_else(|| panic!("{name} does not parse"));
            assert!(layers.iter().any(Option::is_some), "{name} is empty");
            for path in layers.iter().flatten() {
                let b = path.bounds();
                assert!(
                    b.left() >= 1. && b.top() >= 1. && b.right() <= 23. && b.bottom() <= 23.,
                    "{name} leaves the grid: {b:?}"
                );
            }
            let mut img = Pixmap::new(24, 24).unwrap();
            draw(&mut img, shape, 12., 12., 24., 0xffffff);
            let inked = img.pixels().iter().filter(|p| p.alpha() > 0).count();
            assert!(inked > 20, "{name} draws almost nothing");
        }
    }
}
