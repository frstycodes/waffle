// A server's official messages (sent with its official flag) in the colour the server chose for them.
use gpui_kit::{App, Hsla};

use crate::{
    Waffle,
    discord::Channel,
    palette,
    settings::extras::OfficialStyle,
};

// Discord's own, for a server that chose none.
const BLUE: u32 = 0x3498DB;
const WASH: f32 = 0.16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Look {
    pub fill: Option<Hsla>,
    pub ink: Option<Hsla>,
}

fn look(style: OfficialStyle, color: u32, dark: bool) -> Option<Look> {
    let fill = Some(palette::data_color(color).opacity(WASH));
    let ink = Some(palette::role_ink(color, dark));
    match style {
        OfficialStyle::Default => Some(Look { fill, ink }),
        OfficialStyle::NoTextColor => Some(Look { fill, ink: None }),
        OfficialStyle::NoFill => Some(Look { fill: None, ink }),
        OfficialStyle::Plain => None,
    }
}

impl Waffle {
    pub(super) fn official_look(&self, channel: Option<&Channel>, cx: &App) -> Option<Look> {
        let guild = channel.and(self.guild_id.as_ref()).and_then(|id| self.guilds.iter().find(|g| &g.id == id))?;
        look(self.prefs.extras.official_style, guild.official_color.unwrap_or(BLUE), palette::is_dark(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_style_drops_what_it_says() {
        let parts = |style| look(style, BLUE, true).map(|l| (l.fill.is_some(), l.ink.is_some()));
        assert_eq!(parts(OfficialStyle::Default), Some((true, true)));
        assert_eq!(parts(OfficialStyle::NoTextColor), Some((true, false)));
        assert_eq!(parts(OfficialStyle::NoFill), Some((false, true)));
        assert_eq!(parts(OfficialStyle::Plain), None);
    }
}
