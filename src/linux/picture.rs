//! Picture zoom and pan, as on Windows: Ctrl+wheel zooms around the
//! pointer, a drag pans while zoomed, and 0 resets.

/// Zoom steps are powers of two, as libmpv's `video-zoom` is.
pub const MAX_ZOOM: f64 = 4.;
const MAX_PAN: f64 = 0.75;

/// The centred picture rectangle `(x, y, w, h)` inside a `w` × `h` view.
pub fn fit(w: f64, h: f64, aspect: f64) -> (f64, f64, f64, f64) {
    if !(aspect.is_finite() && aspect > 0. && w > 0. && h > 0.) {
        return (0., 0., w.max(0.), h.max(0.));
    }
    if w / h > aspect {
        let pw = h * aspect;
        ((w - pw) / 2., 0., pw, h)
    } else {
        let ph = w / aspect;
        (0., (h - ph) / 2., w, ph)
    }
}

/// Where the pointer sits across the picture, −0.5 to 0.5.
fn anchor(cursor: f64, origin: f64, span: f64) -> f64 {
    let span = span.max(1.);
    (cursor - origin).clamp(0., span) / span - 0.5
}

pub fn clamp_pan(x: f64, y: f64) -> (f64, f64) {
    (x.clamp(-MAX_PAN, MAX_PAN), y.clamp(-MAX_PAN, MAX_PAN))
}

/// New zoom and pan after `amount` zoom steps with the pointer at
/// `(cx, cy)` over the picture `frame`, keeping that spot in place.
pub fn step(
    zoom: f64,
    pan: (f64, f64),
    amount: f64,
    (cx, cy): (f64, f64),
    (fx, fy, fw, fh): (f64, f64, f64, f64),
) -> (f64, (f64, f64)) {
    let next = (zoom + amount).clamp(0., MAX_ZOOM);
    if next <= 0. {
        return (0., (0., 0.));
    }
    let shift = 1. / 2f64.powf(next) - 1. / 2f64.powf(zoom);
    let u = anchor(cx, fx, fw) * shift;
    let v = anchor(cy, fy, fh) * shift;
    (next, clamp_pan(pan.0 + u, pan.1 + v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_letterbox_and_pillarbox() {
        assert_eq!(fit(1000., 600., 16. / 9.).0, 0.);
        assert_eq!(fit(1000., 600., 4. / 3.), (100., 0., 800., 600.));
        assert_eq!(fit(600., 900., 2.), (0., 300., 600., 300.));
        assert_eq!(fit(800., 600., f64::NAN), (0., 0., 800., 600.));
    }

    #[test]
    fn zoom_keeps_the_centre_and_resets_at_zero() {
        let frame = (0., 0., 800., 600.);
        assert_eq!(
            step(0., (0., 0.), 0.25, (400., 300.), frame),
            (0.25, (0., 0.))
        );
        let (z, (x, y)) = step(0., (0., 0.), 1., (800., 0.), frame);
        assert_eq!(z, 1.);
        assert!(x < 0. && y > 0.);
        assert_eq!(step(1., (0.3, 0.2), -2., (10., 10.), frame), (0., (0., 0.)));
        assert_eq!(step(4., (0., 0.), 1., (400., 300.), frame).0, MAX_ZOOM);
        assert_eq!(clamp_pan(5., -5.), (0.75, -0.75));
    }
}
