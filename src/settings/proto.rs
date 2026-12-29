// The settings that live only in Discord's protobuf user settings (PreloadedUserSettings,
// `/users/@me/settings-proto/1`). Field numbers are from the client's descriptors (2026-11-22).
//
// Writing: Discord's client copies the whole section it changes (Privacy, Notifications…), edits the copy and
// sends all of it, and replaces whole sections when it merges an update. So a write here never sends a lone
// field: `Edit::on` puts the change inside the section as last received, carrying every field Waffle doesn't
// know, byte for byte. Not verified against a live account: that the server replaces by section too; sending the
// whole section is right either way.
use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::STANDARD};

use crate::discord::AccountSettings;

pub mod picks;
pub mod status;

const GUILDS: u64 = 3;
const VOICE_AND_VIDEO: u64 = 5;
const DISABLE_STREAM_PREVIEWS: u64 = 10;
const TEXT_AND_IMAGES: u64 = 6;
const NOTIFICATIONS: u64 = 7;
const PRIVACY: u64 = 8;
const APPEARANCE: u64 = 13;
const CLIPS: u64 = 19;

// A google.protobuf.BoolValue: value (1), and an empty one is false.
const BOOL_VALUE: u64 = 1;

// VoiceAndVideoSettings.
const STREAM_NOTIFICATIONS: u64 = 7;
// TextAndImagesSettings. dm_spam_filter_v2 is an enum: DEFAULT_UNSET 0, DISABLED 1, NON_FRIENDS 2,
// FRIENDS_AND_NON_FRIENDS 3.
const DM_SPAM_FILTER_V2: u64 = 27;
const IS_CROSS_DM_SEARCH_ENABLED: u64 = 36;
// The sensitive media filters, each a message of choices: servers 1, friends' DMs 2, others' DMs 3.
const SENSITIVE_SEXUAL: u64 = 29;
const SENSITIVE_GRAPHIC: u64 = 32;
const SENSITIVE_SELF_HARM: u64 = 35;
pub const SPAM_FILTER_NON_FRIENDS: u8 = 2;
// NotificationSettings: BoolValues, but reaction_notifications, an enum: every reaction 0, DMs only 1, none 2.
const NOTIFY_FRIENDS_ON_GO_LIVE: u64 = 2;
const QUIET_MODE: u64 = 5;
const REACTION_NOTIFICATIONS: u64 = 7;
const FRIEND_ONLINE: u64 = 12;
const FRIEND_ANNIVERSARY: u64 = 14;
const PROFILE_UPDATES: u64 = 16;
// PrivacySettings.
const DEFAULT_MESSAGE_REQUEST_RESTRICTED: u64 = 17;
const HIDE_LEGACY_USERNAME: u64 = 22;
// default_guilds_activity_restricted_v2, an enum: UNSET 0, OFF 1 (share everywhere), ON_FOR_LARGE_GUILDS 2 (only
// servers of 200 or fewer), ON 3 (no servers).
const DEFAULT_GUILDS_ACTIVITY_RESTRICTED_V2: u64 = 29;
// AppearanceSettings.timestamp_hour_cycle, an enum: AUTO 0, H12 1, H23 2.
const TIMESTAMP_HOUR_CYCLE: u64 = 9;

// AllGuildSettings: a map (field 1) from fixed64 server id, "0" for the global entry, to GuildSettings, whose
// join_sound (6) is a CustomCallSound: sound_id (1) and guild_id (2), both fixed64.
const GUILD_ENTRIES: u64 = 1;
const ENTRY_KEY: u64 = 1;
const ENTRY_VALUE: u64 = 2;
const JOIN_SOUND: u64 = 6;
// Plain bools of a GuildSettings.
pub const DISABLE_RAID_ALERT_PUSH: u64 = 8;
pub const DISABLE_RAID_ALERT_NAG: u64 = 9;
const SOUND_ID: u64 = 1;
const SOUND_GUILD_ID: u64 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed64(u64),
    Fixed32(u32),
}

// The account's switches that only the proto has, each a BoolValue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    FriendOnline,
    StreamStarts,
    FriendAnniversary,
    ProfileUpdates,
}

impl Flag {
    fn at(self) -> (u64, u64) {
        match self {
            Flag::FriendOnline => (NOTIFICATIONS, FRIEND_ONLINE),
            Flag::StreamStarts => (VOICE_AND_VIDEO, STREAM_NOTIFICATIONS),
            Flag::FriendAnniversary => (NOTIFICATIONS, FRIEND_ANNIVERSARY),
            Flag::ProfileUpdates => (NOTIFICATIONS, PROFILE_UPDATES),
        }
    }

    pub fn of(self, account: &mut AccountSettings) -> &mut bool {
        match self {
            Flag::FriendOnline => &mut account.friend_online_notifications,
            Flag::StreamStarts => &mut account.stream_notifications,
            Flag::FriendAnniversary => &mut account.friend_anniversary_notifications,
            Flag::ProfileUpdates => &mut account.profile_update_notifications,
        }
    }
}

const FLAGS: [Flag; 4] = [Flag::FriendOnline, Flag::StreamStarts, Flag::FriendAnniversary, Flag::ProfileUpdates];

impl AccountSettings {
    // READY's or a fetched `settings` (base64), or an update carrying only the sections that changed. A field
    // missing from a section that came is at its default; a section that didn't come is untouched.
    pub fn apply_proto(&mut self, encoded: &str, partial: bool) {
        let Ok(bytes) = STANDARD.decode(encoded) else { return };
        if bytes.is_empty() || entries(&bytes).is_none() {
            return;
        }
        self.remember_proto(&bytes, partial);
        let came = |section| !partial || fields(&bytes).any(|(n, _)| n == section);
        let number = |path: [u64; 2]| match find(&bytes, &path) {
            Some(Field::Varint(n)) => n,
            _ => 0,
        };
        let flag = |path: [u64; 2], unset: bool| match find(&bytes, &path) {
            Some(Field::Bytes(value)) => matches!(find(value, &[BOOL_VALUE]), Some(Field::Varint(1..))),
            _ => unset,
        };
        for each in FLAGS {
            let (section, field) = each.at();
            if came(section) {
                *each.of(self) = flag([section, field], true);
            }
        }
        if came(TEXT_AND_IMAGES) {
            self.dm_spam_filter = number([TEXT_AND_IMAGES, DM_SPAM_FILTER_V2]).min(3) as u8;
            self.search_all_dms = flag([TEXT_AND_IMAGES, IS_CROSS_DM_SEARCH_ENABLED], false);
            let choice = |kind, place| match find(&bytes, &[TEXT_AND_IMAGES, kind, place]) {
                Some(Field::Varint(n)) => n.min(3) as u8,
                _ => 0,
            };
            let filter = |kind| crate::sensitive::Filter { guilds: choice(kind, 1), friends: choice(kind, 2), others: choice(kind, 3) };
            self.emoji_folded = picks::read_emoji_folded(&bytes);
            self.sensitive = crate::sensitive::Filters { sexual: filter(SENSITIVE_SEXUAL), graphic: filter(SENSITIVE_GRAPHIC), self_harm: filter(SENSITIVE_SELF_HARM) };
        }
        if came(NOTIFICATIONS) {
            self.notify_friends_on_go_live = flag([NOTIFICATIONS, NOTIFY_FRIENDS_ON_GO_LIVE], false);
            self.quiet_mode = flag([NOTIFICATIONS, QUIET_MODE], false);
            self.reaction_notifications = number([NOTIFICATIONS, REACTION_NOTIFICATIONS]).min(2) as u8;
        }
        if came(VOICE_AND_VIDEO) {
            self.stream_previews = !flag([VOICE_AND_VIDEO, DISABLE_STREAM_PREVIEWS], false);
        }
        if came(PRIVACY) {
            self.message_requests = !flag([PRIVACY, DEFAULT_MESSAGE_REQUEST_RESTRICTED], false);
            self.requests_restricted_guilds = picks::requests_restricted_guilds(&bytes);
            self.joining_restricted_guilds = picks::joining_restricted_guilds(&bytes);
            self.hide_legacy_username = flag([PRIVACY, HIDE_LEGACY_USERNAME], false);
            self.default_guilds_activity_restricted = number([PRIVACY, DEFAULT_GUILDS_ACTIVITY_RESTRICTED_V2]).min(3) as u8;
        }
        self.read_picks(&bytes, came);
        if came(APPEARANCE) {
            self.hour_cycle = number([APPEARANCE, TIMESTAMP_HOUR_CYCLE]).min(2) as u8;
        }
        if came(GUILDS) {
            self.guild_join_sounds = join_sounds(&bytes);
            self.join_sound = self.guild_join_sounds.remove("0");
            self.alert_bars_off = guilds_with(&bytes, DISABLE_RAID_ALERT_NAG);
            self.alert_pushes_off = guilds_with(&bytes, DISABLE_RAID_ALERT_PUSH);
        }
    }

    // The settings as last known, for the next write to build on. Without a full copy first, a part is no use.
    pub fn remember_proto(&mut self, bytes: &[u8], partial: bool) {
        self.proto = match (&self.proto, partial) {
            (_, false) => Some(bytes.to_vec()),
            (Some(known), true) => replace_sections(known, bytes),
            (None, true) => None,
        };
    }
}

// One or more changes to make inside the settings as they stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit(Vec<Change>);

#[derive(Clone, Debug, PartialEq)]
struct Change {
    path: Vec<Step>,
    field: u64,
    // The field encoded, or None to take it out.
    value: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Message(u64),
    // The entry of a map field with this fixed64 key.
    Entry { map: u64, key: u64 },
}

impl Edit {
    fn one(section: u64, field: u64, value: Vec<u8>) -> Self {
        Self(vec![Change { path: vec![Step::Message(section)], field, value: Some(value) }])
    }

    // The sections this changes, whole, as they read after it; None when `settings` can't be read, since a
    // write built on that would lose what it couldn't read.
    pub fn on(&self, settings: &[u8]) -> Option<Vec<u8>> {
        let mut all = settings.to_vec();
        let mut sections = Vec::new();
        for change in &self.0 {
            all = edited(&all, &change.path, change)?;
            sections.extend(change.path.first().map(|step| match *step {
                Step::Message(n) | Step::Entry { map: n, .. } => n,
            }));
        }
        Some(entries(&all)?.into_iter().filter(|(n, ..)| sections.contains(n)).flat_map(|(_, _, raw)| raw).copied().collect())
    }
}

fn edited(bytes: &[u8], path: &[Step], change: &Change) -> Option<Vec<u8>> {
    let all = entries(bytes)?;
    let mut out = Vec::new();
    let Some((&step, rest)) = path.split_first() else {
        out.extend(all.iter().filter(|(n, ..)| *n != change.field).flat_map(|(_, _, raw)| *raw));
        out.extend(change.value.iter().flatten());
        return Some(out);
    };
    let (number, key) = match step {
        Step::Message(n) => (n, None),
        Step::Entry { map, key } => (map, Some(key)),
    };
    // A message split over several fields reads as their bodies joined.
    let mut inner = Vec::new();
    for (n, field, raw) in all {
        let body = match field {
            Field::Bytes(body) if n == number => body,
            _ if n == number => return None,
            _ => {
                out.extend(raw);
                continue;
            }
        };
        let Some(key) = key else {
            inner.extend(body);
            continue;
        };
        let its_key = match find(body, &[ENTRY_KEY]) {
            Some(Field::Fixed64(id)) => id,
            _ => 0,
        };
        if its_key == key {
            if let Some(Field::Bytes(value)) = find(body, &[ENTRY_VALUE]) {
                inner = value.to_vec();
            }
        } else {
            out.extend(raw);
        }
    }
    let inner = edited(&inner, rest, change)?;
    out.extend(match key {
        Some(key) => message(number, &[fixed64_field(ENTRY_KEY, key), message(ENTRY_VALUE, &inner)].concat()),
        None => message(number, &inner),
    });
    Some(out)
}

// `known` with each section `part` carries put in place of its own.
fn replace_sections(known: &[u8], part: &[u8]) -> Option<Vec<u8>> {
    let came: Vec<u64> = entries(part)?.into_iter().map(|(n, ..)| n).collect();
    let kept = entries(known)?.into_iter().filter(|(n, ..)| !came.contains(n)).flat_map(|(_, _, raw)| raw).copied();
    Some(kept.chain(part.iter().copied()).collect())
}

fn bool_value(section: u64, field: u64, on: bool) -> Edit {
    Edit::one(section, field, message(field, &varint_field(BOOL_VALUE, on.into())))
}

fn number(section: u64, field: u64, value: u8) -> Edit {
    Edit::one(section, field, varint_field(field, value.into()))
}

pub fn flag(flag: Flag, on: bool) -> Edit {
    let (section, field) = flag.at();
    bool_value(section, field, on)
}

pub fn spam_filter(value: u8) -> Edit {
    number(TEXT_AND_IMAGES, DM_SPAM_FILTER_V2, value)
}

pub fn message_requests(on: bool) -> Edit {
    bool_value(PRIVACY, DEFAULT_MESSAGE_REQUEST_RESTRICTED, !on)
}

pub fn notify_friends_on_go_live(on: bool) -> Edit {
    bool_value(NOTIFICATIONS, NOTIFY_FRIENDS_ON_GO_LIVE, on)
}

pub fn stream_previews(on: bool) -> Edit {
    bool_value(VOICE_AND_VIDEO, DISABLE_STREAM_PREVIEWS, !on)
}

pub fn search_all_dms(on: bool) -> Edit {
    bool_value(TEXT_AND_IMAGES, IS_CROSS_DM_SEARCH_ENABLED, on)
}

pub fn hide_legacy_username(hide: bool) -> Edit {
    bool_value(PRIVACY, HIDE_LEGACY_USERNAME, hide)
}

pub fn guild_activity_default(level: u8) -> Edit {
    number(PRIVACY, DEFAULT_GUILDS_ACTIVITY_RESTRICTED_V2, level.min(3))
}

pub fn reaction_notifications(mode: u8) -> Edit {
    number(NOTIFICATIONS, REACTION_NOTIFICATIONS, mode.min(2))
}

pub fn hour_cycle(cycle: u8) -> Edit {
    number(APPEARANCE, TIMESTAMP_HOUR_CYCLE, cycle.min(2))
}

// The entrance sound of a server, or of every one that has none of its own ("0"): (sound id, its server), or none.
pub fn join_sound(guild: &str, sound: Option<(&str, &str)>) -> Edit {
    let id = |v: &str| v.parse::<u64>().unwrap_or(0);
    let value = sound.map(|(s, g)| message(JOIN_SOUND, &[fixed64_field(SOUND_ID, id(s)), fixed64_field(SOUND_GUILD_ID, id(g))].concat()));
    Edit(vec![Change { path: vec![Step::Message(GUILDS), Step::Entry { map: GUILD_ENTRIES, key: id(guild) }], field: JOIN_SOUND, value }])
}

/// One of a server's own bools, `field` being `DISABLE_RAID_ALERT_NAG` or `DISABLE_RAID_ALERT_PUSH`. False is no field.
pub fn guild_flag(guild: &str, field: u64, on: bool) -> Edit {
    let value = on.then(|| varint_field(field, 1));
    Edit(vec![Change { path: vec![Step::Message(GUILDS), Step::Entry { map: GUILD_ENTRIES, key: guild.parse().unwrap_or(0) }], field, value }])
}

// The servers whose own settings have the bool `field` on.
fn guilds_with(bytes: &[u8], field: u64) -> std::collections::BTreeSet<String> {
    let entries = fields(bytes).filter(|(n, _)| *n == GUILDS).filter_map(|(_, f)| bytes_of(f)).flat_map(fields).filter(|(n, _)| *n == GUILD_ENTRIES).filter_map(|(_, f)| bytes_of(f));
    entries
        .filter(|entry| matches!(find(entry, &[ENTRY_VALUE, field]), Some(Field::Varint(1..))))
        .filter_map(|entry| match find(entry, &[ENTRY_KEY]) {
            Some(Field::Fixed64(id)) => Some(id.to_string()),
            _ => None,
        })
        .collect()
}

// Every entrance sound set, by server; "0" is the one for all of them.
fn join_sounds(bytes: &[u8]) -> BTreeMap<String, (String, String)> {
    let entries = fields(bytes).filter(|(n, _)| *n == GUILDS).filter_map(|(_, f)| bytes_of(f)).flat_map(fields).filter(|(n, _)| *n == GUILD_ENTRIES).filter_map(|(_, f)| bytes_of(f));
    let id = |entry: &[u8], path: &[u64]| match find(entry, path) {
        Some(Field::Fixed64(id)) => id,
        _ => 0,
    };
    entries
        .filter_map(|entry| {
            let sound = id(entry, &[ENTRY_VALUE, JOIN_SOUND, SOUND_ID]);
            (sound != 0).then(|| (id(entry, &[ENTRY_KEY]).to_string(), (sound.to_string(), id(entry, &[ENTRY_VALUE, JOIN_SOUND, SOUND_GUILD_ID]).to_string())))
        })
        .collect()
}

fn bytes_of(field: Field<'_>) -> Option<&[u8]> {
    match field {
        Field::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

// The field at `path`, nested messages first. A repeated message merges, so the last value found wins.
fn find<'a>(bytes: &'a [u8], path: &[u64]) -> Option<Field<'a>> {
    let (&number, rest) = path.split_first()?;
    let hits = fields(bytes).filter(|(n, _)| *n == number).map(|(_, f)| f);
    if rest.is_empty() {
        return hits.last();
    }
    hits.filter_map(|f| match f {
        Field::Bytes(inner) => find(inner, rest),
        _ => None,
    })
    .last()
}

fn fields(mut bytes: &[u8]) -> impl Iterator<Item = (u64, Field<'_>)> {
    std::iter::from_fn(move || next_field(&mut bytes))
}

// Every field with the bytes it was read from; None unless all of `bytes` reads.
fn entries(mut bytes: &[u8]) -> Option<Vec<(u64, Field<'_>, &[u8])>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let before = bytes;
        let (number, field) = next_field(&mut bytes)?;
        out.push((number, field, &before[..before.len() - bytes.len()]));
    }
    Some(out)
}

fn next_field<'a>(bytes: &mut &'a [u8]) -> Option<(u64, Field<'a>)> {
    let key = varint(bytes)?;
    let field = match key & 7 {
        0 => Field::Varint(varint(bytes)?),
        1 => {
            let (value, rest) = bytes.split_first_chunk::<8>()?;
            *bytes = rest;
            Field::Fixed64(u64::from_le_bytes(*value))
        }
        2 => {
            let len = usize::try_from(varint(bytes)?).ok().filter(|&len| len <= bytes.len())?;
            let (value, rest) = bytes.split_at(len);
            *bytes = rest;
            Field::Bytes(value)
        }
        5 => {
            let (value, rest) = bytes.split_first_chunk::<4>()?;
            *bytes = rest;
            Field::Fixed32(u32::from_le_bytes(*value))
        }
        _ => return None,
    };
    Some((key >> 3, field))
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn varint_field(number: u64, value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, number << 3);
    put_varint(&mut out, value);
    out
}

fn fixed64_field(number: u64, value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, (number << 3) | 1);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

fn fixed32_field(number: u64, value: u32) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, (number << 3) | 5);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

fn message(number: u64, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, (number << 3) | 2);
    put_varint(&mut out, body.len() as u64);
    out.extend_from_slice(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(settings: &[u8]) -> AccountSettings {
        let mut account = AccountSettings::default();
        account.apply_proto(&STANDARD.encode(settings), false);
        account
    }

    fn written(edit: Edit) -> AccountSettings {
        read(&edit.on(&[]).unwrap())
    }

    // privacy (8) { a server list (3), a field from the future (99) }, notifications (7) { quiet_mode (5) }.
    fn account() -> Vec<u8> {
        let list = message(3, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let future = message(99, b"kept");
        let quiet = message(QUIET_MODE, &varint_field(BOOL_VALUE, 1));
        [message(PRIVACY, &[list, future].concat()), message(NOTIFICATIONS, &quiet)].concat()
    }

    #[test]
    fn a_write_sends_its_whole_section_and_nothing_else() {
        let body = message_requests(false).on(&account()).unwrap();
        let sections: Vec<u64> = fields(&body).map(|(n, _)| n).collect();
        assert_eq!(sections, [PRIVACY]);
        assert_eq!(find(&body, &[PRIVACY, 3]), Some(Field::Bytes(&[1, 2, 3, 4, 5, 6, 7, 8])));
        assert_eq!(find(&body, &[PRIVACY, 99]), Some(Field::Bytes(b"kept")));
        assert!(!read(&body).message_requests);
        // text_and_images (6) { dm_spam_filter_v2 (27) = 3 }
        assert_eq!(spam_filter(3).on(&account()).unwrap(), [0x32, 3, 0xd8, 0x01, 3]);
    }

    #[test]
    fn writing_a_field_again_replaces_it() {
        let once = [account(), spam_filter(1).on(&[]).unwrap()].concat();
        assert_eq!(spam_filter(3).on(&once).unwrap(), [0x32, 3, 0xd8, 0x01, 3]);
    }

    #[test]
    fn settings_that_dont_read_are_never_written_over() {
        assert_eq!(spam_filter(1).on(&[0x32, 9, 0xd8]), None);
        assert_eq!(message_requests(true).on(&varint_field(PRIVACY, 1)), None, "a section that isn't a message");
    }

    #[test]
    fn reads_back_what_it_writes() {
        assert_eq!(written(spam_filter(1)).dm_spam_filter, 1);
        assert!(written(message_requests(true)).message_requests);
        assert!(written(notify_friends_on_go_live(true)).notify_friends_on_go_live);
        assert!(written(hide_legacy_username(true)).hide_legacy_username);
        assert!(written(search_all_dms(true)).search_all_dms);
        assert!(!written(stream_previews(false)).stream_previews);
        assert!(written(stream_previews(true)).stream_previews);
        assert_eq!(written(reaction_notifications(2)).reaction_notifications, 2);
        assert_eq!(written(hour_cycle(2)).hour_cycle, 2);
        // privacy (8) { default_guilds_activity_restricted_v2 (29) = 3 }
        assert_eq!(guild_activity_default(3).on(&[]).unwrap(), [0x42, 3, 0xe8, 0x01, 3]);
        assert_eq!(written(guild_activity_default(2)).default_guilds_activity_restricted, 2);
        for each in FLAGS {
            assert!(!*each.of(&mut written(flag(each, false))), "{each:?}");
            assert!(*each.of(&mut written(flag(each, true))), "{each:?}");
        }
    }

    #[test]
    fn unset_notifications_are_on() {
        let mut account = read(&account());
        assert!(FLAGS.iter().all(|f| *f.of(&mut account)));
        assert!(account.quiet_mode && account.reaction_notifications == 0);
    }

    #[test]
    fn the_entrance_sound_leaves_every_other_server_alone() {
        let muted = message(4, b"other");
        let entry = |key: u64, body: &[u8]| message(GUILD_ENTRIES, &[fixed64_field(ENTRY_KEY, key), message(ENTRY_VALUE, body)].concat());
        let known = message(GUILDS, &[entry(77, &muted), entry(0, &muted)].concat());

        let set = join_sound("0", Some(("1100", "9"))).on(&known).unwrap();
        assert_eq!(read(&set).join_sound, Some(("1100".into(), "9".into())));
        assert_eq!(find(&set, &[GUILDS, GUILD_ENTRIES, ENTRY_VALUE, 4]), Some(Field::Bytes(b"other")), "the global entry's own fields");
        let guilds = bytes_of(find(&set, &[GUILDS]).unwrap()).unwrap();
        assert!(entries(guilds).unwrap().iter().any(|(_, _, raw)| *raw == entry(77, &muted)));

        let both = read(&join_sound("77", Some(("1200", "77"))).on(&set).unwrap());
        assert_eq!((both.entrance_sound(Some("77")), both.entrance_sound(Some("5"))), (Some(&("1200".into(), "77".into())), both.join_sound.as_ref()), "a server's own comes first");

        let cleared = join_sound("0", None).on(&set).unwrap();
        assert_eq!(read(&cleared).join_sound, None);
        assert_eq!(entries(bytes_of(find(&cleared, &[GUILDS]).unwrap()).unwrap()).unwrap().len(), 2);
    }

    #[test]
    fn a_servers_alerts_are_its_own_switches() {
        let sounded = join_sound("77", Some(("1200", "77"))).on(&[]).unwrap();
        let off = guild_flag("77", DISABLE_RAID_ALERT_NAG, true).on(&sounded).unwrap();
        let account = read(&off);
        assert!(account.alert_bars_off.contains("77") && account.alert_pushes_off.is_empty());
        assert!(account.guild_join_sounds.contains_key("77"), "the rest of the entry stays");
        let on = read(&guild_flag("77", DISABLE_RAID_ALERT_NAG, false).on(&off).unwrap());
        assert!(on.alert_bars_off.is_empty() && on.guild_join_sounds.contains_key("77"));
    }

    #[test]
    fn an_update_replaces_the_sections_it_carries() {
        let mut account = read(&account());
        account.apply_proto(&STANDARD.encode(message(PRIVACY, &varint_field(DEFAULT_GUILDS_ACTIVITY_RESTRICTED_V2, 3))), true);
        assert_eq!(account.default_guilds_activity_restricted, 3);
        assert!(account.quiet_mode, "notifications didn't come, so they stay");
        let known = account.proto.unwrap();
        assert_eq!(find(&known, &[PRIVACY, 99]), None);
        assert!(find(&known, &[NOTIFICATIONS, QUIET_MODE]).is_some());

        let mut fresh = AccountSettings::default();
        fresh.apply_proto(&STANDARD.encode(quiet_section(true)), true);
        assert!(fresh.quiet_mode && fresh.proto.is_none(), "a part alone is nothing to write over");
        fresh.apply_proto(&STANDARD.encode(quiet_section(false)), true);
        assert!(!fresh.quiet_mode);
    }

    fn quiet_section(on: bool) -> Vec<u8> {
        message(NOTIFICATIONS, &message(QUIET_MODE, &varint_field(BOOL_VALUE, on.into())))
    }

    #[test]
    fn unreadable_settings_change_nothing() {
        for bad in ["not base64!", "", "Mgk="] {
            let mut account = AccountSettings { dm_spam_filter: 2, ..Default::default() };
            account.apply_proto(bad, false);
            assert_eq!((account.dm_spam_filter, account.proto), (2, None), "{bad}");
        }
    }

    #[test]
    fn a_later_occurrence_wins() {
        let bytes = [spam_filter(1).on(&[]).unwrap(), spam_filter(3).on(&[]).unwrap()].concat();
        assert_eq!(read(&bytes).dm_spam_filter, 3);
    }
}
