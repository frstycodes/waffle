//! Servers, their channels, roles and threads changing under us.

use std::collections::HashMap;

use crate::{
    discord::{GuildChange, ReadState, ThreadMeta},
    system_message::snowflake_at,
    *,
};

/// Discord counts a channel you never opened as read up to when you joined the server.
pub(super) fn seed_read_states(read: &mut HashMap<String, ReadState>, guild: &Guild) {
    // A server you just joined carries no join time here: you joined it now.
    let joined = guild.me.joined_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).unwrap_or_else(|| chrono::Utc::now().into());
    let joined = snowflake_at(joined.timestamp_millis());
    for channel in guild.channels.iter().filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice | ChannelKind::Forum)) {
        read.entry(channel.id.clone()).or_insert(ReadState { last_read: joined, mentions: 0 });
    }
    // A thread you're in is unread from its own start.
    for thread in guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| m.joined)) {
        let made = thread.id.parse().unwrap_or(joined);
        read.entry(thread.id.clone()).or_insert(ReadState { last_read: made, mentions: 0 });
    }
    // A thread counts from when we joined it.
    for (thread, at) in guild.threads.iter().filter_map(|t| Some((t, t.thread.as_ref()?.joined_at?))) {
        read.entry(thread.id.clone()).or_insert(ReadState { last_read: snowflake_at(at), mentions: 0 });
    }
}

impl Waffle {
    pub(super) fn channel_upsert(&mut self, guild_id: &str, channel: Channel, cx: &mut Context<Self>) {
        let ours = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
        let id = channel.id.clone();
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        let region_moved = ours && guild.channels.iter().find(|c| c.id == channel.id).is_some_and(|old| old.props.rtc_region != channel.props.rtc_region);
        let forum_id = channel.parent_id.clone().filter(|_| channel.kind == ChannelKind::Thread);
        let in_forum = forum_id.clone().filter(|id| guild.channels.iter().any(|c| c.id == *id && c.kind == ChannelKind::Forum));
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
                    let preview = if thread.member_ids.is_empty() { before.member_ids } else { std::mem::take(&mut thread.member_ids) };
                    *thread = ThreadMeta { joined: before.joined, muted: before.muted, mute_end: before.mute_end, flags: before.flags, joined_at: before.joined_at, member_ids: preview, ..std::mem::take(thread) };
                }
            }
            None => {
                // A channel made while we're here has nothing in it we've missed yet.
                if matches!(channel.kind, ChannelKind::Text | ChannelKind::Forum) && let Ok(made) = channel.id.parse() {
                    self.read_states.entry(channel.id.clone()).or_insert(ReadState { last_read: made, mentions: 0 });
                }
                // A forum's newest post is its newest message.
                if let Some(forum) = in_forum
                    && let Ok(made) = channel.id.parse::<u64>()
                {
                    let last = self.last_message.entry(forum.clone()).or_default();
                    *last = made.max(*last);
                    if channel.thread.as_ref().and_then(|t| t.owner_id.as_ref()).is_some_and(|owner| self.me.as_ref().is_some_and(|me| me.id == *owner)) {
                        let read = self.read_states.entry(forum).or_default();
                        read.last_read = made.max(read.last_read);
                    }
                }
                list.push(channel);
            }
        }
        let stored = guild.threads.iter().chain(&guild.channels).find(|c| c.id == id).cloned();
        guild.channels.sort_by_key(|c| c.position);
        // The open channel and the thread beside it are copies: they follow.
        if let Some(stored) = stored {
            self.follow_open_channel(stored, cx);
        }
        self.leave_lost(guild_id, None, cx);
        if region_moved {
            self.follow_stream_region(cx);
        }
        if let Some(forum_id) = forum_id {
            self.on_forum_post_changed(&forum_id, cx);
        }
    }

    fn follow_open_channel(&mut self, channel: Channel, cx: &mut Context<Self>) {
        if let RightPanel::Thread(pane) = &mut self.right_panel
            && pane.thread.id == channel.id
        {
            pane.thread = channel.clone();
        }
        if let Some(open) = self.channel.as_mut().filter(|c| c.id == channel.id) {
            let views_moved = open.overwrites != channel.overwrites;
            *open = channel.clone();
            if views_moved {
                self.show_member_list(&channel, cx);
            }
        }
    }

    pub(super) fn guild_created(&mut self, mut guild: Guild, cx: &mut Context<Self>) {
        guild.no_two_factor = self.my_account.mfa_enabled == Some(false);
        guild.previewing = self.join.previewing.as_ref() == Some(&guild.id);
        // Back from an outage: what we knew of it is merged as if it had never gone.
        let mut back = false;
        if let Some(Some(before)) = self.notices.outages.remove(&guild.id) {
            back = self.guild_id.as_ref() == Some(&guild.id) && self.channel.is_none();
            self.guilds.push(before);
        }
        for channel in guild.channels.iter().chain(&guild.threads) {
            if let Some(last) = channel.last_message_id.as_deref().and_then(|id| id.parse::<u64>().ok()) {
                let known = self.last_message.entry(channel.id.clone()).or_default();
                *known = last.max(*known);
            }
        }
        let joined = self.joining.take_if(|id| *id == guild.id).or_else(|| back.then(|| guild.id.clone()));
        if !guild.previewing {
            self.set_up_new_server(&guild, cx);
        }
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
                // Same for our membership state: of it, GUILD_CREATE carries only when we joined.
                let joined_at = guild.me.joined_at.take();
                guild.me = std::mem::take(&mut existing.me);
                guild.me.joined_at = guild.me.joined_at.take().or(joined_at);
                for thread in existing.threads.drain(..) {
                    if !guild.threads.iter().any(|t| t.id == thread.id) {
                        guild.threads.push(thread);
                    }
                }
                seed_read_states(&mut self.read_states, &guild);
                *existing = guild;
            }
            None => {
                if guild.my_roles.is_empty() {
                    guild.my_roles = known_roles.unwrap_or_default();
                }
                seed_read_states(&mut self.read_states, &guild);
                self.guilds.push(guild);
            }
        }
        if let Some(id) = joined {
            self.open_joined_guild(id, cx);
        }
    }

    pub(super) fn guild_changed(&mut self, guild_id: &str, change: GuildChange, cx: &mut Context<Self>) {
        let roles = matches!(change, GuildChange::Role(_) | GuildChange::RoleDelete(_));
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        match change {
            GuildChange::Settings(update) => {
                guild.apply_settings(&update);
                self.server_info_changed(guild_id, &update);
                return;
            }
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
        if roles {
            self.leave_lost(guild_id, None, cx);
        }
    }

    pub(super) fn reactions_cleared(&mut self, channel_id: &str, message_id: &str, emoji: Option<&crate::discord::Emoji>) {
        self.reactors.retain(|(message, path), _| message != message_id || emoji.is_some_and(|e| e.path() != *path));
        self.change_preview(channel_id, message_id, |m| m.reactions.retain(|r| emoji.is_some_and(|e| *e != r.emoji)));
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
        let channel = |id: &str, kind: u8| parse_thread(&serde_json::json!({ "id": id, "type": kind }), "g").expect("a channel");
        let guild = Guild { channels: vec![channel("1", 0), channel("2", 0), channel("3", 15), channel("4", 16)], me: Membership { joined_at: Some("2015-01-01T00:00:01Z".into()), ..Default::default() }, ..Default::default() };
        let mut read = HashMap::from([("1".to_owned(), ReadState { last_read: 9, mentions: 2 })]);
        seed_read_states(&mut read, &guild);
        assert_eq!((read["1"].last_read, read["1"].mentions), (9, 2), "a known read state stands");
        assert!(["2", "3", "4"].iter().all(|id| read[*id].last_read == 1000 << 22), "forums and media channels too");
    }
}
