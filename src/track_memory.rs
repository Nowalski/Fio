//! Per-file audio and subtitle choices and timing, put back the next time
//! the same file opens. Shared by Windows and the GTK app.
//!
//! A track is remembered by its menu label (language, title and codec) and
//! its place among tracks with the same label, never by mpv's track id
//! alone, so a sidecar subtitle found in a different order still matches.
use serde::{Deserialize, Serialize};

/// Longest label kept; longer ones are cut, like the menus do.
const LABEL: usize = 200;
/// Furthest timing offset kept, in seconds.
const DELAY: f64 = 600.;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tracks {
    /// Only set once the viewer picked an audio track for this file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<Pick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<Pick>,
    pub audio_delay: f64,
    pub sub_delay: f64,
    /// A row of `SUBTITLE_SPEEDS`; 0 for normal speed.
    #[serde(skip_serializing_if = "normal")]
    pub sub_speed: f64,
}
fn normal(speed: &f64) -> bool {
    *speed == 0.
}
/// mpv's `sub-speed` as it is kept: an offered correction, else 0.
pub fn kept_speed(speed: f64) -> f64 {
    crate::media::SUBTITLE_SPEEDS
        .iter()
        .map(|(_, v)| *v)
        .find(|v| *v != 1. && (v - speed).abs() < 1e-4)
        .unwrap_or_default()
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    /// Subtitles turned off.
    pub off: bool,
    pub label: String,
    pub nth: usize,
}

impl Pick {
    /// The track with `id` among `rows` of (id, label), or off for `None`.
    pub fn of(rows: &[(i64, &str)], id: Option<i64>) -> Option<Self> {
        let Some(id) = id else {
            return Some(Self {
                off: true,
                ..Default::default()
            });
        };
        let at = rows.iter().position(|r| r.0 == id)?;
        let label = rows[at].1;
        Some(Self {
            off: false,
            label: label.chars().take(LABEL).collect(),
            nth: rows[..at].iter().filter(|r| same(r.1, label)).count(),
        })
    }
    /// The track to select: `Some(None)` for off, `None` if it is gone.
    pub fn find(&self, rows: &[(i64, &str)]) -> Option<Option<i64>> {
        if self.off {
            return Some(None);
        }
        let matching: Vec<i64> = rows
            .iter()
            .filter(|r| same(r.1, &self.label))
            .map(|r| r.0)
            .collect();
        matching
            .get(self.nth)
            .or_else(|| matching.first())
            .map(|id| Some(*id))
    }
}
fn same(label: &str, kept: &str) -> bool {
    label.chars().take(LABEL).eq(kept.chars())
}

impl Tracks {
    /// Only what the viewer changed from the file's own choice as it
    /// opened (`auto`, with zero offsets), so a nudged offset doesn't pin
    /// the subtitle pick and the preferred languages keep working.
    pub fn changes_from(&self, auto: &Self) -> Self {
        Self {
            audio: self.audio.clone().filter(|_| self.audio != auto.audio),
            subtitles: self
                .subtitles
                .clone()
                .filter(|_| self.subtitles != auto.subtitles),
            audio_delay: self.audio_delay,
            sub_delay: self.sub_delay,
            sub_speed: self.sub_speed,
        }
    }
    /// The track picks alone, for the next episode of the season: timing
    /// belongs to one file.
    pub fn picks(&self) -> Option<Self> {
        (self.audio.is_some() || self.subtitles.is_some()).then(|| Self {
            audio: self.audio.clone(),
            subtitles: self.subtitles.clone(),
            ..Default::default()
        })
    }
    pub fn is_empty(&self) -> bool {
        self.audio.is_none()
            && self.subtitles.is_none()
            && self.audio_delay == 0.
            && self.sub_delay == 0.
            && self.sub_speed == 0.
    }
    /// Drop anything a damaged or edited file could make unsafe to apply.
    pub fn bounded(mut self) -> Self {
        let delay = |d: f64| {
            if d.is_finite() {
                // Whole milliseconds, so 0.1 steps read back exactly.
                ((d.clamp(-DELAY, DELAY) * 1000.).round() / 1000.).clamp(-DELAY, DELAY)
            } else {
                0.
            }
        };
        self.audio_delay = delay(self.audio_delay);
        self.sub_delay = delay(self.sub_delay);
        self.sub_speed = kept_speed(self.sub_speed);
        for pick in [&mut self.audio, &mut self.subtitles] {
            if pick.as_ref().is_some_and(|p| {
                p.label.chars().count() > LABEL || p.nth > 1024 || (p.off && !p.label.is_empty())
            }) {
                *pick = None;
            }
        }
        if self.audio.as_ref().is_some_and(|p| p.off) {
            self.audio = None;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_same_track_when_ids_move() {
        let before = [
            (1, "en · Main"),
            (2, "en · Commentary"),
            (3, "en · Commentary"),
        ];
        let pick = Pick::of(&before, Some(3)).unwrap();
        assert_eq!(pick.nth, 1);
        let after = [
            (4, "de · Main"),
            (5, "en · Commentary"),
            (6, "en · Commentary"),
        ];
        assert_eq!(pick.find(&after), Some(Some(6)));
        // One commentary left: still the commentary, not a guess by id.
        assert_eq!(pick.find(&after[..2]), Some(Some(5)));
        assert_eq!(pick.find(&[(1, "fr")]), None);
        let off = Pick::of(&before, None).unwrap();
        assert_eq!(off.find(&after), Some(None));
        assert_eq!(Pick::of(&before, Some(9)), None);
    }
    #[test]
    fn keeps_only_what_changed() {
        let en = Pick::of(&[(1, "en")], Some(1));
        let off = Pick::of(&[(1, "en")], None);
        let auto = Tracks {
            audio: en.clone(),
            subtitles: off.clone(),
            ..Default::default()
        };
        let nudged = Tracks {
            audio_delay: 0.05,
            ..auto.clone()
        };
        let keep = nudged.changes_from(&auto);
        assert_eq!((keep.audio, keep.subtitles), (None, None));
        assert_eq!(keep.audio_delay, 0.05);
        let picked = Tracks {
            subtitles: en.clone(),
            ..auto.clone()
        };
        assert_eq!(picked.changes_from(&auto).subtitles, en);
        assert!(auto.changes_from(&auto).is_empty());
    }
    #[test]
    fn the_next_episode_gets_the_picks_without_the_timing() {
        let timed = Tracks {
            sub_delay: 0.5,
            ..Default::default()
        };
        assert_eq!(timed.picks(), None);
        let off = Tracks {
            subtitles: Pick::of(&[(1, "en")], None),
            ..timed
        };
        let next = off.picks().unwrap();
        assert_eq!((next.subtitles, next.sub_delay), (off.subtitles, 0.));
    }
    #[test]
    fn keeps_only_offered_subtitle_speeds() {
        for (_, v) in crate::media::SUBTITLE_SPEEDS {
            // mpv is given six decimals.
            let read: f64 = format!("{v:.6}").parse().unwrap();
            assert_eq!(kept_speed(read), if v == 1. { 0. } else { v });
            let t = Tracks {
                sub_speed: kept_speed(read),
                ..Default::default()
            };
            assert_eq!(t.is_empty(), v == 1.);
            let json = serde_json::to_string(&t).unwrap();
            assert_eq!(serde_json::from_str::<Tracks>(&json).unwrap().bounded(), t);
        }
        assert_eq!(kept_speed(0.), 0.);
        assert_eq!(kept_speed(7.), 0.);
        assert_eq!(kept_speed(f64::NAN), 0.);
    }
    #[test]
    fn damaged_memory_is_made_safe() {
        let t: Tracks = serde_json::from_str(
            r#"{"audio":{"off":true},"subtitles":{"label":"x","nth":5000},"audio_delay":1e9,"sub_delay":0.1234}"#,
        )
        .unwrap();
        let t = t.bounded();
        assert_eq!(t.audio, None);
        assert_eq!(t.subtitles, None);
        assert_eq!(t.audio_delay, DELAY);
        assert_eq!(t.sub_delay, 0.123);
        assert!(Tracks::default().is_empty());
        let none: Tracks = serde_json::from_str("{}").unwrap();
        assert!(none.is_empty());
        assert_eq!(
            serde_json::to_string(&none).unwrap(),
            r#"{"audio_delay":0.0,"sub_delay":0.0}"#
        );
    }
}
