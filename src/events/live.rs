// What Discord tells us about events as it happens: one changing, someone answering, one starting, and which of them
// you've seen.
use super::*;
use crate::discord::{EventAnswer, GUILD_EVENT_READS, ReadState, VIEW_CHANNEL};

fn snowflake(id: &str) -> u64 {
    id.parse().unwrap_or(0)
}

// The newest event in a list, by id: what the Events row is read up to.
fn newest<'a>(events: impl Iterator<Item = &'a ScheduledEvent>) -> u64 {
    events.map(|e| snowflake(&e.id)).max().unwrap_or(0)
}

// How an answer moves an event's count and your own answers. A date's answer is a change on top of the series'.
fn apply_answer(event: &mut ScheduledEvent, answer: &EventAnswer, mine: bool, rsvps: &mut HashMap<OccurrenceKey, bool>, counts: &mut HashMap<OccurrenceKey, i64>) {
    let Some(exception) = &answer.exception_id else {
        // Our own Interested echoes back after the optimistic toggle already counted it.
        if mine && event.me_interested == answer.added {
            return;
        }
        event.interested = if answer.added { event.interested + 1 } else { event.interested.saturating_sub(1) };
        if mine {
            event.me_interested = answer.added;
        }
        return;
    };
    let key = (event.id.clone(), exception.clone());
    if mine {
        match answer.added {
            true => rsvps.insert(key, answer.interested),
            false => rsvps.remove(&key),
        };
        return;
    }
    let by = if answer.interested == answer.added { 1 } else { -1 };
    *counts.entry(key).or_default() += by;
}

// "Your event is starting": what the notification says and where a click goes; none when you can't join it.
fn start_notice(event: &ScheduledEvent, guild: &Guild, me: &str, host: &str) -> Option<(String, String, String)> {
    let title = format!("Your event is starting in {}", guild.name);
    let Some(channel) = event.channel_id.as_deref() else { return Some((title, format!("\"{}\". Join in!", event.name), event_link(event))) };
    let channel = guild.channel(channel)?;
    let needs = VIEW_CHANNEL | perm::CONNECT;
    (guild.channel_permissions(me, channel) & needs == needs).then(|| (title, format!("\"{}\" with {host}. Join in!", event.name), crate::notify::join_link(&event.guild_id, &channel.id)))
}

impl Waffle {
    pub(crate) fn on_scheduled_event(&mut self, event: ScheduledEvent) {
        let mine = event.creator_id.as_deref() == Some(self.my_id());
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == event.guild_id) else { return };
        match guild.events.iter_mut().find(|e| e.id == event.id) {
            // Updates carry neither the counts nor our own Interested: keep what we know.
            Some(existing) => *existing = ScheduledEvent { interested: existing.interested, me_interested: existing.me_interested, creator: event.creator.clone().or(existing.creator.take()), ..event },
            None => {
                let (guild_id, id) = (event.guild_id.clone(), snowflake(&event.id));
                let known = newest(guild.events.iter());
                guild.events.push(event);
                // With no read state from Discord, what was there before this one counts as seen.
                self.event_reads.entry(guild_id.clone()).or_insert_with(|| ReadState { last_read: known, ..Default::default() });
                // Making one, or having the list open, reads up to it.
                if mine || self.events.list.as_deref() == Some(guild_id.as_str()) {
                    self.event_reads.entry(guild_id).or_default().last_read = id;
                }
            }
        }
    }

    pub(crate) fn on_event_answer(&mut self, answer: &EventAnswer) {
        let mine = self.me.as_ref().is_some_and(|me| me.id == answer.user_id);
        let event = self.guilds.iter_mut().filter(|g| g.id == answer.guild_id).flat_map(|g| g.events.iter_mut()).find(|e| e.id == answer.event_id);
        let Some(event) = event else { return };
        apply_answer(event, answer, mine, &mut self.events.rsvps, &mut self.events.date_counts);
    }

    // Discord marks the update that says an event you follow began.
    pub(crate) fn on_event_starting(&self, event: &ScheduledEvent, host_id: Option<&str>, cx: &gpui_kit::App) {
        let quiet = self.my_status == discord::Status::Dnd || self.account_settings.quiet_mode;
        if quiet || !self.prefs.desktop_notifications || self.call.as_ref().is_some_and(|c| Some(&c.channel.id) == event.channel_id.as_ref()) {
            return;
        }
        let Some(guild) = self.event_guild(&event.guild_id) else { return };
        let host = host_id.or(event.creator_id.as_deref()).map(|id| self.user_name(id, cx)).unwrap_or_else(|| guild.name.clone());
        if let Some((title, body, link)) = start_notice(event, guild, self.my_id(), &host) {
            crate::notify::post(&title, &body, link);
        }
    }

    // Unread and mentions on the Events row; nothing while new events are muted.
    pub(crate) fn events_unread(&self, guild: &Guild) -> (bool, u32) {
        if self.settings_for(&guild.id).mute_scheduled_events {
            return (false, 0);
        }
        // A server Discord sent no read state for has never had its events opened here: only what's come since counts.
        let Some(read) = self.event_reads.get(&guild.id) else { return (false, 0) };
        let me = self.my_id();
        let unread = newest(listed(guild, me).into_iter().filter(|e| e.upcoming())) > read.last_read;
        (unread, if unread { read.mentions } else { 0 })
    }

    pub(super) fn is_new_event(&self, event: &ScheduledEvent) -> bool {
        self.events.new_since.is_some_and(|since| snowflake(&event.id) > since) && event.creator_id.as_deref() != Some(self.my_id())
    }

    // Reads the server's events up to the newest one, here and on your other devices.
    pub(crate) fn ack_events(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(newest) = self.event_guild(guild_id).map(|g| newest(g.events.iter())).filter(|id| *id > 0) else { return };
        let read = self.event_reads.entry(guild_id.to_owned()).or_default();
        if read.last_read >= newest && read.mentions == 0 {
            return;
        }
        *read = ReadState { last_read: newest, mentions: 0 };
        self.rest(Method::POST, format!("/guilds/{guild_id}/ack/{GUILD_EVENT_READS}/{newest}"), Some(json!({})), |_, _| {}, cx);
    }

    // The Events row's own menu.
    pub(super) fn events_row_menu(&self, guild_id: &str) -> Vec<Entry> {
        let Some(guild) = self.event_guild(guild_id) else { return Vec::new() };
        let muted = self.settings_for(guild_id).mute_scheduled_events;
        let (gid, gid2) = (guild_id.to_owned(), guild_id.to_owned());
        let read = item("Mark As Read", move |this, _, cx| this.ack_events(&gid, cx)).icon(Glyph::Checks);
        vec![
            if self.events_unread(guild).0 { read } else { read.disabled() }.entry(),
            Entry::Separator,
            item("Mute New Events", move |this, _, cx| this.patch_guild_settings(gid2.clone(), json!({ "mute_scheduled_events": !muted }), cx)).checked(muted).entry(),
        ]
    }

    pub(super) fn open_events_row_menu(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_live_menu(window.mouse_position(), move |this, _| this.events_row_menu(&guild_id), cx);
    }

    // How many are interested in one date: the series' count and what that date's own answers change.
    pub(super) fn date_interested(&self, event: &ScheduledEvent, recurrence_id: &str) -> u32 {
        let change = self.events.date_counts.get(&(event.id.clone(), recurrence_id.to_owned())).copied().unwrap_or(0);
        (i64::from(event.interested) + change).max(0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{event_reads, parse_event_answer};

    fn event() -> ScheduledEvent {
        ScheduledEvent { id: "42".into(), guild_id: "1".into(), name: "Movie night".into(), interested: 3, ..Default::default() }
    }

    #[test]
    fn an_answer_on_one_date_leaves_the_series_alone() {
        let d = json!({ "guild_id": "1", "guild_scheduled_event_id": "42", "user_id": "me", "guild_scheduled_event_exception_id": "9", "response": 1 });
        let (mut event, mut rsvps, mut counts) = (event(), HashMap::new(), HashMap::new());
        apply_answer(&mut event, &parse_event_answer(&d, true), true, &mut rsvps, &mut counts);
        assert_eq!((event.me_interested, event.interested), (false, 3));
        assert_eq!(rsvps.get(&("42".to_owned(), "9".to_owned())), Some(&true));
        apply_answer(&mut event, &parse_event_answer(&d, false), true, &mut rsvps, &mut counts);
        assert!(rsvps.is_empty());

        let out = json!({ "guild_id": "1", "guild_scheduled_event_id": "42", "user_id": "x", "guild_scheduled_event_exception_id": "9", "response": 0 });
        apply_answer(&mut event, &parse_event_answer(&out, true), false, &mut rsvps, &mut counts);
        assert_eq!((event.interested, counts[&("42".to_owned(), "9".to_owned())]), (3, -1));
    }

    #[test]
    fn an_answer_on_the_event_counts_once() {
        let d = json!({ "guild_id": "1", "guild_scheduled_event_id": "42", "user_id": "me" });
        let (mut event, mut rsvps, mut counts) = (ScheduledEvent { me_interested: true, ..event() }, HashMap::new(), HashMap::new());
        apply_answer(&mut event, &parse_event_answer(&d, true), true, &mut rsvps, &mut counts);
        assert_eq!(event.interested, 3, "our own echo");
        apply_answer(&mut event, &parse_event_answer(&d, true), false, &mut rsvps, &mut counts);
        assert_eq!(event.interested, 4);
    }

    #[test]
    fn event_reads_are_told_from_channel_reads() {
        let entries = vec![json!({ "id": "1", "last_message_id": "5" }), json!({ "id": "1", "read_state_type": 1, "last_acked_id": "77", "badge_count": 2 })];
        let reads = event_reads(Some(&entries));
        assert_eq!(reads.len(), 1);
        assert_eq!((reads[0].0.as_str(), reads[0].1.last_read, reads[0].1.mentions), ("1", 77, 2));
    }

    #[test]
    fn a_starting_event_says_who_hosts_it_and_an_outside_one_only_its_name() {
        let guild = Guild { id: "1".into(), name: "Night Owls".into(), ..Default::default() };
        let mut e = ScheduledEvent { location: Some("The park".into()), entity_type: ScheduledEvent::EXTERNAL, ..event() };
        let (title, body, link) = start_notice(&e, &guild, "me", "kiwi").expect("an outside event always notifies");
        assert_eq!((title.as_str(), body.as_str(), link.as_str()), ("Your event is starting in Night Owls", "\"Movie night\". Join in!", "https://discord.com/events/1/42"));
        let stage = crate::discord::parse_channel(&json!({ "id": "5", "type": 13, "name": "stage" }), "1").expect("a channel");
        let open = Guild { channels: vec![stage], ..guild.clone() };
        e.channel_id = Some("5".into());
        assert_eq!(start_notice(&e, &open, "me", "kiwi").map(|n| (n.1, n.2)), Some(("\"Movie night\" with kiwi. Join in!".into(), "waffle:join/1/5".into())), "a click joins");
        e.channel_id = Some("gone".into());
        assert_eq!(start_notice(&e, &guild, "me", "kiwi"), None);
    }
}
