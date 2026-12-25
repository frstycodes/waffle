// What a newcomer's leaf opens: what it means, and a hello to them.
use super::*;
use crate::icons::Glyph;

impl Waffle {
    pub(crate) fn open_newcomer(&mut self, user: User, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.emoji_popout = Some(EmojiPopout { shown: Shown::Newcomer(user), at });
        cx.notify(); // lint-allow(global-notify): the card is drawn by Overlays, which only redraws with the app
    }

    pub(super) fn newcomer_card(&self, user: &User, cx: &mut Context<Self>) -> gpui_kit::Div {
        let words = ui::col()
            .flex_1()
            .gap_0p5()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("I'm new here, say hi!"))
            .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("System icon for new server members."));
        let user = user.clone();
        let hello = ui::Button::new("newcomer-mention").w_full().child(ui::line(format!("Mention {}", if user.username.is_empty() { &user.name } else { &user.username }))).on_click(cx.listener(move |this, _, window, cx| {
            this.emoji_popout = None;
            this.mention_user(&user, window, cx);
            this.redraw_overlays(cx);
        }));
        ui::col()
            .gap_3()
            .child(ui::row().items_start().gap_3().child(ui::Icon::new(Glyph::Leaf).size(ui::ICON_XL).flex_none().text_color(palette::positive_ink(cx))).child(words))
            .child(hello)
    }
}
