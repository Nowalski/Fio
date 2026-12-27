//! Optional, reversible viewing look for Linux: the Cinema 3D LUT and a
//! brightness trim, for local Rec.709 SDR video only. Windows applies the
//! same look in its GPU renderer; the Linux software surface has no LUT
//! stage, so FFmpeg's `eq` and `lut3d` filters run in mpv's video chain
//! instead. Nothing is written into the file and the look is per session.
use super::Desktop;
use std::path::PathBuf;

pub(super) const LIMIT: i32 = 30;
const LABEL: &str = "@fiolook";
const BRIGHT: &str = "@fiobright";
const LUT: &[u8] = include_bytes!("../../assets/Fio-Cinema.cube");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Look {
    pub cinema: bool,
    pub brightness: i32,
}

#[derive(Default)]
pub(super) struct LookState {
    /// What the person chose; kept while a file can't take it.
    pub wanted: Look,
    /// What mpv's video chain holds now.
    sent: Look,
    lut: Option<PathBuf>,
    /// The reason last shown in the menu, so the labels only change on news.
    shown: Option<Option<&'static str>>,
}

/// Same gate as Windows: Rec.709 primaries with an SDR transfer.
pub(super) fn sdr709(primaries: &str, gamma: &str) -> bool {
    primaries == "bt.709" && matches!(gamma, "bt.1886" | "srgb" | "gamma2.2" | "bt.709")
}

/// The mpv `vf add` entries for a look, empty for the original picture.
/// Brightness comes first, as in mpv's own equalizer (before the LUT).
pub(super) fn filters(look: Look, lut: &str) -> Vec<String> {
    let mut out = Vec::new();
    if look.brightness != 0 {
        let b = f64::from(look.brightness.clamp(-LIMIT, LIMIT)) / 100.;
        out.push(format!("{BRIGHT}:eq=brightness={b:.2}"));
    }
    if look.cinema {
        // %n% quotes a path of any characters for mpv's option parser.
        out.push(format!(
            "{LABEL}:lut3d=file=%{}%{lut}:interp=tetrahedral",
            lut.len()
        ));
    }
    out
}

fn lut_file() -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    let dir = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Caches/io.github.nowalski.Fio"))
        .ok_or("No private folder for the Cinema look.")?;
    #[cfg(not(target_os = "macos"))]
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .ok_or("No private folder for the Cinema look.")?
        .join("fio-player");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("Fio-Cinema.cube");
    if std::fs::read(&path).ok().as_deref() != Some(LUT) {
        let tmp = dir.join(format!("Fio-Cinema.{}.tmp", std::process::id()));
        std::fs::write(&tmp, LUT).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

impl Desktop {
    /// Why the look can't apply to what is playing now, if it can't.
    pub(super) fn look_blocked(&self) -> Option<&'static str> {
        if self.lab.is_some() {
            return Some("Frame Lab always compares original colors.");
        }
        if !self.loaded || !self.tracks.video || self.tracks.still {
            return Some("Open a local SDR movie to adjust its picture.");
        }
        if self.local().is_none() {
            return Some("Viewing looks are for local movies.");
        }
        // The decoder's values: Fio's own tone mapping makes the filtered
        // picture of an HDR file look like SDR to mpv.
        // Untagged files say `auto` there; mpv's own guess is what it draws.
        let value = |name: &str| {
            let own = self.player.get(&format!("video-dec-params/{name}"));
            if matches!(own.as_str(), "auto" | "unknown") {
                self.player.get(&format!("video-params/{name}"))
            } else {
                own
            }
        };
        let primaries = value("primaries");
        let gamma = value("gamma");
        if primaries.is_empty() {
            return Some("Waiting for the picture…");
        }
        if !sdr709(&primaries, &gamma) {
            return Some("Rec.709 SDR movies only. HDR sources stay original.");
        }
        None
    }

    /// Keep mpv's chain in step with the choice and the playing file.
    pub(super) fn look_sync(&mut self) {
        let blocked = self.look_blocked();
        if self.look.shown != Some(blocked) {
            self.look.shown = Some(blocked);
            self.look_ui();
        }
        let effect = if blocked.is_none() {
            self.look.wanted
        } else {
            Look::default()
        };
        if effect == self.look.sent {
            return;
        }
        self.look_clear();
        if effect.cinema && self.look.lut.is_none() {
            match lut_file() {
                Ok(p) => self.look.lut = Some(p),
                Err(_) => {
                    self.look.wanted.cinema = false;
                    self.toast("The Cinema look could not be prepared. Original kept.");
                    return self.look_ui();
                }
            }
        }
        let lut = self
            .look
            .lut
            .as_ref()
            .and_then(|p| p.to_str())
            .unwrap_or_default()
            .to_owned();
        for f in filters(effect, &lut) {
            if self.player.command(&["vf", "add", &f]).is_err() {
                self.look_clear();
                self.look.wanted = Look::default();
                self.toast("Could not apply the viewing look. Original restored.");
                return self.look_ui();
            }
        }
        self.look.sent = effect;
        self.look_ui();
    }

    pub(super) fn look_clear(&mut self) {
        for label in [LABEL, BRIGHT] {
            let _ = self.player.command(&["vf", "remove", label]);
        }
        self.look.sent = Look::default();
    }

    pub(super) fn look_ui(&self) {
        let blocked = self.look_blocked();
        let usable = blocked.is_none();
        let w = self.look.wanted;
        self.ui.enable("look_cinema", usable);
        self.ui.enable("bright", usable);
        self.ui.enable("look_reset", usable && w != Look::default());
        self.ui.button_label(
            "look_cinema",
            if w.cinema {
                "Cinema: on"
            } else {
                "Cinema: off"
            },
        );
        let state = match blocked {
            Some(why) => why.to_owned(),
            None if w == Look::default() => "Original picture.".to_owned(),
            None => format!(
                "{}brightness {:+}.",
                if w.cinema { "Cinema look, " } else { "" },
                w.brightness
            ),
        };
        self.ui.label("look_state", &state);
        self.ui.label("bright_text", &format!("{:+}", w.brightness));
    }

    pub(super) fn look_cinema(&mut self) {
        if self.look_blocked().is_some() {
            return;
        }
        self.look.wanted.cinema = !self.look.wanted.cinema;
        self.look_sync();
        self.look_ui();
    }

    pub(super) fn look_brightness(&mut self, v: f64) {
        let b = (v.round() as i32).clamp(-LIMIT, LIMIT);
        if self.look_blocked().is_some() || b == self.look.wanted.brightness {
            return;
        }
        self.look.wanted.brightness = b;
        self.look_sync();
        self.look_ui();
    }

    pub(super) fn look_reset(&mut self) {
        self.look.wanted = Look::default();
        self.ui.value("bright", 0.);
        self.look_sync();
        self.look_ui();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rec709_sdr_takes_a_look() {
        assert!(sdr709("bt.709", "bt.1886"));
        assert!(sdr709("bt.709", "srgb"));
        assert!(!sdr709("bt.2020", "pq"));
        assert!(!sdr709("bt.709", "hlg"));
        assert!(!sdr709("bt.601-625", "bt.1886"));
    }

    #[test]
    fn filters_quote_the_lut_and_clamp_brightness() {
        assert!(filters(Look::default(), "/x").is_empty());
        let both = Look {
            cinema: true,
            brightness: 99,
        };
        assert_eq!(
            filters(both, "/run/user/1000/fio player/Fio-Cinema.cube"),
            [
                "@fiobright:eq=brightness=0.30",
                "@fiolook:lut3d=file=%41%/run/user/1000/fio player/Fio-Cinema.cube:interp=tetrahedral"
            ]
        );
        let dim = Look {
            cinema: false,
            brightness: -5,
        };
        assert_eq!(filters(dim, ""), ["@fiobright:eq=brightness=-0.05"]);
    }

    #[test]
    fn the_bundled_lut_is_the_windows_one() {
        assert!(LUT.starts_with(b"TITLE \"Fio Cinema for Rec.709 SDR\""));
    }
}
