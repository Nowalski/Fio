//! Fio's optional, reversible viewing look. No filters are baked into a file.
use crate::{engine::Info, mpv::Player};

pub(crate) const LIMIT: i32 = 30;
const LUT: &str = "Fio-Cinema.cube";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Recipe {
    pub cinema: bool,
    pub brightness: i32,
}

impl Recipe {
    pub fn normalized(self) -> Self {
        Self {
            brightness: self.brightness.clamp(-LIMIT, LIMIT),
            ..self
        }
    }
}

fn rec709(i: &Info) -> bool {
    i.motion_video()
        && i.vo == "gpu-next"
        && i.primaries == "bt.709"
        && matches!(i.transfer.as_str(), "bt.1886" | "srgb" | "gamma2.2")
        && matches!(
            i.output_trc.as_str(),
            "bt.1886" | "srgb" | "gamma2.2" | "pq"
        )
}

pub(crate) fn availability(
    i: &Info,
    ready: bool,
    paired: bool,
    stream: bool,
) -> Result<(), &'static str> {
    if paired {
        return Err("Comparison always uses original colors on both sides.");
    }
    if stream {
        return Err("Viewing looks are for local movies in this preview.");
    }
    if !ready || !i.motion_video() {
        return Err("Open a local SDR movie to adjust its picture.");
    }
    if !rec709(i) {
        return Err("Rec.709 SDR movies only. HDR sources and other renderers stay Original.");
    }
    Ok(())
}

pub(crate) fn apply(
    p: &Player,
    old: Recipe,
    desired: Recipe,
    can_apply: bool,
) -> Result<Recipe, &'static str> {
    let now = desired.normalized();
    if now == old {
        return Ok(old);
    }
    if now != Recipe::default() && !can_apply {
        return Err("The original picture was kept on this output.");
    }
    let lut_location = if now.cinema && now.cinema != old.cinema {
        std::env::current_exe()
            .ok()
            .map(|p| p.with_file_name(LUT))
            .filter(|p| p.is_file())
            .and_then(|p| p.to_str().map(str::to_owned))
            .ok_or("The bundled Cinema look could not be read.")?
    } else {
        String::new()
    };
    let result = (|| {
        if old.cinema != now.cinema {
            if now.cinema {
                p.set("image-lut-type", "normalized")?;
            }
            p.set("image-lut", &lut_location)?;
        }
        if old.brightness != now.brightness {
            p.set("brightness", &now.brightness.to_string())?;
        }
        Ok::<(), String>(())
    })();
    match result {
        Ok(()) => Ok(now),
        Err(_) => {
            let _ = p.set("image-lut", "");
            let _ = p.set("brightness", "0");
            Err("Could not apply the viewing adjustment. Original restored.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sdr() -> Info {
        Info {
            width: 1920,
            height: 1080,
            vo: "gpu-next".into(),
            primaries: "bt.709".into(),
            transfer: "bt.1886".into(),
            output_trc: "srgb".into(),
            ..Info::default()
        }
    }
    #[test]
    fn stays_original_for_hdr_unknown_renderers_comparison_and_network() {
        let mut i = sdr();
        assert!(availability(&i, true, false, false).is_ok());
        assert!(availability(&i, true, true, false).is_err());
        assert!(availability(&i, true, false, true).is_err());
        // A known SDR source can be mapped to a PQ display by mpv after
        // the source-domain look. The display metadata stays unchanged.
        i.output_trc = "pq".into();
        assert!(availability(&i, true, false, false).is_ok());
        let mut i = sdr();
        i.transfer = "hlg".into();
        assert!(availability(&i, true, false, false).is_err());
        let mut i = sdr();
        i.vo = "libmpv".into();
        assert!(availability(&i, true, false, false).is_err());
        assert!(availability(&Info::default(), true, false, false).is_err());
        assert_eq!(
            Recipe {
                cinema: true,
                brightness: 999
            }
            .normalized()
            .brightness,
            LIMIT
        );
    }
}
