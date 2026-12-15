// The settings that live only in Discord's protobuf user settings: message requests, activity sharing, quiet mode
// (PreloadedUserSettings, `PATCH /users/@me/settings-proto/1`). Field numbers are from the protobuf-ts
// descriptors in Discord's web bundle (web.355a76e660bee7a5.js, 2026-11-22). Just enough wire format to read
// and write them: varints and length-delimited fields.
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::discord::AccountSettings;

const TEXT_AND_IMAGES: u64 = 6;
const NOTIFICATIONS: u64 = 7;
// NotificationSettings.notify_friends_on_go_live, a google.protobuf.BoolValue.
const NOTIFY_FRIENDS_ON_GO_LIVE: u64 = 2;
const PRIVACY: u64 = 8;
// NotificationSettings.quiet_mode, a google.protobuf.BoolValue.
const QUIET_MODE: u64 = 5;
// TextAndImagesSettings.dm_spam_filter_v2, enum DmSpamFilterV2.
const DM_SPAM_FILTER_V2: u64 = 27;
// PrivacySettings.default_message_request_restricted, a google.protobuf.BoolValue.
const DEFAULT_MESSAGE_REQUEST_RESTRICTED: u64 = 17;
const BOOL_VALUE: u64 = 1;
// PrivacySettings.hide_legacy_username, a google.protobuf.BoolValue.
const HIDE_LEGACY_USERNAME: u64 = 22;
// PrivacySettings.default_guilds_activity_restricted, enum GuildActivityStatusRestrictionDefault: OFF 0 (share
// in all servers), ON_FOR_LARGE_GUILDS 1 (only servers of 200 or fewer), ON 2 (no servers).
// Not verified: which of this and default_guilds_activity_restricted_v2 (29) Discord's select writes today.
const DEFAULT_GUILDS_ACTIVITY_RESTRICTED: u64 = 14;
// PreloadedUserSettings.guilds, an AllGuildSettings: a map (field 1) from fixed64 server id, "0" for the global
// entry, to GuildSettings, whose join_sound (6) is a CustomCallSound: sound_id (1) and guild_id (2), both fixed64.
const GUILDS: u64 = 3;
const GUILD_ENTRIES: u64 = 1;
const ENTRY_KEY: u64 = 1;
const ENTRY_VALUE: u64 = 2;
const JOIN_SOUND: u64 = 6;
const SOUND_ID: u64 = 1;
const SOUND_GUILD_ID: u64 = 2;

// DmSpamFilterV2: DEFAULT_UNSET 0, DISABLED 1, NON_FRIENDS 2, FRIENDS_AND_NON_FRIENDS 3.
pub const SPAM_FILTER_NON_FRIENDS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed64(u64),
    Fixed,
}

impl AccountSettings {
    // READY's `user_settings_proto` (base64). Unset fields keep their defaults.
    pub fn apply_proto(&mut self, encoded: &str) {
        let Ok(bytes) = STANDARD.decode(encoded) else { return };
        if let Some(Field::Varint(filter)) = find(&bytes, &[TEXT_AND_IMAGES, DM_SPAM_FILTER_V2]) {
            self.dm_spam_filter = filter.min(3) as u8;
        }
        // An empty BoolValue is false.
        if let Some(Field::Bytes(restricted)) = find(&bytes, &[PRIVACY, DEFAULT_MESSAGE_REQUEST_RESTRICTED]) {
            self.message_requests = !matches!(find(restricted, &[BOOL_VALUE]), Some(Field::Varint(1..)));
        }
        if let Some(Field::Bytes(notify)) = find(&bytes, &[NOTIFICATIONS, NOTIFY_FRIENDS_ON_GO_LIVE]) {
            self.notify_friends_on_go_live = matches!(find(notify, &[BOOL_VALUE]), Some(Field::Varint(1..)));
        }
        if let Some(Field::Bytes(hidden)) = find(&bytes, &[PRIVACY, HIDE_LEGACY_USERNAME]) {
            self.hide_legacy_username = matches!(find(hidden, &[BOOL_VALUE]), Some(Field::Varint(1..)));
        }
        if let Some(Field::Bytes(quiet)) = find(&bytes, &[NOTIFICATIONS, QUIET_MODE]) {
            self.quiet_mode = matches!(find(quiet, &[BOOL_VALUE]), Some(Field::Varint(1..)));
        }
        if let Some(Field::Varint(level)) = find(&bytes, &[PRIVACY, DEFAULT_GUILDS_ACTIVITY_RESTRICTED]) {
            self.default_guilds_activity_restricted = level.min(2) as u8;
        }
        self.join_sound = global_join_sound(&bytes);
    }
}

// Each write carries only the changed field, base64 for the request body.
// Not verified: that Discord merges a partial settings proto rather than replacing the whole message.
pub fn spam_filter(value: u8) -> String {
    STANDARD.encode(message(TEXT_AND_IMAGES, &varint_field(DM_SPAM_FILTER_V2, value.into())))
}

pub fn message_requests(on: bool) -> String {
    let restricted = message(DEFAULT_MESSAGE_REQUEST_RESTRICTED, &varint_field(BOOL_VALUE, (!on).into()));
    STANDARD.encode(message(PRIVACY, &restricted))
}

pub fn notify_friends_on_go_live(on: bool) -> String {
    STANDARD.encode(message(NOTIFICATIONS, &message(NOTIFY_FRIENDS_ON_GO_LIVE, &varint_field(BOOL_VALUE, on.into()))))
}

pub fn hide_legacy_username(hide: bool) -> String {
    STANDARD.encode(message(PRIVACY, &message(HIDE_LEGACY_USERNAME, &varint_field(BOOL_VALUE, hide.into()))))
}

pub fn guild_activity_default(level: u8) -> String {
    STANDARD.encode(message(PRIVACY, &varint_field(DEFAULT_GUILDS_ACTIVITY_RESTRICTED, level.min(2).into())))
}

// The entrance sound set for every server: the "0" entry of the guilds map. A sound id of 0 is how it is cleared.
// Not verified: that Discord's server reads an all-zero CustomCallSound as no sound, which is all a partial write
// can say (it can't drop a field).
fn global_join_sound(bytes: &[u8]) -> Option<(String, String)> {
    let entries = fields(bytes).filter(|(n, _)| *n == GUILDS).filter_map(|(_, f)| bytes_of(f)).flat_map(fields).filter(|(n, _)| *n == GUILD_ENTRIES).filter_map(|(_, f)| bytes_of(f));
    entries
        .filter(|entry| find(entry, &[ENTRY_KEY]) == Some(Field::Fixed64(0)))
        .filter_map(|entry| {
            let Some(Field::Fixed64(sound)) = find(entry, &[ENTRY_VALUE, JOIN_SOUND, SOUND_ID]) else { return None };
            let Some(Field::Fixed64(guild)) = find(entry, &[ENTRY_VALUE, JOIN_SOUND, SOUND_GUILD_ID]) else { return None };
            (sound != 0).then(|| (sound.to_string(), guild.to_string()))
        })
        .last()
}

fn bytes_of(field: Field<'_>) -> Option<&[u8]> {
    match field {
        Field::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

// Writes the global entrance sound: (sound id, its server) or, for none, the zeroed sound.
pub fn join_sound(sound: Option<(&str, &str)>) -> String {
    let id = |v: &str| v.parse::<u64>().unwrap_or(0);
    let (sound_id, guild_id) = sound.map_or((0, 0), |(s, g)| (id(s), id(g)));
    let custom = [fixed64_field(SOUND_ID, sound_id), fixed64_field(SOUND_GUILD_ID, guild_id)].concat();
    let entry = [fixed64_field(ENTRY_KEY, 0), message(ENTRY_VALUE, &message(JOIN_SOUND, &custom))].concat();
    STANDARD.encode(message(GUILDS, &message(GUILD_ENTRIES, &entry)))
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
    std::iter::from_fn(move || {
        let key = varint(&mut bytes)?;
        let field = match key & 7 {
            0 => Field::Varint(varint(&mut bytes)?),
            2 => {
                let len = usize::try_from(varint(&mut bytes)?).ok().filter(|&len| len <= bytes.len())?;
                let (value, rest) = bytes.split_at(len);
                bytes = rest;
                Field::Bytes(value)
            }
            1 => {
                let (value, rest) = bytes.split_first_chunk::<8>()?;
                bytes = rest;
                Field::Fixed64(u64::from_le_bytes(*value))
            }
            5 => {
                bytes = bytes.get(4..)?;
                Field::Fixed
            }
            _ => return None,
        };
        Some((key >> 3, field))
    })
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

    fn read(encoded: &str) -> AccountSettings {
        let mut settings = AccountSettings::default();
        settings.apply_proto(encoded);
        settings
    }

    #[test]
    fn writes_only_the_changed_field() {
        // text_and_images (6) { dm_spam_filter_v2 (27) = 3 }
        assert_eq!(STANDARD.decode(spam_filter(3)).unwrap(), [0x32, 3, 0xd8, 0x01, 3]);
        // privacy (8) { default_message_request_restricted (17) { value (1) = true } }
        assert_eq!(STANDARD.decode(message_requests(false)).unwrap(), [0x42, 5, 0x8a, 0x01, 2, 0x08, 1]);
    }

    #[test]
    fn reads_back_what_it_writes() {
        assert_eq!(read(&spam_filter(1)).dm_spam_filter, 1);
        assert!(!read(&message_requests(false)).message_requests);
        assert!(read(&message_requests(true)).message_requests);
        assert_eq!(read(&guild_activity_default(1)).default_guilds_activity_restricted, 1);
        assert_eq!(read(&guild_activity_default(9)).default_guilds_activity_restricted, 2);
    }

    #[test]
    fn go_live_and_legacy_username_round_trip() {
        assert!(read(&notify_friends_on_go_live(true)).notify_friends_on_go_live);
        assert!(!read(&notify_friends_on_go_live(false)).notify_friends_on_go_live);
        assert!(read(&hide_legacy_username(true)).hide_legacy_username);
        assert!(!read(&hide_legacy_username(false)).hide_legacy_username);
        // notifications (7) { notify_friends_on_go_live (2) { value (1) = true } }
        assert_eq!(STANDARD.decode(notify_friends_on_go_live(true)).unwrap(), [0x3a, 4, 0x12, 2, 0x08, 1]);
    }

    #[test]
    fn the_entrance_sound_round_trips_and_clears() {
        // guilds (3) { entries (1) { key (1) = fixed64 0, value (2) { join_sound (6) { sound_id (1), guild_id (2) } } } }
        let set = STANDARD.decode(join_sound(Some(("12", "0")))).unwrap();
        assert_eq!(&set[..4], [0x1a, 33, 0x0a, 31], "{set:?}");
        assert_eq!(read(&join_sound(Some(("1100", "9")))).join_sound, Some(("1100".into(), "9".into())));
        assert_eq!(read(&join_sound(None)).join_sound, None, "the zeroed sound is no sound");
        assert_eq!(read(&spam_filter(1)).join_sound, None);
    }

    #[test]
    fn only_the_global_entry_sets_the_entrance_sound() {
        let elsewhere = |guild: u64| {
            let custom = [fixed64_field(SOUND_ID, 5), fixed64_field(SOUND_GUILD_ID, 0)].concat();
            let entry = [fixed64_field(ENTRY_KEY, guild), message(ENTRY_VALUE, &message(JOIN_SOUND, &custom))].concat();
            STANDARD.encode(message(GUILDS, &message(GUILD_ENTRIES, &entry)))
        };
        assert_eq!(read(&elsewhere(77)).join_sound, None);
        assert_eq!(read(&elsewhere(0)).join_sound, Some(("5".into(), "0".into())));
    }

    #[test]
    fn reads_quiet_mode() {
        let quiet = |on: u64| STANDARD.encode(message(NOTIFICATIONS, &message(QUIET_MODE, &varint_field(BOOL_VALUE, on))));
        assert!(read(&quiet(1)).quiet_mode);
        assert!(!read(&quiet(0)).quiet_mode);
        assert!(!read(&spam_filter(1)).quiet_mode);
    }

    #[test]
    fn reads_past_other_fields_and_keeps_defaults() {
        // versions (1) { client_version (1) = 300 }, a fixed64 at 30, then privacy with an empty BoolValue.
        let mut bytes = message(1, &varint_field(1, 300));
        bytes.extend([(30 << 3 | 1) as u8, 0, 0, 0, 0, 0, 0, 0, 0]);
        bytes.extend(message(PRIVACY, &message(DEFAULT_MESSAGE_REQUEST_RESTRICTED, &[])));
        let settings = read(&STANDARD.encode(&bytes));
        assert!(settings.message_requests);
        assert_eq!(settings.dm_spam_filter, AccountSettings::default().dm_spam_filter);
        assert_eq!(read("not base64!").dm_spam_filter, 0);
    }

    #[test]
    fn a_later_occurrence_wins_and_truncation_stops_cleanly() {
        let mut bytes = message(TEXT_AND_IMAGES, &varint_field(DM_SPAM_FILTER_V2, 1));
        bytes.extend(message(TEXT_AND_IMAGES, &varint_field(DM_SPAM_FILTER_V2, 3)));
        assert_eq!(read(&STANDARD.encode(&bytes)).dm_spam_filter, 3);
        assert_eq!(find(&[0x32, 9, 0xd8], &[TEXT_AND_IMAGES, DM_SPAM_FILTER_V2]), None);
    }
}
