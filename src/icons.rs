// Waffle's own icons, drawn in design/icon-set.js and written to src/icons/ by tools/icon_set.js, and the app's other
// built-in art.
mod drawing;
mod glyph;

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString, assets::IconNamed};

pub use drawing::{Drawing, Posed};
pub use glyph::Glyph;
use glyph::SHOWN;

// Waffle's own mark: a tilted waffle with honey dripping off its edge, one colour, tinted where it's drawn.
// Written by tools/app_icons.py from design/waffle.html.
pub const MARK: &str = "brand/waffle-mark.svg";
// The unread line's "New" sticker (design/squiggle-line.html) as two layers the app tints and stacks: the pill,
// and the word outlined, both tilted in the art itself. 48x26; written by tools/new_sticker.py.
pub const NEW_STICKER: &str = "shapes/new-sticker.svg";
pub const NEW_STICKER_WORD: &str = "shapes/new-sticker-word.svg";

const BRAND: [(&str, &[u8]); 11] = [
    (MARK, include_bytes!("../assets/brand/waffle-mark.svg")),
    (NEW_STICKER, include_bytes!("../assets/icons/new-sticker.svg")),
    (NEW_STICKER_WORD, include_bytes!("../assets/icons/new-sticker-word.svg")),
    // Stand-in art for the demo's profile scene, which stays offline.
    ("demo/decoration.png", include_bytes!("../assets/demo/decoration.png")),
    ("demo/banner.png", include_bytes!("../assets/demo/banner.png")),
    ("demo/banner.gif", include_bytes!("../assets/demo/banner.gif")),
    ("demo/frame-top.png", include_bytes!("../assets/demo/frame-top.png")),
    ("demo/frame-rail.png", include_bytes!("../assets/demo/frame-rail.png")),
    ("demo/effect.png", include_bytes!("../assets/demo/effect.png")),
    (crate::voice_status::ART, include_bytes!("../assets/illustrations/voice-status.png")),
    (crate::whats_new::ART, include_bytes!("../assets/illustrations/whats-new.png")),
];

// Services' marks for profile connections, plus Discord's own, from Simple Icons 13.21.0 (CC0,
// simpleicons.org). One colour, tinted where they're drawn. Xbox has none: Simple Icons dropped Microsoft's marks.
const BRAND_MARKS: [(&str, &[u8]); 17] = [
    ("brands/battlenet.svg", include_bytes!("../assets/icons/brands/battlenet.svg")),
    ("brands/bluesky.svg", include_bytes!("../assets/icons/brands/bluesky.svg")),
    ("brands/crunchyroll.svg", include_bytes!("../assets/icons/brands/crunchyroll.svg")),
    ("brands/discord.svg", include_bytes!("../assets/icons/brands/discord.svg")),
    ("brands/epicgames.svg", include_bytes!("../assets/icons/brands/epicgames.svg")),
    ("brands/github.svg", include_bytes!("../assets/icons/brands/github.svg")),
    ("brands/instagram.svg", include_bytes!("../assets/icons/brands/instagram.svg")),
    ("brands/playstation.svg", include_bytes!("../assets/icons/brands/playstation.svg")),
    ("brands/reddit.svg", include_bytes!("../assets/icons/brands/reddit.svg")),
    ("brands/riotgames.svg", include_bytes!("../assets/icons/brands/riotgames.svg")),
    ("brands/roblox.svg", include_bytes!("../assets/icons/brands/roblox.svg")),
    ("brands/spotify.svg", include_bytes!("../assets/icons/brands/spotify.svg")),
    ("brands/steam.svg", include_bytes!("../assets/icons/brands/steam.svg")),
    ("brands/tiktok.svg", include_bytes!("../assets/icons/brands/tiktok.svg")),
    ("brands/twitch.svg", include_bytes!("../assets/icons/brands/twitch.svg")),
    ("brands/x.svg", include_bytes!("../assets/icons/brands/x.svg")),
    ("brands/youtube.svg", include_bytes!("../assets/icons/brands/youtube.svg")),
];

// The mark for a Discord connection type ("twitter" draws X's), or None for a service without one.
pub fn brand_mark(kind: &str) -> Option<&'static str> {
    let stem = match kind {
        "twitter" | "twitter_legacy" => "x",
        other => other,
    };
    BRAND_MARKS.iter().map(|(path, _)| *path).find(|path| path.strip_prefix("brands/").and_then(|p| p.strip_suffix(".svg")) == Some(stem))
}

impl Glyph {
    // The drawing and which of its states this glyph is: `Mic` and `MicOff` are two states of one drawing.
    pub fn drawing(self) -> (&'static Drawing, usize) {
        let (_, drawing, state) = SHOWN[self as usize];
        (&drawing::DRAWINGS[drawing], state)
    }

    // The glyph at rest, as SVG.
    pub fn svg(self) -> String {
        let (drawing, state) = self.drawing();
        let at: Vec<f32> = (1..=drawing.states()).map(|i| if i == state { 1. } else { 0. }).collect();
        drawing.svg(&at, &[])
    }
}

impl IconNamed for Glyph {
    fn path(self) -> SharedString {
        SHOWN[self as usize].0.into()
    }
}

// Serves Waffle's glyphs and brand art, then falls back to gpui-kit's own assets so its components keep their icons.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(i) = SHOWN.iter().position(|(p, ..)| *p == path) {
            return Ok(Some(Cow::Owned(Glyph::ALL[i].svg().into_bytes())));
        }
        match BRAND.iter().chain(BRAND_MARKS.iter()).chain(crate::app_icon::BRAND_ICONS.iter()).chain(crate::illustration::ASSETS.iter()).chain(crate::chat::code_lang::ICONS.iter()).chain(crate::winter::ASSETS.iter()).chain(crate::wallpaper::ASSETS.iter()).find(|(p, _)| *p == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(SHOWN.iter().map(|(p, ..)| *p).filter(|p| p.starts_with(path)).map(SharedString::from));
        paths.extend(BRAND.iter().chain(BRAND_MARKS.iter()).chain(crate::app_icon::BRAND_ICONS.iter()).chain(crate::illustration::ASSETS.iter()).chain(crate::chat::code_lang::ICONS.iter()).chain(crate::winter::ASSETS.iter()).chain(crate::wallpaper::ASSETS.iter()).map(|(p, _)| *p).filter(|p| p.starts_with(path)).map(SharedString::from));
        Ok(paths)
    }
}
