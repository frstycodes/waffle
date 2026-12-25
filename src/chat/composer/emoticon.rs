// Discord's "Automatically convert emoticons", offered while you type: the draft ends with `:)` and a chip
// above the composer swaps in the emoji on Tab, or on a click. Typing on takes the offer away.
use super::*;

impl Waffle {
    fn emoticon_offer(&self, cx: &App) -> Option<(String, &'static str)> {
        let open = self.autocomplete.is_some() || self.command_picker.is_open();
        if self.account_settings.pick(crate::settings::proto::picks::Pick::ConvertEmoticons) == 0 || open {
            return None;
        }
        let draft = self.composer.read(cx).value();
        let (emoticon, emoji) = crate::emoticons::trailing(&draft)?;
        Some((emoticon.to_owned(), emoji))
    }

    pub(crate) fn accept_emoticon(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((emoticon, emoji)) = self.emoticon_offer(cx) else { return false };
        self.composer.update(cx, |state, cx| {
            let end = state.value().len();
            crate::completion::complete_text(state, end - emoticon.len()..end, emoji, window, cx);
        });
        self.has_draft = true;
        self.redraw_main(cx);
        true
    }

    pub(super) fn emoticon_popup(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (emoticon, emoji) = self.emoticon_offer(cx)?;
        let chip = ui::pill(cx)
            .id("emoticon-offer")
            .h_7()
            .px_2p5()
            .cursor_pointer()
            .occlude()
            .child(div().text_size(ui::TEXT_MD).child(emoji))
            .child(format!("Replace {emoticon} with the emoji"))
            .child(ui::Kbd::new("Tab"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.accept_emoticon(window, cx);
            }));
        Some(ui::row().absolute().left_0().bottom(gpui_kit::relative(1.)).pb(px(POPUP_LIFT)).child(chip))
    }
}
