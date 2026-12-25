// The bar over the composer while you reply: who to, whether it pings them, and the way out of a long chain.
use super::*;
use crate::message_menu::MessageAction;

// A chain this deep is offered a thread, and the count stops here.
const CHAIN_NUDGE: usize = 2;
const CHAIN_MAX: usize = 11;

// How many replies led to `message`, itself included, as far back as is loaded.
fn chain(messages: &[Message], message: &Message) -> usize {
    let mut depth = 0;
    let mut next = message.reply_to.clone();
    while let Some(id) = next.filter(|_| depth < CHAIN_MAX) {
        depth += 1;
        next = messages.iter().find(|m| m.id == id).and_then(|m| m.reply_to.clone());
    }
    depth
}

impl Waffle {
    pub(super) fn composer_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reply = self.replying.as_ref()?;
        let label = emphasised(&[("Replying to ".into(), false), (self.member_name(&reply.author, cx), true)], palette::strong(cx));
        let (id, channel_id) = (reply.id.clone(), reply.channel_id.clone());
        // A DM's reply always reaches the one it's to, and yours can't ping you.
        let pings = self.guild_id.is_some() && reply.author.id != self.my_id();
        let bar = bar_row(cx)
            .child(bar_label(label).id("reply-jump").cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.jump_from(&channel_id, id.clone(), window, cx))))
            .children(pings.then(|| ui::icon_area("reply-ping", self.ping_mention(cx))))
            .child(ui::Button::new("cancel-compose").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Cancel reply").on_click(cx.listener(|this, _, _, cx| this.cancel_reply(cx))));
        Some(ui::col().child(bar).children(self.chain_nudge(reply, cx)).into_any_element())
    }

    // Discord's offer of a thread once a reply answers a reply.
    fn chain_nudge(&self, reply: &Message, cx: &mut Context<Self>) -> Option<Div> {
        let depth = chain(&self.feeds.get(&reply.channel_id)?.messages, reply);
        if depth < CHAIN_NUDGE || reply.thread.is_some() || !MessageAction::Thread.allowed(reply, &self.message_facts(reply)) {
            return None;
        }
        let message = reply.clone();
        let create = ui::Button::new("chain-thread").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child("Create Thread").on_click(cx.listener(move |this, _, window, cx| {
            this.cancel_reply(cx);
            this.create_thread(message.clone(), window, cx);
        }));
        let text = ui::line(format!("Want to make it easier to follow this chain of {depth} replies?")).flex_1();
        Some(bar_row(cx).child(text).child(create))
    }

    // Whether the reply notifies its author.
    fn ping_mention(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.reply_ping;
        let hover = palette::hover(cx);
        ui::pressable(ui::row().id("reply-ping"), 0.96)
            .h_7()
            .px_2()
            .gap_1()
            .squircle(RADIUS_XS)
            .cursor_pointer()
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if on { palette::accent_ink(cx) } else { palette::faint(cx) })
            .hover(move |s| s.bg(hover))
            .child(Icon::new(Glyph::AtBold).size(ui::ICON_MD))
            .child(if on { "On" } else { "Off" })
            .tooltip(ui::Tooltip::text(if on { "Click to disable pinging the original author." } else { "Click to enable pinging the original author." }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_reply_ping(cx);
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_counts_back_through_what_is_loaded() {
        let message = |id: &str, to: Option<&str>| Message { id: id.into(), reply_to: to.map(Into::into), ..Default::default() };
        let all = [message("1", None), message("2", Some("1")), message("3", Some("2")), message("9", Some("gone"))];
        assert_eq!(all.iter().map(|m| chain(&all, m)).collect::<Vec<_>>(), [0, 1, 2, 1]);
        let looped = [message("a", Some("a"))];
        assert_eq!(chain(&looped, &looped[0]), CHAIN_MAX, "it ends");
    }
}
