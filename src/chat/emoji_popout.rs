// The card that opens beside something small in a message: an emoji (emoji_popout/emoji.rs), a sticker (sticker.rs) or
// a newcomer's leaf (newcomer.rs).
use std::time::Duration;

use gpui_kit::{AnyElement, Context, FontWeight, Pixels, Point, SharedString, Styled, div, prelude::*, px};

use crate::{
    Waffle,
    discord::{Emoji, User},
    palette, ui,
};

mod emoji;
mod newcomer;
mod sticker;
pub(super) use sticker::sticker_card;

const WIDTH: f32 = 280.;
// How far the card keeps from the window's edge.
const EDGE: f32 = 8.;

pub(crate) struct EmojiPopout {
    shown: Shown,
    at: Point<Pixels>,
}

enum Shown {
    Emoji(emoji::EmojiCard),
    Sticker(sticker::StickerCard),
    Newcomer(User),
}

impl Waffle {
    // How joining a card's server went: into it, or why not with the card still open.
    fn joined_from_popout(&mut self, guild_id: String, result: Result<(), crate::discord::ApiError>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            self.show_failure(crate::joining::refusal::line(&error), cx);
            return self.redraw_overlays(cx);
        }
        self.emoji_popout = None;
        if !self.guilds.iter().any(|g| g.id == guild_id) {
            self.join.just_joined.insert(guild_id.clone());
        }
        self.redraw_overlays(cx);
        self.open_joined_guild(guild_id, cx);
    }

    pub(crate) fn emoji_popout_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.emoji_popout.as_ref()?;
        let body = match &open.shown {
            Shown::Emoji(card) => self.emoji_popout_card(card, cx),
            Shown::Sticker(card) => self.sticker_popout_card(card, cx),
            Shown::Newcomer(user) => self.newcomer_card(user, cx),
        };
        let card = ui::PopoverContent::new(cx)
            .id("emoji-popout")
            .occlude()
            .w(px(WIDTH))
            .p_4()
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(body);
        // lint-allow(raw-floating): placed inside the overlay backdrop, with a measured top margin floating_at can't take.
        let placed = gpui_kit::anchored()
            .position(open.at)
            .snap_to_window_with_margin(gpui_kit::Edges { top: px(crate::layout::TITLE_HEIGHT + EDGE), right: px(EDGE), bottom: px(EDGE), left: px(EDGE) })
            .child(ui::rise(card, "emoji-popout-rise", Duration::ZERO));
        Some(crate::overlays::backdrop("emoji-popout-backdrop", cx).child(placed).into_any_element())
    }
}
