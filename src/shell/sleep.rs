//! Session-only sleep timer. Off means no Win32 timer, no tick and no work.
//! While armed, one one-shot timer wakes when the visible countdown changes:
//! about once a minute, then once a second during the final minute. It only
//! pauses Fio; it never sleeps, locks or shuts down the PC.
use super::*;

pub(super) const TIMER: usize = 7;
pub(super) const PRESETS: [u64; 6] = [15, 30, 45, 60, 90, 120];
const WARN: Duration = Duration::from_secs(60);
const EXTEND: Duration = Duration::from_secs(10 * 60);
const MAX: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Default)]
pub(super) struct Sleep {
    deadline: Option<Instant>,
    preset: Option<u64>,
    at_end: bool,
    warned: bool,
}

/// Time until the displayed countdown next changes (minutes above one
/// minute, seconds below), never zero so a timer can't spin.
fn next_wake(remaining: Duration) -> Duration {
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

fn countdown(remaining: Duration) -> String {
    if remaining > WARN {
        format!("pauses in {} min", remaining.as_secs().div_ceil(60))
    } else {
        let seconds = remaining.as_secs_f64().ceil() as u64;
        format!("pauses in {}:{:02}", seconds / 60, seconds % 60)
    }
}

impl Sleep {
    pub(super) fn armed(&self) -> bool {
        self.deadline.is_some() || self.at_end
    }
    fn remaining(&self) -> Option<Duration> {
        self.deadline
            .map(|at| at.saturating_duration_since(Instant::now()))
    }
    fn final_minute(&self) -> bool {
        self.remaining().is_some_and(|left| left <= WARN)
    }
    fn label(&self) -> String {
        match self.remaining() {
            Some(left) => countdown(left),
            None if self.at_end => "pauses when this file ends".into(),
            None => String::new(),
        }
    }
}

impl App {
    pub(super) fn sleep_menu(&self) -> Vec<popup::Item> {
        let can_end = self.loaded
            && !self.info.still
            && !self.repeat
            && !self.live_timeline()
            && self.state.duration > 0.;
        let mut items = vec![(
            0,
            if self.sleep.armed() {
                format!("Sleep timer {}", self.sleep.label())
            } else {
                "Sleep timer is off".into()
            },
            false,
            false,
        )];
        items.push(if self.sleep.armed() {
            (SLEEP_OFF, "Cancel sleep timer".into(), true, false)
        } else {
            (SLEEP_OFF, "Off".into(), true, true)
        });
        items.push((0, String::new(), false, false));
        for (i, minutes) in PRESETS.iter().enumerate() {
            let label = if *minutes >= 60 && minutes % 60 == 0 {
                format!(
                    "{} hour{}",
                    minutes / 60,
                    if *minutes == 60 { "" } else { "s" }
                )
            } else if *minutes >= 60 {
                format!("{} h {} min", minutes / 60, minutes % 60)
            } else {
                format!("{minutes} minutes")
            };
            items.push((
                SLEEP_PRESET + i,
                label,
                true,
                self.sleep.deadline.is_some() && self.sleep.preset == Some(*minutes),
            ));
        }
        items.push((
            SLEEP_END,
            if self.repeat {
                "When this file ends (turn off Repeat)".into()
            } else {
                "When this file ends".into()
            },
            can_end || self.sleep.at_end,
            self.sleep.at_end,
        ));
        if self.sleep.deadline.is_some() {
            items.push((SLEEP_EXTEND, "Add 10 minutes".into(), true, false));
        }
        items.extend([
            (0, String::new(), false, false),
            (
                0,
                "Only pauses Fio. Your PC's power settings are unchanged.".into(),
                false,
                false,
            ),
        ]);
        items
    }

    pub(super) fn sleep_action(&mut self, id: usize) {
        match id {
            SLEEP_OFF | SLEEP_BADGE if self.sleep.armed() => {
                self.sleep_cancel();
                self.notify("Sleep timer cancelled.");
            }
            SLEEP_END => {
                if self.sleep.at_end {
                    self.sleep_cancel();
                    self.notify("Sleep timer cancelled.");
                } else if self.repeat {
                    self.notify("Turn off Repeat file first: a repeating file never ends.");
                } else if self.loaded && !self.info.still && !self.live_timeline() {
                    self.sleep_cancel();
                    self.sleep.at_end = true;
                    self.notify("Playback will pause when this file ends.");
                    self.layout_sleep();
                }
            }
            SLEEP_EXTEND => {
                if let Some(at) = self.sleep.deadline {
                    let now = Instant::now();
                    let next = at.max(now) + EXTEND;
                    self.sleep.deadline = Some(next.min(now + MAX));
                    self.sleep.warned = false;
                    self.sleep.preset = None;
                    self.sleep_arm();
                    self.notify(format!("Sleep timer {}.", self.sleep.label()));
                }
            }
            _ if (SLEEP_PRESET..SLEEP_PRESET + PRESETS.len()).contains(&id) => {
                let minutes = PRESETS[id - SLEEP_PRESET];
                self.sleep_cancel();
                self.sleep.deadline = Some(Instant::now() + Duration::from_secs(minutes * 60));
                self.sleep.preset = Some(minutes);
                self.sleep_arm();
                self.notify(format!(
                    "Sleep timer on: playback {}. Press Z to change it.",
                    self.sleep.label()
                ));
            }
            _ => {}
        }
    }

    fn sleep_arm(&mut self) {
        if let Some(left) = self.sleep.remaining() {
            let wait = next_wake(left).as_millis().clamp(5, u128::from(u32::MAX)) as u32;
            unsafe {
                SetTimer(self.hwnd, TIMER, wait, None);
            }
        }
        self.layout_sleep();
    }

    pub(super) fn sleep_cancel(&mut self) {
        let was = self.sleep.armed();
        self.sleep = Sleep::default();
        if was {
            unsafe {
                KillTimer(self.hwnd, TIMER);
            }
            self.layout_sleep();
        }
    }

    /// The one-shot timer fired; WM_TIMER already killed it.
    pub(super) fn sleep_tick(&mut self) {
        let Some(left) = self.sleep.remaining() else {
            return;
        };
        if left <= Duration::from_millis(20) {
            self.sleep_cancel();
            self.sleep_pause("Sleep timer paused playback.");
            return;
        }
        if left <= WARN && !self.sleep.warned {
            self.sleep.warned = true;
            self.notify("Pausing in 1 minute. Press Z or click Sleep to keep watching.");
        }
        self.sleep_arm();
    }

    fn sleep_pause(&mut self, message: &str) {
        if self.compare.is_some() {
            if self.pair_playing() {
                self.toggle_pair();
            }
        } else if self.loaded && !self.state.paused {
            self.set("pause", "yes");
        }
        self.notify(message);
    }

    /// Called once when the playing file reaches its end. Returns true when
    /// the timer consumed the end, so the queue must not advance.
    pub(super) fn sleep_at_end(&mut self) -> bool {
        if !self.sleep.at_end {
            return false;
        }
        self.sleep_cancel();
        self.sleep_pause("Sleep timer: stopped at the end of this file.");
        true
    }

    /// A timed sleep spans files; an end-of-file sleep belongs to one file.
    pub(super) fn sleep_file_changed(&mut self) {
        if self.sleep.at_end {
            self.sleep_cancel();
            self.notify("Sleep timer cancelled: a different file opened. Press Z to set it again.");
        }
    }

    /// A repeating file never ends, so an end-of-file timer can't fire.
    pub(super) fn sleep_repeat_changed(&mut self) {
        if self.repeat && self.sleep.at_end {
            self.sleep_cancel();
            self.notify("Repeat file is on, so the end-of-file sleep timer was cancelled.");
        }
    }

    /// Windowed and mini player: a header badge while armed, when it fits.
    /// Fullscreen: over the picture while controls show and in the final
    /// minute, where it matters most.
    fn sleep_badge_rect(&self) -> Option<(i32, i32, i32, i32)> {
        if !self.sleep.armed() || self.closing {
            None
        } else if self.mini {
            (self.w >= 480).then_some((self.w - 166 - 8 - 136, 7, 136, 34))
        } else if self.full.is_some() {
            (self.sleep.final_minute() || self.hud_open()).then_some((18, 18, 196, 40))
        } else {
            let x = self.last_fps_width - 182;
            (x >= 240).then_some((x, 10, 176, 36))
        }
    }

    pub(super) fn layout_sleep(&self) {
        let badge = self.ctrl(SLEEP_BADGE);
        if badge.is_null() {
            return;
        }
        match self.sleep_badge_rect() {
            Some((x, y, w, h)) => {
                self.name(
                    SLEEP_BADGE,
                    &format!("Cancel sleep timer · {}", self.sleep.label()),
                );
                self.show(SLEEP_BADGE, x, y, w, h, true);
                if self.full.is_some() {
                    unsafe {
                        let mut client = RECT::default();
                        GetClientRect(badge, &mut client);
                        let radius = px(16, self.dpi);
                        let clip = CreateRoundRectRgn(
                            0,
                            0,
                            client.right + 1,
                            client.bottom + 1,
                            radius,
                            radius,
                        );
                        if !clip.is_null() && SetWindowRgn(badge, clip, 1) == 0 {
                            DeleteObject(clip);
                        }
                        SetWindowPos(
                            badge,
                            HWND_TOP,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                } else {
                    unsafe {
                        SetWindowRgn(badge, null_mut(), 1);
                    }
                }
            }
            None => unsafe {
                if IsWindowVisible(badge) != 0 {
                    if GetFocus() == badge {
                        SetFocus(self.hwnd);
                    }
                    ShowWindow(badge, SW_HIDE);
                }
            },
        }
        // The header title stops before the badge.
        if self.full.is_none() && !self.mini {
            self.partial(0, 0, self.w, super::layout::TOP);
        }
    }

    /// Right edge for header text: before the badge only when it is shown.
    pub(super) fn sleep_title_limit(&self, normal: i32) -> i32 {
        match self.sleep_badge_rect() {
            Some((x, ..)) if self.full.is_none() => normal.min(x - 8),
            _ => normal,
        }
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
    }
}
