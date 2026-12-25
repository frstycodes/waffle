//! The member list beside the open channel. Discord keeps one per set of people who can see a channel, names each by
//! an id, and sends updates for every one we follow; only the open channel's is shown.
use std::collections::HashMap;

use crate::{
    discord::{ListItem, ListOp, VIEW_CHANNEL},
    members::Members,
    *,
};

use super::list_ops::apply_list_op;

type List = (Vec<ListItem>, HashMap<String, u32>);

/// By server: which list `Members.lists` holds, which one the open channel should have, and the rest.
#[derive(Default)]
pub struct Lists {
    // lint-allow(unbounded-growth): one per server opened this session
    shown: HashMap<String, String>,
    // lint-allow(unbounded-growth): one per server opened this session
    wanted: HashMap<String, String>,
    // lint-allow(unbounded-growth): one per differing set of channel permissions opened this session
    parked: HashMap<(String, String), List>,
    // The list Discord sent for a channel whose id came out differently here.
    // lint-allow(unbounded-growth): only ids worked out wrongly, normally none
    aliases: HashMap<(String, String), String>,
}

impl Members {
    fn turn_to(&mut self, guild_id: &str, id: &str) {
        if self.by_view.shown.get(guild_id).is_some_and(|shown| shown == id) {
            return;
        }
        let gid = guild_id.to_owned();
        let old = (self.lists.remove(guild_id).unwrap_or_default(), self.groups.remove(guild_id).unwrap_or_default());
        if let Some(shown) = self.by_view.shown.insert(gid.clone(), id.to_owned()) {
            self.by_view.parked.insert((gid.clone(), shown), old);
        }
        if let Some((items, groups)) = self.by_view.parked.remove(&(gid.clone(), id.to_owned())) {
            self.lists.insert(gid.clone(), items);
            self.groups.insert(gid, groups);
        }
    }

    /// The open channel's list is `id`.
    pub(super) fn show_list(&mut self, guild_id: &str, id: String) {
        let actual = self.by_view.aliases.get(&(guild_id.to_owned(), id.clone())).cloned().unwrap_or_else(|| id.clone());
        self.by_view.wanted.insert(guild_id.to_owned(), id);
        self.turn_to(guild_id, &actual);
    }

    // Whether an update to `id` is for the list on show, turning to it if it is the one we wait for.
    fn is_shown(&mut self, guild_id: &str, id: &str, syncs: bool) -> bool {
        if id.is_empty() || self.by_view.shown.get(guild_id).is_some_and(|shown| shown == id) {
            return true;
        }
        let wanted = self.by_view.wanted.get(guild_id).cloned();
        let waiting = syncs && self.lists.get(guild_id).is_none_or(Vec::is_empty);
        match wanted {
            Some(wanted) if wanted == id => drop(self.by_view.aliases.remove(&(guild_id.to_owned(), wanted))),
            Some(wanted) if waiting => drop(self.by_view.aliases.insert((guild_id.to_owned(), wanted), id.to_owned())),
            Some(_) => return false,
            None => {}
        }
        self.turn_to(guild_id, id);
        true
    }

    pub(super) fn apply_list(&mut self, guild_id: &str, id: &str, groups: Vec<(String, u32)>, ops: Vec<ListOp>) {
        let syncs = ops.iter().any(|op| matches!(op, ListOp::Sync { .. }));
        let shown = self.is_shown(guild_id, id, syncs);
        let (list, counts) = if shown {
            (self.lists.entry(guild_id.to_owned()).or_default(), self.groups.entry(guild_id.to_owned()).or_default())
        } else {
            let parked = self.by_view.parked.entry((guild_id.to_owned(), id.to_owned())).or_default();
            (&mut parked.0, &mut parked.1)
        };
        if !groups.is_empty() {
            *counts = groups.into_iter().collect();
        }
        for op in ops {
            apply_list_op(list, op);
        }
    }
}

impl Waffle {
    pub(crate) fn show_member_list(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        // Demo lists carry no id.
        if self.client.is_none() {
            return;
        }
        let Some(guild) = self.guild() else { return };
        let id = list_id(guild, channel);
        let guild_id = guild.id.clone();
        Members::write(&self.members, cx, |m| m.show_list(&guild_id, id));
    }
}

/// "everyone" for a channel everyone sees, else a hash of who may and may not see it.
fn list_id(guild: &Guild, channel: &Channel) -> String {
    let overwrites = &guild.overwrite_source(channel).overwrites;
    let everyone = guild.roles.iter().find(|r| r.id == guild.id).is_none_or(|r| r.permissions & VIEW_CHANNEL != 0);
    if everyone && overwrites.iter().all(|o| o.deny & VIEW_CHANNEL == 0) {
        return "everyone".into();
    }
    let mut views: Vec<String> = overwrites
        .iter()
        .filter_map(|o| match (o.allow & VIEW_CHANNEL != 0, o.deny & VIEW_CHANNEL != 0) {
            (true, _) => Some(format!("allow:{}", o.id)),
            (_, true) => Some(format!("deny:{}", o.id)),
            _ => None,
        })
        .collect();
    views.sort();
    murmur3(views.join(",").as_bytes()).to_string()
}

// MurmurHash3, x86 32-bit, seed 0.
fn murmur3(data: &[u8]) -> u32 {
    let scramble = |k: u32| k.wrapping_mul(0xcc9e_2d51).rotate_left(15).wrapping_mul(0x1b87_3593);
    let (blocks, tail) = data.as_chunks::<4>();
    let tail = tail.iter().rev().fold(0u32, |k, b| (k << 8) | u32::from(*b));
    let mut h = blocks.iter().fold(0u32, |h, b| (h ^ scramble(u32::from_le_bytes(*b))).rotate_left(13).wrapping_mul(5).wrapping_add(0xe654_6b64));
    h ^= scramble(tail);
    h ^= data.len() as u32;
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Overwrite, Role, parse_channel};

    fn group(id: &str) -> ListItem {
        ListItem::Group { id: id.into(), count: 1 }
    }

    fn sync(ids: &[&str]) -> Vec<ListOp> {
        vec![ListOp::Sync { start: 0, items: ids.iter().map(|id| group(id)).collect() }]
    }

    fn shown(m: &Members) -> Vec<String> {
        m.lists.get("g").into_iter().flatten().filter_map(|i| if let ListItem::Group { id, .. } = i { Some(id.clone()) } else { None }).collect()
    }

    #[test]
    fn two_lists_of_one_server_stay_apart() {
        let mut m = Members::default();
        m.show_list("g", "everyone".into());
        m.apply_list("g", "everyone", vec![("a".into(), 5)], sync(&["a", "b"]));
        m.apply_list("g", "77", vec![("x".into(), 1)], sync(&["x"]));
        m.apply_list("g", "77", Vec::new(), vec![ListOp::Insert { index: 1, item: group("y") }]);
        assert_eq!(shown(&m), ["a", "b"]);
        m.show_list("g", "77".into());
        assert_eq!((shown(&m), m.groups["g"].get("x")), (vec!["x".to_owned(), "y".into()], Some(&1)), "it followed its own updates meanwhile");
        m.show_list("g", "everyone".into());
        assert_eq!((shown(&m), m.groups["g"].get("a")), (vec!["a".to_owned(), "b".into()], Some(&5)));
    }

    #[test]
    fn a_list_under_an_unexpected_id_still_shows() {
        let mut m = Members::default();
        m.show_list("g", "1".into());
        m.apply_list("g", "2", Vec::new(), sync(&["a"]));
        assert_eq!(shown(&m), ["a"]);
        m.show_list("g", "everyone".into());
        m.apply_list("g", "everyone", Vec::new(), sync(&["b"]));
        m.show_list("g", "1".into());
        assert_eq!(shown(&m), ["a"], "and is found again when the channel reopens");
    }

    #[test]
    fn murmur3_matches_its_published_vectors() {
        assert_eq!(murmur3(b""), 0);
        assert_eq!(murmur3(b"test"), 0xba6b_d213);
        assert_eq!(murmur3(b"Hello, world!"), 0xc036_3e43);
    }

    #[test]
    fn a_public_channel_is_everyones() {
        let everyone = Role { id: "g".into(), permissions: VIEW_CHANNEL, ..Default::default() };
        let guild = Guild { id: "g".into(), roles: vec![everyone], ..Default::default() };
        let mut channel = parse_channel(&serde_json::json!({ "id": "1", "type": 0 }), "g").expect("a channel");
        assert_eq!(list_id(&guild, &channel), "everyone");
        channel.overwrites = vec![Overwrite { id: "g".into(), allow: 0, deny: VIEW_CHANNEL, member: false }, Overwrite { id: "9".into(), allow: VIEW_CHANNEL, deny: 0, member: false }];
        assert_eq!(list_id(&guild, &channel), murmur3(b"allow:9,deny:g").to_string());
    }
}
