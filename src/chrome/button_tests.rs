use super::*;

// Exercise the exact physical rasterizer used by the Win32 owner-draw callback.
// No change to desktop scaling, registry or other applications.
fn icon(dpi: i32, id: usize, text: &str, state: u32, hover: bool) -> Pixmap {
    let button = Button {
        id,
        text,
        dpi,
        state,
        hover,
        active: false,
        card: false,
    };
    let side = px(if id == PLAY { 50 } else { 38 }, dpi);
    button.render(side, side).unwrap().0
}
fn read(p: &Pixmap, x: u32, y: u32) -> u32 {
    let pixel = p.pixel(x, y).unwrap();
    ((pixel.red() as u32) << 16) | ((pixel.green() as u32) << 8) | pixel.blue() as u32
}
const DPIS: [i32; 7] = [96, 120, 144, 168, 192, 240, 288];

#[test]
fn play_disc_antialiasing_and_optical_alignment() {
    for dpi in DPIS {
        let a = icon(dpi, PLAY, "Play", 0, false);
        let center = a.width() / 2;
        assert_eq!(read(&a, center, center), INK, "solid triangle");
        let b = icon(dpi, PLAY, "Pause", 0, false);
        assert_ne!(read(&b, center, center), INK, "pause is two bars");
        let k = px(5, dpi) as u32;
        for x in [center - k, center + k] {
            assert_eq!(read(&b, x, center), INK);
        }
        let size = a.width();
        for (x, y) in [(0, 0), (size - 1, 0), (0, size - 1), (size - 1, size - 1)] {
            assert_eq!(read(&a, x, y), BG);
        }
        let mut fringe = 0;
        for y in 0..size {
            for x in 0..size {
                let r = ((x as f32 + 0.5 - size as f32 * 0.5)
                    .hypot(y as f32 + 0.5 - size as f32 * 0.5))
                    - size as f32 * 0.5;
                let c = a.pixel(x, y).unwrap();
                // No transparent or half-blended surface passed to GDI.
                assert_eq!(c.alpha(), 255);
                if r > 1.0 {
                    assert_eq!(read(&a, x, y), BG, "overspill at {dpi}");
                }
                if r.abs() < 1. && (32..195).contains(&c.green()) {
                    fringe += 1;
                }
            }
        }
        assert!(fringe > size / 2, "aliased perimeter at {dpi}: {fringe}");
    }
}

#[test]
fn every_state_is_distinct_and_disabled_cannot_look_hovered() {
    let record = std::env::var_os("FIO_RECORD_CONTROLS").is_some();
    if record {
        std::fs::create_dir_all("artifacts/scales").unwrap();
    }
    for dpi in DPIS {
        let variants = [
            icon(dpi, PLAY, "Play", 0, false),
            icon(dpi, PLAY, "Pause", 0, false),
            icon(dpi, PLAY, "Play", 0, true),
            icon(dpi, PLAY, "Play", ODS_SELECTED, true),
            icon(dpi, PLAY, "Play", ODS_FOCUS, false),
            icon(dpi, PLAY, "Play", ODS_DISABLED, false),
        ];
        for (i, a) in variants.iter().enumerate() {
            for b in &variants[..i] {
                assert_ne!(a.data(), b.data());
            }
            if record {
                std::fs::write(format!("artifacts/scales/{dpi}-{i}.rgba"), a.data()).unwrap();
            }
        }
        assert_eq!(
            variants[5].data(),
            icon(dpi, PLAY, "Play", ODS_DISABLED, true).data()
        );
        for (id, title) in BUTTONS.iter().copied().filter(|(id, _)| {
            matches!(
                *id,
                OPEN | QUEUE
                    | LAB
                    | MORE
                    | PREV
                    | NEXT
                    | BACK
                    | FORWARD
                    | VOL
                    | FULL
                    | SUB
                    | AUDIO
                    | UP
                    | DOWN
                    | REMOVE
                    | CLOSE
                    | CONTINUE
            )
        }) {
            let b = icon(dpi, id, title, 0, false);
            assert!(
                b.pixels().iter().filter(|c| c.green() > 100).count() > 6,
                "missing {id} at {dpi}"
            );
        }
    }
}

#[test]
fn secondary_display_rounding_does_not_clip_focus() {
    for dpi in DPIS {
        let button = Button {
            id: PLAY,
            text: "Play",
            state: ODS_FOCUS,
            dpi,
            hover: false,
            active: false,
            card: false,
        };
        for w in -1..=1 {
            let diameter = px(50, dpi);
            let p = button.render(diameter + w, diameter).unwrap().0;
            assert_eq!(p.pixel(0, 0).unwrap().green(), 20);
            let bright = p.pixels().iter().filter(|c| c.red() > 210).count();
            assert!(bright > diameter as usize * 2);
        }
    }
}
