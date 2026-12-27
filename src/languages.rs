//! Preferred audio and subtitle languages, as mpv's `alang` / `slang`.
//! A short fixed list keeps the menus small and the stored value valid.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// ISO 639-1 code, name, and the codes mpv may see in files.
const CHOICES: &[(&str, &str, &str)] = &[
    ("", "Automatic", ""),
    ("en", "English", "en,eng"),
    ("de", "German", "de,deu,ger"),
    ("fr", "French", "fr,fra,fre"),
    ("es", "Spanish", "es,spa"),
    ("it", "Italian", "it,ita"),
    ("pt", "Portuguese", "pt,por"),
    ("nl", "Dutch", "nl,nld,dut"),
    ("sv", "Swedish", "sv,swe"),
    ("da", "Danish", "da,dan"),
    ("no", "Norwegian", "no,nor,nb,nob,nn,nno"),
    ("fi", "Finnish", "fi,fin"),
    ("pl", "Polish", "pl,pol"),
    ("cs", "Czech", "cs,ces,cze"),
    ("sk", "Slovak", "sk,slk,slo"),
    ("hu", "Hungarian", "hu,hun"),
    ("ro", "Romanian", "ro,ron,rum"),
    ("hr", "Croatian", "hr,hrv"),
    ("sr", "Serbian", "sr,srp"),
    ("bg", "Bulgarian", "bg,bul"),
    ("el", "Greek", "el,ell,gre"),
    ("ru", "Russian", "ru,rus"),
    ("uk", "Ukrainian", "uk,ukr"),
    ("tr", "Turkish", "tr,tur"),
    ("he", "Hebrew", "he,heb,iw"),
    ("ar", "Arabic", "ar,ara"),
    ("hi", "Hindi", "hi,hin"),
    ("id", "Indonesian", "id,ind,in"),
    ("vi", "Vietnamese", "vi,vie"),
    ("th", "Thai", "th,tha"),
    ("ja", "Japanese", "ja,jpn"),
    ("ko", "Korean", "ko,kor"),
    ("zh", "Chinese", "zh,zho,chi"),
];

/// One entry of the list; `Lang::default()` is Automatic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lang(u8);

impl Lang {
    /// What changes after picking this language, without a full stop.
    pub fn chosen_message(self, audio: bool) -> String {
        let what = if audio { "Audio tracks" } else { "Subtitles" };
        if self.index() == 0 {
            format!("{what} follow each file's own default from the next file")
        } else {
            format!("{what} prefer {} from the next file", self.name())
        }
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub const COUNT: usize = CHOICES.len();
    pub fn all() -> impl Iterator<Item = Lang> {
        (0..CHOICES.len() as u8).map(Lang)
    }
    pub fn from_index(i: usize) -> Option<Lang> {
        (i < CHOICES.len()).then_some(Lang(i as u8))
    }
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
    pub fn from_code(code: &str) -> Lang {
        CHOICES
            .iter()
            .position(|(c, ..)| c.eq_ignore_ascii_case(code.trim()))
            .map_or(Lang(0), |i| Lang(i as u8))
    }
    pub fn code(self) -> &'static str {
        CHOICES[self.index()].0
    }
    pub fn name(self) -> &'static str {
        CHOICES[self.index()].1
    }
    /// The value for mpv's `alang` or `slang`; empty lets mpv choose.
    pub fn mpv(self) -> &'static str {
        CHOICES[self.index()].2
    }
}

impl Serialize for Lang {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

impl<'de> Deserialize<'de> for Lang {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // Anything unknown, including a code from a newer version, is Automatic.
        Ok(String::deserialize(d).map_or(Lang(0), |c| Lang::from_code(&c)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_unknown_is_automatic() {
        for lang in Lang::all() {
            assert_eq!(Lang::from_code(lang.code()), lang);
        }
        assert_eq!(Lang::from_code("DE").mpv(), "de,deu,ger");
        assert_eq!(Lang::from_code("xx"), Lang::default());
        assert_eq!(Lang::default().mpv(), "");
        let json = serde_json::to_string(&Lang::from_code("ja")).unwrap();
        assert_eq!(json, "\"ja\"");
        assert_eq!(
            serde_json::from_str::<Lang>("\"zz\"").unwrap(),
            Lang::default()
        );
        assert_eq!(serde_json::from_str::<Lang>("7").unwrap(), Lang::default());
    }
}
