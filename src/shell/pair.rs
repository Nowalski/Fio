//! A is the playback/audio master. B holds exact frames for review, runs a
//! separate muted decoder during playback, and rejoins A after seeks or drift.
use super::*;

const LIVE_DRIFT: f64 = 0.165;
const NUDGE_INTERVAL: Duration = Duration::from_millis(360);

#[derive(Default)]
pub(super) struct PairTransport {
    pub play: bool,
    starting: bool,
    waiting_for_a: Option<(f64, Instant)>,
    resume_b_after_seek: bool,
    last_nudge: Option<Instant>,
}

fn projected(s: &State, at: Instant) -> f64 {
    if s.paused || s.seeking || s.eof {
        s.position
    } else {
        s.position + at.elapsed().as_secs_f64().min(0.16) * s.speed.max(0.25)
    }
}

impl App {
    pub(super) fn pair_playing(&self) -> bool {
        self.compare.as_ref().is_some_and(|b| b.transport.play)
    }

    pub(super) fn pause_for_review(&mut self) {
        self.queue_finish.clear();
        self.set("pause", "yes");
        if let Some(b) = &mut self.compare {
            b.transport.play = false;
            b.transport.starting = false;
            b.transport.waiting_for_a = None;
            b.transport.resume_b_after_seek = false;
            b.last = None;
            b.engine.run(&["set", "pause", "yes"]);
        }
        self.sync_labels();
    }

    pub(super) fn toggle_pair(&mut self) {
        if self.pair_playing() {
            self.pause_for_review();
        } else {
            let Some(b) = &mut self.compare else { return };
            b.transport.play = true;
            b.transport.starting = true;
            b.last = None;
            if self.state.eof {
                self.seek(0.);
            }
            self.align_pair();
            self.sync_labels();
        }
    }

    pub(super) fn stage_pair_seek(&mut self, at: f64) {
        let Some(b) = &mut self.compare else { return };
        if !b.transport.play {
            return;
        }
        b.transport.starting = true;
        b.transport.waiting_for_a = Some((at, Instant::now()));
        b.transport.resume_b_after_seek = false;
        b.last = None;
        b.engine.run(&["set", "pause", "yes"]);
        self.set("pause", "yes");
    }

    pub(super) fn align_pair(&mut self) {
        let Some(b) = &mut self.compare else {
            return;
        };
        if !b.loaded || self.state.seeking || b.requested.is_some() {
            return;
        }
        if let Some((_, start)) = b.transport.waiting_for_a {
            if start.elapsed() > Duration::from_secs(4) {
                self.pause_for_review();
                self.notify("The pair is paused. Press Play after the seek settles.");
            }
            return;
        }
        if self.state.eof && !b.transport.starting && b.transport.play {
            self.pause_for_review();
            return;
        }
        if self.state.speed > 0.
            && (b.state.speed - self.state.speed).abs() > 0.005
            && (b.sent_speed - self.state.speed).abs() > 0.005
        {
            b.sent_speed = self.state.speed;
            b.engine
                .run(&["set", "speed", &self.state.speed.to_string()]);
        }
        let target = self.state.position + b.offset;
        let was_out = b.outside;
        b.outside = target < 0. || (b.state.duration > 0. && target >= b.state.duration);
        if b.outside {
            if !was_out || !b.state.paused {
                b.engine.run(&["set", "pause", "yes"]);
            }
            b.last = None;
            if b.transport.play && b.transport.starting && self.state.paused && self.drag.is_none()
            {
                b.transport.starting = false;
                self.set("pause", "no");
            }
        } else if b.transport.play && !b.transport.starting {
            let goal = projected(&self.state, self.a_seen) + b.offset;
            let drift = (goal - projected(&b.state, b.seen)).abs();
            let adjust = b
                .transport
                .last_nudge
                .is_none_or(|n| n.elapsed() >= NUDGE_INTERVAL);
            let bound = (b.state.duration - 0.003).max(0.);
            if was_out || (adjust && ((b.state.paused && !self.state.paused) || b.state.eof)) {
                let to = goal.clamp(0., bound);
                b.transport.resume_b_after_seek = true;
                b.transport.last_nudge = Some(Instant::now());
                b.requested = Some(to);
                b.engine.send(Command::Seek(to));
            } else if !self.state.paused && !b.state.seeking && drift > LIVE_DRIFT && adjust {
                let to = goal.clamp(0., bound);
                b.transport.last_nudge = Some(Instant::now());
                b.requested = Some(to);
                b.engine.send(Command::Seek(to));
            }
        } else if self.state.paused {
            let aligned = b.last.is_some_and(|last| (last - target).abs() < 0.0001);
            if !aligned {
                b.requested = Some(target);
                b.engine.send(Command::Seek(target));
            } else if b.transport.play && b.transport.starting && self.drag.is_none() {
                b.transport.starting = false;
                b.transport.last_nudge = Some(Instant::now());
                b.engine.run(&["set", "pause", "no"]);
                self.set("pause", "no");
            }
        }
        let changed = self.compare.as_ref().is_some_and(|b| b.outside != was_out);
        if changed {
            self.layout();
        }
        if self.full.is_none() {
            self.partial(0, 56, self.w, 38);
        }
    }

    pub(super) fn pair_offset(&mut self, seconds: f64) {
        let Some(b) = &mut self.compare else {
            return;
        };
        b.offset = (b.offset + seconds).clamp(-120., 120.);
        b.last = None;
        if b.transport.play {
            let at = self.state.position;
            self.seek(at);
        }
        self.align_pair();
    }

    /// Shift+minus / Shift+plus: move B by one of A's frames (1/24 s when
    /// the rate is unknown), keeping the offset on a whole millisecond.
    pub(super) fn pair_frame(&mut self, frames: f64) {
        let fps = self.info.fps;
        let step = if fps.is_finite() && (1.0..=480.).contains(&fps) {
            1. / fps
        } else {
            1. / 24.
        };
        let Some(old) = self.compare.as_ref().map(|b| b.offset) else {
            return;
        };
        let new = ((old + step * frames) * 1000.).round() / 1000.;
        self.pair_offset(new - old);
        if let Some(b) = &self.compare {
            self.notify(format!("B offset {:+.0} ms", b.offset * 1000.));
        }
    }

    pub(super) fn pair_a_restarted(&mut self, s: &State) {
        if let Some(b) = &mut self.compare
            && let Some((at, _)) = b.transport.waiting_for_a
            && !s.seeking
            && (s.position - at).abs() < 0.22
        {
            b.transport.waiting_for_a = None;
        }
    }

    pub(super) fn b_restarted(&mut self) {
        if let Some(b) = &mut self.compare
            && b.transport.play
            && b.transport.resume_b_after_seek
            && !b.outside
        {
            b.transport.resume_b_after_seek = false;
            b.engine.run(&["set", "pause", "no"]);
        }
    }
}
