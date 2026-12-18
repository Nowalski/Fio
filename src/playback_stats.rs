//! Live playback telemetry, sampled on the thread that owns libmpv.
//!
//! The player only polls this while the overlay is visible and the selected
//! media has finished loading. See mpv's property reference:
//! https://mpv.io/manual/stable/#properties

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub(crate) const SAMPLE_INTERVAL: Duration = Duration::from_millis(500);
pub(crate) const HISTORY_WINDOW: Duration = Duration::from_secs(60);
const MAX_SAMPLES: usize = 121; // Both endpoints of the 60-second window.
const MAX_CONTIGUOUS_GAP: Duration = Duration::from_millis(1500);

/// Read the raw properties, not their localized on-screen representations.
/// Missing properties must return None. Read counters as integers, not f64.
pub(crate) trait PlaybackStatsSource {
    fn number(&self, property: &str) -> Option<f64>;
    fn integer(&self, property: &str) -> Option<i64>;
    fn string(&self, property: &str) -> Option<String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ActiveDecoder {
    Software,
    Hardware(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sample {
    pub at: Instant,
    /// Start a new graph line segment after an observation gap or seek.
    pub break_before: bool,
    /// Estimated from compressed packets; video may only update per keyframe.
    pub video_bitrate_bps: Option<f64>,
    pub audio_bitrate_bps: Option<f64>,
    /// Nominal rate reported by the container, not proof that video is CFR.
    pub container_fps: Option<f64>,
    /// mpv's recent filter-output estimate, not an exact presentation cadence.
    pub estimated_vf_fps: Option<f64>,
    /// Approximate demuxer buffer in seconds, not the decoder or GPU queue.
    pub demuxer_cache_seconds: Option<f64>,
    /// mpv's raw decoder counter (only certain drop modes increment it).
    pub decoder_drops: Option<u64>,
    /// mpv's separate video-output drop counter.
    pub output_drops: Option<u64>,
    /// Actual active decoding, independent of the user's GPU/CPU preference.
    pub active_decoder: Option<ActiveDecoder>,
}

#[derive(Debug, Default)]
pub(crate) struct PlaybackStats {
    session: Option<u64>,
    history: VecDeque<Sample>,
    break_next: bool,
}

impl PlaybackStats {
    /// Clear on stop or when the active player instance is replaced.
    pub(crate) fn reset(&mut self) {
        self.session = None;
        self.history.clear();
        self.break_next = false;
    }

    /// Use when the same source seeks, or when overlay sampling resumes. The
    /// previous measurements remain in history without a line across the gap.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn mark_discontinuity(&mut self) {
        self.break_next = true;
    }

    /// Poll no faster than 2 Hz. A new input generation clears all samples and
    /// can report its first data immediately. Call on the engine thread with a
    /// generation only after the matching file has loaded.
    pub(crate) fn sample_for(
        &mut self,
        session: u64,
        now: Instant,
        backend: &impl PlaybackStatsSource,
    ) -> bool {
        if self.session != Some(session) {
            self.reset();
            self.session = Some(session);
        }

        let mut break_before = self.break_next;
        if let Some(previous) = self.history.back() {
            let Some(gap) = now.checked_duration_since(previous.at) else {
                return false;
            };
            if gap < SAMPLE_INTERVAL {
                return false;
            }
            break_before |= gap > MAX_CONTIGUOUS_GAP;
        } else {
            break_before = true;
        }

        // Nonfinite/sentinel readings become gaps. Preserve real zero readings
        // for bitrates, cache depth, and counters, not for frame rates.
        let nonnegative = |key| {
            backend
                .number(key)
                .filter(|value| value.is_finite() && *value >= 0.0)
        };
        let fps = |key| nonnegative(key).filter(|value| *value > 0.0);
        let drops = |key| backend.integer(key).and_then(|n| u64::try_from(n).ok());

        let sample = Sample {
            at: now,
            break_before,
            video_bitrate_bps: nonnegative("video-bitrate"),
            audio_bitrate_bps: nonnegative("audio-bitrate"),
            container_fps: fps("container-fps"),
            estimated_vf_fps: fps("estimated-vf-fps"),
            demuxer_cache_seconds: nonnegative("demuxer-cache-duration"),
            decoder_drops: drops("decoder-frame-drop-count"),
            output_drops: drops("frame-drop-count"),
            active_decoder: backend
                .string("hwdec-current")
                .as_deref()
                .and_then(active_decoder),
        };
        self.break_next = false;
        push_sample(&mut self.history, sample);
        true
    }

    pub(crate) fn latest(&self) -> Option<&Sample> {
        self.history.back()
    }

    /// Chronological points; use each timestamp on the x axis, skip None
    /// values and break lines after a gap rather than drawing false zeroes.
    #[cfg(test)]
    pub(crate) fn history(&self) -> &VecDeque<Sample> {
        &self.history
    }
}

/// Add one point on its receiving thread. The engine sends the latest
/// sample only, so it never allocates/copies the chart's entire history.
pub(crate) fn push_sample(history: &mut VecDeque<Sample>, sample: Sample) {
    let at = sample.at;
    if history.back().is_some_and(|last| last.at >= at) {
        return;
    }
    history.push_back(sample);
    while history.len() > MAX_SAMPLES
        || history
            .front()
            .is_some_and(|s| at.saturating_duration_since(s.at) > HISTORY_WINDOW)
    {
        history.pop_front();
    }
}

fn active_decoder(value: &str) -> Option<ActiveDecoder> {
    let name = value.trim();
    match name {
        "no" => Some(ActiveDecoder::Software),
        // Mode settings are not identities of running hardware decoders.
        "" | "auto" | "auto-safe" | "auto-copy" | "auto-copy-safe" | "yes" | "none" => None,
        name if name.len() <= 64
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') =>
        {
            Some(ActiveDecoder::Hardware(name.into()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, collections::HashMap};

    #[derive(Default)]
    struct Fake {
        numbers: HashMap<&'static str, f64>,
        integers: HashMap<&'static str, i64>,
        strings: HashMap<&'static str, &'static str>,
        reads: Cell<usize>,
    }

    impl PlaybackStatsSource for Fake {
        fn number(&self, property: &str) -> Option<f64> {
            self.reads.set(self.reads.get() + 1);
            self.numbers.get(property).copied()
        }

        fn integer(&self, property: &str) -> Option<i64> {
            self.reads.set(self.reads.get() + 1);
            self.integers.get(property).copied()
        }

        fn string(&self, property: &str) -> Option<String> {
            self.reads.set(self.reads.get() + 1);
            self.strings.get(property).map(|s| (*s).to_owned())
        }
    }

    #[test]
    fn reads_current_decoder_nominal_and_estimated_rates_and_separate_counters() {
        let fake = Fake {
            numbers: HashMap::from([
                ("video-bitrate", 5_500_123.0),
                ("audio-bitrate", 192_000.0),
                ("container-fps", 24_000.0 / 1001.0),
                ("estimated-vf-fps", 21.25),
                ("demuxer-cache-duration", 2.5),
            ]),
            integers: HashMap::from([
                ("decoder-frame-drop-count", 17),
                ("frame-drop-count", 9_007_199_254_740_993),
            ]),
            strings: HashMap::from([("hwdec-current", "d3d11va"), ("hwdec", "auto-safe")]),
            ..Fake::default()
        };
        let mut stats = PlaybackStats::default();
        assert!(stats.sample_for(99, Instant::now(), &fake));
        let sample = stats.latest().unwrap();
        assert_eq!(sample.video_bitrate_bps, Some(5_500_123.0));
        assert_eq!(sample.audio_bitrate_bps, Some(192_000.0));
        assert_eq!(sample.container_fps, Some(24_000.0 / 1001.0));
        assert_eq!(sample.estimated_vf_fps, Some(21.25));
        assert_eq!(sample.demuxer_cache_seconds, Some(2.5));
        assert_eq!(sample.decoder_drops, Some(17));
        assert_eq!(sample.output_drops, Some(9_007_199_254_740_993));
        assert_eq!(
            sample.active_decoder,
            Some(ActiveDecoder::Hardware("d3d11va".into()))
        );
        assert_eq!(fake.reads.get(), 8);
    }

    #[test]
    fn separates_unavailable_invalid_and_real_zero_values() {
        let fake = Fake {
            numbers: HashMap::from([
                ("video-bitrate", f64::NAN),
                ("audio-bitrate", 0.0),
                ("container-fps", 0.0),
                ("estimated-vf-fps", f64::INFINITY),
                ("demuxer-cache-duration", -1.0),
            ]),
            integers: HashMap::from([("decoder-frame-drop-count", -1), ("frame-drop-count", 0)]),
            strings: HashMap::from([("hwdec", "auto-safe")]),
            ..Fake::default()
        };
        let mut stats = PlaybackStats::default();
        let t = Instant::now();
        assert!(stats.sample_for(1, t, &fake));
        let point = stats.latest().unwrap();
        assert_eq!(point.video_bitrate_bps, None);
        assert_eq!(point.audio_bitrate_bps, Some(0.0));
        assert_eq!(point.container_fps, None);
        assert_eq!(point.estimated_vf_fps, None);
        assert_eq!(point.demuxer_cache_seconds, None);
        assert_eq!(point.decoder_drops, None);
        assert_eq!(point.output_drops, Some(0));
        assert_eq!(point.active_decoder, None);

        assert!(stats.sample_for(1, t + SAMPLE_INTERVAL, &Fake::default()));
        let point = stats.latest().unwrap();
        assert_eq!(point.audio_bitrate_bps, None);
        assert_eq!(point.output_drops, None);
    }

    #[test]
    fn rejects_policy_values_and_reports_actual_software_and_hardware() {
        for name in [
            "",
            "yes",
            "none",
            "auto-safe",
            "auto-copy-safe",
            "/tmp/foo",
            "bad decoder",
        ] {
            assert_eq!(active_decoder(name), None);
        }
        assert_eq!(active_decoder("no"), Some(ActiveDecoder::Software));
        assert_eq!(
            active_decoder("videotoolbox-copy"),
            Some(ActiveDecoder::Hardware("videotoolbox-copy".into()))
        );
    }

    #[test]
    fn throttles_reads_and_ignores_out_of_order_samples() {
        let fake = Fake::default();
        let mut stats = PlaybackStats::default();
        let start = Instant::now();
        let t = start + Duration::from_secs(1);
        assert!(stats.sample_for(1, t, &fake));
        let read_count = fake.reads.get();
        assert!(!stats.sample_for(1, t, &fake));
        assert!(!stats.sample_for(1, t + Duration::from_millis(499), &fake));
        assert!(!stats.sample_for(1, start, &fake));
        assert_eq!(fake.reads.get(), read_count);
        assert!(stats.sample_for(1, t + SAMPLE_INTERVAL, &fake));
        assert_eq!(stats.history().len(), 2);
        assert_eq!(fake.reads.get(), 2 * read_count);
    }

    #[test]
    fn retains_at_most_one_minute_and_does_not_connect_sparse_samples() {
        let fake = Fake::default();
        let mut stats = PlaybackStats::default();
        let t = Instant::now();
        for idx in 0..400 {
            assert!(stats.sample_for(1, t + SAMPLE_INTERVAL * idx, &fake));
            assert!(stats.history().len() <= MAX_SAMPLES);
        }
        let oldest = stats.history().front().unwrap().at;
        let latest = stats.latest().unwrap().at;
        assert_eq!(latest.duration_since(oldest), HISTORY_WINDOW);
        assert!(!stats.latest().unwrap().break_before);

        let later = latest + Duration::from_secs(7);
        assert!(stats.sample_for(1, later, &fake));
        assert!(stats.latest().unwrap().break_before);
        assert!(stats.history().len() < MAX_SAMPLES);

        let much_later = later + Duration::from_secs(120);
        assert!(stats.sample_for(1, much_later, &fake));
        assert_eq!(stats.history().len(), 1);
        assert!(stats.latest().unwrap().break_before);
    }

    #[test]
    fn discontinuity_survives_a_throttled_tick_without_dropping_history() {
        let fake = Fake::default();
        let mut stats = PlaybackStats::default();
        let t = Instant::now();
        assert!(stats.sample_for(1, t, &fake));
        stats.mark_discontinuity();
        assert!(!stats.sample_for(1, t + Duration::from_millis(20), &fake));
        assert!(stats.sample_for(1, t + SAMPLE_INTERVAL, &fake));
        assert!(stats.latest().unwrap().break_before);
        assert!(stats.sample_for(1, t + SAMPLE_INTERVAL * 2, &fake));
        assert!(!stats.latest().unwrap().break_before);
        assert_eq!(stats.history().len(), 3);
    }

    #[test]
    fn changing_input_or_stopping_cannot_reuse_old_data() {
        let fake = Fake {
            numbers: HashMap::from([("video-bitrate", 4_000_000.0)]),
            integers: HashMap::from([("frame-drop-count", 18)]),
            ..Fake::default()
        };
        let mut stats = PlaybackStats::default();
        let t = Instant::now();
        assert!(stats.sample_for(1, t, &fake));
        assert_eq!(stats.latest().unwrap().output_drops, Some(18));
        let new_input = t + Duration::from_millis(1);
        assert!(stats.sample_for(2, new_input, &Fake::default()));
        assert_eq!(stats.history().len(), 1);
        assert_eq!(stats.latest().unwrap().output_drops, None);
        assert_eq!(stats.latest().unwrap().video_bitrate_bps, None);

        stats.reset();
        assert!(stats.latest().is_none());
        assert!(stats.history().is_empty());
        assert!(stats.sample_for(2, new_input, &Fake::default()));
        assert!(stats.latest().unwrap().break_before);
    }
}
