// "Schedule Poll": a time picked in the poll dialog, shown over its buttons, and the poll handed to Discord to
// post then.
use super::*;
use crate::{
    menu::{Entry, item},
    send_later::{self, Timed},
    ui::OnPress as _,
};

pub(super) fn too_late(at: Option<DateTime<Local>>) -> bool {
    at.is_some_and(|at| send_later::problem(at, Local::now()).is_some())
}

impl Waffle {
    // The dialog comes back as it was when Discord won't take it.
    pub(super) fn post_poll_later(&mut self, draft: PollDraft, creator: PollCreator, at: DateTime<Local>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let channel_id = creator.target.id.clone();
        cx.spawn(async move |this, cx| {
            let result = client.send_poll_later(&channel_id, &draft, at.to_utc()).await;
            this.update(cx, |this, cx| match result {
                Ok(made) => this.scheduled(made, at, cx),
                Err(error) => {
                    this.poll_creator.get_or_insert(creator);
                    this.not_scheduled(&error, cx);
                    cx.notify(); // lint-allow(global-notify): the poll creator is drawn by the root's overlays, over every column
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request: ends when it answers, or when Waffle is dropped
        cx.notify(); // lint-allow(global-notify): the poll creator is drawn by the root's overlays, over every column
    }

    pub(crate) fn poll_time(&self) -> Option<DateTime<Local>> {
        self.poll_creator.as_ref()?.at
    }

    pub(crate) fn time_poll(&mut self, at: Option<DateTime<Local>>, cx: &mut Context<Self>) {
        if let Some(creator) = self.poll_creator.as_mut() {
            creator.at = at;
        }
        cx.notify(); // lint-allow(global-notify): the poll creator is drawn by the root's overlays, over every column
    }

    pub(super) fn poll_schedule_button(&self, cx: &mut Context<Self>) -> ui::Button {
        ui::Button::new("poll-schedule").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::CalendarAdd).tooltip_text("Schedule Poll").on_press(cx.listener(|this, e: &gpui_kit::ClickEvent, _, cx| {
            let mut entries: Vec<Entry> = send_later::times(Local::now()).into_iter().map(|(label, at)| item(label, move |this, _, cx| this.time_poll(Some(at), cx)).entry()).collect();
            entries.push(item("Custom...", |this, window, cx| this.pick_schedule(Timed::Poll, window, cx)).entry());
            this.open_menu(e.position(), entries, cx);
        }))
    }

    // When it posts, with the way to change or drop the time; what's wrong once that time has come too close.
    pub(super) fn poll_schedule_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.poll_time()?;
        let wrong = send_later::problem(at, Local::now());
        let label = wrong.map_or_else(|| format!("Scheduling for {} at {}", at.format("%B %-d"), send_later::clock(at)), str::to_owned);
        let ink = if wrong.is_some() { palette::danger_ink(cx) } else { palette::text(cx) };
        let line = ui::row()
            .gap_2()
            .text_size(ui::TEXT_SM)
            .text_color(ink)
            .child(Icon::new(Glyph::Clock).size(ui::ICON_MD).flex_none())
            .child(ui::line(label).flex_1())
            .child(ui::Button::new("poll-time-edit").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child("Edit").on_click(cx.listener(|this, _, window, cx| this.pick_schedule(Timed::Poll, window, cx))))
            .child(ui::Button::new("poll-time-off").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Post it now instead").on_click(cx.listener(|this, _, _, cx| this.time_poll(None, cx))));
        Some(line.into_any_element())
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_schedule_poll(&mut self, cx: &mut Context<Self>) {
        self.time_poll(Some(Local::now() + chrono::Duration::days(1)), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poll_posts_at_once_or_at_a_time_discord_takes() {
        let from_now = |minutes| Some(Local::now() + chrono::Duration::minutes(minutes));
        assert!(!too_late(None) && !too_late(from_now(60)));
        assert!(too_late(from_now(5)), "the dialog sat open past its time");
    }
}
