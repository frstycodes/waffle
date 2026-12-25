// The tile under the servers for the ones Discord can't reach: they leave the rail and come back by themselves.
use gpui_kit::{Context, IntoElement, StatefulInteractiveElement, Styled, prelude::*};

use super::tiles::rail_action;
use crate::{Waffle, icons::Glyph, palette, status_page, ui};

fn line(count: usize) -> String {
    match count {
        1 => "1 server unavailable due to a temporary outage".into(),
        n => format!("{n} servers unavailable due to a temporary outage"),
    }
}

impl Waffle {
    /// The open server's name while Discord can't reach it.
    pub(crate) fn outage_open(&self) -> Option<&str> {
        let out = self.notices.outages.get(self.guild_id.as_ref()?)?;
        Some(out.as_ref().map_or("Server Unavailable", |g| &g.name))
    }

    /// What the main column says meanwhile.
    pub(crate) fn outage_page(&self, cx: &gpui_kit::App) -> Option<gpui_kit::AnyElement> {
        self.outage_open()?;
        let words = "Discord can't reach it due to a temporary outage. It opens again by itself.";
        Some(ui::row().size_full().justify_center().child(ui::Empty::new("server-outage", crate::illustration::Illustration::LoadFailed, "Server Unavailable", words, cx)).into_any_element())
    }

    pub(super) fn outage_tile(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = self.notices.outages.len();
        let tile = rail_action("rail-outage", ui::Icon::new(Glyph::WarningCircle), line(count), cx)
            .text_color(palette::danger())
            .on_click(|_, _, cx| cx.open_url(status_page::PAGE));
        (count > 0).then_some(tile)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_server_reads_as_one() {
        assert_eq!(super::line(1), "1 server unavailable due to a temporary outage");
        assert_eq!(super::line(3), "3 servers unavailable due to a temporary outage");
    }
}
