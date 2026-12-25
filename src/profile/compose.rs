// Writing to someone from their profile: the popout's "Message @name" and the reply to their status, avatar or
// activity. Both take custom emoji, mentions and several lines, and go to your DM with them.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, Context, Div, Entity, Focusable, Pixels, Point, Window,
    component::input::{InputEvent, Textarea, TextareaState},
    div, prelude::*, px,
};

use super::{CardPop, Ink, ProfileCard, Source, popovers::interaction_text, popovers::reply_placeholder};
use crate::{
    EmojiTarget, Waffle,
    discord::User,
    icons::Glyph,
    palette,
    ui::{self, RADIUS_MD, Squircle},
};

const REPLY_WIDTH: f32 = 300.;
const MAX_ROWS: usize = 6;

impl Waffle {
    // A field once clicked. Enter sends, Shift+Enter breaks the line.
    // lint-allow(custom-component): ui::Input::new is the settings field frame; this one wears the card's themed fill.
    pub(super) fn message_field(&self, card: &ProfileCard, ink: Ink, cx: &mut Context<Self>) -> Div {
        let content = match &card.message {
            Some(input) => Textarea::new(input).appearance(false).text_size(ui::TEXT_SM).into_any_element(),
            None => ui::line(format!("Message @{}", card.user.name)).text_size(ui::TEXT_SM).text_color(ink.muted).into_any_element(),
        };
        let (starter, picker) = (card.user.clone(), card.user.clone());
        let emoji = ui::Button::new("profile-message-emoji")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconSm)
            .scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: ink.tile, ink: ink.muted, ink_hover: ink.strong })
            .icon(Glyph::Emoji)
            .tooltip_text("Select emoji")
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if this.profile_card.as_ref().is_some_and(|c| c.message.is_none()) {
                    this.start_profile_message(&picker, window, cx);
                }
                if let Some(field) = this.profile_card.as_ref().and_then(|c| c.message.clone()) {
                    this.open_emoji_picker(EmojiTarget::ProfileMessage(field), window, cx);
                }
            }));
        let field = ui::row()
            .id("profile-message")
            .min_h_11()
            .pl_3p5()
            .pr_2()
            .gap_2()
            .squircle(RADIUS_MD)
            .bg(ink.tile)
            .text_color(ink.strong)
            .cursor_text()
            .child(div().flex_1().min_w_0().child(content))
            .child(emoji);
        let field = match card.message.is_some() {
            true => field.into_any_element(),
            false => ui::pressable(field, 1.).on_click(cx.listener(move |this, _, window, cx| this.start_profile_message(&starter, window, cx))).into_any_element(),
        };
        div().flex_none().px_4().pt_1().pb_3().child(field)
    }

    fn start_profile_message(&mut self, user: &User, window: &mut Window, cx: &mut Context<Self>) {
        let user_id = user.id.clone();
        let input = self.compose_field(format!("Message @{}", user.name), window, cx, move |this, input, text, sending, window, cx| {
            // Refused, what was typed stays in the field. Sent, the conversation opens and the card closes.
            let (field, id, handle) = (input.downgrade(), user_id.clone(), window.window_handle());
            this.send_profile_message(
                user_id.clone(),
                text,
                move |this, sent, cx| {
                    sending.set(false);
                    let open = sent && this.profile_card.as_ref().is_some_and(|c| c.message.as_ref().is_some_and(|m| m.downgrade() == field));
                    if open {
                        let waffle = cx.weak_entity();
                        cx.defer(move |cx| {
                            handle.update(cx, |_, window, cx| waffle.update(cx, |this, cx| this.message_user(id, window, cx)).ok()).ok();
                        });
                    }
                },
                cx,
            );
        });
        if let Some(card) = self.profile_card.as_mut() {
            card.message = Some(input);
        }
        self.redraw_overlays(cx);
    }

    // Escape leaves the message box, not the card.
    pub(crate) fn close_profile_message(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.profile_card.as_mut().is_some_and(|c| c.message.take().is_some());
        if open {
            self.redraw_overlays(cx);
        }
        open
    }

    // Reply: a field under what you're answering.
    pub(crate) fn open_reply(&mut self, user: &User, source: Source, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (target, answered) = (user.clone(), source.clone());
        let input = self.compose_field(reply_placeholder(&user.name, &source), window, cx, move |this, _, text, sending, _, cx| {
            let content = interaction_text("Replied to", &target.name, &answered, &text);
            // Refused, the field stays open with what was typed.
            this.send_profile_message(
                target.id.clone(),
                content,
                move |this, sent, cx| {
                    sending.set(false);
                    if sent {
                        this.close_card_pop(cx);
                        this.card_toast("Reply sent", cx);
                    }
                },
                cx,
            );
        });
        self.set_card_pop(CardPop::Reply { input, at }, cx);
    }

    pub(super) fn reply_field(&self, input: &Entity<TextareaState>, cx: &mut Context<Self>) -> AnyElement {
        let target = input.clone();
        let emoji = ui::Button::new("profile-reply-emoji").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Emoji).tooltip_text("Select emoji").on_click(cx.listener(move |this, _, window, cx| this.open_emoji_picker(EmojiTarget::ProfileMessage(target.clone()), window, cx)));
        let field = ui::row().items_end().gap_1().pl_2().text_color(palette::strong(cx)).child(div().flex_1().min_w_0().child(Textarea::new(input).appearance(false).text_size(ui::TEXT_SM))).child(emoji);
        ui::col().w(px(REPLY_WIDTH)).p_1().child(field).into_any_element()
    }

    // A focused field that hands `send` what was typed, as Discord takes it, on Enter. `send` clears the flag once it's
    // through, and until then Enter does nothing.
    fn compose_field(&mut self, placeholder: String, window: &mut Window, cx: &mut Context<Self>, send: impl Fn(&mut Waffle, &Entity<TextareaState>, String, Rc<Cell<bool>>, &mut Window, &mut Context<Waffle>) + 'static) -> Entity<TextareaState> {
        let input = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).submit_on_enter(true).auto_grow(1, MAX_ROWS));
        let sending = Rc::new(Cell::new(false));
        cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
            if !matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                return;
            }
            let text = this.to_wire(input.read(cx).value().trim());
            if text.is_empty() || sending.replace(true) {
                return;
            }
            send(this, input, text, sending.clone(), window, cx);
        })
        // lint-allow(detached-task): the subscription lives as long as the field, dropped with the card.
        .detach();
        input.read(cx).focus_handle(cx).focus(window, cx);
        input
    }

    // Sends to the DM with them, opening it first if there's none; the message lands there over the gateway. A refusal
    // is shown here, and `then` hears which it was.
    pub(super) fn send_profile_message(&mut self, user_id: String, text: String, then: impl FnOnce(&mut Waffle, bool, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return then(self, false, cx) };
        let known = self.dms.iter().find(|d| d.raw_type == 1 && d.recipient.as_ref().is_some_and(|r| r.id == user_id)).map(|d| d.id.clone());
        cx.spawn(async move |this, cx| {
            let opened = match known {
                Some(id) => Ok(id),
                None => client.open_dm(&user_id).await.map(|dm| {
                    let id = dm.id.clone();
                    this.update(cx, |this, cx| if !this.dms.iter().any(|d| d.id == dm.id) { this.upsert_dm(dm, cx) }).ok();
                    id
                }),
            };
            let sent = match opened {
                Ok(channel) => client.send_message(&channel, &text, &crate::nonce(), None, false, Default::default()).await.map(|_| ()),
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                let ok = sent.is_ok();
                if let Err(error) = sent {
                    this.show_failure(error, cx);
                }
                then(this, ok, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the send returns, and holds only a WeakEntity.
        .detach();
    }
}
