//! Stable/nightly version format shared with Windows resources and updater.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseVersion {
    pub base: [u16; 3],
    pub nightly: Option<u8>,
}
fn canonical<T: std::str::FromStr>(s: &str) -> Option<T> {
    if s.is_empty() || (s.len() > 1 && s.starts_with('0')) || !s.bytes().all(|x| x.is_ascii_digit())
    {
        return None;
    }
    s.parse().ok()
}
impl ReleaseVersion {
    pub fn parse(v: &str) -> Option<Self> {
        let (base, nightly) = if let Some((base, serial)) = v.split_once("-nightly.") {
            let serial = canonical::<u8>(serial).filter(|n| *n > 0)?;
            (base, Some(serial))
        } else {
            (v, None)
        };
        let mut p = base.split('.');
        let major = u16::from(canonical::<u8>(p.next()?)?);
        let minor = u16::from(canonical::<u8>(p.next()?)?);
        let patch = canonical::<u16>(p.next()?)?;
        if p.next().is_some() || (nightly.is_some() && patch > 255) {
            return None;
        }
        Some(Self {
            base: [major, minor, patch],
            nightly,
        })
    }
    /// Separate MSI UpgradeCodes: compare only builds in the same track.
    /// Nightly holds the patch and serial in the MSI third (16-bit) field.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn numeric(self) -> [u16; 3] {
        let [major, minor, patch] = self.base;
        [
            major,
            minor,
            if let Some(n) = self.nightly {
                patch * 256 + u16::from(n)
            } else {
                patch
            },
        ]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nightly_sequence_and_patch_fit_msi_bounds() {
        assert_eq!(
            ReleaseVersion::parse("0.4.1-nightly.1").unwrap().numeric(),
            [0, 4, 257]
        );
        assert_eq!(
            ReleaseVersion::parse("0.4.255-nightly.255")
                .unwrap()
                .numeric(),
            [0, 4, 65535]
        );
        assert_eq!(
            ReleaseVersion::parse("0.4.65535").unwrap().numeric(),
            [0, 4, 65535]
        );
        for bad in [
            "1.0.0-nightly.0",
            "1.0.0-nightly.256",
            "1.0.256-nightly.1",
            "1.0.0-beta.1",
            "0.04.0",
            "1.0.0-nightly.01",
            "256.0.0",
            "0.4.1.0",
            "1.0.0+extra",
        ] {
            assert!(ReleaseVersion::parse(bad).is_none(), "{bad}");
        }
    }
}
