//! Readable text-caption swatches. Authored and bitmap tracks retain their style.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Ivory,
    Amber,
    Cyan,
    Mint,
    Rose,
    #[default]
    #[serde(other)]
    White,
}
impl Color {
    pub const ALL: [Self; 6] = [
        Self::White,
        Self::Ivory,
        Self::Amber,
        Self::Cyan,
        Self::Mint,
        Self::Rose,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Ivory => "Ivory",
            Self::Amber => "Amber",
            Self::Cyan => "Cyan",
            Self::Mint => "Mint",
            Self::Rose => "Rose",
        }
    }
    pub fn rgb(self) -> u32 {
        match self {
            Self::White => 0xffffff,
            Self::Ivory => 0xfff1d0,
            Self::Amber => 0xffd266,
            Self::Cyan => 0x86e9ff,
            Self::Mint => 0xa6f6ca,
            Self::Rose => 0xffb4cd,
        }
    }
    pub fn option(self) -> String {
        format!("#{:06X}", self.rgb())
    }
}
