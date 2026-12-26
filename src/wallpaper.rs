// Chat wallpaper: a faint texture tiled behind the feed, picked under Appearance. Each is one single-colour SVG
// tile (the dogs from design/rebrand/dogs.js, the rest built by tools/wallpaper_tile.py) tinted with the theme's wallpaper ink, so it follows every theme. The
// winter edition puts the Christmas one on when it starts and gives back the one it replaced when it ends;
// picking another in between sticks.
use chrono::NaiveDate;
use gpui_kit::{AnyElement, App, Bounds, ContentMask, Hsla, IntoElement, Styled, TransformationMatrix, canvas, point, px, size};
use serde::{Deserialize, Serialize};

use crate::{palette, settings::Prefs};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wallpaper {
    None,
    // Saved under the name of the wallpaper it replaced: a version from before the dogs resets every setting over a
    // name it doesn't know.
    #[default]
    #[serde(rename = "Breakfast", alias = "Dogs")]
    Dogs,
    Christmas,
    Dots,
    Lattice,
}

impl Wallpaper {
    pub const ALL: [Self; 5] = [Self::None, Self::Dogs, Self::Christmas, Self::Dots, Self::Lattice];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Dogs => "Dogs",
            Self::Christmas => "Christmas",
            Self::Dots => "Dots",
            Self::Lattice => "Lattice",
        }
    }

    fn path(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Dogs => Some(ASSETS[0].0),
            Self::Christmas => Some(ASSETS[1].0),
            Self::Dots => Some(ASSETS[2].0),
            Self::Lattice => Some(ASSETS[3].0),
        }
    }
}

// The tile as drawn, px: its doodles come out about 40px across, as in a phone's chat wallpaper.
const TILE: f32 = 360.;

pub const ASSETS: [(&str, &[u8]); 4] = [
    ("wallpapers/dogs.svg", include_bytes!("../assets/wallpapers/dogs.svg")),
    ("wallpapers/christmas.svg", include_bytes!("../assets/wallpapers/christmas.svg")),
    ("wallpapers/dots.svg", include_bytes!("../assets/wallpapers/dots.svg")),
    ("wallpapers/lattice.svg", include_bytes!("../assets/wallpapers/lattice.svg")),
];

// The wallpaper filling its positioned parent, as many tiles as cover it; it takes no pointer.
pub fn backdrop(wallpaper: Wallpaper, cx: &App) -> Option<AnyElement> {
    tiled(wallpaper, TILE, palette::wallpaper_ink(cx))
}

// The same for a picker's small swatch: half the size and in a stronger ink, since at the chat's own strength a tile
// that small reads as blank.
pub fn sample(wallpaper: Wallpaper, cx: &App) -> Option<AnyElement> {
    tiled(wallpaper, TILE / 2., palette::wallpaper_swatch_ink(cx))
}

fn tiled(wallpaper: Wallpaper, tile: f32, ink: Hsla) -> Option<AnyElement> {
    let path = wallpaper.path()?;
    let paint = move |bounds: Bounds<gpui_kit::Pixels>, _: (), window: &mut gpui_kit::Window, cx: &mut App| {
        let (cols, rows) = ((f32::from(bounds.size.width) / tile).ceil() as usize, (f32::from(bounds.size.height) / tile).ceil() as usize);
        // The last row and column of tiles run past the parent; a squircled parent's clip doesn't reach a canvas's
        // sprites, so the canvas clips them to itself.
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (col, row) in (0..cols).flat_map(|c| (0..rows).map(move |r| (c, r))) {
                let at = Bounds::new(bounds.origin + point(px(col as f32 * tile), px(row as f32 * tile)), size(px(tile), px(tile)));
                // A tile that fails to load leaves the page plain; nothing to report.
                window.paint_svg(at, path.into(), None, TransformationMatrix::unit(), ink, cx).ok();
            }
        });
    };
    Some(canvas(|_, _, _| {}, paint).absolute().inset_0().into_any_element())
}

// Puts the Christmas wallpaper on when the winter edition starts (the season comes round with its switch on, or the
// switch goes on in season) and gives back the one it replaced when it ends, unless another was picked meanwhile.
// Returns whether it changed anything, so the caller saves.
pub fn follow_season(prefs: &mut Prefs, today: NaiveDate) -> bool {
    let on = prefs.winter_look && crate::winter::in_season(today);
    let season = crate::winter::season(today);
    match prefs.winter_wallpaper {
        Some((started, _)) if on && started == season => false,
        swap if on => {
            // A swap left from an earlier season keeps what it replaced, not the Christmas it put on.
            let before = match swap {
                Some((_, before)) if prefs.chat_wallpaper == Wallpaper::Christmas => before,
                _ => prefs.chat_wallpaper,
            };
            prefs.winter_wallpaper = Some((season, before));
            prefs.chat_wallpaper = Wallpaper::Christmas;
            true
        }
        Some((_, before)) => {
            if prefs.chat_wallpaper == Wallpaper::Christmas {
                prefs.chat_wallpaper = before;
            }
            prefs.winter_wallpaper = None;
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("a real date")
    }

    #[test]
    fn the_dogs_are_saved_under_a_name_older_versions_know() {
        assert_eq!(serde_json::to_string(&Wallpaper::Dogs).expect("json"), "\"Breakfast\"");
        for name in ["\"Breakfast\"", "\"Dogs\""] {
            assert_eq!(serde_json::from_str::<Wallpaper>(name).expect("a known name"), Wallpaper::Dogs);
        }
    }

    #[test]
    fn winter_puts_on_christmas_and_gives_the_old_one_back() {
        let mut prefs = Prefs { chat_wallpaper: Wallpaper::Dots, winter_look: true, ..Prefs::default() };
        assert!(follow_season(&mut prefs, day(2026, 12, 1)));
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Christmas);
        assert!(!follow_season(&mut prefs, day(2027, 1, 3)), "still the same season");
        assert!(follow_season(&mut prefs, day(2027, 1, 7)));
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Dots);
    }

    #[test]
    fn dogs_are_the_default_and_comes_back_after_winter() {
        let mut prefs: Prefs = serde_json::from_str("{}").expect("an empty settings file");
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Dogs);
        follow_season(&mut prefs, day(2026, 12, 21));
        follow_season(&mut prefs, day(2027, 1, 7));
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Dogs);
    }

    #[test]
    fn a_saved_breakfast_opens_as_the_dogs() {
        let prefs: Prefs = serde_json::from_str(r#"{"chat_wallpaper":"Breakfast"}"#).expect("an older settings file");
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Dogs);
    }

    #[test]
    fn a_wallpaper_picked_in_winter_sticks() {
        let mut prefs = Prefs { chat_wallpaper: Wallpaper::Dots, winter_look: true, ..Prefs::default() };
        follow_season(&mut prefs, day(2026, 12, 1));
        prefs.chat_wallpaper = Wallpaper::Lattice;
        assert!(!follow_season(&mut prefs, day(2026, 12, 20)), "not put back on after you changed it");
        follow_season(&mut prefs, day(2027, 2, 1));
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Lattice, "and not taken off when winter ends");
    }

    #[test]
    fn the_switch_takes_it_off_and_puts_it_back() {
        let mut prefs = Prefs { chat_wallpaper: Wallpaper::Dogs, winter_look: true, ..Prefs::default() };
        follow_season(&mut prefs, day(2026, 12, 21));
        prefs.winter_look = false;
        follow_season(&mut prefs, day(2026, 12, 21));
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Dogs);
        prefs.winter_look = true;
        follow_season(&mut prefs, day(2026, 12, 21));
        assert_eq!(prefs.chat_wallpaper, Wallpaper::Christmas);
    }

    #[test]
    fn every_wallpaper_has_its_svg() {
        for w in Wallpaper::ALL.into_iter().filter(|w| *w != Wallpaper::None) {
            let path = w.path().expect("a tile");
            let (_, bytes) = ASSETS.iter().find(|(p, _)| *p == path).expect("embedded");
            assert!(path.ends_with(&format!("{}.svg", w.label().to_lowercase())) && (bytes.starts_with(b"<?xml") || bytes.starts_with(b"<svg")), "{path}");
        }
    }
}
