// Reactions apply at once and reach Discord one request at a time per message and emoji, like Discord's own
// per-route request queue, so a burst of clicks settles on the last one, not on whichever request lands last.
use crate::*;

pub(crate) struct ReactionSync {
    channel_id: String,
    message_id: String,
    emoji: Emoji,
    // What the last click asked for, and what Discord last confirmed.
    want: bool,
    confirmed: bool,
    sending: bool,
}

#[derive(Debug, PartialEq)]
enum Next {
    Wait,
    Settled,
    Send(bool),
}

impl ReactionSync {
    fn next(&self) -> Next {
        match (self.sending, self.want == self.confirmed) {
            (true, _) => Next::Wait,
            (false, true) => Next::Settled,
            (false, false) => Next::Send(self.want),
        }
    }
}

impl Waffle {
    pub(crate) fn toggle_reaction(&mut self, message: &Message, emoji: Emoji, cx: &mut Context<Self>) {
        if self.client.is_none() {
            return;
        }
        if self.previewing(self.guild_id.as_ref()) {
            return self.show_failure("You can't react until you join!", cx);
        }
        let add = !message.reactions.iter().any(|r| r.emoji == emoji && r.me);
        if add && crate::reactions::reaction_limit_reached(&message.reactions, &emoji) {
            return self.notice("We appreciate the enthusiasm, but...", "Your reaction was not added because there are too many reactions on this message.", "Okay", cx);
        }
        if add {
            self.update_prefs(cx, |p| p.record_emoji(&emoji));
            self.save_emoji_frecency(crate::frecency_sync::List::Reactions, cx);
        }
        self.show_my_reaction(&message.channel_id, &message.id, &emoji, add);
        match self.reaction_syncs.iter_mut().find(|s| s.message_id == message.id && s.emoji == emoji) {
            Some(sync) => sync.want = add,
            None => self.reaction_syncs.push(ReactionSync { channel_id: message.channel_id.clone(), message_id: message.id.clone(), emoji: emoji.clone(), want: add, confirmed: !add, sending: false }),
        }
        self.send_reaction(&message.id, &emoji, cx);
        self.redraw_main(cx);
    }

    // Whether our requests for this reaction are still going, so the gateway's echo of an older one is ignored.
    pub(crate) fn reaction_syncing(&self, message_id: &str, emoji: &Emoji) -> bool {
        self.reaction_syncs.iter().any(|s| s.message_id == message_id && &s.emoji == emoji)
    }

    // Sends what the last click asked for, unless a request is already going or Discord already has it.
    fn send_reaction(&mut self, message_id: &str, emoji: &Emoji, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(ix) = self.reaction_syncs.iter().position(|s| s.message_id == message_id && &s.emoji == emoji) else { return };
        let sync = &mut self.reaction_syncs[ix];
        let add = match sync.next() {
            Next::Wait => return,
            Next::Settled => {
                self.reaction_syncs.swap_remove(ix);
                return;
            }
            Next::Send(add) => add,
        };
        sync.sending = true;
        let (channel_id, message_id, emoji) = (sync.channel_id.clone(), sync.message_id.clone(), sync.emoji.clone());
        let (unarchive, timer) = (self.unarchive_request(&channel_id), cx.background_executor().clone());
        cx.spawn(async move |this, cx| {
            let sent = crate::message_menu::react(&client, unarchive, (&channel_id, &message_id), &emoji, add, &timer).await;
            this.update(cx, |this, cx| {
                this.reaction_sent(&channel_id, &message_id, &emoji, add, sent.is_ok(), cx);
                sent.err().inspect(|refused| this.reaction_refused(refused, cx));
            })
            .ok();
        })
        // lint-allow(detached-task): one reaction request, then it ends
        .detach();
    }

    fn reaction_sent(&mut self, channel_id: &str, message_id: &str, emoji: &Emoji, add: bool, sent: bool, cx: &mut Context<Self>) {
        let Some(ix) = self.reaction_syncs.iter().position(|s| s.message_id == message_id && &s.emoji == emoji) else { return };
        if sent {
            let sync = &mut self.reaction_syncs[ix];
            (sync.confirmed, sync.sending) = (add, false);
            self.send_reaction(message_id, emoji, cx);
            return;
        }
        // Refused (rate limits were already waited out): back to what Discord has.
        let confirmed = self.reaction_syncs.swap_remove(ix).confirmed;
        self.show_my_reaction(channel_id, message_id, emoji, confirmed);
        self.redraw_main(cx);
    }

    fn show_my_reaction(&mut self, channel_id: &str, message_id: &str, emoji: &Emoji, on: bool) {
        let me = self.my_id().to_owned();
        self.change_preview(channel_id, message_id, |m| {
            if m.reactions.iter().any(|r| &r.emoji == emoji && r.me) != on {
                adjust_reaction(m, emoji, on, true, false);
            }
        });
        let Some(m) = self.message_mut(channel_id, message_id) else { return };
        if m.reactions.iter().any(|r| &r.emoji == emoji && r.me) == on {
            return;
        }
        adjust_reaction(m, emoji, on, true, false);
        self.reactors_changed(message_id, emoji, &me, on);
    }
}

/// Applies a reaction change. `from_gateway` echoes of our own toggles are already counted.
pub(crate) fn adjust_reaction(message: &mut Message, emoji: &Emoji, added: bool, mine: bool, from_gateway: bool) {
    if from_gateway && mine && message.reactions.iter().any(|r| &r.emoji == emoji && r.me == added) {
        return;
    }
    if from_gateway && mine && !added && !message.reactions.iter().any(|r| &r.emoji == emoji) {
        return;
    }
    match message.reactions.iter().position(|r| &r.emoji == emoji) {
        Some(ix) => {
            let r = &mut message.reactions[ix];
            r.count = if added { r.count + 1 } else { r.count.saturating_sub(1) };
            if mine {
                r.me = added;
            }
            if r.count == 0 {
                message.reactions.remove(ix);
            }
        }
        None if added => message.reactions.push(discord::Reaction { emoji: emoji.clone(), count: 1, me: mine, burst_count: 0 }),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{Next, ReactionSync};
    use crate::discord::Emoji;

    #[test]
    fn a_burst_settles_on_the_last_click() {
        let emoji = Emoji { id: None, name: "👍".into(), animated: false };
        let mut sync = ReactionSync { channel_id: "c".into(), message_id: "m".into(), emoji, want: true, confirmed: false, sending: false };
        assert_eq!(sync.next(), Next::Send(true));
        sync.sending = true;
        // Clicks while the add is going only move what's wanted.
        for click in [false, true, false] {
            sync.want = click;
        }
        assert_eq!(sync.next(), Next::Wait);
        (sync.confirmed, sync.sending) = (true, false);
        assert_eq!(sync.next(), Next::Send(false), "the landed add leaves the last click's remove to send");
        sync.confirmed = false;
        assert_eq!(sync.next(), Next::Settled);
    }
}
