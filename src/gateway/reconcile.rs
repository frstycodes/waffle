//! What a dropped connection can leave behind, put right once Discord is back.

use crate::*;

impl Waffle {
    /// A fresh session replays nothing: what was said, who stopped ringing and what we'd asked for while we
    /// were away all have to be fetched or cleared.
    pub(super) fn catch_up_after_ready(&mut self, cx: &mut Context<Self>) {
        // Discord sends the calls still going again as CALL_CREATE; ours is rejoined by the voice engine.
        self.stop_ringing_in();
        self.dm_calls.clear();
        let ours = self.call.as_ref().map(|c| c.channel.id.clone());
        self.dm_voice.retain(|v| v.channel_id.is_some() && v.channel_id == ours);
        for feed in self.feeds.values_mut().filter(|f| f.loaded) {
            feed.gap_after = feed.messages.iter().rev().find(|m| m.state == SendState::Sent).map(|m| order(&m.id)).or(Some(0));
        }
        for feed in self.feeds.values_mut() {
            // A request the drop swallowed would hold off this one.
            feed.fetching = false;
        }
        let pane = match &self.right_panel {
            RightPanel::Thread(pane) => Some(pane.thread.id.clone()),
            _ => None,
        };
        let open = self.channel.as_ref().filter(|c| c.kind != ChannelKind::Forum).map(|c| c.id.clone());
        for id in open.into_iter().chain(pane).chain(ours.filter(|id| self.feeds.contains_key(id))) {
            self.fetch_latest(&id, cx);
        }
        self.resubscribe();
    }

    /// Asks again for what the open channel shows live; anything asked for as the old socket died is lost.
    pub(super) fn resubscribe(&mut self) {
        self.requested_members.clear();
        if let (Some(client), Some(guild_id), Some(channel)) = (&self.client, &self.guild_id, &self.channel) {
            client.request_member_list(guild_id, &channel.id);
        }
    }
}
