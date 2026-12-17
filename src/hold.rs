//! Hold-for-speed, shared by both shells: while a key is held, play at a
//! faster rate, then return to exactly the speed the viewer had.

/// The held rate, or `None` when the viewer already plays this fast or
/// the current speed is unusable.
pub fn faster(current: f64, fast: f64) -> Option<f64> {
    (current.is_finite() && current > 0. && current < fast - 0.01).then_some(fast)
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
    }
}
