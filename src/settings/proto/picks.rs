//! Settings that are one small value on the account: where each lives in the proto, how it's written there, and
//! what it is while Discord has none. `AccountSettings::pick` reads one, `pick` writes it.
use super::*;

const FULL_PROFILE: u32 = 3;
const SECONDS_PER_MINUTE: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pick {
    // Content & social.
    ProfileVisibility,
    ShareProfileUpdates,
    HideRequestNotes,
    DmSafetyAlerts,
    AdultAppCommands,
    // Activity privacy.
    ShareComingOnline,
    ShareStreaming,
    JoinFromFriends,
    JoinFromVoice,
    // Minutes at the computer's side before the phone is told instead.
    MobileDelay,
    // Kept in `Prefs` too, which every view reads (settings/prefs_sync.rs).
    Spoilers,
    ImageDescriptions,
    TtsCommand,
    AlwaysPreviewVideo,
    Density,
    // f32 bits, amplitude in percent.
    SoundboardVolume,
    SoundmojiVolume,
    SkinTone,
    // The text box.
    LivePreview,
    ConvertEmoticons,
    StickerSuggestions,
    GameSuggestions,
    CommandSuggestions,
    ThreadsBeside,
    // 1 dark, 2 light, 3 darker, 4 midnight.
    Theme,
    // Whether your voice may be in other people's Clips.
    ClipVoice,
}

#[derive(Clone, Copy)]
enum Kind {
    // A BoolValue, or one stored turned round.
    Bool,
    Enum { most: u32 },
    // A UInt32Value in seconds.
    Minutes { most: u32 },
    // A StringValue, by its place in the list.
    Word(&'static [&'static str]),
    // A message holding one float.
    Float,
}

const ALL: [Pick; 26] = [
    Pick::ProfileVisibility,
    Pick::ShareProfileUpdates,
    Pick::HideRequestNotes,
    Pick::DmSafetyAlerts,
    Pick::AdultAppCommands,
    Pick::ShareComingOnline,
    Pick::ShareStreaming,
    Pick::JoinFromFriends,
    Pick::JoinFromVoice,
    Pick::MobileDelay,
    Pick::Spoilers,
    Pick::ImageDescriptions,
    Pick::TtsCommand,
    Pick::AlwaysPreviewVideo,
    Pick::Density,
    Pick::SoundboardVolume,
    Pick::SoundmojiVolume,
    Pick::SkinTone,
    Pick::LivePreview,
    Pick::ConvertEmoticons,
    Pick::StickerSuggestions,
    Pick::GameSuggestions,
    Pick::CommandSuggestions,
    Pick::ThreadsBeside,
    Pick::Theme,
    Pick::ClipVoice,
];

impl Pick {
    // (section, field, how it's written, what unset means).
    fn spec(self) -> (u64, u64, Kind, u32) {
        let full = 100f32.to_bits();
        match self {
            Pick::ProfileVisibility => (PRIVACY, 32, Kind::Enum { most: 3 }, FULL_PROFILE),
            Pick::ShareProfileUpdates => (NOTIFICATIONS, 24, Kind::Bool, 1),
            Pick::HideRequestNotes => (PRIVACY, 33, Kind::Bool, 0),
            Pick::DmSafetyAlerts => (PRIVACY, 23, Kind::Bool, 1),
            Pick::AdultAppCommands => (TEXT_AND_IMAGES, 23, Kind::Bool, 0),
            Pick::ShareComingOnline => (NOTIFICATIONS, 25, Kind::Bool, 1),
            Pick::ShareStreaming => (NOTIFICATIONS, 26, Kind::Bool, 1),
            Pick::JoinFromFriends => (PRIVACY, 1, Kind::Bool, 1),
            Pick::JoinFromVoice => (PRIVACY, 2, Kind::Bool, 1),
            Pick::MobileDelay => (VOICE_AND_VIDEO, 6, Kind::Minutes { most: 10 }, 1),
            Pick::Spoilers => (TEXT_AND_IMAGES, 4, Kind::Word(&["ON_CLICK", "IF_MODERATOR", "ALWAYS"]), 0),
            Pick::ImageDescriptions => (TEXT_AND_IMAGES, 7, Kind::Bool, 0),
            Pick::TtsCommand => (TEXT_AND_IMAGES, 16, Kind::Bool, 1),
            Pick::AlwaysPreviewVideo => (VOICE_AND_VIDEO, 5, Kind::Bool, 1),
            Pick::Density => (APPEARANCE, 12, Kind::Enum { most: 4 }, 0),
            Pick::SoundboardVolume => (VOICE_AND_VIDEO, 9, Kind::Float, full),
            Pick::SoundmojiVolume => (VOICE_AND_VIDEO, 11, Kind::Float, full),
            Pick::SkinTone => (TEXT_AND_IMAGES, 1, Kind::Word(&["", "\u{1F3FB}", "\u{1F3FC}", "\u{1F3FD}", "\u{1F3FE}", "\u{1F3FF}"]), 0),
            Pick::LivePreview => (TEXT_AND_IMAGES, 2, Kind::Bool, 1),
            Pick::ConvertEmoticons => (TEXT_AND_IMAGES, 21, Kind::Bool, 1),
            Pick::StickerSuggestions => (TEXT_AND_IMAGES, 28, Kind::Bool, 0),
            Pick::GameSuggestions => (TEXT_AND_IMAGES, 39, Kind::Bool, 1),
            Pick::CommandSuggestions => (TEXT_AND_IMAGES, 8, Kind::Bool, 1),
            Pick::ThreadsBeside => (TEXT_AND_IMAGES, 3, Kind::Bool, 1),
            Pick::Theme => (APPEARANCE, 1, Kind::Enum { most: 4 }, 0),
            Pick::ClipVoice => (CLIPS, 1, Kind::Bool, 1),
            // A plain bool, unlike the rest: on is 1, off is left out.
        }
    }

    // None while Discord has no value, or one Waffle doesn't know.
    fn read(self, settings: &[u8]) -> Option<u32> {
        let (section, field, kind, _) = self.spec();
        let found = find(settings, &[section, field])?;
        let inside = || find(bytes_of(found)?, &[BOOL_VALUE]);
        match kind {
            Kind::Bool => Some(matches!(inside(), Some(Field::Varint(1..))).into()),
            Kind::Enum { most } => match found {
                Field::Varint(n) => u32::try_from(n).ok().filter(|n| (1..=most).contains(n)),
                _ => None,
            },
            Kind::Minutes { most } => match inside() {
                Some(Field::Varint(secs)) => u32::try_from(secs).ok().map(|s| s.div_ceil(SECONDS_PER_MINUTE).clamp(1, most)),
                _ => None,
            },
            Kind::Word(words) => match inside() {
                Some(Field::Bytes(word)) => words.iter().position(|w| w.as_bytes() == word).map(|i| i as u32),
                // An empty string is left out of what's sent.
                None if words[0].is_empty() => Some(0),
                _ => None,
            },
            Kind::Float => match inside() {
                Some(Field::Fixed32(bits)) => f32::from_bits(bits).is_finite().then_some(bits),
                _ => Some(0f32.to_bits()),
            },
        }
    }
}

pub fn pick(pick: Pick, value: u32) -> Edit {
    let (section, field, kind, _) = pick.spec();
    let raw = match kind {
        Kind::Bool => message(field, &varint_field(BOOL_VALUE, (value != 0).into())),
        Kind::Enum { most } => varint_field(field, value.min(most).into()),
        Kind::Minutes { most } => message(field, &varint_field(BOOL_VALUE, (value.clamp(1, most) * SECONDS_PER_MINUTE).into())),
        Kind::Word(words) => message(field, &message(BOOL_VALUE, words[(value as usize).min(words.len() - 1)].as_bytes())),
        Kind::Float => message(field, &fixed32_field(BOOL_VALUE, value)),
    };
    Edit::one(section, field, raw)
}

impl AccountSettings {
    pub fn pick(&self, pick: Pick) -> u32 {
        self.picked(pick).unwrap_or(pick.spec().3)
    }

    // What the account says, None while it says nothing.
    pub fn picked(&self, pick: Pick) -> Option<u32> {
        self.picks.get(&pick).copied()
    }

    pub(super) fn read_picks(&mut self, settings: &[u8], came: impl Fn(u64) -> bool) {
        for pick in ALL {
            if !came(pick.spec().0) {
                continue;
            }
            match pick.read(settings) {
                Some(value) => _ = self.picks.insert(pick, value),
                None => _ = self.picks.remove(&pick),
            }
        }
    }
}

// The three places flagged media can show, in the order of a filter's fields: servers, friends' DMs, others' DMs.
// `kind` is 0 for sexual media and 1 for graphic.
pub fn media_filter(kind: usize, place: u64, value: u8) -> Edit {
    let filter = [SENSITIVE_SEXUAL, SENSITIVE_GRAPHIC][kind.min(1)];
    Edit(vec![Change { path: vec![Step::Message(TEXT_AND_IMAGES), Step::Message(filter)], field: place, value: Some(varint_field(place, value.min(3).into())) }])
}

const REQUESTS_RESTRICTED_GUILDS: u64 = 16;
const JOINING_RESTRICTED_GUILDS: u64 = 15;

// The servers whose members' first messages skip your requests; with `default`, whether that goes for servers you
// join later.
pub fn requests_restricted(guilds: &[String], default: Option<bool>) -> Edit {
    let change = |field, value| Change { path: vec![Step::Message(PRIVACY)], field, value };
    let list = guild_list(REQUESTS_RESTRICTED_GUILDS, guilds);
    let field = DEFAULT_MESSAGE_REQUEST_RESTRICTED;
    let default = default.map(|on| change(field, Some(message(field, &varint_field(BOOL_VALUE, on.into())))));
    Edit([list].into_iter().chain(default).collect())
}

/// The servers whose members can't join your activity.
pub fn joining_restricted(guilds: &[String]) -> Edit {
    Edit(vec![guild_list(JOINING_RESTRICTED_GUILDS, guilds)])
}

fn guild_list(field: u64, guilds: &[String]) -> Change {
    let packed: Vec<u8> = guilds.iter().filter_map(|id| id.parse::<u64>().ok()).flat_map(u64::to_le_bytes).collect();
    Change { path: vec![Step::Message(PRIVACY)], field, value: (!packed.is_empty()).then(|| message(field, &packed)) }
}

pub(super) fn requests_restricted_guilds(settings: &[u8]) -> Vec<String> {
    read_guild_list(settings, REQUESTS_RESTRICTED_GUILDS)
}

pub(super) fn joining_restricted_guilds(settings: &[u8]) -> Vec<String> {
    read_guild_list(settings, JOINING_RESTRICTED_GUILDS)
}

const EMOJI_FOLDED: u64 = 5;

/// The emoji picker's folded sections, a repeated string.
pub fn emoji_folded(keys: &[String]) -> Edit {
    let all: Vec<u8> = keys.iter().flat_map(|key| message(EMOJI_FOLDED, key.as_bytes())).collect();
    Edit(vec![Change { path: vec![Step::Message(TEXT_AND_IMAGES)], field: EMOJI_FOLDED, value: (!all.is_empty()).then_some(all) }])
}

pub(super) fn read_emoji_folded(settings: &[u8]) -> Vec<String> {
    let section = fields(settings).filter(|(n, _)| *n == TEXT_AND_IMAGES).filter_map(|(_, f)| bytes_of(f));
    let keys = section.flat_map(fields).filter(|(n, _)| *n == EMOJI_FOLDED).filter_map(|(_, f)| bytes_of(f));
    keys.filter_map(|key| String::from_utf8(key.to_vec()).ok()).collect()
}

// A repeated fixed64: packed into one field, or one field each.
fn read_guild_list(settings: &[u8], list: u64) -> Vec<String> {
    let privacy = fields(settings).filter(|(n, _)| *n == PRIVACY).filter_map(|(_, f)| bytes_of(f));
    let lists = privacy.flat_map(fields).filter(|(n, _)| *n == list);
    lists
        .flat_map(|(_, field)| match field {
            Field::Bytes(packed) => packed.as_chunks::<8>().0.iter().map(|id| u64::from_le_bytes(*id).to_string()).collect(),
            Field::Fixed64(id) => vec![id.to_string()],
            _ => Vec::new(),
        })
        .collect()
}

// AudioSettings (16): a map from fixed64 user id to { muted 1, volume 2 (float, percent), modified_at 3, soundboard_muted 4 }.
const AUDIO: u64 = 16;
const AUDIO_USERS: u64 = 1;
const AUDIO_STREAMS: u64 = 2;
/// Before a streamer's id: their stream's sound, not their voice.
pub const STREAM: &str = "stream:";
const NORMAL_VOLUME: f32 = 100.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HeardAs {
    // Where the slider stands, in percent. The account holds the amplitude instead (`crate::soundboard::amplitude`).
    pub volume: f32,
    pub muted: bool,
    pub soundboard_muted: bool,
}

impl Default for HeardAs {
    fn default() -> Self {
        Self { volume: NORMAL_VOLUME, muted: false, soundboard_muted: false }
    }
}

impl HeardAs {
    /// To a tenth of a percent, so a volume reads the same whichever way it was stored, and none looks changed.
    pub fn at(volume: f32) -> f32 {
        (volume * 10.).round() / 10.
    }

    /// What it plays at: 1 as it came, 0 for nothing.
    pub fn loudness(self) -> f32 {
        if self.muted { 0. } else { self.volume / NORMAL_VOLUME }
    }
}

// How you hear each person, and each stream under `STREAM`, as the account has it. None when the settings that came
// don't carry it.
pub fn heard_as(settings: &[u8], partial: bool) -> Option<Vec<(String, HeardAs)>> {
    entries(settings)?;
    let mut sections = fields(settings).filter(|(n, _)| *n == AUDIO).filter_map(|(_, f)| bytes_of(f)).peekable();
    if partial && sections.peek().is_none() {
        return None;
    }
    let heard = sections.flat_map(fields).filter(|(n, _)| [AUDIO_USERS, AUDIO_STREAMS].contains(n)).filter_map(|(n, f)| Some((n, bytes_of(f)?)));
    Some(
        heard
            .filter_map(|(map, entry)| {
                let kind = if map == AUDIO_STREAMS { STREAM } else { "" };
                let Some(Field::Fixed64(id)) = find(entry, &[ENTRY_KEY]) else { return None };
                let on = |field| matches!(find(entry, &[ENTRY_VALUE, field]), Some(Field::Varint(1..)));
                let volume = match find(entry, &[ENTRY_VALUE, 2]) {
                    Some(Field::Fixed32(bits)) => f32::from_bits(bits),
                    _ => 0.,
                };
                Some((format!("{kind}{id}"), HeardAs { volume: if volume.is_finite() { HeardAs::at(crate::soundboard::perceptual(volume)) } else { NORMAL_VOLUME }, muted: on(1), soundboard_muted: on(4) }))
            })
            .collect(),
    )
}

// Someone back at normal keeps an entry at 100%, which reads the same as none.
pub fn hear_as(user_id: &str, heard: HeardAs, now_ms: u64) -> Option<Edit> {
    let (map, id) = user_id.strip_prefix(STREAM).map_or((AUDIO_USERS, user_id), |id| (AUDIO_STREAMS, id));
    let key = id.parse().ok()?;
    let change = |field, raw| Change { path: vec![Step::Message(AUDIO), Step::Entry { map, key }], field, value: Some(raw) };
    Some(Edit(vec![
        change(1, varint_field(1, heard.muted.into())),
        change(2, fixed32_field(2, crate::soundboard::amplitude(heard.volume).to_bits())),
        change(3, fixed64_field(3, now_ms)),
        change(4, varint_field(4, heard.soundboard_muted.into())),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(settings: &[u8]) -> AccountSettings {
        let mut account = AccountSettings::default();
        account.apply_proto(&STANDARD.encode(settings), false);
        account
    }

    #[test]
    fn every_value_reads_back_as_written() {
        let values = |of: Pick| match of.spec().2 {
            Kind::Bool => vec![0, 1],
            Kind::Enum { most } | Kind::Minutes { most } => (1..=most).collect(),
            Kind::Word(words) => (0..words.len() as u32).collect(),
            Kind::Float => vec![0f32.to_bits(), 42.5f32.to_bits()],
        };
        for each in ALL {
            assert_eq!(read(&[]).picked(each), None, "{each:?}");
            for value in values(each) {
                assert_eq!(read(&pick(each, value).on(&[]).unwrap()).picked(each), Some(value), "{each:?}");
            }
        }
    }

    #[test]
    fn a_pick_is_written_as_discord_writes_it() {
        assert_eq!(pick(Pick::Spoilers, 2).on(&[]).unwrap(), [0x32, 10, 0x22, 8, 0x0a, 6, b'A', b'L', b'W', b'A', b'Y', b'S']);
        // voice_and_video (5) { afk_timeout (6) { value (1) = 300 } }
        assert_eq!(pick(Pick::MobileDelay, 5).on(&[]).unwrap(), [0x2a, 5, 0x32, 3, 0x08, 0xac, 0x02]);
        // privacy (8) { profile_visibility (32) = 2 }
        assert_eq!(pick(Pick::ProfileVisibility, 2).on(&[]).unwrap(), [0x42, 3, 0x80, 0x02, 2]);
    }

    #[test]
    fn one_media_filter_leaves_the_others() {
        let first = media_filter(0, 1, 2).on(&[]).unwrap();
        let both = media_filter(0, 3, 3).on(&first).unwrap();
        let sensitive = read(&media_filter(1, 2, 1).on(&both).unwrap()).sensitive;
        assert_eq!((sensitive.sexual.guilds, sensitive.sexual.friends, sensitive.sexual.others), (2, 0, 3));
        assert_eq!(sensitive.graphic.friends, 1);
    }

    #[test]
    fn a_server_list_is_replaced_whole() {
        let list = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let two = requests_restricted(&list(&["7", "9"]), Some(true)).on(&[]).unwrap();
        assert_eq!(read(&two).requests_restricted_guilds, ["7", "9"]);
        assert!(!read(&two).message_requests);
        let none = requests_restricted(&[], None).on(&two).unwrap();
        assert!(read(&none).requests_restricted_guilds.is_empty());
        assert!(!read(&none).message_requests, "the default wasn't part of it");
        let joining = joining_restricted(&list(&["8"])).on(&two).unwrap();
        let both = read(&joining);
        assert_eq!((both.joining_restricted_guilds, both.requests_restricted_guilds), (list(&["8"]), list(&["7", "9"])));
    }

    #[test]
    fn folded_emoji_sections_are_a_list_of_words_and_servers() {
        let keys = ["people", "81384788765712384"].map(str::to_owned);
        let two = emoji_folded(&keys).on(&pick(Pick::GameSuggestions, 0).on(&[]).unwrap()).unwrap();
        assert_eq!(read(&two).emoji_folded, keys);
        let none = read(&emoji_folded(&[]).on(&two).unwrap());
        assert_eq!((none.emoji_folded.len(), none.picked(Pick::GameSuggestions)), (0, Some(0)), "its neighbours stay");
    }

    #[test]
    fn a_volume_is_stored_as_amplitude_and_comes_back_as_it_was() {
        let stored = |amplitude: f32| {
            let there = Change { path: vec![Step::Message(AUDIO), Step::Entry { map: AUDIO_USERS, key: 11 }], field: 2, value: Some(fixed32_field(2, amplitude.to_bits())) };
            heard_as(&Edit(vec![there]).on(&[]).unwrap(), false).unwrap()[0].1.volume
        };
        assert_eq!([0., 14.358_73, 100., 199.526_23].map(stored), [0., 50., 100., 200.], "as Discord's slider shows them");
        for tenths in 0..=2000u16 {
            let heard = HeardAs { volume: HeardAs::at(f32::from(tenths) / 10.), ..Default::default() };
            assert_eq!(heard_as(&hear_as("11", heard, 1).unwrap().on(&[]).unwrap(), false).unwrap(), [("11".to_owned(), heard)]);
        }
    }

    #[test]
    fn hearing_one_person_differently_leaves_the_rest() {
        let quiet = HeardAs { volume: 40., ..Default::default() };
        let muted = HeardAs { muted: true, ..Default::default() };
        let one = hear_as("11", quiet, 5).unwrap().on(&[]).unwrap();
        let two = hear_as("12", muted, 6).unwrap().on(&one).unwrap();
        let mut all = heard_as(&two, true).unwrap();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(all, [("11".to_owned(), quiet), ("12".to_owned(), muted)]);
        let stream = hear_as("stream:11", muted, 7).unwrap().on(&one).unwrap();
        assert_eq!(heard_as(&stream, true).unwrap(), [("11".to_owned(), quiet), ("stream:11".to_owned(), muted)], "their stream apart from their voice");
        assert_eq!(heard_as(&[0x42, 0], true), None, "a part without it says nothing");
        assert_eq!(heard_as(&[0x42, 0], false), Some(Vec::new()));
    }
}
