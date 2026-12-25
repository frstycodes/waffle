// The + menu's invites to what you play, hear or watch, sent straight to the open chat.
use super::*;
use crate::{
    discord::{ActivityKind, Channel, ChannelKind, InviteKind, Method, RichPresence},
    game_invites::{invite_body, open_party},
    menu::{Entry, item},
};

// What of yours others can join, and Discord's words for asking a chat into it.
fn offer(rich: &RichPresence, place: &str) -> Option<(InviteKind, String, Glyph)> {
    let name = &rich.name;
    let synced = rich.sync_id.is_some() && rich.party_id.is_some();
    match rich.kind {
        ActivityKind::Playing if open_party(rich) => Some((InviteKind::Join, format!("Invite {place} to Play {name}"), Glyph::Game)),
        ActivityKind::Listening if synced => Some((InviteKind::Listen, format!("Invite {place} to Listen to {name}"), Glyph::Headphones)),
        ActivityKind::Watching if synced => Some((InviteKind::Watch, format!("Invite {place} to Watch {name}"), Glyph::Eye)),
        _ => None,
    }
}

impl Waffle {
    pub(super) fn party_entries(&self, channel: &Channel, cx: &App) -> Vec<Entry> {
        let place = match channel.kind {
            ChannelKind::Dm if channel.recipient.is_some() => format!("@{}", channel.name),
            ChannelKind::Dm => channel.name.clone(),
            _ => format!("#{}", channel.name),
        };
        let mine = self.activities_of(self.my_id(), cx);
        let entry = |rich: &RichPresence| {
            let (kind, label, glyph) = offer(rich, &place)?;
            let (channel_id, rich) = (channel.id.clone(), rich.clone());
            Some(item(label, move |this, _, cx| this.send_party_invite(kind, channel_id.clone(), &rich, cx)).icon(glyph).entry())
        };
        mine.iter().filter_map(entry).collect()
    }

    // The message itself comes back over the gateway, as any other does.
    fn send_party_invite(&mut self, kind: InviteKind, channel_id: String, rich: &RichPresence, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(body) = invite_body(kind, rich, &self.gateway_session, &crate::nonce()) else { return };
        cx.spawn(async move |this, cx| {
            let sent = client.call(Method::POST, format!("/channels/{channel_id}/messages"), Some(body)).await;
            this.update(cx, |this, cx| match sent {
                Ok(_) => this.show_toast("Invite Sent", cx),
                Err(error) => this.show_failure(error, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_others_can_join_is_offered() {
        let game = RichPresence { kind: ActivityKind::Playing, name: "Celeste".into(), joinable: true, party: Some((1, 4)), ..Default::default() };
        assert_eq!(offer(&game, "#general").map(|(kind, label, _)| (kind, label)), Some((InviteKind::Join, "Invite #general to Play Celeste".into())));
        assert!(offer(&RichPresence { party: Some((4, 4)), ..game.clone() }, "#general").is_none(), "a full party");
        let song = RichPresence { kind: ActivityKind::Listening, name: "Spotify".into(), sync_id: Some("t".into()), party_id: Some("spotify:1".into()), ..Default::default() };
        assert_eq!(offer(&song, "@Wren").map(|(_, label, _)| label), Some("Invite @Wren to Listen to Spotify".into()));
        assert!(offer(&RichPresence { sync_id: None, ..song }, "@Wren").is_none(), "nothing to follow along with");
    }
}
