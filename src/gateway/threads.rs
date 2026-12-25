//! Threads we join and leave, who else is in them, and the lists Discord syncs.

use std::collections::HashMap;

use crate::{
    discord::{Member, ReadState, ThreadMembersChange, ThreadMembership, ThreadSync},
    members::Members,
    system_message::snowflake_at,
    *,
};

// A thread of Discord's type 10, in an announcement channel: its readers are the channel's.
const ANNOUNCEMENT_THREAD: u8 = 10;

impl Waffle {
    // Our own membership: we're in the thread, with these settings.
    pub(super) fn thread_member(&mut self, ours: &ThreadMembership) {
        let me = self.my_id();
        if ours.user_id.as_deref().is_some_and(|id| id != me) {
            return;
        }
        self.each_thread(&ours.thread_id, |meta| {
            meta.joined = true;
            meta.flags = ours.flags.unwrap_or(meta.flags);
            meta.joined_at = ours.joined_at.or(meta.joined_at);
            if let Some(muted) = ours.muted {
                (meta.muted, meta.mute_end) = (muted, ours.mute_end.clone());
            }
        });
        if let Some(at) = ours.joined_at {
            self.read_states.entry(ours.thread_id.clone()).or_insert(ReadState { last_read: snowflake_at(at), mentions: 0 });
        }
    }

    // Being mentioned in a thread joins us to it, and a moderator can take us out: both arrive here.
    pub(super) fn thread_members_changed(&mut self, change: ThreadMembersChange, cx: &mut Context<Self>) {
        let me = self.my_id().to_owned();
        for ours in change.joined.iter().filter(|m| m.user_id.as_deref() == Some(me.as_str())) {
            self.thread_member(ours);
        }
        let out = change.left.contains(&me);
        self.each_thread(&change.thread_id, |meta| {
            if out {
                (meta.joined, meta.joined_at) = (false, None);
            }
            if let Some(preview) = &change.preview {
                meta.member_ids = preview.clone();
            }
            meta.member_count = change.count.unwrap_or(meta.member_count);
        });
        let shown = self.members.read(cx).lists.get(&change.thread_id).map(|list| people(list));
        let Some(mut members) = shown else { return };
        members.retain(|m| !change.left.contains(&m.user.id) && !change.people.iter().any(|p| p.user.id == m.user.id));
        members.extend(change.people);
        self.keep_thread_members(&change.guild_id, &change.thread_id, members, cx);
    }

    pub(super) fn thread_member_list(&mut self, guild_id: &str, thread_id: &str, members: Vec<Member>, cx: &mut Context<Self>) {
        let fresh: Vec<_> = members.iter().map(|m| (m.user.id.clone(), m.presence.clone())).collect();
        self.presences.update(cx, |p, cx| p.extend(fresh, cx));
        self.keep_thread_members(guild_id, thread_id, members, cx);
        self.apply_members(guild_id, cx);
    }

    // A thread's list lives beside the servers' own, under the thread's id.
    fn keep_thread_members(&mut self, guild_id: &str, thread_id: &str, members: Vec<Member>, cx: &mut Context<Self>) {
        let positions: HashMap<String, i64> = self.guilds.iter().find(|g| g.id == guild_id).map(|g| g.roles.iter().map(|r| (r.id.clone(), r.position)).collect()).unwrap_or_default();
        Members::write(&self.members, cx, |store| {
            // The server's own list heads its groups with the roles shown apart from the rest.
            let hoisted: Vec<(String, i64)> = store.groups.get(guild_id).into_iter().flat_map(|g| g.keys()).filter_map(|id| Some((id.clone(), *positions.get(id)?))).collect();
            for member in &members {
                store.roles.entry(guild_id.to_owned()).or_default().insert(member.user.id.clone(), member.roles.clone());
                store.by_guild.entry(guild_id.to_owned()).or_default().insert(member.user.id.clone(), member.user.clone());
            }
            store.lists.insert(thread_id.to_owned(), grouped(members, &hoisted));
        });
    }

    // What the channels it covers hold now: a thread archived or closed to us while we were away is gone.
    pub(super) fn thread_sync(&mut self, sync: ThreadSync, cx: &mut Context<Self>) {
        let ThreadSync { guild_id, channel_ids, threads, ours } = sync;
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
            guild.threads.retain(|t| !stale(t, channel_ids.as_deref(), &threads));
        }
        for thread in threads {
            self.channel_upsert(&guild_id, thread, cx);
        }
        for membership in &ours {
            self.thread_member(membership);
        }
    }

    // The member list beside what's open: a thread's own people, or the channel's.
    pub(crate) fn follow_members(&self, channel: &Channel) {
        let (Some(client), Some(guild_id)) = (&self.client, &self.guild_id) else { return };
        match (&channel.thread, channel.parent_id.as_deref()) {
            (Some(_), Some(parent)) if channel.raw_type == ANNOUNCEMENT_THREAD => client.request_member_list(guild_id, parent),
            (Some(meta), _) if !meta.archived => client.request_thread_members(guild_id, &channel.id),
            (Some(_), _) => {}
            (None, _) => client.request_member_list(guild_id, &channel.id),
        }
    }

    // Every copy we hold of the thread's state.
    fn each_thread(&mut self, id: &str, change: impl Fn(&mut discord::ThreadMeta)) {
        self.update_thread(id, |thread| {
            if let Some(meta) = thread.thread.as_mut() {
                change(meta);
            }
        });
    }
}

// Whether a sync of `channels` (None: every channel) drops this thread: active as we knew it, absent from the sync.
fn stale(thread: &Channel, channels: Option<&[String]>, synced: &[Channel]) -> bool {
    let covered = channels.is_none_or(|ids| thread.parent_id.as_ref().is_some_and(|p| ids.contains(p)));
    let active = thread.thread.as_ref().is_some_and(|m| !m.archived);
    covered && active && !synced.iter().any(|t| t.id == thread.id)
}

fn people(list: &[ListItem]) -> Vec<Member> {
    list.iter().filter_map(|item| if let ListItem::Member(m) = item { Some(m.clone()) } else { None }).collect()
}

// A thread's people as its list shows them: under the highest role set apart, then Online, then Offline, by name.
fn grouped(members: Vec<Member>, hoisted: &[(String, i64)]) -> Vec<ListItem> {
    let mut groups: Vec<(String, i64)> = hoisted.to_vec();
    groups.sort_by_key(|(_, position)| std::cmp::Reverse(*position));
    let group_of = |m: &Member| match m.presence.status {
        discord::Status::Offline => "offline".to_owned(),
        _ => groups.iter().find(|(id, _)| m.roles.contains(id)).map_or_else(|| "online".to_owned(), |(id, _)| id.clone()),
    };
    let mut held: HashMap<String, Vec<Member>> = HashMap::new();
    for member in members {
        held.entry(group_of(&member)).or_default().push(member);
    }
    let order = groups.iter().map(|(id, _)| id.clone()).chain(["online".to_owned(), "offline".to_owned()]);
    let mut out = Vec::new();
    for id in order {
        let Some(mut members) = held.remove(&id) else { continue };
        members.sort_by_cached_key(|m| m.user.name.to_lowercase());
        out.push(ListItem::Group { id, count: members.len() as u32 });
        out.extend(members.into_iter().map(ListItem::Member));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Presence, Status, parse_thread};

    fn thread(id: &str, parent: &str, archived: bool) -> Channel {
        parse_thread(&serde_json::json!({ "id": id, "type": 11, "parent_id": parent, "thread_metadata": { "archived": archived } }), "g").expect("a thread")
    }

    #[test]
    fn a_sync_drops_the_active_threads_it_leaves_out() {
        let synced = [thread("kept", "c", false)];
        let covers = Some(vec!["c".to_owned()]);
        assert!(stale(&thread("gone", "c", false), covers.as_deref(), &synced));
        assert!(!stale(&thread("kept", "c", false), covers.as_deref(), &synced));
        assert!(!stale(&thread("elsewhere", "d", false), covers.as_deref(), &synced), "a channel it doesn't cover");
        assert!(!stale(&thread("older", "c", true), covers.as_deref(), &synced), "archived already, so no sync lists it");
        assert!(stale(&thread("elsewhere", "d", false), None, &synced), "no list of channels covers them all");
    }

    #[test]
    fn a_thread_s_people_sit_under_their_role_then_online_then_offline() {
        let member = |name: &str, roles: &[&str], status: Status| Member {
            user: discord::User { id: name.into(), name: name.into(), ..Default::default() },
            roles: roles.iter().map(|r| r.to_string()).collect(),
            presence: Presence { status, ..Default::default() },
            boosting_since: None,
        };
        let members = vec![member("Wren", &[], Status::Online), member("ash", &["mod", "chef"], Status::Idle), member("Bo", &["mod"], Status::Offline), member("abe", &[], Status::Online)];
        let list = grouped(members, &[("chef".into(), 2), ("mod".into(), 5)]);
        let shape: Vec<String> = list.iter().map(|i| match i { ListItem::Group { id, count } => format!("{id}:{count}"), ListItem::Member(m) => m.user.name.clone() }).collect();
        assert_eq!(shape, ["mod:1", "ash", "online:2", "abe", "Wren", "offline:1", "Bo"]);
    }
}
