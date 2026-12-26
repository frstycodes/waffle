//! Messages sent at a time you pick: the + menu's Schedule Message, the bar that says when, and the list of
//! those still waiting, in the Inbox.
use std::cmp::Reverse;

use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone};
use gpui_kit::{Context, Entity, Window, base::CalendarState, component::time_field::TimeFieldState};

use crate::{
    Waffle, attachments,
    discord::{self, LaterMessage, Message},
    icons::Glyph,
    menu::{Entry, item, submenu},
};

mod view;

// Discord takes a time from ten minutes to eight days ahead.
const SOONEST: Duration = Duration::minutes(10);
const LATEST: Duration = Duration::days(8);
// And one already waiting to thirty days after it was made, however often its time is changed.
const LATEST_AFTER_MADE: Duration = Duration::days(30);

/// The time picked for a draft, and the channel whose draft it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Schedule {
    channel_id: String,
    at: DateTime<Local>,
}

#[derive(Default)]
pub(crate) struct Later {
    // None until the Inbox's tab asks for them.
    list: Option<Result<Vec<LaterMessage>, String>>,
    picker: Option<Picker>,
}

impl Later {
    pub(crate) fn close_picker(&mut self) -> bool {
        self.picker.take().is_some()
    }

    fn put(&mut self, message: LaterMessage) {
        let Some(Ok(list)) = &mut self.list else { return };
        list.retain(|m| m.id != message.id);
        list.push(message);
        list.sort_by_key(|m| Reverse(m.at));
    }

    fn take(&mut self, id: &str) {
        if let Some(Ok(list)) = &mut self.list {
            list.retain(|m| m.id != id);
        }
    }
}

// Whose time the dialog sets.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Timed {
    Draft,
    Poll,
    Waiting(Box<LaterMessage>),
}

struct Picker {
    timed: Timed,
    date: Entity<CalendarState>,
    time: Entity<TimeFieldState>,
}

pub(crate) fn problem(at: DateTime<Local>, now: DateTime<Local>) -> Option<&'static str> {
    problem_by(at, now, now + LATEST)
}

// The last time `timed` can go out.
fn last(timed: &Timed, now: DateTime<Local>) -> DateTime<Local> {
    let made = match timed {
        Timed::Waiting(message) => message.id.parse().ok().and_then(|id| DateTime::from_timestamp_millis(crate::requests::snowflake_ms(id) as i64)),
        Timed::Draft | Timed::Poll => None,
    };
    made.map_or(now + LATEST, |made| (now + LATEST).min(made.with_timezone(&Local) + LATEST_AFTER_MADE))
}

fn problem_by(at: DateTime<Local>, now: DateTime<Local>, last: DateTime<Local>) -> Option<&'static str> {
    match at {
        at if at < now + SOONEST => Some("Scheduled time is too soon"),
        at if at > last => Some("Scheduled time is too far away"),
        _ => None,
    }
}

// Discord's presets: nine and one o'clock, today's or tomorrow's once today's is past or too close, then Monday.
pub(crate) fn times(now: DateTime<Local>) -> Vec<(String, DateTime<Local>)> {
    let on = |days: i64, hour: u32| {
        let time = NaiveTime::from_hms_opt(hour, 0, 0).unwrap_or_default();
        Local.from_local_datetime(&(now.date_naive() + Duration::days(days)).and_time(time)).earliest()
    };
    let to_monday = 7 - i64::from(now.weekday().num_days_from_monday());
    let next = |hour: u32, clock: &str| {
        let today = on(0, hour).filter(|at| *at > now + SOONEST).map(|at| (format!("Today at {clock}"), at));
        today.or_else(|| Some((format!("Tomorrow at {clock}"), on(1, hour)?)))
    };
    let monday = on(to_monday, 9).map(|at| ("Monday at 9:00am".to_owned(), at));
    let mut out: Vec<(String, DateTime<Local>)> = [next(9, "9:00am"), next(13, "1:00pm")].into_iter().flatten().collect();
    // On a Sunday, Monday is tomorrow.
    out.extend(monday.filter(|(_, monday)| out.iter().all(|(_, at)| at != monday)));
    out
}

pub(crate) fn clock(at: DateTime<Local>) -> String {
    crate::chat::clock(&at.to_rfc3339())
}

impl Waffle {
    /// The + menu's Schedule Message, with its times.
    pub(crate) fn schedule_entry(&self) -> Entry {
        let mut entries: Vec<Entry> = times(Local::now()).into_iter().map(|(label, at)| item(label, move |this, _, cx| this.schedule_for(at, cx)).entry()).collect();
        entries.push(item("Custom...", |this, window, cx| this.pick_schedule(Timed::Draft, window, cx)).entry());
        submenu("Schedule Message", entries).icon(Glyph::Clock).entry()
    }

    fn schedule_for(&mut self, at: DateTime<Local>, cx: &mut Context<Self>) {
        let Some(channel_id) = self.compose_channel().map(|c| c.id.clone()) else { return };
        self.extras.schedule = Some(Schedule { channel_id, at });
        self.redraw_main(cx);
    }

    /// When the draft in this composer goes out, if a time was picked for it.
    pub(crate) fn scheduled_at(&self) -> Option<DateTime<Local>> {
        let schedule = self.extras.schedule.as_ref()?;
        (schedule.channel_id == self.compose_channel()?.id).then_some(schedule.at)
    }

    /// Enter with a time picked: Discord keeps the message until then. The draft comes back if it's refused.
    pub(crate) fn send_draft_later(&mut self, content: String, options: discord::SendOptions, at: DateTime<Local>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(client), Some(channel)) = (self.client.clone(), self.compose_channel().cloned()) else { return };
        let too_long = content.chars().count() > discord::message_limit(self.my_account.premium_type);
        let blocked = problem(at, Local::now()).or_else(|| too_long.then_some("A scheduled message can't be longer than your message limit. Upload it as a file instead."));
        if let Some(why) = blocked {
            self.send_error = Some(why.into());
            return self.redraw_main(cx);
        }
        self.extras.schedule = None;
        self.hold_up = None;
        self.send_error = None;
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        self.has_draft = false;
        self.drafts.clear(&channel.id);
        self.save_drafts_soon(cx);
        let files = std::mem::take(&mut self.pending_files);
        let uploads: Vec<discord::Upload> = files.iter().map(attachments::PendingFile::upload).collect();
        let reply = self.replying.take();
        let ping = self.reply_ping;
        self.redraw_main(cx);
        cx.spawn(async move |this, cx| {
            let result = client.send_later(&channel.id, &content, &uploads, reply.as_ref().map(|r| (r.id.as_str(), ping)), options, at.to_utc()).await;
            this.update(cx, |this, cx| match result {
                Ok(made) => {
                    for file in &files {
                        this.file_previews.remove(&file.path);
                        attachments::discard(&file.path);
                        attachments::discard(&file.source);
                    }
                    this.scheduled(made, at, cx);
                }
                Err(error) => {
                    this.give_back(&channel.id, &content, files, reply, cx);
                    this.not_scheduled(&error, cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one send, then it ends
        .detach();
    }

    pub(crate) fn scheduled(&mut self, made: Option<LaterMessage>, at: DateTime<Local>, cx: &mut Context<Self>) {
        if let Some(made) = made {
            self.desk.later.put(made);
        }
        self.show_toast(format!("Message scheduled for {} at {}", at.format("%B %-d, %Y"), clock(at)), cx);
    }

    pub(crate) fn not_scheduled(&mut self, error: &discord::SendError, cx: &mut Context<Self>) {
        match error.code {
            Some(discord::TOO_MANY_LATER) => self.later_full(cx),
            _ => self.show_failure(format!("Failed to schedule message. {}", error.text), cx),
        }
    }

    // As many wait as Discord allows: the way on is the list, to cancel one.
    pub(crate) fn later_full(&mut self, cx: &mut Context<Self>) {
        let max = discord::later_limit(self.my_account.premium_type);
        let messages = if max == 1 { "message" } else { "messages" };
        self.confirm("Oops! Limit reached.", format!("You've reached the limit of {max} scheduled {messages}. Cancel one to schedule another."), "Manage Messages", |this, _, cx| {
            this.open_inbox(cx);
            this.set_inbox_tab(crate::inbox::InboxTab::Scheduled, cx);
        }, cx);
        self.set_dialog_cancel("Okay");
        self.set_dialog_plain();
    }

    /// Puts what couldn't be sent back in its box: false, and nothing changes, when something else is being written
    /// there.
    pub(crate) fn give_back(&mut self, channel_id: &str, content: &str, files: Vec<attachments::PendingFile>, reply: Option<Message>, cx: &mut Context<Self>) -> bool {
        let open = self.compose_channel().is_some_and(|c| c.id == channel_id);
        let writing = match open {
            true => !self.composer.read(cx).value().trim().is_empty(),
            false => self.drafts.has(channel_id),
        };
        if writing {
            return false;
        }
        match open {
            true => self.pending_files.extend(files),
            false if files.is_empty() => {}
            false => self.drafts.keep_files(channel_id, files),
        }
        let draft = self.editable(content, cx);
        self.drafts.set(channel_id, crate::drafts::Draft::new(&draft, reply));
        self.save_drafts_soon(cx);
        self.show_draft(channel_id, cx);
        true
    }

    pub(crate) fn fetch_later(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let list = client.later_messages().await;
            this.update(cx, |this, cx| {
                this.desk.later.list = Some(list.map(|mut list| {
                    list.sort_by_key(|m| Reverse(m.at));
                    list
                }));
                cx.notify(); // lint-allow(global-notify): the Inbox is an overlay drawn by the root
            })
            .ok();
        })
        // lint-allow(detached-task): one fetch, then it ends
        .detach();
    }

    fn change_later(&mut self, message: LaterMessage, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.change_later(&message).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.desk.later.put(message);
                        this.show_toast("Scheduled message updated", cx);
                    }
                    Err(error) => this.show_failure(format!("Failed to update message. {error}"), cx),
                }
                cx.notify(); // lint-allow(global-notify): the Inbox is an overlay drawn by the root
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }

    // Send now, or cancel: either way the message leaves the list once Discord agrees.
    fn finish_later(&mut self, id: String, send: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = match send {
                true => client.send_later_now(&id).await,
                false => client.cancel_later(&id).await,
            };
            this.update(cx, |this, cx| {
                match (result, send) {
                    (Ok(()), _) => {
                        this.desk.later.take(&id);
                        this.show_toast(if send { "Message sent." } else { "Successfully canceled the message." }, cx);
                    }
                    (Err(error), true) => this.show_failure(format!("Failed to send scheduled message. {error}"), cx),
                    (Err(error), false) => this.show_failure(format!("Failed to cancel scheduled message. {error}"), cx),
                }
                cx.notify(); // lint-allow(global-notify): the Inbox is an overlay drawn by the root
            })
            .ok();
        })
        // lint-allow(detached-task): one request, then it ends
        .detach();
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    pub(crate) fn demo_later(&mut self, list: Vec<LaterMessage>) {
        self.desk.later.list = Some(Ok(list));
    }

    pub(crate) fn demo_schedule(&mut self, cx: &mut Context<Self>) {
        self.schedule_for(Local::now() + Duration::days(1), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap()
    }

    fn labels(now: DateTime<Local>) -> Vec<String> {
        times(now).into_iter().map(|(label, _)| label).collect()
    }

    #[test]
    fn a_time_must_be_ten_minutes_to_eight_days_away() {
        let now = at(10, 12, 0);
        assert_eq!(problem(at(10, 12, 9), now), Some("Scheduled time is too soon"));
        assert_eq!(problem(at(10, 12, 10), now), None);
        assert_eq!(problem(at(18, 12, 0), now), None);
        assert_eq!(problem(at(18, 12, 1), now), Some("Scheduled time is too far away"));
    }

    #[test]
    fn a_waiting_message_goes_out_within_thirty_days_of_being_made() {
        let now = at(10, 12, 0);
        let made = |ago: i64| {
            let ms = (now - Duration::days(ago)).timestamp_millis() as u64 - 1_420_070_400_000;
            Timed::Waiting(Box::new(LaterMessage { id: (ms << 22).to_string(), channel_id: "3".into(), content: String::new(), flags: 0, at: now.to_utc(), files: Vec::new(), poll: None, state: Default::default() }))
        };
        assert_eq!(last(&made(0), now), now + LATEST);
        assert_eq!(last(&made(28), now), now + Duration::days(2));
        assert_eq!(last(&Timed::Draft, now), now + LATEST);
    }

    #[test]
    fn presets_leave_out_what_has_passed() {
        // 2026-12-15 is a Tuesday, the 20th a Sunday.
        assert_eq!(labels(at(15, 8, 0)), ["Today at 9:00am", "Today at 1:00pm", "Monday at 9:00am"]);
        assert_eq!(labels(at(15, 8, 55)), ["Tomorrow at 9:00am", "Today at 1:00pm", "Monday at 9:00am"]);
        assert_eq!(labels(at(15, 13, 0)), ["Tomorrow at 9:00am", "Tomorrow at 1:00pm", "Monday at 9:00am"]);
        assert_eq!(times(at(15, 13, 0))[2].1.day(), 21);
        assert_eq!(labels(at(20, 20, 0)), ["Tomorrow at 9:00am", "Tomorrow at 1:00pm"]);
    }
}
