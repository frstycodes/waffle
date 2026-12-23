//! Servers, their channels, roles and threads changing under us.

use std::collections::HashMap;

use crate::{
    discord::{GuildChange, ReadState},
    system_message::snowflake_at,
    *,
};

/// Discord counts a channel you never opened as read up to when you joined the server.
pub(super) fn seed_read_states(read: &mut HashMap<String, ReadState>, guild: &Guild) {
    let Some(joined) = guild.me.joined_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) else { return };
    let joined = snowflake_at(joined.timestamp_millis());
    for channel in guild.channels.iter().filter(|c| c.kind == ChannelKind::Text) {
        read.entry(channel.id.clone()).or_insert(ReadState { last_read: joined, mentions: 0 });
    }
}

impl Waffle {
    pub(super) fn channel_upsert(&mut self, guild_id: &str, channel: Channel, cx: &mut Context<Self>) {
        let ours = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        let region_moved = ours && guild.channels.iter().find(|c| c.id == channel.id).is_some_and(|old| old.props.rtc_region != channel.props.rtc_region);
        let list = if channel.kind == ChannelKind::Thread { &mut guild.threads } else { &mut guild.channels };
        if let Some(last) = channel.last_message_id.as_deref().and_then(|id| id.parse::<u64>().ok()) {
            let known = self.last_message.entry(channel.id.clone()).or_default();
            *known = last.max(*known);
        }
        match list.iter_mut().find(|c| c.id == channel.id) {
            Some(existing) => {
                // THREAD_UPDATE carries no membership: keep ours, its mute and notification level included.
                let before = existing.thread.take();
                *existing = channel;
                if let (Some(thread), Some(before)) = (existing.thread.as_mut(), before)
                    && !thread.joined
                {
                    (thread.joined, thread.muted, thread.flags) = (before.joined, before.muted, before.flags);
                }
            }
            None => {
                // A channel made while we're here has nothing in it we've missed yet.
                if channel.kind == ChannelKind::Text && let Ok(made) = channel.id.parse() {
                    self.read_states.entry(channel.id.clone()).or_insert(ReadState { last_read: made, mentions: 0 });
                }
                list.push(channel);
            }
        }
        guild.channels.sort_by_key(|c| c.position);
        if region_moved {
            self.follow_stream_region(cx);
        }
    }

    pub(super) fn thread_member(&mut self, id: &str, muted: Option<bool>, flags: Option<u64>) {
        for meta in self.guilds.iter_mut().flat_map(|g| g.threads.iter_mut()).filter(|t| t.id == id).filter_map(|t| t.thread.as_mut()) {
            meta.joined = true;
            meta.muted = muted.unwrap_or(meta.muted);
            meta.flags = flags.unwrap_or(meta.flags);
        }
    }

    pub(super) fn guild_created(&mut self, mut guild: Guild, cx: &mut Context<Self>) {
        let joined = self.joining.take_if(|id| *id == guild.id);
        // GUILD_CREATE carries no member entry for us: keep the roles we know (READY, or
        // GUILD_MEMBER_UPDATE), or take them from the member cache, so permissions hold.
        let me = self.me.as_ref().map(|m| m.id.clone()).unwrap_or_default();
        let known_roles = self.members.read(cx).roles.get(&guild.id).and_then(|r| r.get(&me)).cloned();
        match self.guilds.iter_mut().find(|g| g.id == guild.id) {
            Some(existing) => {
                if guild.my_roles.is_empty() {
                    guild.my_roles = std::mem::take(&mut existing.my_roles);
                }
                guild.timed_out_until = guild.timed_out_until.or(existing.timed_out_until);
                guild.viewing_as = existing.viewing_as.take();
                // Same for our membership state: GUILD_CREATE doesn't carry it.
                guild.me = std::mem::take(&mut existing.me);
                for thread in existing.threads.drain(..) {
                    if !guild.threads.iter().any(|t| t.id == thread.id) {
                        guild.threads.push(thread);
                    }
                }
                *existing = guild;
            }
            None => {
                if guild.my_roles.is_empty() {
                    guild.my_roles = known_roles.unwrap_or_default();
                }
                self.guilds.push(guild);
            }
        }
        if let Some(id) = joined {
            self.open_joined_guild(id, cx);
        }
    }

    pub(super) fn guild_removed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.guilds.retain(|g| g.id != id);
        if self.guild_id.as_deref() == Some(id) {
            self.show_no_channel(None, cx);
        }
    }

    pub(super) fn guild_changed(&mut self, guild_id: &str, change: GuildChange) {
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        match change {
            GuildChange::Settings(update) => guild.apply_settings(&update),
            GuildChange::Role(role) => match guild.roles.iter_mut().find(|r| r.id == role.id) {
                Some(existing) => *existing = role,
                None => guild.roles.push(role),
            },
            GuildChange::RoleDelete(id) => {
                guild.roles.retain(|r| r.id != id);
                guild.my_roles.retain(|r| *r != id);
            }
            GuildChange::Emojis { all, unavailable } => (guild.emojis, guild.unavailable_emojis) = (all, unavailable),
            GuildChange::Stickers(stickers) => guild.stickers = stickers,
        }
    }

    pub(super) fn reactions_cleared(&mut self, channel_id: &str, message_id: &str, emoji: Option<&crate::discord::Emoji>) {
        self.reactors.retain(|(message, path), _| message != message_id || emoji.is_some_and(|e| e.path() != *path));
        if let Some(message) = self.message_mut(channel_id, message_id) {
            message.reactions.retain(|r| emoji.is_some_and(|e| *e != r.emoji));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Membership, parse_thread};

    #[test]
    fn a_channel_never_opened_is_read_up_to_joining() {
        let channel = |id: &str| parse_thread(&serde_json::json!({ "id": id, "type": 0 }), "g").expect("a text channel");
        let guild = Guild { channels: vec![channel("1"), channel("2")], me: Membership { joined_at: Some("2015-01-01T00:00:01Z".into()), ..Default::default() }, ..Default::default() };
        let mut read = HashMap::from([("1".to_owned(), ReadState { last_read: 9, mentions: 2 })]);
        seed_read_states(&mut read, &guild);
        assert_eq!((read["1"].last_read, read["1"].mentions), (9, 2), "a known read state stands");
        assert_eq!(read["2"].last_read, 1000 << 22);
    }
}
