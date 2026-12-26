// Deleting a channel, from its menu or its settings: what can't go, then asking with what goes along.
use super::*;
use crate::joining::{Onboarding, Welcome, api as join};

const CANNOT: &str = "Cannot Delete Channel";

// Why a Community server's onboarding holds on to a channel.
// Not verified: Discord may let a default channel go while enough others are left; here any default is held.
fn held_by_onboarding(channel_id: &str, onboarding: Option<&Onboarding>, guide: Option<&Welcome>) -> Option<&'static str> {
    if onboarding.is_some_and(|o| o.enabled && o.default_channel_ids.iter().any(|c| c == channel_id)) {
        return Some("You must designate a replacement Default Channel in Server Settings > Community > Onboarding before this channel can be deleted.");
    }
    let guide = guide.filter(|g| g.enabled)?;
    if guide.actions.iter().any(|a| a.channel_id == channel_id) {
        return Some("You must remove or replace the To Do in Server Settings > Community > Onboarding before this channel can be deleted.");
    }
    guide.resources.iter().any(|r| r.channel_id == channel_id).then_some("You must remove or replace the Resource in Server Settings > Community > Onboarding before this channel can be deleted.")
}

// What the question adds for a channel events are set in.
fn events_line(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("There is 1 event associated with this channel. Deleting this channel will also delete the event.".into()),
        n => Some(format!("There are {n} events associated with this channel. Deleting this channel will also delete the events.")),
    }
}

impl Waffle {
    pub(super) fn ask_delete_channel(&mut self, cx: &mut Context<Self>) {
        let (Some(channel), Some(guild_id)) = (self.settings_channel().cloned(), self.channel_settings.as_ref().map(|v| v.guild_id.clone())) else { return };
        self.ask_delete(channel, guild_id, cx);
    }

    // The question, once nothing the server needs holds the channel. A Community server's onboarding and guide are
    // read first; when they can't be, Discord's own refusal still stands behind the question.
    pub(crate) fn ask_delete(&mut self, channel: Channel, guild_id: String, cx: &mut Context<Self>) {
        if self.community_needs(&guild_id, &channel.id) {
            return self.alert(CANNOT, "You must designate another inside Server Settings > Community > Overview before this channel can be deleted.", cx);
        }
        let community = self.guilds.iter().any(|g| g.id == guild_id && g.has_feature(crate::joining::features::COMMUNITY));
        if !community || channel.kind == ChannelKind::Category || self.client.is_none() {
            return self.confirm_channel_delete(channel, guild_id, cx);
        }
        let (onboarding, guide) = (join::onboarding(&guild_id), join::welcome(&guild_id));
        self.server_call(onboarding, move |this, onboarding, cx| {
            let onboarding = onboarding.ok().map(|v| Onboarding::parse(&v));
            this.server_call(guide, move |this, guide, cx| {
                let guide = guide.ok().map(|v| Welcome::parse(&v));
                if this.dialog.is_some() || !this.guilds.iter().any(|g| g.id == guild_id && g.channel(&channel.id).is_some()) {
                    return;
                }
                match held_by_onboarding(&channel.id, onboarding.as_ref(), guide.as_ref()) {
                    Some(why) => this.alert(CANNOT, why, cx),
                    None => this.confirm_channel_delete(channel, guild_id, cx),
                }
            }, cx);
        }, cx);
    }

    fn confirm_channel_delete(&mut self, channel: Channel, guild_id: String, cx: &mut Context<Self>) {
        let events = self.guilds.iter().find(|g| g.id == guild_id).map_or(0, |g| g.events.iter().filter(|e| e.channel_id.as_deref() == Some(channel.id.as_str())).count());
        let (title, name) = match channel.kind {
            ChannelKind::Category => ("Delete Category", channel.name.clone()),
            ChannelKind::Voice => ("Delete Channel", channel.name.clone()),
            _ => ("Delete Channel", format!("#{}", channel.name)),
        };
        let mut body = format!("Are you sure you want to delete {name}? This cannot be undone.");
        if let Some(line) = events_line(events) {
            body = format!("{body} {line}");
        }
        let id = channel.id;
        self.confirm_delete(title, body, title, move |this, _, cx| {
            if this.channel_settings.as_ref().is_none_or(|v| !v.is_for(&id)) {
                return this.delete_channel_optimistic(&id, cx);
            }
            // Its settings stay open until Discord has deleted it.
            let (id, guild_id) = (id.clone(), guild_id.clone());
            this.rest(Method::DELETE, format!("/channels/{id}"), None, move |this, cx| this.on_event(Event::ChannelDelete { guild_id: guild_id.clone(), id: id.clone() }, cx), cx);
        }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_and_its_guide_hold_their_channels() {
        use serde_json::json;
        let onboarding = |enabled: bool| Onboarding::parse(&json!({ "enabled": enabled, "default_channel_ids": ["a"] }));
        let guide = Welcome::parse(&json!({ "enabled": true, "new_member_actions": [{ "channel_id": "b" }], "resource_channels": [{ "channel_id": "c" }] }));
        let why = |id: &str, on: bool| held_by_onboarding(id, Some(&onboarding(on)), Some(&guide));
        assert!(why("a", true).unwrap().contains("Default Channel"));
        assert_eq!(why("a", false), None);
        assert!(why("b", true).unwrap().contains("To Do") && why("c", true).unwrap().contains("Resource"));
        assert_eq!((why("d", true), held_by_onboarding("a", None, None)), (None, None));
    }

    #[test]
    fn events_are_counted_in_words() {
        assert_eq!(events_line(0), None);
        assert!(events_line(1).unwrap().starts_with("There is 1 event "));
        assert!(events_line(3).unwrap().starts_with("There are 3 events "));
    }
}
