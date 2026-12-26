// How often you use each emoji, synced through Discord's user settings: settings-proto type 2
// (FrecencyUserSettings), field 6 `emoji_frecency` for messages and 13 `emoji_reaction_frecency` for
// reactions, each an EmojiFrecency whose field 1 maps an
// emoji key to a FrecencyItem { total_uses: 1 uint32, recent_uses: 2 packed uint64 (unix ms),
// frecency: 3, score: 4 }. Schema read from Discord's web client (2026-11-21).
use base64::{Engine, engine::general_purpose::STANDARD};

use std::collections::HashMap;

use gpui_kit::Context;

use crate::{Waffle, discord::Emoji};

pub const SETTINGS_TYPE: u8 = 2;
// Discord keeps no more than this many emoji in a list.
const MOST: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Messages,
    Reactions,
}

impl List {
    fn field(self) -> u64 {
        match self {
            List::Messages => 6,
            List::Reactions => 13,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub key: String,
    pub total: u32,
    // Unix milliseconds, oldest first.
    pub recent: Vec<u64>,
}

// What this session knows of the account's lists on Discord. Nothing is sent until it has been read, since what
// is sent replaces it.
#[derive(Default)]
pub struct Synced {
    messages: Known,
    reactions: Known,
}

#[derive(Default)]
struct Known {
    save_pending: bool,
    read: Option<Theirs>,
}

impl Synced {
    fn of(&mut self, list: List) -> &mut Known {
        match list {
            List::Messages => &mut self.messages,
            List::Reactions => &mut self.reactions,
        }
    }
}

struct Theirs {
    account: String,
    // Uses of emoji this device can't show (a server you left, a name it doesn't know): sent back as they came.
    kept: Vec<Use>,
    // Discord's own key for an emoji where ours differs. lint-allow(unbounded-growth): built whole from one list
    names: HashMap<String, String>,
}

type Used = (Emoji, u32, Vec<i64>);

// Discord's list as this device's uses, and what has to go back with them.
fn read(account: String, uses: Vec<Use>, custom: impl Fn(&str) -> Option<Emoji>) -> (Vec<Used>, Theirs) {
    let mut theirs = Theirs { account, kept: Vec::new(), names: HashMap::new() };
    let mut used = Vec::new();
    for u in uses {
        let Some(emoji) = emoji(&u.key, &custom) else {
            theirs.kept.push(u);
            continue;
        };
        if let Some(ours) = key(&emoji).filter(|ours| *ours != u.key) {
            theirs.names.insert(ours, u.key.clone());
        }
        used.push((emoji, u.total, u.recent.iter().map(|ms| (*ms / 1000) as i64).collect()));
    }
    (used, theirs)
}

impl Theirs {
    // This device's uses under Discord's keys, and the ones it couldn't show.
    fn all(&self, uses: Vec<Used>) -> Vec<Use> {
        let mut out: Vec<Use> = uses
            .into_iter()
            .filter_map(|(emoji, total, recent)| {
                let key = key(&emoji)?;
                Some(Use { key: self.names.get(&key).cloned().unwrap_or(key), total, recent: recent.into_iter().map(|s| s as u64 * 1000).collect() })
            })
            .collect();
        let missing: Vec<Use> = self.kept.iter().filter(|k| !out.iter().any(|u| u.key == k.key)).cloned().collect();
        out.extend(missing);
        if out.len() > MOST {
            out.sort_by_key(|u| std::cmp::Reverse(u.recent.last().copied()));
            out.truncate(MOST);
        }
        out
    }
}

impl Waffle {
    // Your emoji's uses from Discord, merged into this device's.
    pub(crate) fn load_emoji_frecency(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(account)) = (self.client.clone(), self.me.as_ref().map(|me| me.id.clone())) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(settings) = client.settings_proto(SETTINGS_TYPE).await else { return };
            this.update(cx, |this, cx| {
                this.favorites_changed(&settings, false, cx);
                this.note_frequent_places(&settings, cx);
            })
            .ok();
            let (Some(sent), Some(reacted)) = (decode(&settings, List::Messages), decode(&settings, List::Reactions)) else { return };
            this.update(cx, |this, cx| {
                if this.me.as_ref().is_none_or(|me| me.id != account) {
                    return;
                }
                let custom = |id: &str| this.guilds.iter().flat_map(|g| g.emojis.iter()).find(|e| e.id.as_deref() == Some(id)).cloned();
                let (sent, their_sent) = read(account.clone(), sent, custom);
                let (reacted, their_reacted) = read(account.clone(), reacted, custom);
                this.frecency.messages.read = Some(their_sent);
                this.frecency.reactions.read = Some(their_reacted);
                this.update_prefs(cx, |p| {
                    if p.emoji_account.as_ref().is_some_and(|of| *of != account) {
                        p.emoji_uses.clear();
                        p.emoji_times.clear();
                        p.extras.message_emojis.clear();
                    }
                    p.emoji_account = Some(account);
                    p.merge_emoji_uses(reacted);
                    p.extras.message_emojis.merge(sent);
                });
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    /// Counts the emoji in a message you sent.
    pub(crate) fn record_sent_emoji(&mut self, content: &str, cx: &mut Context<Self>) {
        let found = crate::settings::emoji_uses::emojis_in(content);
        if found.is_empty() {
            return;
        }
        let now = chrono::Utc::now().timestamp();
        self.update_prefs(cx, |p| found.iter().for_each(|emoji| p.extras.message_emojis.record(emoji, now)));
        self.save_emoji_frecency(List::Messages, cx);
    }

    // This device's uses for one list, as Discord's are read.
    fn emoji_used(&self, list: List) -> Vec<Used> {
        match list {
            List::Messages => self.prefs.extras.message_emojis.all().map(|t| (t.emoji.clone(), t.total, t.recent.clone())).collect(),
            List::Reactions => {
                let times = |emoji: &Emoji| self.prefs.emoji_times.iter().find(|(e, _)| e == emoji).map(|(_, t)| t.clone()).unwrap_or_default();
                self.prefs.emoji_uses.iter().map(|(emoji, total)| (emoji.clone(), *total, times(emoji))).collect()
            }
        }
    }

    // Sends one of this account's lists to Discord a moment after the last use.
    pub(crate) fn save_emoji_frecency(&mut self, list: List, cx: &mut Context<Self>) {
        const DELAY: std::time::Duration = std::time::Duration::from_secs(5);
        if std::mem::replace(&mut self.frecency.of(list).save_pending, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DELAY).await;
            let Ok(Some((client, settings))) = this.update(cx, |this, cx| {
                this.frecency.of(list).save_pending = false;
                let me = this.me.as_ref()?.id.clone();
                let used = this.emoji_used(list);
                let Some(theirs) = this.frecency.of(list).read.as_ref().filter(|t| t.account == me) else {
                    // Reading it failed at sign-in: read it now, so the next use can be saved.
                    this.load_emoji_frecency(cx);
                    return None;
                };
                let settings = encode(&theirs.all(used), list);
                Some((this.client.clone()?, settings))
            }) else {
                return;
            };
            if let Err(e) = client.patch_settings_proto(SETTINGS_TYPE, settings).await {
                eprintln!("frecency: save failed: {e}");
            }
        })
        .detach(); // lint-allow(detached-task): a one-shot sync that ends when the request returns, holding a WeakEntity
    }
}

// None when the settings can't be read; empty when the account has no such list yet.
pub fn decode(settings: &str, list: List) -> Option<Vec<Use>> {
    let bytes = STANDARD.decode(settings).ok()?;
    let Some(frecency) = fields(&bytes)?.into_iter().find(|(n, _)| *n == list.field()).and_then(|(_, v)| v.bytes()) else { return Some(Vec::new()) };
    let mut out = Vec::new();
    for (n, entry) in fields(frecency)? {
        let Some(entry) = entry.bytes().filter(|_| n == 1) else { continue };
        let (mut key, mut item) = (None, None);
        for (n, v) in fields(entry)? {
            match n {
                1 => key = v.bytes().and_then(|b| String::from_utf8(b.to_vec()).ok()),
                2 => item = v.bytes(),
                _ => {}
            }
        }
        let (Some(key), Some(item)) = (key, item) else { continue };
        let mut found = Use { key, total: 0, recent: Vec::new() };
        for (n, v) in fields(item)? {
            match (n, v) {
                (1, Value::Varint(total)) => found.total = total as u32,
                (2, Value::Bytes(packed)) => found.recent.extend(varints(packed)?),
                (2, Value::Varint(at)) => found.recent.push(at),
                _ => {}
            }
        }
        out.push(found);
    }
    Some(out)
}

// A FrecencyUserSettings carrying only that list, for PATCH: the server merges it over the rest.
pub fn encode(uses: &[Use], list: List) -> String {
    let mut map = Vec::new();
    for u in uses {
        let mut item = Vec::new();
        if u.total > 0 {
            tag(&mut item, 1, 0);
            varint(&mut item, u64::from(u.total));
        }
        if !u.recent.is_empty() {
            let mut packed = Vec::new();
            for at in &u.recent {
                varint(&mut packed, *at);
            }
            bytes_field(&mut item, 2, &packed);
        }
        let mut entry = Vec::new();
        bytes_field(&mut entry, 1, u.key.as_bytes());
        bytes_field(&mut entry, 2, &item);
        bytes_field(&mut map, 1, &entry);
    }
    let mut out = Vec::new();
    bytes_field(&mut out, list.field(), &map);
    STANDARD.encode(out)
}

// Discord keys a custom emoji by its id and a Unicode one by its name ("thumbsup", "100").
// Not verified: Discord's emoji names come from its own table, which isn't in the downloaded bundle;
// they match gemoji's word shortcodes ("thumbsup" over "+1"), so the first of those stands in.
pub fn key(emoji: &Emoji) -> Option<String> {
    if let Some(id) = &emoji.id {
        return Some(id.clone());
    }
    let found = emojis::get(&emoji.name)?;
    found.shortcodes().find(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(str::to_owned)
}

// `custom` finds a server emoji by id. Names come first: "100" is one.
pub fn emoji(key: &str, custom: impl Fn(&str) -> Option<Emoji>) -> Option<Emoji> {
    emojis::get_by_shortcode(key).map(|e| Emoji::unicode(e.as_str())).or_else(|| custom(key))
}

enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

impl<'a> Value<'a> {
    fn bytes(self) -> Option<&'a [u8]> {
        match self {
            Value::Bytes(b) => Some(b),
            Value::Varint(_) => None,
        }
    }
}

// Top-level fields of a message; fixed-width ones are skipped. None if malformed.
fn fields(mut buf: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let head = read_varint(&mut buf)?;
        let (number, wire) = (head >> 3, head & 7);
        match wire {
            0 => out.push((number, Value::Varint(read_varint(&mut buf)?))),
            1 => buf = buf.get(8..)?,
            2 => {
                let len = usize::try_from(read_varint(&mut buf)?).ok()?;
                out.push((number, Value::Bytes(buf.get(..len)?)));
                buf = &buf[len..];
            }
            5 => buf = buf.get(4..)?,
            _ => return None,
        }
    }
    Some(out)
}

fn varints(mut buf: &[u8]) -> Option<Vec<u64>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        out.push(read_varint(&mut buf)?);
    }
    Some(out)
}

fn read_varint(buf: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = buf.split_first()?;
        *buf = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn tag(out: &mut Vec<u8>, number: u64, wire: u64) {
    varint(out, number << 3 | wire);
}

fn bytes_field(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    tag(out, number, 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_skips_other_fields() {
        let uses = vec![Use { key: "thumbsup".into(), total: 7, recent: vec![1_700_000_000_000, 1_700_000_100_000] }, Use { key: "1234".into(), total: 1, recent: vec![5] }];
        let encoded = encode(&uses, List::Reactions);
        assert_eq!(decode(&encoded, List::Reactions), Some(uses.clone()));
        assert_eq!(decode(&encoded, List::Messages), Some(Vec::new()), "the two lists stay apart");
        // Another field before ours is ignored.
        let mut raw = Vec::new();
        bytes_field(&mut raw, 6, &[8, 1]);
        raw.extend(STANDARD.decode(&encoded).unwrap());
        assert_eq!(decode(&STANDARD.encode(raw), List::Reactions), Some(uses));
    }

    #[test]
    fn what_this_device_cannot_show_goes_back_unchanged() {
        let of = |key: &str| Use { key: key.into(), total: 3, recent: vec![1_700_000_000_000] };
        let list = vec![of("100"), of("+1"), of("998877665544332211"), of("no_such_name")];
        let (used, theirs) = read("me".into(), decode(&encode(&list, List::Reactions), List::Reactions).unwrap(), |_| None);
        assert_eq!(used.iter().map(|(e, ..)| e.name.as_str()).collect::<Vec<_>>(), ["💯", "👍"]);
        assert_eq!(theirs.all(used), list);
    }

    #[test]
    fn a_long_list_keeps_what_was_used_last() {
        let kept = (0..MOST as u64 + 5).map(|at| Use { key: format!("no_such_name_{at}"), total: 1, recent: vec![at] }).collect();
        let all = Theirs { account: "me".into(), kept, names: HashMap::new() }.all(Vec::new());
        assert_eq!((all.len(), all[0].recent[0], all[MOST - 1].recent[0]), (MOST, MOST as u64 + 4, 5));
    }

    #[test]
    fn keys_use_discord_names() {
        assert_eq!(key(&Emoji::unicode("👍")).as_deref(), Some("thumbsup"));
        assert_eq!(key(&Emoji { id: Some("42".into()), name: "blob".into(), animated: false }).as_deref(), Some("42"));
        assert_eq!(emoji("thumbsup", |_| None), Some(Emoji::unicode("👍")));
    }
}
