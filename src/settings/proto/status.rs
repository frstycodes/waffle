//! StatusSettings (11): your status, your custom status and when each ends; and how long you may be away before
//! the server takes you for AFK (VoiceAndVideoSettings.afk_timeout).
use chrono::{DateTime, Utc};

use super::*;
use crate::{
    Waffle,
    discord::{CustomStatus, Emoji, Status, status_wire},
    my_status::ChosenStatus,
};

const STATUS_SETTINGS: u64 = 11;
// StringValue, CustomStatus, fixed64 (0 is forever) and UInt64Value.
const STATUS: u64 = 1;
const CUSTOM: u64 = 2;
const EXPIRES_AT: u64 = 4;
const CREATED_AT: u64 = 5;
// CustomStatus: string, fixed64, string, fixed64.
const TEXT: u64 = 1;
const EMOJI_ID: u64 = 2;
const EMOJI_NAME: u64 = 3;
const CUSTOM_EXPIRES_AT: u64 = 4;
// StringValue and UInt32Value both keep their value in field 1.
const VALUE: u64 = 1;
const AFK_TIMEOUT: u64 = 6;
const AFK_TIMEOUT_DEFAULT: u32 = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct StatusSettings {
    pub status: Status,
    pub until: Option<DateTime<Utc>>,
    pub custom: Option<CustomStatus>,
}

fn text(field: Option<Field<'_>>) -> Option<String> {
    field.and_then(bytes_of).map(|b| String::from_utf8_lossy(b).into_owned()).filter(|t| !t.is_empty())
}

fn fixed(field: Option<Field<'_>>) -> Option<u64> {
    match field {
        Some(Field::Fixed64(n)) if n > 0 => Some(n),
        _ => None,
    }
}

fn time(field: Option<Field<'_>>) -> Option<DateTime<Utc>> {
    fixed(field).and_then(|ms| DateTime::from_timestamp_millis(ms as i64))
}

impl StatusSettings {
    // None when the settings that came don't carry it. A status past its end is Online again, a custom status past
    // its own is none.
    pub fn read(settings: &[u8], partial: bool, now: DateTime<Utc>) -> Option<Self> {
        entries(settings)?;
        if partial && !fields(settings).any(|(n, _)| n == STATUS_SETTINGS) {
            return None;
        }
        let at = |field| find(settings, &[STATUS_SETTINGS, field]);
        let until = time(at(EXPIRES_AT));
        let status = match text(find(settings, &[STATUS_SETTINGS, STATUS, VALUE])).as_deref() {
            _ if until.is_some_and(|t| t <= now) => Status::Online,
            Some("idle") => Status::Idle,
            Some("dnd") => Status::Dnd,
            Some("invisible") => Status::Offline,
            _ => Status::Online,
        };
        let custom = at(CUSTOM).and_then(bytes_of).and_then(|custom| {
            let emoji = text(find(custom, &[EMOJI_NAME])).map(|name| Emoji { id: fixed(find(custom, &[EMOJI_ID])).map(|id| id.to_string()), name, animated: false });
            let custom = CustomStatus { text: text(find(custom, &[TEXT])).unwrap_or_default(), emoji, expires_at: time(find(custom, &[CUSTOM_EXPIRES_AT])) };
            let shown = (!custom.text.is_empty() || custom.emoji.is_some()) && custom.expires_at.is_none_or(|t| t > now);
            shown.then_some(custom)
        });
        Some(Self { status, until: until.filter(|t| *t > now), custom })
    }
}

// Seconds away before you count as AFK; None when the settings that came don't say.
pub fn afk_timeout(settings: &[u8], partial: bool) -> Option<u32> {
    entries(settings)?;
    if partial && !fields(settings).any(|(n, _)| n == VOICE_AND_VIDEO) {
        return None;
    }
    let set = find(settings, &[VOICE_AND_VIDEO, AFK_TIMEOUT]).and_then(bytes_of);
    Some(match set.map(|value| find(value, &[VALUE])) {
        Some(Some(Field::Varint(secs))) => u32::try_from(secs).unwrap_or(AFK_TIMEOUT_DEFAULT),
        Some(_) => 0,
        None => AFK_TIMEOUT_DEFAULT,
    })
}

fn choose(status: Status, until: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Edit {
    let change = |field, value| Change { path: vec![Step::Message(STATUS_SETTINGS)], field, value };
    let ms = |t: DateTime<Utc>| t.timestamp_millis().max(0) as u64;
    Edit(vec![
        change(STATUS, Some(message(STATUS, &message(VALUE, status_wire(status).as_bytes())))),
        change(EXPIRES_AT, until.map(|t| fixed64_field(EXPIRES_AT, ms(t)))),
        change(CREATED_AT, Some(message(CREATED_AT, &varint_field(VALUE, ms(now))))),
    ])
}

impl Waffle {
    // Your status and its end on the account, where your other devices and the next launch read them.
    // Refused, it goes back to `before`.
    pub(crate) fn save_status(&mut self, chosen: ChosenStatus, before: ChosenStatus, cx: &mut gpui_kit::Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let edit = choose(chosen.0, chosen.1, Utc::now());
        cx.spawn(async move |this, cx| {
            if let Err(e) = super::super::account_sync::write_proto(&this, &client, edit, cx).await {
                eprintln!("[settings] saving your status: {e}");
                this.update(cx, |this, cx| {
                    this.status_refused(chosen, before, cx);
                    this.show_failure("Couldn't change your status. Try again.", cx);
                })
                .ok();
            }
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: i64) -> DateTime<Utc> {
        DateTime::from_timestamp_millis(ms).expect("a valid time")
    }

    #[test]
    fn a_chosen_status_reads_back_with_its_end() {
        let written = choose(Status::Dnd, Some(at(5000)), at(1000)).on(&[]).expect("writes");
        let read = |now| StatusSettings::read(&written, true, at(now)).expect("carries the status");
        assert_eq!((read(1000).status, read(1000).until), (Status::Dnd, Some(at(5000))));
        assert_eq!((read(5000).status, read(5000).until), (Status::Online, None), "past its end");
        let forever = choose(Status::Offline, None, at(1000)).on(&written).expect("writes over it");
        assert_eq!(StatusSettings::read(&forever, true, at(9000)), Some(StatusSettings { status: Status::Offline, until: None, custom: None }));
    }

    #[test]
    fn choosing_a_status_keeps_the_custom_one() {
        let custom = [message(TEXT, b"brb"), fixed64_field(EMOJI_ID, 42), message(EMOJI_NAME, b"bun")].concat();
        let settings = message(STATUS_SETTINGS, &message(CUSTOM, &custom));
        let written = choose(Status::Idle, None, at(1000)).on(&settings).expect("writes");
        let read = StatusSettings::read(&written, true, at(1000)).expect("carries the status");
        let emoji = Emoji { id: Some("42".into()), name: "bun".into(), animated: false };
        assert_eq!((read.status, read.custom), (Status::Idle, Some(CustomStatus { text: "brb".into(), emoji: Some(emoji), expires_at: None })));
    }

    #[test]
    fn other_settings_say_nothing_about_status() {
        let voice = message(VOICE_AND_VIDEO, &message(AFK_TIMEOUT, &varint_field(VALUE, 300)));
        assert_eq!(StatusSettings::read(&voice, true, at(0)), None);
        assert_eq!(StatusSettings::read(&voice, false, at(0)).map(|s| s.status), Some(Status::Online), "a full copy without one is Online");
        assert_eq!(afk_timeout(&voice, true), Some(300));
        assert_eq!(afk_timeout(&message(STATUS_SETTINGS, &[]), true), None);
        assert_eq!(afk_timeout(&message(STATUS_SETTINGS, &[]), false), Some(60));
    }
}
