// Message reminders: Discord's saved messages with a due time. The message menu's Create Reminder offers its presets or
// a custom time; a reminder due is a desktop notification, or a toast while you're looking at Waffle.
use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone, Timelike, Utc};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, Task, Window,
    base::{CalendarState, Matcher},
    component::time_field::{HourCycle, TimeFieldState, TimePrecision},
    div,
    prelude::*,
};
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{Message, Method},
    icons::Glyph,
    inbox::InboxTab,
    menu::{Entry, item, submenu},
    overlays::backdrop,
    palette,
    toast::ToastAction,
    ui::{self},
};

const DIALOG_WIDTH: f32 = 400.;
// How many of each Discord keeps for an account.
const MAX_BOOKMARKS: usize = 500;
const MAX_REMINDERS: usize = 50;
// The longest the timer sleeps: a computer that slept, or a clock that moved, is noticed within a minute.
const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Clone, Default)]
struct Reminder {
    due: DateTime<Utc>,
    summary: String,
    channel_id: String,
    guild_id: Option<String>,
    // Discord no longer has the message.
    missing: bool,
}

#[derive(Default)]
pub(crate) struct Reminders {
    // By message id.
    set: HashMap<String, Reminder>,
    custom: Option<CustomReminder>,
    timer: Option<Task<()>>,
    // Reminders due up to here have been shown; kept on disk, so a launch shows what came due while closed, once.
    shown: Option<DateTime<Utc>>,
}

impl Reminder {
    // What we know of the message it's about.
    fn message(&self, id: &str) -> Message {
        Message { id: id.to_owned(), channel_id: self.channel_id.clone(), guild_id: self.guild_id.clone(), content: self.summary.clone(), ..Default::default() }
    }
}

// The reminders to show now, soonest first: due since `shown`.
fn due_now(set: &HashMap<String, Reminder>, shown: DateTime<Utc>, now: DateTime<Utc>) -> Vec<Message> {
    let mut due: Vec<_> = set.iter().filter(|(_, r)| r.due > shown && r.due <= now).collect();
    due.sort_by_key(|(id, r)| (r.due, *id));
    due.into_iter().map(|(id, r)| r.message(id)).collect()
}

fn due_text(due: &[Message]) -> Option<String> {
    let first = due.first()?;
    Some(match (due.len(), first.content.is_empty()) {
        (1, true) => "Reminder due".to_owned(),
        (1, false) => format!("Reminder: {}", first.content),
        (n, true) => format!("{n} reminders due"),
        (n, false) => format!("Reminder: {} (and {} more)", first.content, n - 1),
    })
}

fn shown_path() -> Option<std::path::PathBuf> {
    crate::data_dir().map(|dir| dir.join("reminders-shown.txt"))
}

impl Reminders {
    pub(crate) fn has(&self, message_id: &str) -> bool {
        self.set.contains_key(message_id)
    }

    pub(crate) fn count(&self) -> usize {
        self.set.len()
    }

    pub(crate) fn is_missing(&self, message_id: &str) -> bool {
        self.set.get(message_id).is_some_and(|r| r.missing)
    }

    // Each as the message it stands for, what we know of it, the soonest due first.
    pub(crate) fn messages(&self) -> Vec<(DateTime<Utc>, Message)> {
        let mut all: Vec<_> = self.set.iter().map(|(id, r)| (r.due, r.message(id))).collect();
        all.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
        all
    }

    #[cfg(debug_assertions)]
    // Due an hour ago, in one, and in three days.
    pub(crate) fn demo(&mut self, messages: Vec<Message>) {
        let hours = [(-1, false), (1, false), (72, true)];
        self.set = messages.into_iter().zip(hours).map(|(m, (h, missing))| (m.id, Reminder { missing, due: Utc::now() + chrono::Duration::hours(h) + chrono::Duration::minutes(1), summary: m.content, channel_id: m.channel_id, guild_id: m.guild_id })).collect();
    }

    pub(crate) fn close_custom(&mut self) -> bool {
        self.custom.take().is_some()
    }
}

struct CustomReminder {
    message: Message,
    date: Entity<CalendarState>,
    time: Entity<TimeFieldState>,
}

// The five presets of Discord's menu, soonest first, labelled as it labels them.
pub(crate) fn presets(now: DateTime<Local>) -> Vec<(&'static str, String, DateTime<Local>)> {
    let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default();
    let at_nine = |days: i64| Local.from_local_datetime(&(now.date_naive() + Duration::days(days)).and_time(nine)).earliest().unwrap_or(now);
    let (morning, morning_label) = if now.hour() >= 9 { (at_nine(1), "Tomorrow at 9:00am") } else { (at_nine(0), "Today at 9:00am") };
    // Monday of this week while it's still ahead (Sunday, or Monday before nine), else next week's.
    let sunday_based = i64::from(now.weekday().num_days_from_sunday());
    let monday = match sunday_based == 0 || (sunday_based == 1 && now.hour() < 9) {
        true => at_nine(1 - sunday_based),
        false => at_nine(8 - sunday_based),
    };
    vec![
        ("in-30m", "in 30m".into(), now + Duration::minutes(30)),
        ("in-1h", "in 1h".into(), now + Duration::hours(1)),
        ("in-4h", "in 4h".into(), now + Duration::hours(4)),
        ("morning", morning_label.into(), morning),
        ("monday", "Monday at 9:00am".into(), monday),
    ]
}

impl Waffle {
    // Create Reminder, or with a reminder already set Mark Complete and Edit Reminder.
    pub(crate) fn reminder_entries(&self, message: &Message) -> Vec<Entry> {
        let set = self.reminders.has(&message.id);
        let times = self.reminder_times(message);
        let mut out = Vec::new();
        if set {
            let m = message.clone();
            out.push(item("Mark Complete", move |this, _, cx| this.clear_reminder(&m, cx)).icon(Glyph::Checkmark).entry());
        }
        out.push(submenu(if set { "Edit Reminder" } else { "Create Reminder" }, times).icon(Glyph::Clock).entry());
        out
    }

    pub(crate) fn reminder_times(&self, message: &Message) -> Vec<Entry> {
        let mut times: Vec<Entry> = presets(Local::now())
            .into_iter()
            .map(|(_, label, due)| {
                let m = message.clone();
                item(label, move |this, _, cx| this.set_reminder(&m, due.with_timezone(&Utc), cx)).entry()
            })
            .collect();
        let m = message.clone();
        times.push(item("Custom...", move |this, window, cx| this.open_custom_reminder(m.clone(), window, cx)).entry());
        times
    }

    pub(crate) fn set_reminder(&mut self, message: &Message, due: DateTime<Utc>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if !self.reminders.has(&message.id) && self.saved_is_full(true, cx) {
            return;
        }
        let reminder = Reminder { missing: false, due, summary: crate::p2p::app::summary(message).as_deref().unwrap_or(&message.content).chars().take(100).collect(), channel_id: message.channel_id.clone(), guild_id: message.guild_id.clone() };
        let before = self.reminders.set.insert(message.id.clone(), reminder);
        self.arm_reminders(cx);
        self.show_toast("Reminder added.", cx);
        let (path, id) = (format!("/users/@me/saved-messages/{}/{}", message.channel_id, message.id), message.id.clone());
        let body = json!({ "due_at": due.to_rfc3339_opts(chrono::SecondsFormat::Millis, true), "source": "context_menu" });
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(Method::PUT, path, Some(body)).await else { return };
            this.update(cx, |this, cx| {
                match before {
                    Some(before) => this.reminders.set.insert(id, before),
                    None => this.reminders.set.remove(&id),
                };
                this.arm_reminders(cx);
                this.show_toast(error, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }

    pub(crate) fn clear_reminder(&mut self, message: &Message, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let before = self.reminders.set.remove(&message.id);
        self.arm_reminders(cx);
        self.show_toast("Reminder removed.", cx);
        let (path, id) = (format!("/users/@me/saved-messages/{}/{}", message.channel_id, message.id), message.id.clone());
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(Method::DELETE, path, None).await else { return };
            this.update(cx, |this, cx| {
                if let Some(before) = before {
                    this.reminders.set.insert(id, before);
                    this.arm_reminders(cx);
                }
                this.show_toast(error, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }

    // The reminders Discord holds, as the client loads them on connect.
    pub(crate) fn fetch_reminders(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let shown = cx.background_spawn(async { shown_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| Some(DateTime::parse_from_rfc3339(t.trim()).ok()?.with_timezone(&Utc))) });
        cx.spawn(async move |this, cx| {
            let Ok(body) = client.call(Method::GET, "/users/@me/saved-messages?bookmark_ids=true".into(), None).await else { return };
            let shown = shown.await;
            this.update(cx, |this, cx| {
                this.reminders.set = parse_reminders(&body);
                this.reminders.shown = this.reminders.shown.max(shown);
                this.arm_reminders(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity.
        .detach();
    }

    // At Discord's limit of bookmarks or reminders: says so, with a way to the list to clear.
    pub(crate) fn saved_is_full(&mut self, reminder: bool, cx: &mut Context<Self>) -> bool {
        let (held, max, what, tab) = match reminder {
            true => (self.reminders.set.len(), MAX_REMINDERS, "reminders", InboxTab::Reminders),
            false => (self.saved_ids.len(), MAX_BOOKMARKS, "bookmarks", InboxTab::Saved),
        };
        if held < max {
            return false;
        }
        let more = if reminder { "reminders" } else { "messages" };
        let body = format!("You've reached the limit for {what} ({max} total). To add more, please delete a few {more}.");
        self.confirm("Oops! Limit reached.", body, "Manage Messages", move |this, _, cx| {
            this.open_inbox(cx);
            this.set_inbox_tab(tab, cx);
        }, cx);
        self.set_dialog_cancel("Okay");
        true
    }

    // A bookmark or reminder made, changed or taken off, on this device or another. A message is one or the other.
    pub(crate) fn saved_elsewhere(&mut self, data: &Value, gone: bool, cx: &mut Context<Self>) {
        let save = if gone { data } else { &data["save_data"] };
        let Some(id) = save["message_id"].as_str().map(str::to_owned) else { return };
        let reminder = parse_reminder(save).filter(|_| !gone);
        let bookmarked = !gone && reminder.is_none();
        let ids = std::rc::Rc::make_mut(&mut self.saved_ids);
        if bookmarked { ids.insert(id.clone()) } else { ids.remove(&id) };
        if let Some(Some(Ok(list))) = &mut self.saved {
            match crate::discord::parse_message(&data["message"]) {
                Some(message) if bookmarked && !list.iter().any(|m| m.id == id) => list.insert(0, message),
                _ if !bookmarked => list.retain(|m| m.id != id),
                _ => {}
            }
        }
        match reminder {
            Some((id, reminder)) => _ = self.reminders.set.insert(id, reminder),
            None => _ = self.reminders.set.remove(&id),
        }
        self.arm_reminders(cx);
    }

    // Shows what is due, then sleeps towards the soonest reminder still ahead and looks again.
    fn arm_reminders(&mut self, cx: &mut Context<Self>) {
        let now = Utc::now();
        // The first run has nothing on disk: only what comes due from here on.
        let shown = *self.reminders.shown.get_or_insert(now);
        let due = due_now(&self.reminders.set, shown, now);
        if let Some(text) = due_text(&due) {
            self.reminders.shown = Some(now);
            if self.window_active || due.iter().filter(|m| self.notify_reminder(m, cx)).count() == 0 {
                let first = due[0].clone();
                let run = std::rc::Rc::new(move |_: &mut Waffle, cx: &mut Context<Waffle>| jump_to_reminder(first.clone(), cx));
                self.show_toast_action(text, ToastAction { glyph: Glyph::Clock, detail: None, label: "Jump".into(), run }, cx);
            }
            if self.client.is_some() {
                cx.background_spawn(async move { note_shown(now) }).detach(); // lint-allow(detached-task): one small write, then it ends
            }
        }
        let next = self.reminders.set.values().map(|r| r.due).filter(|due| *due > now).min();
        self.reminders.timer = next.map(|due| {
            let wait = (due - now).to_std().unwrap_or_default().min(LONGEST_WAIT);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.arm_reminders(cx)).ok();
            })
        });
    }

    fn open_custom_reminder(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        let at = Local::now() + Duration::hours(1);
        let today = ui::calendar_day(Local::now().date_naive());
        let date = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx).disabled_matcher(Matcher::custom(move |d| *d < today));
            state.set_date(ui::calendar_day(at.date_naive()), window, cx);
            state
        });
        let time = cx.new(|cx| {
            let mut state = TimeFieldState::new(window, cx).precision(TimePrecision::Minute).hour_cycle(HourCycle::H12);
            state.set_time(ui::field_time(at.time()), window, cx);
            state
        });
        // lint-allow(detached-task): the subscription ends when the date picker, held by the dialog, drops
        cx.subscribe(&date, |_, _, _: &gpui_kit::base::CalendarEvent, cx| cx.notify()).detach(); // lint-allow(global-notify): the dialog is drawn by the root's overlays, over every column
        // lint-allow(detached-task): the subscription ends when the time picker, held by the dialog, drops
        cx.subscribe(&time, |_, _, _: &gpui_kit::component::time_field::TimeFieldEvent, cx| cx.notify()).detach(); // lint-allow(global-notify): the dialog is drawn by the root's overlays, over every column
        self.reminders.custom = Some(CustomReminder { message, date, time });
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's overlays, over every column
    }

    fn picked_reminder(&self, cx: &gpui_kit::App) -> Option<DateTime<Utc>> {
        let custom = self.reminders.custom.as_ref()?;
        let day = ui::picked_day(custom.date.read(cx))?;
        let local = Local.from_local_datetime(&day.and_time(ui::picked_time(custom.time.read(cx)))).earliest()?;
        Some(local.with_timezone(&Utc))
    }

    fn save_custom_reminder(&mut self, cx: &mut Context<Self>) {
        let Some(due) = self.picked_reminder(cx).filter(|due| *due > Utc::now()) else { return };
        let Some(custom) = self.reminders.custom.take() else { return };
        self.set_reminder(&custom.message, due, cx);
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's overlays, over every column
    }

    pub(crate) fn reminder_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let custom = self.reminders.custom.as_ref()?;
        let past = self.picked_reminder(cx).is_none_or(|due| due <= Utc::now());
        let title = div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Set Custom Reminder");
        let cancel = ui::Button::new("reminder-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| {
            this.reminders.close_custom();
            cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's overlays, over every column
        }));
        let save = ui::Button::new("reminder-save").disabled(past).child("Set Reminder").on_click(cx.listener(|this, _, _, cx| this.save_custom_reminder(cx)));
        let body = ui::DialogContent::new()
            .child(title)
            .child(ui::Field::new("Date", cx).child(ui::DatePicker::date("reminder-date", &custom.date, past, window, cx)))
            .child(ui::Field::new("Time", cx).child(ui::DatePicker::time("reminder-time", &custom.time, past, window, cx)))
            .child(ui::row().gap_2().justify_end().child(cancel).child(save));
        Some(ui::Dialog::modal(backdrop("reminder-backdrop", cx), ui::Dialog::new("reminder-dialog", DIALOG_WIDTH, body, window, cx), cx))
    }
}

// A toast's button has no window to hand on, so the jump asks for Waffle's.
fn jump_to_reminder(message: Message, cx: &mut Context<Waffle>) {
    cx.spawn(async move |this, cx| {
        let Ok(window) = this.update(cx, |this, _| this.main_window) else { return };
        window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.open_message(message.guild_id.clone(), &message.channel_id, message.id.clone(), window, cx)).ok()).ok();
    })
    // lint-allow(detached-task): one jump, then it ends
    .detach();
}

// `reminders` from GET /users/@me/saved-messages: each a `save_data` with the message's ids, a due time and
// Discord's own summary of the message.
fn parse_reminders(body: &Value) -> HashMap<String, Reminder> {
    body["reminders"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let (id, reminder) = parse_reminder(&r["save_data"])?;
            Some((id, Reminder { missing: r.get("message").is_some_and(Value::is_null), ..reminder }))
        })
        .collect()
}

// One `save_data`; None for a bookmark, which has no due time.
fn parse_reminder(data: &Value) -> Option<(String, Reminder)> {
    let due = DateTime::parse_from_rfc3339(data["due_at"].as_str()?).ok()?.with_timezone(&Utc);
    let reminder = Reminder {
        due,
        summary: data["message_summary"].as_str().unwrap_or_default().to_owned(),
        channel_id: data["channel_id"].as_str().unwrap_or_default().to_owned(),
        guild_id: data["guild_id"].as_str().map(str::to_owned),
        missing: false,
    };
    Some((data["message_id"].as_str()?.to_owned(), reminder))
}

fn note_shown(now: DateTime<Utc>) {
    if let Some(path) = shown_path()
        && let Err(error) = std::fs::write(path, now.to_rfc3339())
    {
        eprintln!("reminders: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, hour: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, day, hour, 30, 0).unwrap()
    }

    fn labels(now: DateTime<Local>) -> (String, DateTime<Local>, DateTime<Local>) {
        let p = presets(now);
        (p[3].1.clone(), p[3].2, p[4].2)
    }

    #[test]
    fn nine_o_clock_is_today_until_it_has_passed() {
        let (label, due, _) = labels(at(15, 8));
        assert_eq!((label.as_str(), due.day(), due.hour()), ("Today at 9:00am", 15, 9));
        let (label, due, _) = labels(at(15, 9));
        assert_eq!((label.as_str(), due.day()), ("Tomorrow at 9:00am", 16));
    }

    #[test]
    fn monday_is_the_next_one() {
        // 2026-12-15 is a Tuesday: next Monday is the 21st.
        assert_eq!(labels(at(15, 12)).2.day(), 21);
        // Sunday the 20th: tomorrow.
        assert_eq!(labels(at(20, 12)).2.day(), 21);
        // Monday the 21st before nine: today; after: the 28th.
        assert_eq!(labels(at(21, 8)).2.day(), 21);
        assert_eq!(labels(at(21, 10)).2.day(), 28);
    }

    #[test]
    fn everything_due_since_the_last_look_shows_once() {
        let now = at(15, 12).with_timezone(&Utc);
        let reminder = |minutes: i64, summary: &str| Reminder { due: now + Duration::minutes(minutes), summary: summary.into(), ..Default::default() };
        let set: HashMap<String, Reminder> = [("a", reminder(-90, "old")), ("b", reminder(0, "tea")), ("c", reminder(0, "call")), ("d", reminder(5, "later"))].map(|(id, r)| (id.to_owned(), r)).into();
        let due = due_now(&set, now - Duration::hours(1), now);
        assert_eq!(due.len(), 2, "two at the same minute, not the one shown before");
        assert!(due_text(&due).unwrap().ends_with("(and 1 more)"));
        assert!(due_now(&set, now, now).is_empty());
        assert_eq!(due_text(&[]), None);
    }

    #[test]
    fn a_bookmark_is_not_a_reminder() {
        assert!(parse_reminder(&json!({ "channel_id": "1", "message_id": "2", "due_at": null })).is_none());
        let (id, reminder) = parse_reminder(&json!({ "channel_id": "1", "message_id": "2", "due_at": "2026-12-20T09:00:00+00:00", "guild_id": 0 })).unwrap();
        assert_eq!((id.as_str(), reminder.guild_id), ("2", None));
    }

    #[test]
    fn reads_reminders_from_saved_messages() {
        let body = json!({ "reminders": [
            { "save_data": { "channel_id": "1", "message_id": "2", "due_at": "2026-12-20T09:00:00.000000+00:00", "message_summary": "hello" } },
            { "save_data": { "channel_id": "1", "message_id": "3" } }
        ] });
        let parsed = parse_reminders(&body);
        assert_eq!(parsed.len(), 1);
        assert_eq!((parsed["2"].summary.as_str(), parsed["2"].channel_id.as_str()), ("hello", "1"));
    }
}
