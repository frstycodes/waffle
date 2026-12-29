use gpui_kit::{
    AnyElement, AppContext as _, FontWeight, SharedString, StyledText,
    base::{CalendarEvent, Matcher},
    component::time_field::{HourCycle, TimeFieldEvent, TimePrecision},
    div,
    prelude::*,
};

use super::*;
use crate::{
    overlays::backdrop,
    palette,
    ui::{self, OnPress as _, Icon},
};

const DIALOG_WIDTH: f32 = 400.;

impl Waffle {
    /// Over the composer while a time is picked: when the draft goes, and an X that takes the time off.
    pub(crate) fn schedule_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.scheduled_at()?;
        let label = StyledText::new(format!("Scheduling message for {} at {}", at.format("%B %-d"), clock(at)));
        let bar = crate::chat::bar_row(cx)
            .child(div().flex_none().text_color(palette::accent_ink(cx)).child(Icon::new(Glyph::Clock).size(ui::ICON_MD)))
            .child(crate::chat::bar_label(label))
            .child(ui::Button::new("schedule-change").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child("Edit").on_click(cx.listener(|this, _, window, cx| this.pick_schedule(Timed::Draft, window, cx))))
            .child(ui::Button::new("schedule-off").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Cancel").on_click(cx.listener(|this, _, _, cx| {
                this.extras.schedule = None;
                this.redraw_main(cx);
            })));
        Some(bar.into_any_element())
    }

    pub(crate) fn pick_schedule(&mut self, timed: Timed, window: &mut Window, cx: &mut Context<Self>) {
        let now = Local::now();
        let set = match &timed {
            Timed::Waiting(message) => Some(message.at.with_timezone(&Local)),
            Timed::Draft => self.scheduled_at(),
            Timed::Poll => self.poll_time(),
        };
        let start = set.unwrap_or(now + Duration::hours(1));
        let (first, last) = (ui::calendar_day(now.date_naive()), ui::calendar_day(last(&timed, now).date_naive()));
        let date = cx.new(|cx| {
            let mut state = CalendarState::new(window, cx).disabled_matcher(Matcher::custom(move |d| *d < first || *d > last));
            state.set_date(ui::calendar_day(start.date_naive()), window, cx);
            state
        });
        let time = cx.new(|cx| {
            let mut state = TimeFieldState::new(window, cx).precision(TimePrecision::Minute).hour_cycle(HourCycle::H12);
            state.set_time(ui::field_time(start.time()), window, cx);
            state
        });
        // lint-allow(detached-task): the subscription ends when the date picker, held by the dialog, drops
        cx.subscribe(&date, |_, _, _: &CalendarEvent, cx| cx.notify()).detach(); // lint-allow(global-notify): the dialog is drawn by the root's overlays
        // lint-allow(detached-task): the subscription ends when the time picker, held by the dialog, drops
        cx.subscribe(&time, |_, _, _: &TimeFieldEvent, cx| cx.notify()).detach(); // lint-allow(global-notify): the dialog is drawn by the root's overlays
        self.menu = None;
        self.desk.later.picker = Some(Picker { timed, date, time });
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's overlays
    }

    fn picked_schedule(&self, cx: &gpui_kit::App) -> Option<DateTime<Local>> {
        let picker = self.desk.later.picker.as_ref()?;
        let day = ui::picked_day(picker.date.read(cx))?;
        Local.from_local_datetime(&day.and_time(ui::picked_time(picker.time.read(cx)))).earliest()
    }

    fn schedule_problem(&self, at: DateTime<Local>) -> Option<&'static str> {
        let (picker, now) = (self.desk.later.picker.as_ref()?, Local::now());
        problem_by(at, now, last(&picker.timed, now))
    }

    fn save_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.picked_schedule(cx).filter(|at| self.schedule_problem(*at).is_none()) else { return };
        let Some(picker) = self.desk.later.picker.take() else { return };
        match picker.timed {
            Timed::Waiting(message) => self.change_later(LaterMessage { at: at.to_utc(), ..*message }, cx),
            Timed::Draft => self.schedule_for(at, cx),
            Timed::Poll => self.time_poll(Some(at), cx),
        }
        cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's overlays
    }

    pub(crate) fn schedule_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.desk.later.picker.as_ref()?;
        let wrong = match self.picked_schedule(cx) {
            Some(at) => self.schedule_problem(at),
            None => Some("Pick a date"),
        };
        let bad = wrong.is_some();
        let (title, save) = match picker.timed {
            Timed::Waiting(_) => ("Update Scheduled Message", "Save"),
            Timed::Draft => ("Schedule Message", "Set Schedule"),
            Timed::Poll => ("Schedule Poll", "Set Schedule"),
        };
        let title = div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title);
        // A time already set can be taken off here too.
        let set = match picker.timed {
            Timed::Waiting(_) => false,
            Timed::Draft => self.scheduled_at().is_some(),
            Timed::Poll => self.poll_time().is_some(),
        };
        let cancel = ui::Button::new("schedule-cancel").variant(ui::ButtonVariant::Secondary).child(if set { "Clear" } else { "Cancel" }).on_click(cx.listener(move |this, _, _, cx| {
            match this.desk.later.picker.take().map(|p| p.timed).filter(|_| set) {
                Some(Timed::Draft) => {
                    this.extras.schedule = None;
                    this.redraw_main(cx);
                }
                Some(Timed::Poll) => this.time_poll(None, cx),
                Some(Timed::Waiting(_)) | None => {}
            }
            cx.notify(); // lint-allow(global-notify): the dialog is drawn by the root's overlays
        }));
        let save = ui::Button::new("schedule-save").disabled(bad).child(save).on_click(cx.listener(|this, _, _, cx| this.save_schedule(cx)));
        let body = ui::DialogContent::new()
            .child(title)
            .child(ui::Field::new("Date", cx).child(ui::DatePicker::date("schedule-date", &picker.date, bad, window, cx)))
            .child(ui::Field::new("Time", cx).child(ui::DatePicker::time("schedule-time", &picker.time, bad, window, cx)))
            .children(wrong.map(|why| div().text_size(ui::TEXT_SM).text_color(palette::danger_ink(cx)).child(why)))
            .child(ui::row().gap_2().justify_end().child(cancel).child(save));
        Some(ui::Dialog::modal(backdrop("schedule-backdrop", cx), ui::Dialog::new("schedule-dialog", DIALOG_WIDTH, body, window, cx), cx))
    }

    /// The Inbox's Scheduled tab.
    pub(crate) fn later_list(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.desk.later.list {
            None => ui::row().justify_center().p_4().child(ui::Spinner::new("later-loading", palette::accent_ink(cx), 16.)).into_any_element(),
            Some(Err(error)) => ui::Alert::load_failed("Couldn't load your scheduled messages", error.clone(), cx)
                .child(ui::Button::retry("later-retry").on_click(cx.listener(|this, _, _, cx| {
                    this.desk.later.list = None;
                    this.fetch_later(cx);
                    cx.notify(); // lint-allow(global-notify): the Inbox is an overlay drawn by the root
                })))
                .into_any_element(),
            Some(Ok(list)) if list.is_empty() => ui::Empty::new("later-empty", crate::illustration::Illustration::InboxEmpty, "No scheduled messages", "Schedule a message from the + menu beside the message box.", cx).into_any_element(),
            // lint-allow(unvirtualized-list): Discord caps scheduled messages per account at a few dozen
            Some(Ok(list)) => ui::col().gap_1p5().children(list.iter().map(|m| self.later_card(m, cx)).collect::<Vec<_>>()).into_any_element(),
        }
    }

    fn later_card(&self, message: &LaterMessage, cx: &mut Context<Self>) -> AnyElement {
        let at = message.at.with_timezone(&Local);
        let place = self.channel_place(&message.channel_id);
        let failed = message.state.failed();
        let when = failed.map_or_else(|| format!("Scheduled for {} at {}", at.format("%B %-d"), clock(at)), str::to_owned);
        let ink = if failed.is_some() { palette::danger_ink(cx) } else { palette::muted(cx) };
        let content = self.editable(&message.content, cx);
        let files = (!message.files.is_empty()).then(|| ui::line(message.files.join(", ")).text_size(ui::TEXT_SM).text_color(palette::muted(cx)));
        let picked = message.clone();
        let more = ui::Button::new(SharedString::from(format!("later-more-{}", message.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::More).tooltip_text("More").on_press(cx.listener(move |this, e: &gpui_kit::ClickEvent, _, cx| {
            cx.stop_propagation();
            this.open_menu(e.position(), Self::later_entries(&picked), cx);
        }));
        ui::Card::interactive(SharedString::from(format!("later-{}", message.id)), cx)
            .stacked()
            .gap_2()
            .child(ui::row().gap_2().child(ui::line(place).flex_1().text_size(ui::TEXT_XS).text_color(palette::faint(cx))).child(more))
            .when(!message.content.is_empty(), |card| card.child(div().line_clamp(4).text_color(palette::strong(cx)).child(content.text().to_string())))
            .children(message.poll.clone().map(|question| ui::row().gap_2().text_color(palette::strong(cx)).child(Icon::new(Glyph::Poll).size(ui::ICON_MD).flex_none()).child(ui::line(question))))
            .children(files)
            .child(ui::line(when).text_size(ui::TEXT_XS).text_color(ink))
            .into_any_element()
    }

    fn later_entries(message: &LaterMessage) -> Vec<Entry> {
        let (send, edit, time, cancel) = (message.id.clone(), message.clone(), message.clone(), message.id.clone());
        let mut out = vec![
            item("Send Now", move |this, _, cx| this.finish_later(send.clone(), true, cx)).icon(Glyph::PaperPlane).entry(),
            item("Edit Message", move |this, window, cx| {
                let message = edit.clone();
                let text = message.content.clone();
                this.prompt("Update Scheduled Message", "", &text, "Save", move |this, text, _, cx| {
                    let text = text.trim().to_owned();
                    if !text.is_empty() || !message.files.is_empty() {
                        this.change_later(LaterMessage { content: text, ..message.clone() }, cx);
                    }
                }, window, cx);
            })
            .icon(Glyph::Pen)
            .entry(),
            item("Edit schedule time", move |this, window, cx| this.pick_schedule(Timed::Waiting(Box::new(time.clone())), window, cx)).icon(Glyph::Clock).entry(),
            Entry::Separator,
            item("Cancel scheduled message", move |this, _, cx| this.finish_later(cancel.clone(), false, cx)).icon(Glyph::Trash).danger().entry(),
        ];
        // A poll has no text to change.
        if message.poll.is_some() {
            out.remove(1);
        }
        out
    }

    // "#general · Pancake House", or the person's name for a DM.
    fn channel_place(&self, channel_id: &str) -> String {
        if let Some(dm) = self.dms.iter().find(|d| d.id == channel_id) {
            return dm.name.clone();
        }
        let place = |g: &discord::Guild| Some(format!("#{} · {}", g.channel(channel_id)?.name, g.name));
        self.guilds.iter().find_map(place).unwrap_or_else(|| "Unknown channel".to_owned()) // lint-allow(render-scan): once per scheduled message, a few dozen at most, and only while the tab is open
    }
}
