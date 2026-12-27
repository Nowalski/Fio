//! Session-only sleep timer. Off means no Win32 timer, no tick and no work.
//! While armed, one one-shot timer wakes when the visible countdown changes:
//! about once a minute, then once a second during the final minute. It only
//! pauses Fio; it never sleeps, locks or shuts down the PC.
use super::*;

pub(super) const TIMER: usize = 7;
pub(super) use crate::sleep_clock::PRESETS;
use crate::sleep_clock::{WARN, countdown, next_wake};
const EXTEND: Duration = Duration::from_secs(10 * 60);
const MAX: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Default)]
pub(super) struct Sleep {
    deadline: Option<Instant>,
    preset: Option<u64>,
    pub(super) at_end: bool,
    warned: bool,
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
            let label = crate::sleep_clock::preset_label(*minutes);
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
            // A file still opening (slow share, stream) would start playing
            // after this: look again shortly and pause it once it is up.
            if self.loading && !self.dead {
                unsafe {
                    SetTimer(self.hwnd, TIMER, 250, None);
                }
                return;
            }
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
        // Restoring a minimized window must not undo this pause.
        self.paused_for_minimize = false;
        // Pausing on the last frame must not open the next file.
        self.queue_finish.clear();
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
                        let clip = crate::chrome::rounded_region(
                            client.right,
                            client.bottom,
                            crate::chrome::overlay_radius(self.dpi),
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
