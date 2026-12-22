//! Dialogue boost, shared by both shells: one labelled libmpv audio filter
//! that lifts the speech band and evens out loud and quiet passages. Only
//! FFmpeg's built-in LGPL filters are used, and it works on any channel
//! layout, so surround output stays surround.

/// The label lets Fio add and remove its own filter without touching any
/// other `af` entry.
const LABEL: &str = "@fiodialogue";

/// Rumble cut, gentle compression with make-up gain, a presence lift around
/// 2.5 kHz where consonants sit, then a limiter so the lift never clips.
const GRAPH: &str = "lavfi=[highpass=f=80,\
acompressor=threshold=0.125:ratio=3:attack=10:release=250:makeup=2,\
equalizer=f=2500:t=q:w=1:g=4,\
alimiter=limit=0.9:level=0]";

/// The libmpv command that turns the boost on or off.
pub fn command(on: bool) -> Vec<String> {
    if on {
        vec!["af".into(), "add".into(), format!("{LABEL}:{GRAPH}")]
    } else {
        vec!["af".into(), "remove".into(), LABEL.into()]
    }
}

pub fn label(on: bool) -> &'static str {
    if on {
        "Dialogue boost on. Voices are lifted and loud scenes evened out."
    } else {
        "Dialogue boost off."
    }
}

/// mpv's `replaygain` value: each track's own tag, or none.
pub fn replay_gain(on: bool) -> &'static str {
    if on { "track" } else { "no" }
}

pub fn replay_gain_label(on: bool) -> &'static str {
    if on {
        "ReplayGain on. Music with volume tags plays at an even level."
    } else {
        "ReplayGain off."
    }
}

/// mpv's `audio-channels` value: two speakers, or what the output takes.
pub fn stereo(on: bool) -> &'static str {
    if on { "stereo" } else { "auto-safe" }
}

pub fn stereo_label(on: bool) -> &'static str {
    if on {
        "Stereo mix on."
    } else {
        "Stereo mix off."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removes_only_its_labelled_filter() {
        let on = command(true);
        assert_eq!(on[..2], ["af", "add"]);
        assert!(on[2].starts_with("@fiodialogue:lavfi=["));
        assert!(on[2].ends_with(']'));
        // A comma outside the brackets would split mpv's filter list.
        assert!(!on[2].contains(' '));
        assert_eq!(command(false), ["af", "remove", "@fiodialogue"]);
    }
}
