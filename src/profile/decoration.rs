// A person's avatar with its decoration (their "profile picture frame"), which plays only while they speak,
// as in a call: the still frame otherwise.
use gpui_kit::{Hsla, ParentElement, Styled};

use crate::{
    Waffle,
    discord::{Mark, User},
    layout::{decorated_avatar, playing_avatar},
    ui,
};

// A decoration is drawn at this multiple of its avatar.
const FRAME: f32 = 1.2;
// Discord serves a decoration at any power of two; ask for twice what's drawn, so it stays sharp on a 2x screen.
const SCALE: f32 = 2.;
const MIN_SIZE: u32 = 32;
const MAX_SIZE: u32 = 512;

// `url` (a decoration's address) asking for the size it is drawn at beside an avatar of `avatar`.
pub(crate) fn decoration_at(url: &str, avatar: f32) -> String {
    let size = ((avatar * FRAME * SCALE).ceil() as u32).next_power_of_two().clamp(MIN_SIZE, MAX_SIZE);
    match url.split_once("size=") {
        Some((head, tail)) => format!("{head}size={size}{}", tail.trim_start_matches(|c: char| c.is_ascii_digit())),
        None => url.to_owned(),
    }
}

// The avatar at `size` in its decoration. The decoration moves while `speaking` (and the window is focused);
// `key` names it for gpui, which animates only an image with an id.
pub(crate) fn speaking_face(key: &str, url: &str, decoration: Option<&str>, size: f32, speaking: bool, status: Option<Mark>, surface: Hsla) -> ui::Badged {
    let decoration = decoration.map(|d| decoration_at(d, size));
    match speaking && crate::presence::may_animate() {
        true => playing_avatar(key, url, decoration.as_deref(), size, status, surface),
        false => decorated_avatar(url, decoration.as_deref(), size, status, surface),
    }
}

impl Waffle {
    // A call tile's avatar when there's no camera: in its decoration, playing while they speak. Your own comes
    // from your account, since the call's voice state doesn't carry it.
    pub(crate) fn tile_face(&self, user: &User, size: f32, speaking: bool) -> gpui_kit::Div {
        let decoration = user.decoration.clone().or_else(|| self.me.as_ref().filter(|m| m.id == user.id).and_then(|m| m.decoration.clone()));
        gpui_kit::div().flex_none().child(speaking_face(&format!("tile-{}", user.id), &user.avatar, decoration.as_deref(), size, speaking, None, gpui_kit::transparent_black()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoration_asks_for_the_size_it_is_drawn_at() {
        let url = "https://cdn.discordapp.com/avatar-decoration-presets/a_x.png?size=96&passthrough=false";
        assert_eq!(decoration_at(url, 24.), "https://cdn.discordapp.com/avatar-decoration-presets/a_x.png?size=64&passthrough=false");
        assert_eq!(decoration_at(url, 80.), "https://cdn.discordapp.com/avatar-decoration-presets/a_x.png?size=256&passthrough=false");
        assert_eq!(decoration_at(url, 4.), url.replace("size=96", "size=32"));
        assert_eq!(decoration_at("brand/a.png", 40.), "brand/a.png");
    }
}
