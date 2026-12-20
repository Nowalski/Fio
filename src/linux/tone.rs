//! HDR to SDR tone mapping when the picture is drawn in software.
//!
//! The OpenGL renderer tone maps HDR10 and HLG itself. Fio's default Linux
//! surface is software, and there mpv only converts PQ or HLG to SDR by
//! clipping: highlights blow out to white and bright colors shift hue. A
//! software surface therefore adds FFmpeg's `tonemap` (Hable) for those
//! files. Tone mapping runs in 32-bit float, so the picture is first fitted
//! into 1920 × 1080; mpv scales the result to the window as usual.
use crate::mpv::Player;

const LABEL: &str = "@fiotone";
const MAX_W: i64 = 1920;
const MAX_H: i64 = 1080;

/// Whether the decoder's picture is HDR that needs tone mapping.
pub fn hdr(gamma: &str) -> bool {
    matches!(gamma, "pq" | "hlg")
}

/// The decoded size fitted inside 1920 × 1080, with even sides for 4:2:0.
pub fn fitted(w: i64, h: i64) -> (i64, i64) {
    if w <= 0 || h <= 0 {
        return (MAX_W, MAX_H);
    }
    let scale = (MAX_W as f64 / w as f64)
        .min(MAX_H as f64 / h as f64)
        .min(1.);
    let even = |v: f64| ((v / 2.).round() as i64 * 2).max(2);
    (even(w as f64 * scale), even(h as f64 * scale))
}

/// The filter that tone maps a `w` × `h` BT.2020 PQ or HLG picture to
/// Rec.709 SDR. The input is named, because mpv does not pass its color
/// tags into the filter graph.
pub fn filter(gamma: &str, w: i64, h: i64) -> String {
    let (w, h) = fitted(w, h);
    let tin = if gamma == "hlg" {
        "arib-std-b67"
    } else {
        "smpte2084"
    };
    format!(
        "{LABEL}:lavfi=[zscale=w={w}:h={h}:tin={tin}:pin=2020:min=2020_ncl:t=linear:npl=100,\
         format=gbrpf32le,\
         zscale=p=bt709,tonemap=tonemap=hable:desat=0,\
         zscale=t=bt709:m=bt709:r=tv,format=yuv420p]"
    )
}

/// What the tone mapper did for one player.
#[derive(Default)]
pub struct Tone {
    /// The decoded size the filter was last tried for (None: SDR).
    tried: Option<Option<(i64, i64)>>,
    /// Whether the filter is in mpv's chain now.
    on: bool,
}

impl Tone {
    /// Brings `p`'s filter in step with its decoded picture. Call it on each
    /// tick; it only touches mpv's filter chain when the picture changed,
    /// so an FFmpeg without `zscale` is asked once, not on every tick.
    /// Returns true when an HDR picture could not be tone mapped just now.
    pub fn sync(&mut self, p: &Player, software: bool) -> bool {
        // OpenGL tone maps in mpv itself; skip the per-tick property read.
        if !software && self.tried == Some(None) {
            return false;
        }
        let gamma = if software {
            p.get("video-dec-params/gamma")
        } else {
            String::new()
        };
        let want = hdr(&gamma).then(|| {
            let n = |k| p.number(k).map_or(0, |v| v as i64);
            (n("video-dec-params/w"), n("video-dec-params/h"))
        });
        if self.tried == Some(want) {
            return false;
        }
        self.clear(p);
        self.tried = Some(want);
        if let Some((w, h)) = want {
            // First in the chain: the size it names is the decoded,
            // unrotated picture, so it must run before `@fioturn`.
            self.on = p.command(&["vf", "pre", &filter(&gamma, w, h)]).is_ok();
            return !self.on;
        }
        false
    }
    /// Removes the filter, e.g. before another file opens.
    pub fn clear(&mut self, p: &Player) {
        self.tried = None;
        if std::mem::take(&mut self.on) {
            let _ = p.command(&["vf", "remove", LABEL]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pq_and_hlg_are_tone_mapped() {
        assert!(hdr("pq") && hdr("hlg"));
        assert!(!hdr("bt.1886") && !hdr("srgb") && !hdr(""));
    }

    #[test]
    fn large_pictures_fit_1080p_and_stay_even() {
        assert_eq!(fitted(3840, 2160), (1920, 1080));
        assert_eq!(fitted(3840, 1600), (1920, 800));
        assert_eq!(fitted(4096, 1716), (1920, 804));
        assert_eq!(fitted(1280, 720), (1280, 720));
        assert_eq!(fitted(1919, 1079), (1920, 1080));
        assert_eq!(fitted(0, 0), (1920, 1080));
    }

    #[test]
    fn the_filter_names_its_size() {
        assert!(
            filter("pq", 3840, 2160)
                .starts_with("@fiotone:lavfi=[zscale=w=1920:h=1080:tin=smpte2084:")
        );
    }
}
