//! Turning the picture when it is drawn in software.
//!
//! libmpv's render API says every backend can rotate (`vo_libmpv` sets
//! `VO_CAP_ROTATE90`), but the software backend can't: a phone video with a
//! rotation tag, or Fio's Rotate button, makes `mp_image_crop` abort the
//! whole app (seen with mpv 0.37; mpv master is the same). A software
//! surface therefore tells mpv to ignore rotation, and Fio turns the picture
//! in FFmpeg's `transpose` filter instead. OpenGL keeps mpv's own rotation.
use crate::mpv::Player;

const LABEL: &str = "@fioturn";

/// Makes mpv draw this player's picture unturned; [`apply`] turns it.
pub fn software(p: &Player) -> Result<(), String> {
    p.set("video-rotate", "no")
}

/// The filter that turns a picture clockwise by `degrees`, if any.
pub fn filter(degrees: i64) -> Option<String> {
    let graph = match degrees.rem_euclid(360) {
        90 => "transpose=clock",
        180 => "hflip,vflip",
        270 => "transpose=cclock",
        _ => return None,
    };
    Some(format!("{LABEL}:lavfi=[{graph}]"))
}

/// The clockwise turn the file's own rotation tag asks for.
/// Drops the turn, e.g. before another file opens (its own turn is
/// added once it has loaded).
pub fn clear(p: &Player) {
    let _ = p.command(&["vf", "remove", LABEL]);
}
pub fn tagged(p: &Player) -> i64 {
    p.number("current-tracks/video/demux-rotation")
        .map_or(0, |r| r as i64)
}

/// Shows the file turned `extra` degrees clockwise on top of its own tag.
pub fn apply(p: &Player, software: bool, extra: i64) -> Result<(), String> {
    if !software {
        return p.set("video-rotate", &extra.rem_euclid(360).to_string());
    }
    let _ = p.command(&["vf", "remove", LABEL]);
    match filter(tagged(p) + extra) {
        Some(f) => p.command(&["vf", "add", &f]),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_map_to_transpose() {
        assert_eq!(filter(0), None);
        assert_eq!(filter(360), None);
        assert_eq!(
            filter(90).as_deref(),
            Some("@fioturn:lavfi=[transpose=clock]")
        );
        assert_eq!(
            filter(450).as_deref(),
            Some("@fioturn:lavfi=[transpose=clock]")
        );
        assert_eq!(filter(180).as_deref(), Some("@fioturn:lavfi=[hflip,vflip]"));
        assert_eq!(
            filter(-90).as_deref(),
            Some("@fioturn:lavfi=[transpose=cclock]")
        );
        // mpv only turns in quarter steps; anything else stays as it is.
        assert_eq!(filter(45), None);
    }
}
