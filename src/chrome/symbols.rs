//! Fio's strokes live on a 24-unit grid; no MDL2/font fallback in the controls.
//! A solid play symbol gets a deliberately right-shifted optical centre.
use super::*;
use crate::art::{color, fill, flat, rounded, triangle, wash};
use tiny_skia::{FillRule, LineCap, LineJoin, Path, PathBuilder, Pixmap, Stroke, Transform};

pub(super) struct Button<'a> {
    pub id: usize,
    pub text: &'a str,
    pub dpi: i32,
    pub state: u32,
    pub active: bool,
    pub hover: bool,
    /// One row of a settings card, as in Preferences.
    pub card: bool,
}

impl Button<'_> {
    fn base(&self) -> u32 {
        match self.id {
            START | FOLDER | DEMO | CONTINUE | RECENT_HOME | SKIP_FILE | RETRY_MEDIA => BLACK,
            CLOSE | LEGAL_BACK | TAB_PICTURE | TAB_SOUND | TAB_CAPTIONS => 0x181f2b,
            REJOIN_LIVE => BG,
            QUEUE_PLAY_NEXT => menu_art::CARD,
            ADD..=DETAILS
            | COPY
            | PREF_COMPACT..=PREF_CLEAR
            | PREF_RESUME
            | PREF_AUTO_INTRO
            | PREF_SKIP_INTROS..=PREF_SKIP_CREDITS
            | SOUND_DIALOGUE
            | OPEN_SAVED
            | SAVE_SAVED
            | CONNECT_STREAM
            | UPDATE_CHECK_BUTTON
            | UPDATE_DOWNLOAD
            | UPDATE_FOLDER
            | UPDATE_TRACK_STABLE
            | UPDATE_TRACK_NIGHTLY
            | PICTURE_ORIGINAL
            | PICTURE_CINEMA
            | PICTURE_RESET
            | PAIR_PLAY
            | PAIR_VIEW
            | SOUND_RESET
            | SOUND_MUTE
            | FRAME_FROM_PICTURE..=LAST_BUTTON
            | SCENE_REVERT_DRAFT..=SCENE_PREVIEW_TARGET
            | HDR_MEASURE
            | SOUND_RECONNECT
            | DECODE_GPU
            | DECODE_CPU
            | DECODE_OVERLAY
            | CUE_GO
            | CUE_LOAD
            | CROP_DETECT..=CROP_RESET => PANEL,
            _ => BG,
        }
    }
    fn caption(&self, width: i32) -> &str {
        match self.id {
            OPEN if width >= 74 => "Open",
            QUEUE if width >= 80 => "Queue",
            LAB if width >= 96 => "Frame Lab",
            DETAILS if width >= 100 => "Playback Doctor",
            CLOSE if width >= 73 => "Close",
            LEGAL_BACK => "‹  Back",
            TAB_PICTURE => "Picture",
            TAB_SOUND => "Sound",
            TAB_CAPTIONS => "Captions",
            SAVE_SAVED => "Save queue",
            CONTINUE => self
                .text
                .split_once("  ·  ")
                .map_or(self.text, |(label, _)| label),
            OPEN | QUEUE | LAB | MORE | PREV | NEXT | PLAY | BACK | FORWARD | VOL | SUB | AUDIO
            | FULL | CLOSE | UP | DOWN | REMOVE | DETAILS | PREFERENCES | REPEAT => "",
            _ => self.text,
        }
    }
    fn has_icon(&self) -> bool {
        matches!(
            self.id,
            OPEN | QUEUE
                | LAB
                | MORE
                | START
                | FOLDER
                | PREV
                | NEXT
                | PLAY
                | BACK
                | FORWARD
                | VOL
                | SUB
                | AUDIO
                | FULL
                | CLOSE
                | UP
                | DOWN
                | REMOVE
                | DETAILS
                | DEMO
                | PREFERENCES
                | REPEAT
                | CONTINUE
        )
    }

    fn render(&self, width: i32, height: i32) -> Option<(Pixmap, u32)> {
        let (w, h) = (width as f32, height as f32);
        let s = self.dpi as f32 / 96.;
        let base = self.base();
        let id = self.id;
        let pressed = self.state & ODS_SELECTED != 0;
        let disabled = self.state & ODS_DISABLED != 0;
        let focus = !disabled && self.state & ODS_FOCUS != 0;
        let primary = matches!(
            id,
            PLAY | START
                | NOTE
                | JUMP
                | CONNECT_STREAM
                | UPDATE_DOWNLOAD
                | PAIR_PLAY
                | QUEUE_PLAY_NEXT
                | SCENE_SAVE_MARKER
                | CUE_GO
                | CROP_APPLY
        );
        let secondary = matches!(
            id,
            FOLDER
                | CLOSE
                | ADD
                | EXPORT
                | COMPARE
                | STOP_COMPARE
                | COPY
                | SPEED
                | OFFSET_PLUS
                | OFFSET_MINUS
                | WIPE
                | PREF_COMPACT
                ..=PREF_CLEAR
                    | PREF_RESUME | PREF_AUTO_INTRO | SOUND_DIALOGUE | PREF_SKIP_INTROS..=PREF_SKIP_CREDITS
                    | CONTINUE
                    | RECENT_HOME
                    | SKIP_FILE
                    | OPEN_SAVED
                    | SAVE_SAVED
                    | RETRY_MEDIA
                    | UPDATE_CHECK_BUTTON
                    | UPDATE_FOLDER
                    | UPDATE_TRACK_STABLE
                    | UPDATE_TRACK_NIGHTLY
                    | PICTURE_ORIGINAL
                    | PICTURE_CINEMA
                    | PICTURE_RESET
                    | PAIR_VIEW | SOUND_RESET | SOUND_MUTE | FRAME_FROM_PICTURE..=FRAME_SQUARE
                    | QUEUE_SHUFFLE | QUEUE_REPEAT | QUEUE_PLAY_SELECTED | REJOIN_LIVE
                    | SCENE_SKIP | SCENE_CONTINUE | CAPTION_COLOR_CHOICE | CAPTIONS_RESET
                    | SCENE_NEW | SCENE_TYPE | SCENE_START_NOW | SCENE_END_NOW
                    | SCENE_REMOVE_MARKER | SCENE_IMPORT_BUTTON | SCENE_EXPORT_BUTTON | SCOPE_QUAD..=SCOPE_HIST
                    | DECODE_GPU | DECODE_CPU | DECODE_OVERLAY | HDR_MEASURE
                    | SCENE_REVERT_DRAFT | SCENE_PREVIEW_START | SCENE_TARGET_NOW | SCENE_PREVIEW_TARGET
                    | CUE_LOAD | CROP_DETECT | CROP_RESET | SLEEP_BADGE
                    | HELP_SHORTCUTS | HELP_DOCTOR | HELP_ABOUT | HELP_CENTER_BUTTON
                    | OPEN_LICENSES | ABOUT_UPDATES | LEGAL_BACK
                    | TAB_PICTURE | TAB_SOUND | TAB_CAPTIONS
                    | PREF_ADVANCED | PREF_ALANG | PREF_SLANG | SOUND_OUTPUT
        );
        let (bg, fg) = if disabled {
            (if secondary || primary { 0x1a222e } else { base }, 0x69798f)
        } else if primary {
            (
                if pressed {
                    0x42cbb2
                } else if self.hover {
                    0x98ffe6
                } else {
                    ACCENT
                },
                INK,
            )
        } else if pressed {
            (0x24504d, 0xd1fff4)
        } else if self.active
            && !matches!(
                id,
                PREF_COMPACT..=PREF_HISTORY | PREF_RESUME | PREF_AUTO_INTRO | SOUND_DIALOGUE | PREF_SKIP_INTROS..=PREF_SKIP_CREDITS
            )
        {
            (if self.hover { 0x215049 } else { 0x173a38 }, ACCENT)
        } else if self.hover {
            (
                if matches!(id, REMOVE | CLOSE) {
                    0x512e32
                } else {
                    0x293441
                },
                if matches!(id, REMOVE | CLOSE) {
                    0xffacac
                } else {
                    TEXT
                },
            )
        } else if secondary {
            (0x202935, TEXT)
        } else {
            (
                base,
                match id {
                    DEMO => ACCENT,
                    CLOCK => MUTED,
                    _ => TEXT,
                },
            )
        };
        let mut img = Pixmap::new(width.try_into().ok()?, height.try_into().ok()?)?;
        img.fill(color(base));
        let radius = if id == PLAY { w.min(h) * 0.5 } else { 9. * s };
        let shape = |d: f32| {
            let (left, top, ww, hh) = if id == PLAY {
                let size = w.min(h);
                ((w - size) * 0.5, (h - size) * 0.5, size, size)
            } else {
                (0., 0., w, h)
            };
            rounded(
                left + d,
                top + d,
                (ww - 2. * d).max(1.),
                (hh - 2. * d).max(1.),
                (radius - d).max(0.),
            )
        };
        // Focus gets a separate neutral ring, never just a hue change.
        let mut inset = 0.;
        if focus {
            fill(&mut img, &shape(0.), &flat(TEXT));
            fill(&mut img, &shape((2. * s).round()), &flat(base));
            inset = (3. * s).round();
        }
        if secondary && !disabled {
            fill(
                &mut img,
                &shape(inset),
                &flat(if self.hover { 0x506276 } else { 0x33404f }),
            );
            inset += (0.8 * s).round().max(1.);
        }
        if bg != base {
            let paint = if primary && !disabled && !pressed {
                if self.hover {
                    wash(0xbcffe8, 0x6bf1e3, w, h)
                } else {
                    wash(0x94f8d5, 0x45d9d6, w, h)
                }
            } else {
                flat(bg)
            };
            fill(&mut img, &shape(inset), &paint);
        }
        if self.has_icon() && !(id == CLOSE && dp(width, self.dpi) >= 73) {
            let caption = self.caption(dp(width, self.dpi));
            let cx = if caption.is_empty() {
                w * 0.5
            } else {
                match id {
                    DETAILS => w * 0.5 - 64. * s,
                    DEMO => w * 0.5 - 86. * s,
                    START | FOLDER | CONTINUE => 21. * s,
                    CLOSE => 13. * s,
                    _ => 17. * s,
                }
            };
            let size = match id {
                PLAY => 24.,
                PREV | NEXT => 22.,
                BACK | FORWARD => 21.,
                VOL | FULL | SUB | AUDIO => 22.,
                CLOSE => 18.,
                REMOVE | UP | DOWN => 20.,
                _ => 19.,
            };
            let ink = if !disabled
                && !self.active
                && !self.hover
                && matches!(id, QUEUE | LAB | OPEN | DETAILS)
            {
                0xb9c6d6
            } else {
                fg
            };
            self.symbol(&mut img, cx, h * 0.5, size * s, ink);
            if id == REPEAT
                && self.active
                && !disabled
                && let Some(dot) = PathBuilder::from_circle(w - 6. * s, 6. * s, 2. * s)
            {
                fill(&mut img, &dot, &flat(ACCENT));
            }
        }
        if matches!(
            id,
            PREF_COMPACT..=PREF_HISTORY | PREF_RESUME | PREF_AUTO_INTRO | SOUND_DIALOGUE | PREF_SKIP_INTROS..=PREF_SKIP_CREDITS
        ) {
            let x = w - 47. * s;
            let y = (h - 18. * s) / 2.;
            let outside = if disabled {
                0x354255
            } else if self.active {
                0x2d776e
            } else {
                0x5d6f88
            };
            let inside = if disabled {
                0x202936
            } else if self.active {
                0x184c46
            } else {
                0x121923
            };
            fill(
                &mut img,
                &rounded(x, y, 34. * s, 18. * s, 9. * s),
                &flat(outside),
            );
            fill(
                &mut img,
                &rounded(x + s, y + s, 32. * s, 16. * s, 8. * s),
                &flat(inside),
            );
            if let Some(knob) = PathBuilder::from_circle(
                x + if self.active { 25. * s } else { 9. * s },
                y + 9. * s,
                5.4 * s,
            ) {
                fill(
                    &mut img,
                    &knob,
                    &flat(if disabled {
                        0x67768a
                    } else if self.active {
                        ACCENT
                    } else {
                        0x8998ab
                    }),
                );
            }
        }
        Some((img, fg))
    }

    fn symbol(&self, img: &mut Pixmap, cx: f32, cy: f32, size: f32, ink: u32) {
        let id = self.id;
        let scale = size / 24.;
        let flip = if matches!(id, PREV | BACK) { -1. } else { 1. };
        let trans = Transform::from_row(
            scale * flip,
            0.,
            0.,
            scale,
            cx - 12. * scale * flip,
            cy - 12. * scale,
        );
        let paint = flat(ink);
        let stroke = Stroke {
            width: 1.95,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let solid =
            |img: &mut Pixmap, p: &Path| img.fill_path(p, &paint, FillRule::Winding, trans, None);
        let edge = |img: &mut Pixmap, p: &Path| img.stroke_path(p, &paint, &stroke, trans, None);
        let line = |img: &mut Pixmap, points: &[(f32, f32)]| {
            let mut p = PathBuilder::new();
            p.move_to(points[0].0, points[0].1);
            for (x, y) in &points[1..] {
                p.line_to(*x, *y);
            }
            edge(img, &p.finish().unwrap());
        };
        let dot = |img: &mut Pixmap, x: f32, y: f32, r: f32| {
            solid(img, &PathBuilder::from_circle(x, y, r).unwrap())
        };
        match id {
            PLAY if self.text.starts_with("Pause") => {
                // Integer physical stems avoid soft vertical edges at 125/150%.
                let bar = (5. * scale).round();
                let left = (cx - 7. * scale).round();
                let top = (cy - 9. * scale).round();
                let height = (18. * scale).round();
                for x in [left, (cx + 2. * scale).round()] {
                    fill(img, &rounded(x, top, bar, height, 1.35 * scale), &paint);
                }
            }
            PLAY => solid(img, &triangle(5.5, 2., 16.8, 20.)),
            PREV | NEXT => {
                solid(img, &triangle(4., 4.25, 12.5, 15.5));
                solid(img, &rounded(17.5, 4., 2.8, 16., 1.1));
            }
            BACK | FORWARD => {
                line(img, &[(6., 5.), (13., 12.), (6., 19.)]);
                line(img, &[(18., 5.), (18., 19.)]);
            }
            FULL => {
                for (x, sign_x) in [(4., 1.), (20., -1.)] {
                    for (y, sign_y) in [(4., 1.), (20., -1.)] {
                        let a = (x + 5. * sign_x, y);
                        let b = (x, y + 5. * sign_y);
                        let corner = if self.text.starts_with("Exit") {
                            (a.0, b.1)
                        } else {
                            (x, y)
                        };
                        line(img, &[a, corner, b]);
                    }
                }
            }
            VOL => {
                let mut p = PathBuilder::new();
                p.move_to(2., 9.);
                p.line_to(6., 9.);
                p.line_to(11.5, 4.5);
                p.line_to(11.5, 19.5);
                p.line_to(6., 15.);
                p.line_to(2., 15.);
                p.close();
                solid(img, &p.finish().unwrap());
                if self.text.starts_with("Unmute") {
                    line(img, &[(15.75, 9.5), (21., 14.75)]);
                    line(img, &[(15.75, 14.75), (21., 9.5)]);
                } else {
                    let mut p = PathBuilder::new();
                    p.move_to(15.5, 8.4);
                    p.quad_to(18.5, 12., 15.5, 15.6);
                    p.move_to(18.6, 5.5);
                    p.quad_to(24., 12., 18.6, 18.5);
                    edge(img, &p.finish().unwrap());
                }
            }
            OPEN | FOLDER => {
                let mut path = PathBuilder::new();
                path.move_to(3., 18.);
                path.line_to(3., 6.);
                path.quad_to(3., 4., 5., 4.);
                path.line_to(9., 4.);
                path.line_to(11.5, 7.);
                path.line_to(19., 7.);
                path.quad_to(21., 7., 21., 9.);
                path.line_to(21., 17.);
                path.quad_to(21., 19., 19., 19.);
                path.line_to(5., 19.);
                path.quad_to(3., 19., 3., 17.);
                path.close();
                edge(img, &path.finish().unwrap());
                line(img, &[(3.5, 10.5), (20.5, 10.5)]);
            }
            CONTINUE => {
                edge(img, &PathBuilder::from_circle(12., 12., 8.9).unwrap());
                solid(img, &triangle(10., 8., 6.0, 8.));
            }
            START => {
                edge(img, &rounded(3., 4.5, 18., 15., 3.));
                solid(img, &triangle(9.5, 8., 6.5, 8.));
            }
            PREFERENCES => {
                edge(img, &PathBuilder::from_circle(12., 12., 6.8).unwrap());
                dot(img, 12., 12., 2.15);
                for n in 0..8 {
                    let a = n as f32 * std::f32::consts::FRAC_PI_4;
                    let ray = |s: f32| (12. + a.cos() * s, 12. + a.sin() * s);
                    line(img, &[ray(7.), ray(9.5)]);
                }
            }
            REPEAT => {
                line(img, &[(3.8, 11.), (3.8, 8.), (6.2, 5.8), (19.9, 5.8)]);
                line(img, &[(16.6, 2.6), (20., 5.8), (16.6, 9.1)]);
                line(img, &[(20.2, 13.), (20.2, 16.), (17.8, 18.2), (4.1, 18.2)]);
                line(img, &[(7.4, 14.9), (4., 18.2), (7.4, 21.4)]);
            }
            MORE => {
                for x in [4.5, 12., 19.5] {
                    dot(img, x, 12., 1.8);
                }
            }
            QUEUE => {
                for y in [5., 12., 19.] {
                    line(img, &[(3., y), (if y == 5. { 20. } else { 11. }, y)]);
                }
                solid(img, &triangle(15., 10., 7., 10.));
            }
            LAB | DEMO => {
                edge(img, &rounded(2., 4., 20., 16., 3.));
                line(img, &[(12., 4.), (12., 20.)]);
                if id == DEMO {
                    solid(img, &triangle(5., 8.5, 5., 7.));
                }
            }
            SUB => {
                edge(img, &rounded(2., 4., 20., 16., 3.));
                for (a, b, y) in [
                    (6., 11., 11.),
                    (15., 18., 11.),
                    (6., 8., 15.),
                    (12., 18., 15.),
                ] {
                    line(img, &[(a, y), (b, y)]);
                }
            }
            AUDIO => {
                for (x, l) in [(3., 3.), (7.5, 7.), (12., 4.), (16.5, 8.), (21., 2.)] {
                    line(img, &[(x, 12. - l), (x, 12. + l)]);
                }
            }
            CLOSE => {
                line(img, &[(5.5, 5.5), (18.5, 18.5)]);
                line(img, &[(18.5, 5.5), (5.5, 18.5)]);
            }
            UP | DOWN => {
                let (a, b) = if id == UP { (5., 19.) } else { (19., 5.) };
                line(img, &[(12., a), (12., b)]);
                line(img, &[(5., 12.), (12., a), (19., 12.)]);
            }
            REMOVE => {
                line(img, &[(3., 6.), (21., 6.)]);
                line(img, &[(9., 3.), (15., 3.)]);
                line(img, &[(5., 6.), (6.5, 20.5), (17.5, 20.5), (19., 6.)]);
                for x in [10., 14.] {
                    line(img, &[(x, 10.), (x, 16.)]);
                }
            }
            DETAILS => {
                edge(img, &PathBuilder::from_circle(12., 12., 9.25).unwrap());
                dot(img, 12., 8., 1.2);
                line(img, &[(12., 12.), (12., 16.)]);
            }
            _ => {}
        }
    }

    /// Icon, title and one plain sentence; a switch, value or arrow at the
    /// right. The window text keeps the state for screen readers.
    fn draw_setting(&self, p: &Canvas, width: i32, height: i32) {
        let (w, h) = (dp(width, self.dpi), dp(height, self.dpi));
        let enabled = self.state & ODS_DISABLED == 0;
        let link = link_detail(self.id);
        let (title, value, detail) = if let Some(detail) = link {
            let text = self.text.trim_end_matches('›').trim_end();
            let (title, value) = text.split_once(": ").unwrap_or((text, ""));
            (title, value, detail)
        } else if let Some((title, _)) = self.text.rsplit_once("    ") {
            (title, "", switch_detail(self.id))
        } else {
            (self.text, "", "Empty the list of files you opened.")
        };
        let row = menu_art::Setting {
            width,
            height,
            dpi: self.dpi,
            icon: setting_icon(self.id),
            on: (link.is_none() && self.text.contains("    ")).then_some(self.active),
            link: link.is_some(),
            enabled,
            hover: self.hover,
            pressed: self.state & ODS_SELECTED != 0,
            focus: self.state & ODS_FOCUS != 0,
        };
        if let Some(image) = row.render() {
            p.blit(0, 0, image);
        } else {
            p.fill(0, 0, w + 1, h + 1, menu_art::CARD);
        }
        let left = 44;
        let right = if row.on.is_some() {
            60
        } else if row.link {
            34
        } else {
            12
        };
        // A long device name must leave room for the title.
        let value_w = if value.is_empty() {
            0
        } else {
            text_width(value, 13, 500, self.dpi).min((w - left - right) / 2) + 2
        };
        let room = w - left - right - if value_w > 0 { value_w + 12 } else { 0 };
        let ink = if enabled { TEXT } else { 0x8a97a9 };
        let note = if enabled { MUTED } else { 0x74839a };
        if h >= 36 && !detail.is_empty() {
            let top = (h - 36) / 2;
            p.label([left, top, room, 20], title, 14, 600, ink, LEFT);
            p.label([left, top + 19, room, 16], detail, 12, 400, note, LEFT);
        } else {
            p.label([left, 0, room, h], title, 14, 600, ink, LEFT);
        }
        if value_w > 0 {
            p.label(
                [w - right - value_w, 0, value_w, h],
                value,
                13,
                500,
                if enabled { ACCENT } else { note },
                RIGHT,
            );
        }
    }

    pub(super) fn draw(&self, p: &Canvas, width: i32, height: i32) {
        if self.card {
            self.draw_setting(p, width, height);
            return;
        }
        let (w, h) = (dp(width, self.dpi), dp(height, self.dpi));
        let caption = self.caption(w);
        // The clock repaints frequently. Its idle state needs no vector raster.
        let fg = if self.id == CLOCK && !self.hover && self.state & (ODS_FOCUS | ODS_SELECTED) == 0
        {
            p.fill(0, 0, w + 2, h + 2, BG);
            if self.state & ODS_DISABLED != 0 {
                0x78879b
            } else {
                0xc3d0df
            }
        } else if let Some((img, ink)) = self.render(width, height) {
            p.blit(0, 0, img);
            ink
        } else {
            p.fill(0, 0, w + 1, h + 1, self.base());
            TEXT
        };
        if caption.is_empty() {
            return;
        }
        if self.id == SCENE_SKIP {
            if let Some((what, _)) = caption.rsplit_once("  ·  Skip scene") {
                let label = what.strip_prefix("Warning: ").unwrap_or(what);
                let right = if w >= 218 { 100 } else { 42 };
                p.label(
                    [12, 4, w - right - 17, 17],
                    "Content note",
                    11,
                    600,
                    CORAL,
                    LEFT,
                );
                p.label([12, 20, w - right - 17, 23], label, 13, 600, fg, LEFT);
                p.fill(w - right, 11, 1, h - 22, LINE);
                p.label(
                    [w - right + 7, 0, right - 15, h],
                    if w >= 218 { "Skip scene ›" } else { "Skip" },
                    13,
                    600,
                    CORAL,
                    CENTER,
                );
            } else if let Some((destination, label)) = caption
                .strip_prefix("Jump to ")
                .and_then(|v| v.split_once("  ·  "))
            {
                let call = format!("Jump to {destination}");
                if w >= 240 {
                    let right = 117;
                    p.label(
                        [12, 4, w - right - 17, 17],
                        "Scene marker",
                        11,
                        600,
                        ACCENT,
                        LEFT,
                    );
                    p.label([12, 20, w - right - 17, 23], label, 13, 600, fg, LEFT);
                    p.fill(w - right, 11, 1, h - 22, LINE);
                    p.label(
                        [w - right + 6, 0, right - 12, h],
                        &call,
                        13,
                        650,
                        ACCENT,
                        CENTER,
                    );
                } else {
                    p.label([8, 0, w - 16, h], &call, 13, 650, ACCENT, CENTER);
                }
            } else if let Some((title, at)) = caption.split_once("     ") {
                p.label([13, 0, w - 72, h], title, 15, 600, ACCENT, LEFT);
                p.mono([w - 63, 0, 50, h], at, 12, MUTED, RIGHT);
            }
            return;
        }
        if self.id == SLEEP_BADGE {
            // "Cancel sleep timer · pauses in 42 min": the full sentence is
            // the accessible name; the face shows the countdown and a cross.
            let detail = caption.split_once(" · ").map_or(caption, |(_, d)| d);
            let detail = if detail.starts_with("pauses when") {
                "at file end"
            } else {
                detail.strip_prefix("pauses in ").unwrap_or(detail)
            };
            p.label([11, 0, 44, h], "Sleep", 13, 600, ACCENT, LEFT);
            p.label([54, 0, w - 54 - 26, h], detail, 13, 600, fg, LEFT);
            p.label([w - 26, 0, 16, h], "✕", 12, 600, MUTED, CENTER);
            return;
        }
        if self.id == CLOCK {
            if (w <= 120 || (caption.len() > 18 && w < 170))
                && let Some((elapsed, total)) = caption.split_once('/')
            {
                p.mono([0, 0, w, h / 2 + 1], elapsed.trim(), 12, fg, CENTER);
                p.mono(
                    [0, h / 2 - 1, w, h - h / 2 + 1],
                    &format!("/ {}", total.trim()),
                    11,
                    MUTED,
                    CENTER,
                );
            } else {
                p.mono([0, 0, w, h], caption, 13, fg, CENTER);
            }
            return;
        }
        if matches!(
            self.id,
            PREF_COMPACT..=PREF_HISTORY | PREF_RESUME | PREF_AUTO_INTRO | SOUND_DIALOGUE | PREF_SKIP_INTROS..=PREF_SKIP_CREDITS
        ) && let Some((title, status)) = caption.rsplit_once("    ")
        {
            let detail = switch_detail(self.id);
            let disabled = self.state & ODS_DISABLED != 0;
            if h >= 34 {
                p.label([12, 3, w - 101, 18], title, 13, 600, fg, LEFT);
                p.label(
                    [12, 20, w - 101, h - 23],
                    detail,
                    11,
                    400,
                    if disabled { 0x7d8da2 } else { MUTED },
                    LEFT,
                );
            } else {
                p.label([12, 0, w - 101, h], title, 13, 550, fg, LEFT);
            }
            p.mono(
                [w - 91, 0, 32, h],
                status,
                11,
                if disabled {
                    0x7d8da2
                } else if self.active {
                    ACCENT
                } else {
                    MUTED
                },
                RIGHT,
            );
            return;
        }
        if let Some(detail) = link_detail(self.id) {
            // A page link: what it opens on the left, a chevron on the right,
            // so it reads as "go to" rather than as a command.
            let muted = if self.state & ODS_DISABLED != 0 {
                0x7d8da2
            } else {
                MUTED
            };
            let caption = caption.trim_end_matches('›').trim_end();
            if h >= 44 {
                p.label([14, h / 2 - 19, w - 50, 21], caption, 14, 600, fg, LEFT);
                p.label([14, h / 2 + 1, w - 50, 17], detail, 11, 400, muted, LEFT);
            } else {
                p.label([14, 0, w - 50, h], caption, 13, 600, fg, LEFT);
            }
            p.label([w - 34, 0, 20, h], "›", 19, 500, muted, CENTER);
            return;
        }
        let (left, right, size) = match self.id {
            START | FOLDER | CONTINUE => (34, 8, 14),
            OPEN | QUEUE | LAB => (29, 6, 13),
            DETAILS | DEMO => (24, 2, 13),
            _ => (3, 3, 13),
        };
        p.label(
            [left, 0, w - left - right, h],
            caption,
            size,
            600,
            fg,
            CENTER,
        );
    }
}

/// The second line under a switch.
fn switch_detail(id: usize) -> &'static str {
    match id {
        PREF_COMPACT => "Use the mini player for audio.",
        PREF_DARK => "Keep menus in the dark theme.",
        PREF_NEXT => "Continue through the queue when a file ends.",
        PREF_HW => "Use the GPU. Applies after reopening Fio.",
        PREF_HISTORY => "Keep a list of files you opened on this PC.",
        PREF_RESUME => "Continue from your last position.",
        PREF_AUTO_INTRO => "Compare nearby episodes on this PC.",
        SOUND_DIALOGUE => "Lift voices and even out loud scenes.",
        PREF_SKIP_INTROS => "Jump past a found or marked intro as it starts.",
        PREF_SKIP_CREDITS => "Play the next file when a credits chapter starts.",
        PREF_PREVIEWS => "Show a frame while hovering the timeline.",
        PREF_PAUSE_MIN => "Video waits while Fio is minimized; audio plays on.",
        PREF_SEEK_STEP => "← and → move 10 seconds instead of 5.",
        _ => "",
    }
}

fn setting_icon(id: usize) -> Option<&'static str> {
    Some(match id {
        PREF_COMPACT => menu_art::MINI,
        PREF_DARK => menu_art::MOON,
        PREF_NEXT => menu_art::QUEUE,
        PREF_HW => menu_art::CHIP,
        PREF_AUTO_INTRO => menu_art::SEARCH,
        PREF_HISTORY => menu_art::CLOCK,
        PREF_RESUME => menu_art::JUMP,
        PREF_CLEAR => menu_art::BIN,
        SOUND_DIALOGUE => menu_art::SPEECH,
        PREF_SKIP_INTROS => menu_art::SKIP,
        PREF_SKIP_CREDITS => menu_art::FORWARD,
        PREF_PREVIEWS => menu_art::PICTURE,
        PREF_PAUSE_MIN => menu_art::PAUSE,
        PREF_SEEK_STEP => menu_art::RIGHT,
        PREF_ALANG => menu_art::AUDIO,
        PREF_SLANG => menu_art::SUBTITLES,
        SOUND_OUTPUT => menu_art::SPEAKER,
        ABOUT_UPDATES => menu_art::DOWNLOAD,
        PREF_ADVANCED => menu_art::SLIDERS,
        HELP_CENTER_BUTTON => menu_art::HELP,
        HELP_SHORTCUTS => menu_art::CHAPTERS,
        HELP_DOCTOR => menu_art::SCOPES,
        HELP_ABOUT => menu_art::INFO,
        OPEN_LICENSES => menu_art::TEXT,
        _ => return None,
    })
}

/// The second line under a page link in the tool panel.
pub(super) fn link_detail(id: usize) -> Option<&'static str> {
    Some(match id {
        HELP_SHORTCUTS => "Playback, timeline and review commands",
        HELP_DOCTOR => "See the active decoder, tracks and output signal",
        HELP_ABOUT => "Version, release track and open-source notices",
        HELP_CENTER_BUTTON => "Shortcuts, Playback Doctor and About",
        OPEN_LICENSES => "GPL-3.0-or-later and third-party notices",
        ABOUT_UPDATES => "Check for a new version or switch release track",
        PREF_ADVANCED => "Intros, previews, seeking, languages",
        PREF_ALANG => "Fio picks this audio track first in each file",
        PREF_SLANG => "Fio picks these subtitles first in each file",
        SOUND_OUTPUT => "Speakers, headphones or HDMI Fio plays through",
        _ => return None,
    })
}

#[cfg(test)]
#[path = "button_tests.rs"]
mod tests;
