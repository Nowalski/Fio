//! Sleep timer arithmetic shared by the player shells. A timer only pauses
//! the player; it never sleeps, locks or shuts down the computer.
use std::time::Duration;

/// Offered durations, in minutes.
pub const PRESETS: [u64; 6] = [15, 30, 45, 60, 90, 120];
pub const WARN: Duration = Duration::from_secs(60);

pub fn preset_label(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} minutes"),
        (1, 0) => "1 hour".into(),
        (h, 0) => format!("{h} hours"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Time until the displayed countdown next changes (minutes above one
/// minute, seconds below), never zero so a timer can't spin. The GTK shell
/// refreshes on its existing clock tick instead of a dedicated timer.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn next_wake(remaining: Duration) -> Duration {
    let unit = if remaining > WARN {
        WARN
    } else {
        Duration::from_secs(1)
    };
    let steps = remaining.as_nanos().div_ceil(unit.as_nanos()).max(1);
    let shown = unit.saturating_mul(u32::try_from(steps - 1).unwrap_or(u32::MAX));
    // Above a minute, stop exactly at the one-minute warning boundary.
    remaining
        .saturating_sub(shown.max(if remaining > WARN {
            WARN
        } else {
            Duration::ZERO
        }))
        .max(Duration::from_millis(5))
}

pub fn countdown(remaining: Duration) -> String {
    if remaining > WARN {
        format!("pauses in {} min", remaining.as_secs().div_ceil(60))
    } else {
        let seconds = remaining.as_secs_f64().ceil() as u64;
        format!("pauses in {}:{:02}", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wakes_only_when_the_visible_countdown_changes() {
        let s = Duration::from_secs;
        assert_eq!(next_wake(s(45 * 60)), s(60));
        assert_eq!(next_wake(s(90)), s(30));
        assert_eq!(
            next_wake(Duration::from_millis(60_500)),
            Duration::from_millis(500)
        );
        assert_eq!(next_wake(s(60)), s(1));
        assert_eq!(
            next_wake(Duration::from_millis(42_300)),
            Duration::from_millis(300)
        );
        assert_eq!(next_wake(Duration::ZERO), Duration::from_millis(5));
        // Roughly one wake per minute: a 15-minute timer needs 14 + 60 wakes.
        let mut left = s(15 * 60);
        let mut wakes = 0;
        while left > Duration::ZERO {
            left = left.saturating_sub(next_wake(left));
            wakes += 1;
        }
        assert!(wakes <= 75, "{wakes}");
    }

    #[test]
    fn countdown_text_rounds_up_and_switches_to_seconds() {
        let s = Duration::from_secs;
        assert_eq!(countdown(s(45 * 60)), "pauses in 45 min");
        assert_eq!(countdown(Duration::from_millis(61_000)), "pauses in 2 min");
        assert_eq!(countdown(s(60)), "pauses in 1:00");
        assert_eq!(countdown(Duration::from_millis(41_200)), "pauses in 0:42");
        assert_eq!(preset_label(45), "45 minutes");
        assert_eq!(preset_label(60), "1 hour");
        assert_eq!(preset_label(90), "1 h 30 min");
        assert_eq!(preset_label(120), "2 hours");
    }
}
