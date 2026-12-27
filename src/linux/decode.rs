//! Live decode readout for Linux: the same mpv telemetry as the Windows
//! overlay (`crate::playback_stats`), shown as a small badge over the video.
//! Nothing is sampled while the readout is off.
use super::Desktop;
use crate::mpv::Player;
use crate::playback_stats::{ActiveDecoder, PlaybackStats, PlaybackStatsSource, Sample};
use std::time::Instant;

#[derive(Default)]
pub(super) struct DecodeView {
    pub on: bool,
    stats: PlaybackStats,
    session: u64,
}

struct Source<'a>(&'a Player);

impl PlaybackStatsSource for Source<'_> {
    fn number(&self, key: &str) -> Option<f64> {
        self.0.number(key)
    }
    fn integer(&self, key: &str) -> Option<i64> {
        self.0
            .number(key)
            .filter(|v| v.is_finite() && v.fract() == 0.)
            .map(|v| v as i64)
    }
    fn string(&self, key: &str) -> Option<String> {
        let v = self.0.get(key);
        (!v.is_empty()).then_some(v)
    }
}

fn rate(v: Option<f64>) -> String {
    match v {
        Some(b) if b >= 1_000_000. => format!("{:.2} Mb/s", b / 1_000_000.),
        Some(b) => format!("{:.0} kb/s", b / 1000.),
        None => "n/a".into(),
    }
}

pub(super) fn describe(s: Option<&Sample>) -> String {
    let decoder = match s.and_then(|s| s.active_decoder.as_ref()) {
        Some(ActiveDecoder::Hardware(name)) => format!("GPU · {name}"),
        Some(ActiveDecoder::Software) => "CPU · software".into(),
        None => "Decoder n/a".into(),
    };
    let fps = |v: Option<f64>| v.map_or_else(|| "n/a".into(), |v| format!("{v:.2}"));
    let count = |v: Option<u64>| v.map_or_else(|| "n/a".into(), |v| v.to_string());
    let cache = s
        .and_then(|v| v.demuxer_cache_seconds)
        .map_or_else(|| "n/a".into(), |v| format!("{v:.1} s"));
    format!(
        "Live decode\n{decoder}  ·  video {}  ·  audio {}\nfps {} container / {} filtered  ·  cache {cache}\ndropped: decoder {}  ·  output {}",
        rate(s.and_then(|v| v.video_bitrate_bps)),
        rate(s.and_then(|v| v.audio_bitrate_bps)),
        fps(s.and_then(|v| v.container_fps)),
        fps(s.and_then(|v| v.estimated_vf_fps)),
        count(s.and_then(|v| v.decoder_drops)),
        count(s.and_then(|v| v.output_drops)),
    )
}

impl Desktop {
    pub(super) fn decode_toggle(&mut self) {
        self.decode.on = !self.decode.on;
        self.decode.stats.reset();
        self.ui.button_label(
            "decode",
            if self.decode.on {
                "Live decode readout: on"
            } else {
                "Live decode readout: off"
            },
        );
        self.decode_tick();
        if !(self.loaded && self.tracks.video) {
            // Nothing shows it yet; say what changed.
            self.toast(if self.decode.on {
                "Live decode readout on. It shows while a video plays."
            } else {
                "Live decode readout off."
            });
        }
    }

    /// A new file starts a new history.
    pub(super) fn decode_file_changed(&mut self) {
        self.decode.session += 1;
    }

    /// At most twice a second, and only while the readout is on.
    pub(super) fn decode_tick(&mut self) {
        let visible = self.decode.on && self.loaded && self.tracks.video;
        if !visible {
            self.ui.show("decode_badge", false);
            return;
        }
        let session = self.decode.session;
        if self
            .decode
            .stats
            .sample_for(session, Instant::now(), &Source(&self.player))
            || self.decode.stats.latest().is_none()
        {
            self.ui
                .label("decode_badge", &describe(self.decode.stats.latest()));
        }
        self.ui.decode_below(self.lab.is_some());
        self.ui.show("decode_badge", true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readout_says_not_available_instead_of_zero() {
        let text = describe(None);
        assert!(text.contains("Decoder n/a"));
        assert!(text.contains("video n/a"));
        assert_eq!(rate(Some(4_500_000.)), "4.50 Mb/s");
        assert_eq!(rate(Some(128_000.)), "128 kb/s");
    }
}
