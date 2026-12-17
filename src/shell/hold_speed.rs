//! Hold D to play at 2x; release to return to the previous speed. A timer
//! checks the key itself, so a release in another window still restores it.
use super::*;

pub(super) const TIMER: usize = 8;
pub(super) const KEY: u16 = b'D' as u16;
const FAST: f64 = 2.;

impl App {
    /// Key down. Auto-repeat and a second press while held do nothing.
    pub(super) fn hold_start(&mut self, repeat: bool) {
        if repeat
            || self.hold_speed.is_some()
            || !self.loaded
            || self.state.paused
            || self.compare.is_some()
        {
            return;
        }
        let previous = self.state.speed;
        if crate::hold::faster(previous, FAST).is_none() {
            return;
        }
        self.hold_speed = Some(previous);
        self.set("speed", &FAST.to_string());
        self.notify("2× while D is held");
        unsafe {
            SetTimer(self.hwnd, TIMER, 80, None);
        }
    }

    pub(super) fn hold_tick(&mut self) {
        if unsafe { GetKeyState(i32::from(KEY)) } >= 0 {
            self.hold_end();
        }
    }

    pub(super) fn hold_end(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER);
        }
        if let Some(previous) = self.hold_speed.take() {
            self.set("speed", &previous.to_string());
            self.notify(format!("Speed {}", crate::hold::speed_label(previous)));
        }
    }
}
