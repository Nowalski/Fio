//! Hold-for-speed, shared by both shells: while a key is held, play at a
//! faster rate, then return to exactly the speed the viewer had.

/// The held rate, or `None` when the viewer already plays this fast or
/// the current speed is unusable.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn faster(current: f64, fast: f64) -> Option<f64> {
    (current.is_finite() && current > 0. && current < fast - 0.01).then_some(fast)
}

/// Playback speeds offered by both shells' menus and [ ] keys.
pub const SPEEDS: &[f64] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];

/// The next listed speed below or above `current`, if any.
pub fn step(current: f64, up: bool) -> Option<f64> {
    if up {
        SPEEDS.iter().copied().find(|x| *x > current + 0.001)
    } else {
        SPEEDS.iter().rev().copied().find(|x| *x < current - 0.001)
    }
}

/// The menu row closest to `speed`.
#[cfg_attr(windows, allow(dead_code))]
pub fn nearest(speed: f64) -> usize {
    (0..SPEEDS.len())
        .min_by(|a, b| {
            (SPEEDS[*a] - speed)
                .abs()
                .total_cmp(&(SPEEDS[*b] - speed).abs())
        })
        .unwrap_or(3)
}

pub fn speed_label(speed: f64) -> String {
    let text = format!("{speed:.2}");
    format!("{}×", text.trim_end_matches('0').trim_end_matches('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_speeds_up_and_labels_plainly() {
        assert_eq!(faster(1., 2.), Some(2.));
        assert_eq!(faster(0.5, 2.), Some(2.));
        assert_eq!(faster(2., 2.), None);
        assert_eq!(faster(3., 2.), None);
        assert_eq!(faster(f64::NAN, 2.), None);
        assert_eq!(speed_label(1.), "1×");
        assert_eq!(speed_label(1.25), "1.25×");
        assert_eq!(speed_label(0.5), "0.5×");
        assert_eq!(step(1., true), Some(1.25));
        assert_eq!(step(1., false), Some(0.75));
        assert_eq!(step(1.1, false), Some(1.));
        assert_eq!(step(4., true), None);
        assert_eq!(step(0.25, false), None);
        assert_eq!(SPEEDS[nearest(1.)], 1.);
        assert_eq!(SPEEDS[nearest(1.6)], 1.5);
        assert_eq!(SPEEDS[nearest(9.)], 4.);
    }
}
