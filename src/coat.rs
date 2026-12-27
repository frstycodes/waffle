// Waffle's coats: eight primary colours, each picked twice, once for day and once for night, so no colour here is worked
// out from the other mode. A coat colours the accent and the dog and gives the app its icon; the greys, text and status
// colours are the same under all of them (`palette::tokens`).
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

// One mode of a coat. `fill` is a button, with `on_fill` its label; `mark` is what the accent draws with nothing on it
// (switches, sliders, focus); `dog` draws the pictures.
pub struct Shades {
    pub fill: u32,
    pub fill_hover: u32,
    pub on_fill: u32,
    pub accent_ink: u32,
    pub mark: u32,
    pub dog: u32,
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

const BALL: Dyed = Dyed {
    tile: 0xDDEB3C,
    light: Shades { fill: 0xDBE512, fill_hover: 0xD0D90C, on_fill: 0x15321F, accent_ink: 0x355C0A, mark: 0x5C8900, dog: 0x15321F },
    dark: Shades { fill: 0xD8E555, fill_hover: 0xE3F072, on_fill: 0x102D1A, accent_ink: 0xDDE96B, mark: 0xD8E555, dog: 0xD8E555 },
};
const PUDDLE: Dyed = Dyed {
    tile: 0x7CC4FF,
    light: Shades { fill: 0x50B1FE, fill_hover: 0x42A5F6, on_fill: 0x0A2A4A, accent_ink: 0x0E599D, mark: 0x177DD1, dog: 0x0A2A4A },
    dark: Shades { fill: 0x7CC2FD, fill_hover: 0x98D0FE, on_fill: 0x052545, accent_ink: 0x93CFFE, mark: 0x7CC2FD, dog: 0x7CC2FD },
};
const TONGUE: Dyed = Dyed {
    tile: 0xFF9DC0,
    light: Shades { fill: 0xFD80B1, fill_hover: 0xF571A6, on_fill: 0x15382A, accent_ink: 0xA72262, mark: 0xD93E85, dog: 0x15382A },
    dark: Shades { fill: 0xFC9CBF, fill_hover: 0xFEB3CD, on_fill: 0x0F3225, accent_ink: 0xFFB6CE, mark: 0xFC9CBF, dog: 0xFC9CBF },
};
const POTATO: Dyed = Dyed {
    tile: 0xFF872F,
    light: Shades { fill: 0xFF882A, fill_hover: 0xF7791A, on_fill: 0x1E1F51, accent_ink: 0xA03D00, mark: 0xDA5801, dog: 0x1E1F51 },
    dark: Shades { fill: 0xFB984A, fill_hover: 0xFEAC65, on_fill: 0x1A1A4B, accent_ink: 0xFBBA7B, mark: 0xFB984A, dog: 0xFB984A },
};
const BATH: Dyed = Dyed {
    tile: 0x97E9C5,
    light: Shades { fill: 0x60E0A8, fill_hover: 0x53D49D, on_fill: 0x451F0D, accent_ink: 0x046546, mark: 0x048E5C, dog: 0x451F0D },
    dark: Shades { fill: 0x8EE5BF, fill_hover: 0xA5EDCD, on_fill: 0x401A08, accent_ink: 0x9EEBC9, mark: 0x8EE5BF, dog: 0x8EE5BF },
};
const RAINCOAT: Dyed = Dyed {
    tile: 0xFEDB1D,
    light: Shades { fill: 0xFFD60F, fill_hover: 0xF7CB01, on_fill: 0x4D0E32, accent_ink: 0x8F2361, mark: 0xAE2C77, dog: 0x4D0E32 },
    dark: Shades { fill: 0xF8DA51, fill_hover: 0xFCE87C, on_fill: 0x47072D, accent_ink: 0xF7DE6E, mark: 0xF8DA51, dog: 0xF8DA51 },
};
const BELLY: Dyed = Dyed {
    tile: 0xFEC2A3,
    light: Shades { fill: 0xFE9E79, fill_hover: 0xF7906C, on_fill: 0x610722, accent_ink: 0x952345, mark: 0xB5355D, dog: 0x610722 },
    dark: Shades { fill: 0xFCBE9C, fill_hover: 0xFECDB0, on_fill: 0x5A001C, accent_ink: 0xFDC9AD, mark: 0xFCBE9C, dog: 0xFCBE9C },
};
const GRASS: Dyed = Dyed {
    tile: 0x7ADE52,
    light: Shades { fill: 0x6FD84E, fill_hover: 0x62CC49, on_fill: 0x241A54, accent_ink: 0x1F6A11, mark: 0x369426, dog: 0x241A54 },
    dark: Shades { fill: 0x88DE68, fill_hover: 0x9FE880, on_fill: 0x20154F, accent_ink: 0xA8EA8C, mark: 0x88DE68, dog: 0x88DE68 },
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
