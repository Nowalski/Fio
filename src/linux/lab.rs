//! Frame Lab for the GTK shell: a second, muted video (B) beside the playing
//! one (A), side by side or as a wipe. A keeps the audio and the timeline;
//! B follows A plus an offset, holds the exact frame while paused, and is
//! re-aligned when it drifts during playback.
use super::{Desktop, Source, model::file_title, render::Surface};
use crate::mpv::{EndFile, Player};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// Drift tolerated while both play before B is re-seeked.
const LIVE_DRIFT: f64 = 0.165;
const NUDGE_INTERVAL: Duration = Duration::from_millis(360);
/// Paused B is re-seeked when it is further than this from A + offset.
const HOLD_TOLERANCE: f64 = 0.004;
const MS: f64 = 0.001;

pub(super) struct Lab {
    player: Player,
    /// One render context per player: dropped before a new one is made.
    surface: Option<Surface>,
    path: PathBuf,
    loaded: bool,
    offset: f64,
    wipe: bool,
    divider: f64,
    held: Option<f64>,
    last_nudge: Option<Instant>,
    playing: bool,
    /// B is always drawn in software, so it tone maps HDR like A does.
    tone: super::tone::Tone,
}

/// A swap waiting for the old B to open as A.
pub(super) struct Swap {
    /// The old A, which becomes B.
    path: PathBuf,
    offset: f64,
    wipe: bool,
    divider: f64,
    at: f64,
}

impl Drop for Lab {
    /// libmpv aborts if a player is destroyed while its render context
    /// lives, and fields drop in declaration order (player first).
    fn drop(&mut self) {
        self.surface = None;
    }
}

/// Where B should be for A's position, kept inside B's length.
pub(super) fn b_target(a: f64, offset: f64, b_duration: Option<f64>) -> (f64, bool) {
    let want = a + offset;
    let end = b_duration.filter(|d| d.is_finite() && *d > 0.);
    let clamped = want
        .max(0.)
        .min(end.map_or(f64::INFINITY, |d| (d - 0.001).max(0.)));
    (clamped, (clamped - want).abs() > 0.0005)
}

/// One frame of B, falling back to 1/24 s for unknown rates.
pub(super) fn frame_step(fps: Option<f64>) -> f64 {
    fps.filter(|f| f.is_finite() && (1.0..=480.).contains(f))
        .map_or(1. / 24., |f| 1. / f)
}

pub(super) fn offset_label(offset: f64) -> String {
    if offset.abs() < 0.0005 {
        "in sync".into()
    } else if offset.abs() < 1. {
        format!("{:+.0} ms", offset * 1000.)
    } else {
        format!("{offset:+.3} s")
    }
}

impl Desktop {
    pub(super) fn lab_open(&mut self, path: PathBuf) -> Result<(), String> {
        if !self.lab_source_ok() {
            return Err("Open a local video as A first, then compare it with B.".into());
        }
        if !crate::media::explicit_file(&path)
            || !crate::media::extension(&path, crate::media::VIDEO)
        {
            return Err("Choose a local video file for B.".into());
        }
        self.lab_close();
        // A and B must be compared at the same framing; Frame Lab has no
        // picture zoom of its own.
        self.picture_reset();
        let player = Player::new(self.player.api.clone(), 0, true, true, false, 0.)?;
        player.set("aid", "no")?;
        // Reaching its end must not leave B paused when A seeks back.
        player.set("keep-open-pause", "no")?;
        let area = self.lab_area(false);
        let surface = Surface::software(&player, area)?;
        player.open_at(&path, None, true)?;
        self.lab = Some(Lab {
            player,
            surface: Some(surface),
            path,
            loaded: false,
            offset: 0.,
            wipe: false,
            divider: 0.5,
            held: None,
            last_nudge: None,
            playing: false,
            tone: Default::default(),
        });
        self.ui.value("lab_divider", 0.5);
        self.lab_layout();
        Ok(())
    }

    fn lab_area(&self, wipe: bool) -> super::ffi::Ptr {
        self.ui.w(if wipe { "cpu_bw" } else { "cpu_b" })
    }

    /// Frame Lab compares a local video (A) with another file (B).
    pub(super) fn lab_ready(&self) -> bool {
        self.lab.is_some() || self.lab_source_ok()
    }

    /// A is a moving local video: not a stream, still image or cover art.
    fn lab_source_ok(&self) -> bool {
        self.loaded
            && self.tracks.video
            && !self.tracks.still
            && !self.tracks.cover
            && !self.live
            && self.local().is_some()
    }

    pub(super) fn lab_close(&mut self) {
        if self.lab.take().is_some() {
            for id in ["cpu_b", "cpu_bw", "lab_tag_a", "lab_tag_b", "lab_bar"] {
                self.ui.show(id, false);
            }
        }
    }

    /// Show the right B area and controls for the current mode.
    fn lab_layout(&mut self) {
        let Some(lab) = &self.lab else {
            return;
        };
        let wipe = lab.wipe;
        self.ui.show("cpu_b", !wipe);
        self.ui.show("cpu_bw", wipe);
        self.ui.show("lab_bar", true);
        // B's own video window stacks above overlay labels in a wipe.
        self.ui.show("lab_tag_a", !wipe);
        self.ui.show("lab_tag_b", !wipe);
        self.ui.show("lab_divider", wipe);
        self.ui
            .button_label("lab_mode", if wipe { "Side by side" } else { "Wipe" });
        self.lab_label();
    }

    fn lab_label(&self) {
        if let Some(lab) = &self.lab {
            let (_, outside) = b_target(self.position, lab.offset, lab.player.number("duration"));
            let mut text = format!(
                "B: {}   ·   {}",
                file_title(&lab.path),
                offset_label(lab.offset)
            );
            if !lab.loaded {
                text.push_str("   ·   opening…");
            } else if outside {
                text.push_str("   ·   outside B");
            }
            self.ui.label("lab_label", &text);
            self.ui.tooltip("lab_label", &text);
        }
    }

    pub(super) fn lab_toggle_mode(&mut self) -> Result<(), String> {
        let Some(lab) = &mut self.lab else {
            return Ok(());
        };
        lab.wipe = !lab.wipe;
        let wipe = lab.wipe;
        let area = if wipe { "cpu_bw" } else { "cpu_b" };
        if let Some(surface) = &mut lab.surface {
            surface.move_to(self.ui.w(area));
            surface.set_clip(wipe.then_some(lab.divider));
            surface.refresh();
        }
        self.lab_layout();
        Ok(())
    }

    pub(super) fn lab_divider(&mut self, v: f64) {
        if let Some(lab) = &mut self.lab {
            lab.divider = v.clamp(0., 1.);
            if lab.wipe
                && let Some(surface) = &mut lab.surface
            {
                surface.set_clip(Some(lab.divider));
                surface.refresh();
            }
        }
    }

    /// Shift+Left/Right in a wipe; returns false when there is no wipe to move.
    pub(super) fn lab_step_divider(&mut self, by: f64) -> bool {
        let Some(divider) = self
            .lab
            .as_ref()
            .filter(|lab| lab.wipe)
            .map(|lab| lab.divider)
        else {
            return false;
        };
        let v = (divider + by).clamp(0., 1.);
        self.lab_divider(v);
        unsafe { super::ffi::gtk_range_set_value(self.ui.w("lab_divider"), v) };
        true
    }

    pub(super) fn lab_nudge(&mut self, by: f64) {
        if let Some(lab) = &mut self.lab {
            lab.offset = ((lab.offset + by) / MS).round() * MS;
            lab.held = None;
        }
        self.lab_label();
    }

    pub(super) fn lab_frame(&mut self, frames: f64) {
        let step = self
            .lab
            .as_ref()
            .map(|lab| frame_step(lab.player.number("container-fps")));
        // Snap to whole frames, not milliseconds: rounding 41.708 ms to
        // 42 ms each press drifts a frame after about 18 presses at 23.976.
        if let Some(step) = step
            && let Some(lab) = &mut self.lab
        {
            lab.offset = ((lab.offset + step * frames) / step).round() * step;
            lab.held = None;
            self.lab_label();
        }
    }

    pub(super) fn lab_reset(&mut self) {
        if let Some(lab) = &mut self.lab {
            lab.offset = 0.;
            lab.held = None;
        }
        self.lab_label();
    }

    /// Swap A and B: B's file becomes the playing one, A moves to B, and
    /// the offset flips so the same pictures stay paired.
    pub(super) fn lab_swap(&mut self) -> Result<(), String> {
        let Some(lab) = &self.lab else {
            return Ok(());
        };
        let Some(Source::File(a)) = self.source.clone() else {
            return Ok(());
        };
        let (b, offset, wipe) = (lab.path.clone(), lab.offset, lab.wipe);
        let divider = lab.divider;
        let at = self.position + offset;
        self.lab_close();
        // Keep the queue position, so Next and Previous still work. A B
        // from outside the queue takes A's place; swapping back restores it.
        let index = self.queue.iter().position(|p| p == &b).or_else(|| {
            let i = self.current?;
            *self.queue.get_mut(i)? = b.clone();
            Some(i)
        });
        self.open(Source::File(b), index, true)?;
        self.lab_pending = Some(Swap {
            path: a,
            offset: -offset,
            wipe,
            divider,
            at,
        });
        Ok(())
    }

    /// After a swap, reopen the old A as B once the new A has loaded.
    fn lab_after_swap(&mut self) -> Result<(), String> {
        if !self.loaded || self.lab.is_some() {
            return Ok(());
        }
        let Some(swap) = self.lab_pending.take() else {
            return Ok(());
        };
        // The swap's position wins over the file's saved resume time.
        self.ab.resume = false;
        self.seek(swap.at)?;
        self.lab_open(swap.path)?;
        if let Some(lab) = &mut self.lab {
            lab.offset = swap.offset;
            lab.divider = swap.divider;
        }
        self.ui.value("lab_divider", swap.divider);
        if swap.wipe {
            self.lab_toggle_mode()?;
        }
        Ok(())
    }

    /// Polled by the main loop: drain B's events, then keep B aligned.
    pub(super) fn lab_tick(&mut self) -> Result<(), String> {
        self.lab_after_swap()?;
        // This runs on every pass of the main loop: ask mpv nothing while
        // Frame Lab is closed.
        if self.lab.is_none() {
            return Ok(());
        }
        let a_paused = self.paused;
        let a_speed = self.player.number("speed").unwrap_or(1.);
        let a_pos = self.player.number("time-pos").unwrap_or(self.position);
        let a_seeking = self.player.flag("seeking");
        let mut failed = false;
        let mut relabel = false;
        if let Some(lab) = &mut self.lab {
            for _ in 0..64 {
                let e = unsafe { &*(lab.player.api.mpv_wait_event)(lab.player.raw, 0.) };
                match e.id {
                    0 => break,
                    8 => {
                        // B is always drawn in software; turn it as its
                        // file asks, as A is.
                        let _ = super::turn::apply(&lab.player, true, 0);
                        lab.loaded = true;
                        lab.held = None;
                        relabel = true;
                    }
                    7 if !e.data.is_null() => {
                        let end = unsafe { &*e.data.cast::<EndFile>() };
                        if end.reason == 4 {
                            failed = true;
                        }
                    }
                    _ => {}
                }
            }
            if lab.loaded {
                let _ = lab.tone.sync(&lab.player, true);
            }
            if lab.loaded && !failed && !a_seeking {
                let (target, outside) = b_target(a_pos, lab.offset, lab.player.number("duration"));
                if let Some(surface) = &mut lab.surface
                    && surface.set_dark(outside)
                {
                    surface.refresh();
                    relabel = true;
                }
                let b_pos = lab.player.number("time-pos").unwrap_or(target);
                let b_seeking = lab.player.flag("seeking");
                if a_paused {
                    if lab.playing {
                        lab.player.set("pause", "yes")?;
                        lab.playing = false;
                        lab.held = None;
                    }
                    let moved = lab.held.is_none_or(|h| (h - target).abs() > HOLD_TOLERANCE);
                    if moved && !b_seeking {
                        lab.player
                            .command(&["seek", &format!("{target:.6}"), "absolute+exact"])?;
                        lab.held = Some(target);
                        relabel = true;
                    }
                } else {
                    lab.held = None;
                    if (lab.player.number("speed").unwrap_or(1.) - a_speed).abs() > 0.001 {
                        lab.player.set("speed", &format!("{a_speed}"))?;
                    }
                    if !lab.playing {
                        lab.player
                            .command(&["seek", &format!("{target:.6}"), "absolute+exact"])?;
                        lab.player.set("pause", "no")?;
                        lab.playing = true;
                        lab.last_nudge = Some(Instant::now());
                    } else if !b_seeking
                        && (b_pos - target).abs() > LIVE_DRIFT
                        && lab.last_nudge.is_none_or(|t| t.elapsed() > NUDGE_INTERVAL)
                    {
                        lab.player
                            .command(&["seek", &format!("{target:.6}"), "absolute+exact"])?;
                        lab.last_nudge = Some(Instant::now());
                    }
                }
            }
        }
        if failed {
            self.lab_close();
            return Err("Could not open B. Choose another video file.".into());
        }
        if relabel {
            self.lab_label();
        }
        Ok(())
    }

    pub(super) fn lab_refresh(&self) {
        if let Some(surface) = self.lab.as_ref().and_then(|lab| lab.surface.as_ref()) {
            surface.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b_follows_a_plus_offset_inside_its_own_timeline() {
        assert_eq!(b_target(10., 0.04, Some(60.)), (10.04, false));
        assert_eq!(b_target(0.02, -0.04, Some(60.)), (0., true));
        let (t, outside) = b_target(70., 0., Some(60.));
        assert!(outside && (t - 59.999).abs() < 1e-9);
        assert_eq!(b_target(5., 0., None), (5., false));
    }

    #[test]
    fn frame_steps_and_labels() {
        assert!((frame_step(Some(25.)) - 0.04).abs() < 1e-12);
        assert!((frame_step(None) - 1. / 24.).abs() < 1e-12);
        assert!((frame_step(Some(f64::NAN)) - 1. / 24.).abs() < 1e-12);
        assert_eq!(offset_label(0.), "in sync");
        assert_eq!(offset_label(0.04), "+40 ms");
        assert_eq!(offset_label(-0.0417), "-42 ms");
        assert_eq!(offset_label(15.), "+15.000 s");
    }
}
