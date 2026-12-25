// Your favourites as Discord syncs them (settings-proto field 15): the channels, your nicknames and categories, and
// how a drag, a category or a prune changes them.
use std::collections::{BTreeMap, HashSet};

use super::wire;

const FREE_LIMIT: usize = 3;
const NITRO_LIMIT: usize = 200;
// Every entry, categories included.
const MAX_ENTRIES: usize = 200;
const NITRO: u8 = 2;
// FavoriteChannel.type
const CHANNEL: u64 = 1;
const CATEGORY: u64 = 2;
const THREAD_TYPES: [u64; 3] = [10, 11, 12];
const VOICE_TYPES: [u64; 2] = [2, 13];
// Discord sorts voice after text inside a group by adding this to the position.
const VOICE_AFTER: u64 = 10_000;
// settings-proto `Favorites`. Fields Waffle doesn't use (thread settings) ride along in `unknown`, so a save
// sends them back unchanged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Favorites {
    pub channels: BTreeMap<u64, FavoriteChannel>,
    pub muted: bool,
    // Unset: shown once anything is favourited; never shown with nothing favourited.
    pub guild_visible: Option<bool>,
    unknown: Vec<u8>,
    // Read from Discord, not the empty start: only then may it be saved over what Discord has.
    loaded: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FavoriteChannel {
    // A channel's local nickname ("" for none), or a category's name.
    pub nickname: String,
    pub kind: u64,
    pub position: u32,
    // 0 is the root; otherwise a CATEGORY entry.
    pub parent_id: u64,
    // The channel's Discord type, cached for sorting and for pruning threads.
    pub channel_type: Option<u64>,
    pub collapsed: bool,
    unknown: Vec<u8>,
}

// Where a dragged favourite goes: beside another entry of its own kind, or first in a group (0, the root,
// or a category).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    Beside { target: u64, after: bool },
    First { parent: u64 },
}

// Whether a favourite's channel can still be opened, as the save-time prune asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    Viewable,
    Hidden,
    Gone,
}

impl FavoriteChannel {
    pub fn is_category(&self) -> bool {
        self.kind == CATEGORY
    }

    fn is_thread(&self) -> bool {
        self.channel_type.is_some_and(|t| THREAD_TYPES.contains(&t))
    }

    fn sort_key(&self) -> u64 {
        let voice = self.channel_type.is_some_and(|t| VOICE_TYPES.contains(&t));
        u64::from(self.position) + if voice { VOICE_AFTER } else { 0 }
    }

    fn decode(buf: &[u8]) -> Option<Self> {
        let mut entry = Self::default();
        for field in wire::fields(buf)? {
            match (field.number, field.value) {
                (1, wire::Value::Bytes(b)) => entry.nickname = String::from_utf8(b.to_vec()).ok()?,
                (2, wire::Value::Varint(v)) => entry.kind = v,
                (3, wire::Value::Varint(v)) => entry.position = v as u32,
                (4, wire::Value::Fixed64(v)) => entry.parent_id = v,
                (5, wire::Value::Bytes(b)) => entry.channel_type = Some(wire::wrapped(b)?),
                (6, wire::Value::Varint(v)) => entry.collapsed = v != 0,
                _ => entry.unknown.extend_from_slice(field.raw),
            }
        }
        Some(entry)
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if !self.nickname.is_empty() {
            wire::put_bytes(&mut out, 1, self.nickname.as_bytes());
        }
        if self.kind != 0 {
            wire::put_uint(&mut out, 2, self.kind);
        }
        if self.position != 0 {
            wire::put_uint(&mut out, 3, u64::from(self.position));
        }
        if self.parent_id != 0 {
            wire::put_fixed64(&mut out, 4, self.parent_id);
        }
        if let Some(kind) = self.channel_type {
            wire::put_bytes(&mut out, 5, &wire::wrap(kind));
        }
        if self.collapsed {
            wire::put_uint(&mut out, 6, 1);
        }
        out.extend_from_slice(&self.unknown);
        out
    }
}

impl Favorites {
    // What an account with no favourites has saved.
    pub fn none() -> Self {
        Self { loaded: true, ..Self::default() }
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    // Favorites from a whole PreloadedUserSettings: None when malformed, Some(None) when field 15 is absent.
    pub fn from_settings(settings: &[u8]) -> Option<Option<Self>> {
        let mut found = None;
        for field in wire::fields(settings)? {
            if let (15, wire::Value::Bytes(b)) = (field.number, field.value) {
                found = Some(Self::decode(b)?);
            }
        }
        Some(found)
    }

    // A PreloadedUserSettings holding only field 15: Discord merges top-level fields it is sent.
    pub fn to_settings(&self) -> Vec<u8> {
        let mut out = Vec::new();
        wire::put_bytes(&mut out, 15, &self.encode());
        out
    }

    fn decode(buf: &[u8]) -> Option<Self> {
        let mut favorites = Self::none();
        for field in wire::fields(buf)? {
            match (field.number, field.value) {
                (1, wire::Value::Bytes(b)) => {
                    let (id, entry) = decode_map_entry(b)?;
                    favorites.channels.insert(id, entry);
                }
                (2, wire::Value::Varint(v)) => favorites.muted = v != 0,
                (3, wire::Value::Bytes(b)) => favorites.guild_visible = Some(wire::wrapped(b)? != 0),
                _ => favorites.unknown.extend_from_slice(field.raw),
            }
        }
        Some(favorites)
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (id, entry) in &self.channels {
            let mut pair = Vec::new();
            wire::put_fixed64(&mut pair, 1, *id);
            wire::put_bytes(&mut pair, 2, &entry.encode());
            wire::put_bytes(&mut out, 1, &pair);
        }
        if self.muted {
            wire::put_uint(&mut out, 2, 1);
        }
        if let Some(visible) = self.guild_visible {
            wire::put_bytes(&mut out, 3, &wire::wrap(u64::from(visible)));
        }
        out.extend_from_slice(&self.unknown);
        out
    }

    pub fn shown(&self) -> bool {
        self.channels.values().any(|e| !e.is_category()) && self.guild_visible.unwrap_or(true)
    }

    // Uncategorised channels first, then each category by position; inside each, position order with voice last.
    pub fn sections(&self) -> Vec<(Option<u64>, Vec<u64>)> {
        let mut out = vec![(None, self.members(0))];
        out.extend(self.ordered_categories().into_iter().map(|c| (Some(c), self.members(c))));
        out
    }

    pub fn ordered_categories(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.channels.iter().filter(|(_, e)| e.is_category()).map(|(id, _)| *id).collect();
        ids.sort_by_key(|id| (self.channels[id].position, *id));
        ids
    }

    // The channels shown under `parent` (0, the root, also takes those whose parent isn't a category), in order.
    fn members(&self, parent: u64) -> Vec<u64> {
        let mut ids: Vec<u64> = self.channels.iter().filter(|(_, e)| !e.is_category() && self.group_of(e) == parent).map(|(id, _)| *id).collect();
        ids.sort_by_key(|id| (self.channels[id].sort_key(), *id));
        ids
    }

    pub fn group_of(&self, entry: &FavoriteChannel) -> u64 {
        match self.channels.get(&entry.parent_id) {
            Some(parent) if parent.is_category() => entry.parent_id,
            _ => 0,
        }
    }

    // A drag let go of: `moved` goes into `slot`, and every group it left or joined is renumbered from 0 in
    // its new order. Categories only reorder among themselves (none goes inside another); a channel lands in
    // the group of the channel it's dropped beside. False when refused or nothing changed.
    pub fn arrange(&mut self, moved: u64, slot: Slot) -> bool {
        let Some(entry) = self.channels.get(&moved) else { return false };
        let is_category = entry.is_category();
        let from = self.group_of(entry);
        let (to, anchor) = match slot {
            Slot::First { parent } => (parent, None),
            Slot::Beside { target, after } => match self.channels.get(&target) {
                Some(t) if target != moved && t.is_category() == is_category => (self.group_of(t), Some((target, after))),
                _ => return false,
            },
        };
        let valid_parent = to == 0 || (!is_category && self.channels.get(&to).is_some_and(FavoriteChannel::is_category));
        if !valid_parent {
            return false;
        }
        let before = self.channels.clone();
        let mut order = if is_category { self.ordered_categories() } else { self.members(to) };
        order.retain(|&id| id != moved);
        let at = anchor.and_then(|(target, after)| Some(order.iter().position(|&id| id == target)? + usize::from(after))).unwrap_or(0);
        order.insert(at, moved);
        if !is_category {
            self.channels.get_mut(&moved).expect("checked above").parent_id = to;
        }
        self.renumber(&order);
        if !is_category && from != to {
            let left = self.members(from);
            self.renumber(&left);
        }
        self.channels != before
    }

    fn renumber(&mut self, order: &[u64]) {
        for (position, id) in order.iter().enumerate() {
            if let Some(entry) = self.channels.get_mut(id) {
                entry.position = position as u32;
            }
        }
    }

    pub fn categories(&self) -> Vec<(u64, String)> {
        self.sections().into_iter().filter_map(|(c, _)| c).map(|c| (c, self.channels[&c].nickname.clone())).collect()
    }

    // What stops one more channel: the alert's text, when a limit is reached.
    pub fn over_limit(&self, premium_type: u8) -> Option<String> {
        let limit = if premium_type == NITRO { NITRO_LIMIT } else { FREE_LIMIT };
        let channels = self.channels.values().filter(|e| !e.is_category()).count();
        let limit = match channels >= limit {
            true => limit,
            false => (self.channels.len() >= MAX_ENTRIES).then_some(MAX_ENTRIES)?,
        };
        Some(format!("You cannot have more than {limit} favorite channels."))
    }

    fn next_position(&self) -> u32 {
        self.channels.values().map(|e| e.position + 1).max().unwrap_or(0)
    }

    // Adding shows Favorites again if it was hidden.
    pub fn add_channel(&mut self, id: u64, channel_type: u64, parent_id: u64) {
        let hidden = !self.shown();
        let position = self.next_position();
        self.channels.insert(id, FavoriteChannel { kind: CHANNEL, position, parent_id, channel_type: Some(channel_type), ..Default::default() });
        if hidden {
            self.guild_visible = Some(true);
        }
    }

    // Category names are unique ignoring case: an existing one is reused.
    pub fn add_category(&mut self, name: &str, id: u64) -> u64 {
        if let Some((&existing, _)) = self.channels.iter().find(|(_, e)| e.is_category() && e.nickname.eq_ignore_ascii_case(name)) {
            return existing;
        }
        let position = self.next_position();
        self.channels.insert(id, FavoriteChannel { nickname: name.to_owned(), kind: CATEGORY, position, ..Default::default() });
        id
    }

    // A removed category's channels move to the root.
    pub fn remove(&mut self, id: u64) {
        self.channels.remove(&id);
        for entry in self.channels.values_mut().filter(|e| e.parent_id == id) {
            entry.parent_id = 0;
        }
    }

    // Discord's save-time prune: channels that are gone (threads excepted) or no longer viewable, and parents
    // that aren't categories.
    pub fn prune(&mut self, reach: impl Fn(u64) -> Reach) {
        self.channels.retain(|&id, e| {
            e.is_category()
                || match reach(id) {
                    Reach::Viewable => true,
                    Reach::Hidden => false,
                    Reach::Gone => e.is_thread(),
                }
        });
        let categories: HashSet<u64> = self.channels.iter().filter(|(_, e)| e.is_category()).map(|(id, _)| *id).collect();
        for entry in self.channels.values_mut().filter(|e| e.parent_id != 0 && !categories.contains(&e.parent_id)) {
            entry.parent_id = 0;
        }
    }
}

fn decode_map_entry(buf: &[u8]) -> Option<(u64, FavoriteChannel)> {
    let (mut id, mut entry) = (None, FavoriteChannel::default());
    for field in wire::fields(buf)? {
        match (field.number, field.value) {
            (1, wire::Value::Fixed64(v)) => id = Some(v),
            (2, wire::Value::Bytes(b)) => entry = FavoriteChannel::decode(b)?,
            _ => {}
        }
    }
    Some((id?, entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Favorites { 5: {"gen", channel, position 2, parent 9, channel_type 0, unknown field 7}, 9: {"Work",
    // category, collapsed}, muted, guild_visible true, unknown field 4 }, laid out as the encoder writes it.
    fn favorites_bytes() -> Vec<u8> {
        let channel = [&[0x0a, 3, b'g', b'e', b'n', 0x10, 1, 0x18, 2, 0x21, 9, 0, 0, 0, 0, 0, 0, 0, 0x2a, 0][..], &[0x38, 5]].concat();
        let category = [0x0a, 4, b'W', b'o', b'r', b'k', 0x10, 2, 0x30, 1];
        let entry = |id: u8, value: &[u8]| [&[0x09, id, 0, 0, 0, 0, 0, 0, 0, 0x12, value.len() as u8][..], value].concat();
        let (a, b) = (entry(5, &channel), entry(9, &category));
        [&[0x0a, a.len() as u8][..], &a, &[0x0a, b.len() as u8], &b, &[0x10, 1, 0x1a, 2, 0x08, 1, 0x20, 1]].concat()
    }

    #[test]
    fn favorites_round_trip_byte_for_byte() {
        let bytes = favorites_bytes();
        let favorites = Favorites::decode(&bytes).expect("decodes");
        let channel = &favorites.channels[&5];
        assert_eq!((channel.nickname.as_str(), channel.kind, channel.position, channel.parent_id, channel.channel_type), ("gen", CHANNEL, 2, 9, Some(0)));
        assert!(favorites.channels[&9].is_category() && favorites.channels[&9].collapsed);
        assert!(favorites.muted);
        assert_eq!(favorites.guild_visible, Some(true));
        assert_eq!(favorites.encode(), bytes);
    }

    #[test]
    fn settings_skip_other_fields_and_find_field_15() {
        let favorites = favorites_bytes();
        let settings = [&[0x0a, 2, 0x08, 1, 0x7a, favorites.len() as u8][..], &favorites, &[0x18, 0x96, 0x01]].concat();
        let found = Favorites::from_settings(&settings).expect("well formed").expect("has favorites");
        assert_eq!(found.channels.len(), 2);
        assert_eq!(Favorites::from_settings(&found.to_settings()), Some(Some(found)));
        assert_eq!(Favorites::from_settings(&[0x0a, 2, 0x08, 1]), Some(None));
        assert_eq!(Favorites::from_settings(&[0x7a, 9, 1]), None);
    }

    fn over(limit: usize) -> String {
        format!("You cannot have more than {limit} favorite channels.")
    }

    #[test]
    fn only_a_list_read_from_discord_may_be_saved() {
        assert!(!Favorites::default().loaded());
        assert!(Favorites::none().loaded());
        assert!(Favorites::decode(&favorites_bytes()).expect("decodes").loaded());
    }

    #[test]
    fn limits_count_channels_per_tier_and_every_entry_overall() {
        let mut favorites = Favorites::default();
        for id in 1..=3 {
            favorites.add_channel(id, 0, 0);
        }
        assert_eq!(favorites.over_limit(0), Some(over(FREE_LIMIT)));
        assert_eq!(favorites.over_limit(NITRO), None);
        favorites.remove(3);
        for id in 100..110 {
            favorites.add_category(&format!("c{id}"), id);
        }
        assert_eq!(favorites.over_limit(0), None, "categories don't count against the tier");
        for id in 1000..1188 {
            favorites.add_channel(id, 0, 0);
        }
        assert_eq!(favorites.channels.len(), MAX_ENTRIES);
        assert_eq!(favorites.over_limit(NITRO), Some(over(MAX_ENTRIES)));
    }

    #[test]
    fn sections_put_loose_first_and_voice_after_text() {
        let mut favorites = Favorites::default();
        favorites.add_channel(1, 2, 0);
        favorites.add_channel(2, 0, 0);
        let work = favorites.add_category("Work", 50);
        assert_eq!(favorites.add_category("work", 51), work);
        favorites.add_channel(3, 0, work);
        favorites.add_channel(4, 0, 77);
        assert_eq!(favorites.sections(), vec![(None, vec![2, 4, 1]), (Some(work), vec![3])]);
    }

    #[test]
    fn prune_drops_gone_and_hidden_but_keeps_gone_threads() {
        let mut favorites = Favorites::default();
        favorites.add_channel(1, 0, 0);
        favorites.add_channel(2, 0, 0);
        favorites.add_channel(3, 11, 0);
        favorites.add_channel(4, 0, 9);
        favorites.prune(|id| match id {
            1 => Reach::Gone,
            2 => Reach::Hidden,
            _ => Reach::Viewable,
        });
        assert_eq!(favorites.channels.keys().copied().collect::<Vec<_>>(), [3, 4]);
        assert_eq!(favorites.channels[&4].parent_id, 0);
        favorites.prune(|_| Reach::Gone);
        assert_eq!(favorites.channels.keys().copied().collect::<Vec<_>>(), [3]);
    }

    // Root 1, 2, 3; Work (50) holding 4, 5; Play (60) empty.
    fn arranged() -> Favorites {
        let mut favorites = Favorites::default();
        for id in 1..=3 {
            favorites.add_channel(id, 0, 0);
        }
        let work = favorites.add_category("Work", 50);
        favorites.add_category("Play", 60);
        favorites.add_channel(4, 0, work);
        favorites.add_channel(5, 0, work);
        favorites
    }

    fn positions(favorites: &Favorites, ids: &[u64]) -> Vec<u32> {
        ids.iter().map(|id| favorites.channels[id].position).collect()
    }

    #[test]
    fn arrange_moves_within_a_group_and_renumbers_it() {
        let mut favorites = arranged();
        assert!(favorites.arrange(3, Slot::Beside { target: 1, after: false }));
        assert_eq!(favorites.sections()[0], (None, vec![3, 1, 2]));
        assert_eq!(positions(&favorites, &[3, 1, 2]), [0, 1, 2]);
        assert!(favorites.arrange(3, Slot::Beside { target: 2, after: true }));
        assert_eq!(favorites.sections()[0], (None, vec![1, 2, 3]));
        assert!(!favorites.arrange(3, Slot::Beside { target: 2, after: true }), "already there");
        assert!(!favorites.arrange(3, Slot::Beside { target: 3, after: false }), "onto itself");
    }

    #[test]
    fn arrange_moves_across_groups_and_renumbers_both() {
        let mut favorites = arranged();
        assert!(favorites.arrange(1, Slot::Beside { target: 4, after: true }));
        assert_eq!(favorites.sections(), vec![(None, vec![2, 3]), (Some(50), vec![4, 1, 5]), (Some(60), vec![])]);
        assert_eq!(favorites.channels[&1].parent_id, 50);
        assert_eq!(positions(&favorites, &[2, 3]), [0, 1]);
        assert_eq!(positions(&favorites, &[4, 1, 5]), [0, 1, 2]);
        assert!(favorites.arrange(5, Slot::First { parent: 60 }));
        assert_eq!(favorites.sections()[2], (Some(60), vec![5]));
        assert_eq!(positions(&favorites, &[4, 1]), [0, 1]);
        assert!(favorites.arrange(4, Slot::First { parent: 0 }));
        assert_eq!(favorites.sections()[0], (None, vec![4, 2, 3]));
        assert_eq!(favorites.channels[&4].parent_id, 0);
    }

    #[test]
    fn arrange_reorders_categories_but_never_nests_them() {
        let mut favorites = arranged();
        assert!(favorites.arrange(60, Slot::Beside { target: 50, after: false }));
        assert_eq!(favorites.categories().iter().map(|(id, _)| *id).collect::<Vec<_>>(), [60, 50]);
        assert_eq!(positions(&favorites, &[60, 50]), [0, 1]);
        let before = favorites.clone();
        assert!(!favorites.arrange(60, Slot::First { parent: 50 }), "a category into a category");
        assert!(!favorites.arrange(60, Slot::Beside { target: 4, after: false }), "a category among channels");
        assert!(!favorites.arrange(1, Slot::Beside { target: 50, after: false }), "a channel among categories");
        assert!(!favorites.arrange(1, Slot::First { parent: 2 }), "a channel into a channel");
        assert_eq!(favorites, before);
    }

    #[test]
    fn adding_shows_hidden_favorites_and_removing_a_category_frees_its_channels() {
        let mut favorites = Favorites { guild_visible: Some(false), ..Default::default() };
        let work = favorites.add_category("Work", 50);
        favorites.add_channel(1, 0, work);
        assert_eq!(favorites.guild_visible, Some(true));
        favorites.remove(work);
        assert_eq!(favorites.channels[&1].parent_id, 0);
    }
}
