//! The mute and notification rows of the channel, thread, server and DM menus.
use super::{settings::{inherited_level, resolved_level}, *};
use crate::{discord::{GuildSettings, STAGE_TYPE, channel_flag}, thread_state::Asked};

// Discord's mute lengths (seconds; -1 is "until I turn it back on").
pub(crate) const MUTE_FOR: [(&str, i64); 6] =
    [("For 15 Minutes", 900), ("For 1 Hour", 3600), ("For 3 Hours", 10_800), ("For 8 Hours", 28_800), ("For 24 Hours", 86_400), ("Until I turn it back on", FOREVER)];
const FOREVER: i64 = -1;

const LEVELS: [(&str, u8); 3] = [("All Messages", 0), ("Only @mentions", 1), ("Nothing", 2)];
// A stage has no messages of its own to notify for, only its starting; Discord stores that as "only mentions".
const STAGE_LEVELS: [(&str, u8); 2] = [("All Live Stages", 1), ("Nothing", 2)];

impl Waffle {
    // Mute and its six lengths, or Unmute with when it ends: the same shape for channels and servers. Clicking the
    // row itself mutes until you turn it back on.
    pub(crate) fn mute_entry(&self, label: &str, unmute: &str, muted: bool, end: Option<&str>, apply: impl Fn(&mut Waffle, Value, &mut Context<Waffle>) + Clone + 'static) -> Entry {
        if muted {
            let hint = end.and_then(|e| chrono::DateTime::parse_from_rfc3339(e).ok()).map(|e| format!("Muted until {}", until(e.with_timezone(&chrono::Local), chrono::Local::now())));
            let row = item(unmute.to_owned(), move |this, _, cx| apply(this, json!({ "muted": false }), cx)).icon(Glyph::BellRinging);
            return match hint {
                Some(hint) => row.hint(hint),
                None => row,
            }
            .entry();
        }
        let lengths: Vec<Entry> = MUTE_FOR
            .iter()
            .map(|&(text, seconds)| {
                let apply = apply.clone();
                let row = item(text, move |this, _, cx| apply(this, mute_body(seconds), cx));
                // Each length says when it ends; the menu redraws, so the times stay current.
                let now = chrono::Local::now();
                if seconds > 0 { row.hint(format!("Until {}", until(now + chrono::Duration::seconds(seconds), now))) } else { row }.entry()
            })
            .collect();
        submenu(label.to_owned(), lengths).run(move |this, _, cx| apply(this, mute_body(FOREVER), cx)).icon(Glyph::BellSlash).entry()
    }

    // The levels to pick from, "use the default" first where there's one to fall back on (`inherited`: its words and
    // the level it comes to).
    pub(super) fn notification_radios(&self, levels: &[(&'static str, u8)], current: u8, inherited: Option<(&'static str, u8)>, apply: impl Fn(&mut Waffle, u8, &mut Context<Waffle>) + Clone + 'static) -> Vec<Entry> {
        let level = |label: &'static str, value: u8| {
            let apply = apply.clone();
            item(label, move |this, _, cx| apply(this, value, cx)).radio(current == value)
        };
        let fallback = inherited.map(|(label, value)| level(label, INHERIT).hint(level_label(levels, value)).entry());
        fallback.into_iter().chain(levels.iter().map(|&(label, value)| level(label, value).entry())).collect()
    }

    pub(super) fn server_level_radios(&self, guild_id: &str, settings: &GuildSettings) -> Vec<Entry> {
        let gid = guild_id.to_owned();
        self.notification_radios(&LEVELS, settings.notifications, None, move |this, level, cx| this.patch_guild_settings(gid.clone(), json!({ "message_notifications": level }), cx))
    }

    /// Mute and notification level for one channel: in its right-click menu and behind the header's bell.
    pub(crate) fn channel_notify_entries(&self, channel: &Channel, guild_id: &str) -> Vec<Entry> {
        let settings = self.settings_for(guild_id);
        let mut out = vec![self.channel_mute_entry(channel, guild_id, &settings)];
        if let Some(levels) = self.channel_level_entries(channel, guild_id, &settings) {
            let hint = level_label(levels_of(channel), resolved_level(&settings, channel));
            out.push(submenu("Notification Settings", levels).hint(hint).icon(Glyph::Bell).entry());
        }
        out
    }

    fn channel_mute_entry(&self, channel: &Channel, guild_id: &str, settings: &GuildSettings) -> Entry {
        let end = settings.channels.get(&channel.id).and_then(|c| c.mute_end.as_deref());
        let (gid, cid) = (guild_id.to_owned(), channel.id.clone());
        let category = channel.kind == ChannelKind::Category;
        let (mute, unmute) = if category { ("Mute Category", "Unmute Category") } else { ("Mute Channel", "Unmute Channel") };
        self.mute_entry(mute, unmute, settings.channel_muted(&channel.id), end, move |this, mut body, cx| {
            // Muting a category folds it away too.
            if category && body["muted"] == json!(true) {
                this.folded.insert(cid.clone());
                this.folds_changed(cx);
            }
            body["channel_id"] = json!(cid);
            this.patch_channel_override(gid.clone(), &cid, body, cx);
        })
    }

    // None for a voice channel, which has no levels to pick from.
    fn channel_level_entries(&self, channel: &Channel, guild_id: &str, settings: &GuildSettings) -> Option<Vec<Entry>> {
        if channel.kind == ChannelKind::Voice && channel.raw_type != STAGE_TYPE {
            return None;
        }
        let own = settings.channels.get(&channel.id).map_or(INHERIT, |c| c.notifications);
        let fallback = if channel.parent_id.is_some() { "Use Category Default" } else { "Use Server Default" };
        let (gid, cid) = (guild_id.to_owned(), channel.id.clone());
        let radios = self.notification_radios(levels_of(channel), own, Some((fallback, inherited_level(settings, channel))), move |this, level, cx| {
            this.patch_channel_override(gid.clone(), &cid, json!({ "message_notifications": level }), cx);
        });
        if channel.kind != ChannelKind::Forum {
            return Some(radios);
        }
        let on = notifies_new_posts(settings, channel);
        let flags = new_posts_flags(settings.channel_flags(&channel.id), !on);
        let (gid, cid) = (guild_id.to_owned(), channel.id.clone());
        let created = item("New Posts Created", move |this, _, cx| this.set_channel_flags(gid.clone(), &cid, flags, cx)).checked(on).entry();
        Some([created, Entry::Separator].into_iter().chain(radios).collect())
    }

    // The bell's: Mute Channel, then the levels in the open.
    pub(crate) fn open_notify_menu(&mut self, channel: Channel, guild_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| {
            let settings = this.settings_for(&guild_id);
            let mut out = vec![this.channel_mute_entry(&channel, &guild_id, &settings)];
            if let Some(levels) = this.channel_level_entries(&channel, &guild_id, &settings) {
                out.push(Entry::Separator);
                out.extend(levels);
            }
            out
        }, cx);
    }

    // A thread's own mute and level. Discord takes them from members only, so picking one in a thread you haven't
    // joined joins it first.
    pub(super) fn thread_notify_entries(&self, thread: &Channel, post: bool) -> Vec<Entry> {
        vec![self.thread_mute_entry(thread, post), submenu("Notification Settings", self.thread_level_entries(thread)).icon(Glyph::Bell).entry()]
    }

    /// Mutes a thread for good, or lifts its mute.
    pub(crate) fn mute_thread(&mut self, thread_id: &str, muted: bool, cx: &mut Context<Self>) {
        self.set_thread_member(thread_id, json!({ "muted": muted }), move |meta| (meta.muted, meta.mute_end) = (muted, None), cx);
    }

    fn thread_mute_entry(&self, thread: &Channel, post: bool) -> Entry {
        let meta = thread.thread.clone().unwrap_or_default();
        let id = thread.id.clone();
        let (mute, unmute) = if post { ("Mute Post", "Unmute Post") } else { ("Mute Thread", "Unmute Thread") };
        self.mute_entry(mute, unmute, meta.is_muted(), meta.mute_end.as_deref(), move |this, body, cx| {
            let muted = body["muted"].as_bool().unwrap_or(false);
            let end = body["mute_config"]["end_time"].as_str().map(str::to_owned);
            this.set_thread_member(&id, body, move |meta| (meta.muted, meta.mute_end) = (muted, end.clone()), cx);
        })
    }

    // The level is one of three flag bits; the member's other flag bits are kept.
    fn thread_level_entries(&self, thread: &Channel) -> Vec<Entry> {
        let now = thread.thread.as_ref().map_or(0, |m| m.flags);
        let row = |(label, flag): (&'static str, u64)| {
            let (id, flags) = (thread.id.clone(), (now & !THREAD_LEVELS) | flag);
            item(label, move |this, _, cx| this.set_thread_member(&id, json!({ "flags": flags }), move |meta| meta.flags = flags, cx)).radio(now & flag != 0).entry()
        };
        [("All Messages", 2), ("Only @mentions", 4), ("Nothing", 8)].into_iter().map(row).collect()
    }

    /// Whether a thread tells you nothing: muted, or set to Nothing.
    pub(crate) fn thread_silent(&self, thread: &Channel) -> bool {
        thread.thread.as_ref().is_some_and(|m| m.is_muted() || m.flags & 8 != 0)
    }

    // The bell's in a thread, its levels in the open as a channel's are.
    pub(crate) fn open_thread_notify_menu(&mut self, thread_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| {
            let Some(thread) = this.thread_now(&thread_id) else { return Vec::new() };
            let mute = this.thread_mute_entry(&thread, this.is_post(&thread));
            [mute, Entry::Separator].into_iter().chain(this.thread_level_entries(&thread)).collect()
        }, cx);
    }

    // Our settings in a thread (mute, level), shown at once, joining it first where we haven't.
    fn set_thread_member(&mut self, thread_id: &str, body: Value, change: impl Fn(&mut crate::discord::ThreadMeta) + 'static, cx: &mut Context<Self>) {
        let Some(before) = self.thread_now(thread_id).and_then(|t| t.thread) else { return };
        if !before.joined {
            let id = thread_id.to_owned();
            return self.thread_joined_then(thread_id, true, move |this, cx| this.set_thread_member(&id, body, change, cx), cx);
        }
        self.update_thread(thread_id, |t| t.thread.iter_mut().for_each(&change));
        cx.notify(); // lint-allow(global-notify): a thread's mute shows in the channel list, its own view and the threads panel
        let Some(client) = self.client.clone() else { return };
        let (id, post) = (thread_id.to_owned(), self.thread_now(thread_id).is_some_and(|t| self.is_post(&t)));
        cx.spawn(async move |this, cx| {
            let Err(error) = client.thread_call(Method::PATCH, format!("/channels/{id}/thread-members/@me/settings"), Some(body)).await else { return };
            this.update(cx, |this, cx| {
                this.update_thread(&id, |t| t.thread.iter_mut().for_each(|m| (m.muted, m.mute_end, m.flags) = (before.muted, before.mute_end.clone(), before.flags)));
                this.thread_refused(Asked::Change, post, &error, cx);
                cx.notify(); // lint-allow(global-notify): as above, now that the change is undone
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the one request, and holds only a WeakEntity
        .detach();
    }
}

// The notification level that means "use the default", and a thread member's three level bits.
const INHERIT: u8 = 3;
const THREAD_LEVELS: u64 = 0b1110;

fn levels_of(channel: &Channel) -> &'static [(&'static str, u8)] {
    if channel.raw_type == STAGE_TYPE { &STAGE_LEVELS } else { &LEVELS }
}

fn level_label(levels: &[(&'static str, u8)], level: u8) -> &'static str {
    // A stage under a server that notifies for everything hears about every stage.
    levels.iter().find(|(_, value)| *value == level).or(levels.first()).map_or("", |(label, _)| *label)
}

/// Whether a forum tells you about each new post: its own switch, else a level of All Messages.
pub(crate) fn notifies_new_posts(settings: &GuildSettings, forum: &Channel) -> bool {
    let flags = settings.channel_flags(&forum.id);
    match (flags & channel_flag::NEW_FORUM_THREADS_ON != 0, flags & channel_flag::NEW_FORUM_THREADS_OFF != 0) {
        (true, _) => true,
        (false, true) => false,
        (false, false) => resolved_level(settings, forum) == 0,
    }
}

fn new_posts_flags(flags: u64, on: bool) -> u64 {
    let (set, clear) = match on {
        true => (channel_flag::NEW_FORUM_THREADS_ON, channel_flag::NEW_FORUM_THREADS_OFF),
        false => (channel_flag::NEW_FORUM_THREADS_OFF, channel_flag::NEW_FORUM_THREADS_ON),
    };
    flags & !clear | set
}

// When a mute ends, as a menu says it: "8:56 PM", or "tomorrow at 4:41 AM", or a date further out.
pub(crate) fn until(end: chrono::DateTime<chrono::Local>, now: chrono::DateTime<chrono::Local>) -> String {
    let time = end.format(crate::chat::time_format(false));
    match (end.date_naive() - now.date_naive()).num_days() {
        0 => time.to_string(),
        1 => format!("tomorrow at {time}"),
        _ => format!("{} at {time}", end.format("%b %-d")),
    }
}

// The server menu's own level, as its Notification Settings row says it.
pub(super) fn server_level_label(settings: &GuildSettings) -> &'static str {
    level_label(&LEVELS, settings.notifications)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(kind: u8) -> Channel {
        crate::discord::parse_channel(&json!({ "id": "9", "type": kind }), "g").expect("a channel")
    }

    #[test]
    fn a_stage_offers_live_stages_or_nothing() {
        assert_eq!(levels_of(&channel(STAGE_TYPE)), &STAGE_LEVELS);
        assert_eq!(level_label(&STAGE_LEVELS, 0), "All Live Stages");
        assert_eq!(level_label(levels_of(&channel(0)), 1), "Only @mentions");
    }

    #[test]
    fn a_forums_switch_wins_over_its_level() {
        let forum = channel(15);
        let mut settings = GuildSettings::default();
        assert!(notifies_new_posts(&settings, &forum));
        let off = new_posts_flags(channel_flag::FAVORITED | channel_flag::NEW_FORUM_THREADS_ON, false);
        assert_eq!(off, channel_flag::FAVORITED | channel_flag::NEW_FORUM_THREADS_OFF);
        settings.channels.insert("9".into(), crate::discord::ChannelSettings { flags: off, notifications: 0, ..Default::default() });
        assert!(!notifies_new_posts(&settings, &forum));
    }
}
