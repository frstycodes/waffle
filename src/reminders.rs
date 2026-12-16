// Message reminders: Discord's saved messages with a due time. The message menu's Remind Me offers its presets or
// a custom time; a reminder due shows as a toast.
// GAP: reminders made on another device show up after the next connect, and the Inbox's Reminders tab isn't built.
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
    menu::{Entry, item, submenu},
    overlays::backdrop,
    palette,
    ui::{self},
};

const DIALOG_WIDTH: f32 = 400.;
// Reminders further out than this wait for a later connect to arm their timer.
const HORIZON_DAYS: i64 = 7;

#[derive(Clone)]
struct Reminder {
    due: DateTime<Utc>,
    summary: String,
}

#[derive(Default)]
pub(crate) struct Reminders {
    // By message id.
    set: HashMap<String, Reminder>,
    custom: Option<CustomReminder>,
    timer: Option<Task<()>>,
}

impl Reminders {
    pub(crate) fn has(&self, message_id: &str) -> bool {
        self.set.contains_key(message_id)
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
    // Remind Me, or with a reminder already set Mark Complete and Edit Reminder.
    pub(crate) fn reminder_entries(&self, message: &Message) -> Vec<Entry> {
        let set = self.reminders.has(&message.id);
        let mut times: Vec<Entry> = presets(Local::now())
            .into_iter()
            .map(|(_, label, due)| {
                let m = message.clone();
                item(label, move |this, _, cx| this.set_reminder(&m, due.with_timezone(&Utc), cx)).entry()
            })
            .collect();
        let m = message.clone();
        times.push(item("Custom...", move |this, window, cx| this.open_custom_reminder(m.clone(), window, cx)).entry());
        let mut out = Vec::new();
        if set {
            let m = message.clone();
            out.push(item("Mark Complete", move |this, _, cx| this.clear_reminder(&m, cx)).icon(Glyph::Checkmark).entry());
        }
        out.push(submenu(if set { "Edit Reminder" } else { "Remind Me" }, times).icon(Glyph::Clock).entry());
        out
    }

    pub(crate) fn set_reminder(&mut self, message: &Message, due: DateTime<Utc>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let reminder = Reminder { due, summary: crate::p2p::app::summary(message).as_deref().unwrap_or(&message.content).chars().take(100).collect() };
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

    fn clear_reminder(&mut self, message: &Message, cx: &mut Context<Self>) {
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
        cx.spawn(async move |this, cx| {
            let Ok(body) = client.call(Method::GET, "/users/@me/saved-messages?bookmark_ids=true".into(), None).await else { return };
            this.update(cx, |this, cx| {
                this.reminders.set = parse_reminders(&body);
                this.arm_reminders(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity.
        .detach();
    }

    // One timer, for the soonest reminder still ahead and inside the week; it fires, then arms for the next.
    fn arm_reminders(&mut self, cx: &mut Context<Self>) {
        let now = Utc::now();
        let next = self.reminders.set.iter().filter(|(_, r)| r.due > now && r.due < now + Duration::days(HORIZON_DAYS)).min_by_key(|(_, r)| r.due).map(|(id, r)| (id.clone(), r.due));
        self.reminders.timer = next.map(|(id, due)| {
            let wait = (due - now).to_std().unwrap_or_default();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| {
                    if let Some(reminder) = this.reminders.set.get(&id).filter(|r| r.due == due) {
                        let text = if reminder.summary.is_empty() { "Reminder due".to_owned() } else { format!("Reminder: {}", reminder.summary) };
                        this.show_toast(text, cx);
                    }
                    this.arm_reminders(cx);
                })
                .ok();
            })
        });
    }

    fn open_custom_reminder(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        let at = Local::now() + Duration::hours(1);
        let today = Local::now().date_naive();
        let date = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx).disabled_matcher(Matcher::custom(move |d| *d < today));
            state.set_date(at.date_naive(), window, cx);
            state
        });
        let time = cx.new(|cx| {
            let mut state = TimeFieldState::new(window, cx).precision(TimePrecision::Minute).hour_cycle(HourCycle::H12);
            state.set_time(at.time(), window, cx);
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
        let day = custom.date.read(cx).date().start()?;
        let local = Local.from_local_datetime(&day.and_time(custom.time.read(cx).time())).earliest()?;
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

// `reminders` from GET /users/@me/saved-messages: each a `save_data` with the message's ids, a due time and
// Discord's own summary of the message.
fn parse_reminders(body: &Value) -> HashMap<String, Reminder> {
    body["reminders"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let data = &r["save_data"];
            let due = DateTime::parse_from_rfc3339(data["due_at"].as_str()?).ok()?.with_timezone(&Utc);
            let message_id = data["message_id"].as_str()?.to_owned();
            let reminder = Reminder { due, summary: data["message_summary"].as_str().unwrap_or_default().to_owned() };
            Some((message_id, reminder))
        })
        .collect()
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
    fn reads_reminders_from_saved_messages() {
        let body = json!({ "reminders": [
            { "save_data": { "channel_id": "1", "message_id": "2", "due_at": "2026-12-20T09:00:00.000000+00:00", "message_summary": "hello" } },
            { "save_data": { "channel_id": "1", "message_id": "3" } }
        ] });
        let parsed = parse_reminders(&body);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed["2"].summary, "hello");
    }
}
