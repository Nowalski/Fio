//! Playback-owner audio output recovery. Nothing here changes a system
//! endpoint, device volume, selected track, or user mute/pause preference.
use crate::mpv::Player;
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Format {
    pub layout: String,
    pub hz: i64,
    pub channels: i64,
}
impl Format {
    pub fn read(p: &Player, key: &str) -> Self {
        p.read_node(key, |node| Self {
            layout: node
                .item("channels")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(40)
                .collect(),
            hz: node
                .item("samplerate")
                .and_then(|v| v.integer())
                .filter(|n| *n > 0 && *n <= 768_000)
                .unwrap_or_default(),
            channels: node
                .item("channel-count")
                .and_then(|v| v.integer())
                .filter(|n| *n > 0 && *n <= 64)
                .unwrap_or_default(),
        })
        .unwrap_or_default()
    }
    pub fn describe(layout: &str, channels: i64, hz: i64) -> String {
        let layout = if !layout.is_empty() {
            layout.to_owned()
        } else if channels > 0 {
            format!("{channels} channels")
        } else {
            return "Not reported".into();
        };
        if hz > 0 {
            format!("{layout} · {} kHz", hz as f64 / 1_000.)
        } else {
            layout
        }
    }
    pub fn summary(&self, backend: &str) -> String {
        if backend == "null" {
            return "No sound (null output)".into();
        }
        let description = Self::describe(&self.layout, self.channels, self.hz);
        if backend.is_empty() {
            description
        } else {
            format!("{description} ({})", backend.to_ascii_uppercase())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconnectResult {
    Confirmed,
    Unavailable,
    Failed,
    NoOutput,
    PositionUnconfirmed,
}
impl ReconnectResult {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Confirmed => "Audio output reconnected.",
            Self::Unavailable => "There is no active audio output to reconnect.",
            Self::Failed => "This audio engine could not reconnect the output.",
            Self::NoOutput => {
                "No usable audio output confirmed. Check the Windows device, then try again."
            }
            Self::PositionUnconfirmed => {
                "Audio reconnect was requested, but Fio couldn't confirm the paused position."
            }
        }
    }
}

pub struct Reconnect {
    pub until: Instant,
    pub reconfigured: bool,
    pub restarted: bool,
    hold: Option<f64>,
}

fn paused_position(local: bool, paused: bool, seekable: bool, at: Option<f64>) -> Option<f64> {
    (local && paused && seekable)
        .then_some(at)
        .flatten()
        .filter(|t| t.is_finite() && *t >= 0.)
}

pub fn moves_transport(args: &[String]) -> bool {
    let cmd = args.first().map(String::as_str);
    matches!(cmd, Some("seek" | "frame-step" | "frame-back-step"))
        || (matches!(cmd, Some("set" | "cycle")) && args.get(1).is_some_and(|s| s == "pause"))
}

impl Reconnect {
    pub fn start(p: &Player, local: bool) -> Result<Self, ReconnectResult> {
        if p.get("current-ao").is_empty()
            || p.flag("seeking")
            || p.flag("eof-reached")
            || p.number("aid").is_none_or(|n| n <= 0.)
        {
            return Err(ReconnectResult::Unavailable);
        }
        let paused_local = local && p.flag("pause") && p.flag("seekable");
        let hold = if paused_local {
            let motion = p.read_node("track-list", |tracks| {
                tracks.array().iter().any(|track| {
                    track.item("type").and_then(|x| x.as_str()) == Some("video")
                        && track.item("selected").is_some_and(|x| x.flag())
                        && !track.item("image").is_some_and(|x| x.flag())
                        && !track.item("albumart").is_some_and(|x| x.flag())
                })
            });
            // On paused A/V, mpv retains its visible video PTS by itself.
            // Do not force a video seek to fix audio-only buffer advancement.
            paused_position(true, motion == Some(false), true, p.number("time-pos"))
        } else {
            None
        };
        // This command is internal in the pinned mpv. It reopens the same
        // driver/route, unlike audio-reload (which reloads an external track).
        p.command(&["ao-reload"])
            .map_err(|_| ReconnectResult::Failed)?;
        if let Some(t) = hold {
            // mpv can advance a paused playhead by already-buffered audio.
            // Queue the exact restore now, before later user transport intents.
            p.command(&["seek", &format!("{t:.7}"), "absolute+exact"])
                .map_err(|_| ReconnectResult::PositionUnconfirmed)?;
        }
        Ok(Self {
            until: Instant::now() + Duration::from_secs(4),
            reconfigured: false,
            restarted: false,
            hold,
        })
    }
    pub fn user_moved(&mut self) {
        // The restore seek has already been queued. Never issue another one
        // against newer transport input, and don't demand its previous PTS.
        self.hold = None;
    }
    pub fn result(&self, p: &Player, event: bool) -> Option<ReconnectResult> {
        let expired = Instant::now() >= self.until;
        if !expired && (!event || !self.reconfigured || (self.hold.is_some() && !self.restarted)) {
            return None;
        }
        let backend = p.get("current-ao");
        if !self.reconfigured
            || backend.is_empty()
            || backend == "null"
            || Format::read(p, "audio-out-params").channels == 0
        {
            return expired.then_some(ReconnectResult::NoOutput);
        }
        if let Some(t) = self.hold
            && (!self.restarted
                || !p.flag("pause")
                || p.flag("seeking")
                || p.number("time-pos").is_none_or(|at| (at - t).abs() > 0.002))
        {
            return expired.then_some(ReconnectResult::PositionUnconfirmed);
        }
        Some(ReconnectResult::Confirmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_seeks_playing_live_or_unknown_media_during_recovery() {
        assert_eq!(paused_position(true, true, true, Some(0.)), Some(0.));
        assert_eq!(paused_position(true, true, true, Some(3.)), Some(3.));
        for flags in [
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            assert_eq!(paused_position(flags.0, flags.1, flags.2, Some(3.)), None);
        }
        assert_eq!(paused_position(true, true, true, Some(f64::NAN)), None);
    }
    #[test]
    fn labels_route_without_treating_null_as_sound_or_guessing_layout() {
        let audio = Format {
            layout: "stereo".into(),
            channels: 2,
            hz: 48_000,
        };
        assert_eq!(Format::describe("5.1", 6, 48_000), "5.1 · 48 kHz");
        assert_eq!(audio.summary("wasapi"), "stereo · 48 kHz (WASAPI)");
        assert_eq!(audio.summary("null"), "No sound (null output)");
        assert_eq!(Format::default().summary(""), "Not reported");
    }
}
