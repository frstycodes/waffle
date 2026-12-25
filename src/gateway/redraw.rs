// Where the gateway's frequent events show. Typing, reactions, votes, edits, deletes and read marks each change one
// corner of the app; redrawing only that corner keeps a busy server from redrawing every column many times a second.
use crate::{part::Column, *};

// The views an event changes. The Nav column's redraw reaches the server rail inside it.
#[derive(Default, Debug, PartialEq)]
pub(super) struct Spots {
    main: bool,
    nav: bool,
    panel: bool,
    overlays: bool,
    // A channel and its marks before a message came: with the same marks after, the columns look the same.
    unless_marked: Option<(String, (bool, u32))>,
}

impl Waffle {
    // What `event` will change, read before it applies; `None` for an event that redraws the whole app.
    pub(super) fn spots(&self, event: &Event) -> Option<Spots> {
        match event {
            Event::Typing { channel_id, .. } => Some(self.typing_spots(channel_id)),
            Event::Reaction { channel_id, message_id, .. } | Event::PollVote { channel_id, message_id, .. } | Event::MessageDelete { channel_id, id: message_id } => self.feed_spots(channel_id, message_id),
            Event::MessageUpdate(patch) => self.feed_spots(patch["channel_id"].as_str()?, patch["id"].as_str()?),
            // The NEW line in the open channel, unread channels and servers, and the inbox.
            Event::Ack { .. } => Some(Spots { main: true, nav: true, panel: false, overlays: true, ..Default::default() }),
            Event::MessageCreate(message) => {
                let spots = self.arrival_spots(&message.channel_id)?;
                Some(Spots { unless_marked: self.only_marks(message).then(|| (message.channel_id.clone(), self.marks(&message.channel_id))), ..spots })
            }
            _ => None,
        }
    }

    // The typing line under the open channel's feed, the dots on a DM's row, and the open channel's member rows.
    pub(super) fn typing_spots(&self, channel_id: &str) -> Spots {
        let main = self.channel.as_ref().is_some_and(|c| c.id == channel_id);
        let card = self.has_card(channel_id);
        let nav = self.dms.iter().any(|d| d.id == channel_id);
        // The open channel's typers also mark its member rows.
        Spots { main: main || card, nav, panel: main, ..Default::default() }
    }

    // A change to one loaded message: the feed, the thread panel and the reaction pickers. Nothing shows a message
    // that isn't loaded. The call's chat also shows in the game overlay, which follows only the app's own redraw.
    fn feed_spots(&self, channel_id: &str, message_id: &str) -> Option<Spots> {
        let call_chat = self.call.as_ref().is_some_and(|c| c.channel.id == channel_id);
        let loaded = self.feeds.get(channel_id).is_some_and(|f| f.messages.iter().any(|m| m.id == message_id)) || self.on_a_card(channel_id, message_id);
        message_spots(call_chat, loaded)
    }

    // A message in a channel nobody is looking at shows only as unread marks, mention counts, a DM's place in
    // the list and the inbox, as a read mark does. One on screen may be anywhere (the open channel, a
    // thread pane, the call's chat), and the game overlay's chat toasts follow only the app's own redraw.
    fn arrival_spots(&self, channel_id: &str) -> Option<Spots> {
        let call_chat = self.call.as_ref().is_some_and(|c| c.channel.id == channel_id);
        let toasts = self.games.overlay.is_some() && self.prefs.game_overlay.chat_toasts;
        arrival_spots(call_chat || toasts, self.feed_on_screen(channel_id))
    }

    fn marks(&self, channel_id: &str) -> (bool, u32) {
        (self.unread(channel_id), self.mention_count(channel_id))
    }

    // Whether someone's message in a channel that isn't on screen can change nothing in the columns but its marks. A DM
    // also moves up its list, and a thread's own row and its parent's post count follow it.
    fn only_marks(&self, message: &crate::discord::Message) -> bool {
        let mine = self.me.as_ref().is_some_and(|me| me.id == message.author.id);
        let guild = message.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id));
        !mine && guild.is_some_and(|g| g.channels.iter().any(|c| c.id == message.channel_id))
    }

    pub(super) fn redraw_spots(&mut self, mut spots: Spots, cx: &mut Context<Self>) {
        if spots.unless_marked.take().is_some_and(|(channel, before)| self.marks(&channel) == before) {
            (spots.main, spots.nav) = (false, false);
        }
        if spots.main {
            self.redraw_main(cx);
        }
        if spots.nav {
            self.redraw(Column::Nav, cx);
        }
        if spots.panel {
            self.redraw(Column::Panel, cx);
        }
        if spots.overlays {
            self.redraw_overlays(cx);
        }
    }
}

fn arrival_spots(overlay: bool, on_screen: bool) -> Option<Spots> {
    if overlay || on_screen {
        return None;
    }
    Some(Spots { main: true, nav: true, panel: false, overlays: true, ..Default::default() })
}

fn message_spots(call_chat: bool, loaded: bool) -> Option<Spots> {
    if call_chat {
        return None;
    }
    Some(Spots { main: loaded, nav: false, panel: loaded, overlays: loaded, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_change_redraws_only_where_the_message_shows() {
        assert_eq!(message_spots(true, true), None, "the call's chat is also in the game overlay");
        assert_eq!(message_spots(false, false), Some(Spots::default()), "a message not loaded shows nowhere");
        assert_eq!(message_spots(false, true), Some(Spots { main: true, nav: false, panel: true, overlays: true, ..Default::default() }));
    }

    #[test]
    fn a_message_elsewhere_redraws_only_its_marks() {
        assert_eq!(arrival_spots(false, false), Some(Spots { main: true, nav: true, panel: false, overlays: true, ..Default::default() }));
        assert_eq!(arrival_spots(false, true), None, "a feed on screen may be anywhere");
        assert_eq!(arrival_spots(true, false), None, "the game overlay follows only the app's own redraw");
    }
}
