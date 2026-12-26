// Waffle's coats (design/rebrand/palettes.js): eight palettes, each drawn twice, once for day and once for night, so
// no colour here is worked out from the other mode. A coat colours the whole app, the dog included, and gives the app
// its icon.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Coat {
    Puddle,
    Tongue,
    Potato,
    Bath,
    #[serde(rename = "coat")]
    Raincoat,
    Belly,
    Grass,
    // Last because it also takes any name no longer offered, so an old pick can't fail the whole prefs file, and
    // serde wants that catch-all at the end.
    #[default]
    #[serde(other)]
    Ball,
}

// One mode of a coat. `side`, `page` and `raise` are the surfaces; `fill` is a button, with `on_fill` its label;
// `tint` is a chosen row; `mark` is what the accent draws with nothing on it (switches, sliders, focus); `dog`
// draws the pictures.
pub struct Shades {
    pub side: u32,
    pub page: u32,
    pub raise: u32,
    pub ink: u32,
    pub mute: u32,
    pub fill: u32,
    pub fill_hover: u32,
    pub on_fill: u32,
    pub tint: u32,
    pub accent_ink: u32,
    pub mark: u32,
    pub dog: u32,
    pub online: u32,
    pub alert: u32,
    pub danger_ink: u32,
    pub link: u32,
}

pub struct Dyed {
    // The app icon's ground, the same day and night; the dog on it is `light.dog`.
    pub tile: u32,
    pub light: Shades,
    pub dark: Shades,
}

impl Coat {
    pub const ALL: [Coat; 8] = [Coat::Ball, Coat::Puddle, Coat::Tongue, Coat::Potato, Coat::Bath, Coat::Raincoat, Coat::Belly, Coat::Grass];

    pub fn label(self) -> &'static str {
        match self {
            Coat::Ball => "Tennis ball",
            Coat::Puddle => "Puddle",
            Coat::Tongue => "Tongue",
            Coat::Potato => "Sweet potato",
            Coat::Bath => "Bath time",
            Coat::Raincoat => "Raincoat",
            Coat::Belly => "Belly rub",
            Coat::Grass => "Long grass",
        }
    }

    // The name it's saved, and its files are named, under.
    pub fn key(self) -> &'static str {
        match self {
            Coat::Ball => "ball",
            Coat::Puddle => "puddle",
            Coat::Tongue => "tongue",
            Coat::Potato => "potato",
            Coat::Bath => "bath",
            Coat::Raincoat => "coat",
            Coat::Belly => "belly",
            Coat::Grass => "grass",
        }
    }

    pub fn named(key: &str) -> Option<Coat> {
        Coat::ALL.into_iter().find(|coat| coat.key() == key)
    }

    pub const fn dyed(self) -> &'static Dyed {
        match self {
            Coat::Ball => &BALL,
            Coat::Puddle => &PUDDLE,
            Coat::Tongue => &TONGUE,
            Coat::Potato => &POTATO,
            Coat::Bath => &BATH,
            Coat::Raincoat => &RAINCOAT,
            Coat::Belly => &BELLY,
            Coat::Grass => &GRASS,
        }
    }

    pub fn shades(self, dark: bool) -> &'static Shades {
        if dark { &self.dyed().dark } else { &self.dyed().light }
    }
}

// Neutral greys under the lime, where the others' greys lean towards their own colour.
const BALL: Dyed = Dyed {
    tile: 0xDDEB3C,
    light: Shades { side: 0xECEEF0, page: 0xF8F9FB, raise: 0xF0F1F3, ink: 0x14161A, mute: 0x55585E, fill: 0xDBE512, fill_hover: 0xD0D90C, on_fill: 0x15321F, tint: 0xEFF3B5, accent_ink: 0x355C0A, mark: 0x5C8900, dog: 0x15321F, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x111213, page: 0x17181A, raise: 0x25272A, ink: 0xF3F5F8, mute: 0xA0A5AC, fill: 0xD8E555, fill_hover: 0xE3F072, on_fill: 0x102D1A, tint: 0x363923, accent_ink: 0xDDE96B, mark: 0xD8E555, dog: 0xD8E555, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const PUDDLE: Dyed = Dyed {
    tile: 0x7CC4FF,
    light: Shades { side: 0xE9EBEE, page: 0xFCFDFE, raise: 0xF0F2F4, ink: 0x181C21, mute: 0x51575E, fill: 0x50B1FE, fill_hover: 0x42A5F6, on_fill: 0x0A2A4A, tint: 0xCAE9FF, accent_ink: 0x0E599D, mark: 0x177DD1, dog: 0x0A2A4A, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x0F1114, page: 0x171A1D, raise: 0x22262B, ink: 0xECEFF1, mute: 0xA3A8AE, fill: 0x7CC2FD, fill_hover: 0x98D0FE, on_fill: 0x052545, tint: 0x1A3957, accent_ink: 0x93CFFE, mark: 0x7CC2FD, dog: 0x7CC2FD, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const TONGUE: Dyed = Dyed {
    tile: 0xFF9DC0,
    light: Shades { side: 0xE8ECEA, page: 0xFCFDFC, raise: 0xEFF3F1, ink: 0x171E1A, mute: 0x505955, fill: 0xFD80B1, fill_hover: 0xF571A6, on_fill: 0x15382A, tint: 0xFFD9E6, accent_ink: 0xA72262, mark: 0xD93E85, dog: 0x15382A, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x0F1210, page: 0x171B19, raise: 0x222825, ink: 0xECEFEE, mute: 0xA2AAA6, fill: 0xFC9CBF, fill_hover: 0xFEB3CD, on_fill: 0x0F3225, tint: 0x542738, accent_ink: 0xFFB6CE, mark: 0xFC9CBF, dog: 0xFC9CBF, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const POTATO: Dyed = Dyed {
    tile: 0xFF872F,
    light: Shades { side: 0xEAEBEF, page: 0xFCFDFE, raise: 0xF1F2F4, ink: 0x1A1B21, mute: 0x54565F, fill: 0xFF882A, fill_hover: 0xF7791A, on_fill: 0x1E1F51, tint: 0xFFE5C9, accent_ink: 0xA03D00, mark: 0xDA5801, dog: 0x1E1F51, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x101114, page: 0x19191D, raise: 0x24262B, ink: 0xEDEEF1, mute: 0xA6A7AE, fill: 0xFB984A, fill_hover: 0xFEAC65, on_fill: 0x1A1A4B, tint: 0x512C14, accent_ink: 0xFBBA7B, mark: 0xFB984A, dog: 0xFB984A, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const BATH: Dyed = Dyed {
    tile: 0x97E9C5,
    light: Shades { side: 0xE8ECEA, page: 0xFCFDFC, raise: 0xEFF3F1, ink: 0x171E1A, mute: 0x505955, fill: 0x60E0A8, fill_hover: 0x53D49D, on_fill: 0x451F0D, tint: 0xCAF8E2, accent_ink: 0x046546, mark: 0x048E5C, dog: 0x451F0D, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x0F1210, page: 0x171B19, raise: 0x222825, ink: 0xECEFEE, mute: 0xA2AAA6, fill: 0x8EE5BF, fill_hover: 0xA5EDCD, on_fill: 0x401A08, tint: 0x123E30, accent_ink: 0x9EEBC9, mark: 0x8EE5BF, dog: 0x8EE5BF, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const RAINCOAT: Dyed = Dyed {
    tile: 0xFEDB1D,
    light: Shades { side: 0xEDEAEC, page: 0xFEFCFD, raise: 0xF4F1F3, ink: 0x1F1A1E, mute: 0x5C545A, fill: 0xFFD60F, fill_hover: 0xF7CB01, on_fill: 0x4D0E32, tint: 0xFCF0B2, accent_ink: 0x8F2361, mark: 0xAE2C77, dog: 0x4D0E32, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x131012, page: 0x1C181B, raise: 0x292428, ink: 0xF0EDEF, mute: 0xACA5AA, fill: 0xF8DA51, fill_hover: 0xFCE87C, on_fill: 0x47072D, tint: 0x44380F, accent_ink: 0xF7DE6E, mark: 0xF8DA51, dog: 0xF8DA51, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const BELLY: Dyed = Dyed {
    tile: 0xFEC2A3,
    light: Shades { side: 0xEEEAEA, page: 0xFEFCFC, raise: 0xF4F1F1, ink: 0x211A1A, mute: 0x5E5455, fill: 0xFE9E79, fill_hover: 0xF7906C, on_fill: 0x610722, tint: 0xFFDCCB, accent_ink: 0x952345, mark: 0xB5355D, dog: 0x610722, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x141010, page: 0x1D1819, raise: 0x2B2425, ink: 0xF1EDEE, mute: 0xAEA5A6, fill: 0xFCBE9C, fill_hover: 0xFECDB0, on_fill: 0x5A001C, tint: 0x4F3025, accent_ink: 0xFDC9AD, mark: 0xFCBE9C, dog: 0xFCBE9C, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};
const GRASS: Dyed = Dyed {
    tile: 0x7ADE52,
    light: Shades { side: 0xEAEBEE, page: 0xFCFDFE, raise: 0xF1F1F4, ink: 0x1A1B21, mute: 0x55565F, fill: 0x6FD84E, fill_hover: 0x62CC49, on_fill: 0x241A54, tint: 0xD6F9CB, accent_ink: 0x1F6A11, mark: 0x369426, dog: 0x241A54, online: 0x129953, alert: 0xD72C3A, danger_ink: 0xBE222D, link: 0x1161BB },
    dark: Shades { side: 0x111114, page: 0x19191D, raise: 0x25252B, ink: 0xEEEEF1, mute: 0xA6A7AE, fill: 0x88DE68, fill_hover: 0x9FE880, on_fill: 0x20154F, tint: 0x233F1D, accent_ink: 0xA8EA8C, mark: 0x88DE68, dog: 0x88DE68, online: 0x3EC873, alert: 0xDB313D, danger_ink: 0xF98284, link: 0x7ABEFD },
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coat_is_saved_under_its_key_and_an_unknown_one_is_the_default() {
        for coat in Coat::ALL {
            assert_eq!(serde_json::to_string(&coat).unwrap(), format!("\"{}\"", coat.key()));
            assert_eq!(Coat::named(coat.key()), Some(coat));
        }
        assert_eq!(serde_json::from_str::<Coat>("\"paper\"").unwrap(), Coat::default());
    }
}
