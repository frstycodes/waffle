// The Inbox's Reminders: messages you asked to be reminded of, the soonest due first, each with its jump, a new
// time and its removal.
use chrono::{DateTime, Utc};
use gpui_kit::{AnyElement, ClickEvent, Context, SharedString, prelude::*};

use crate::{
    Waffle,
    icons::Glyph,
    illustration::Illustration,
    palette,
    ui::{self, OnPress as _, Icon, Squircle},
};

// Discord's card line, to the largest whole unit.
fn due_line(due: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (due - now).num_minutes().abs();
    let (n, unit) = match minutes {
        m if m >= 48 * 60 => (m / (24 * 60), "day"),
        m if m >= 60 => (m / 60, "hour"),
        m => (m.max(1), "minute"),
    };
    let span = format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    if due > now { format!("Reminder due in {span}") } else { format!("Reminder due {span} ago") }
}

impl Waffle {
    pub(super) fn reminder_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let reminders = self.reminders.messages();
        if reminders.is_empty() {
            return ui::Empty::new("reminders-empty", Illustration::InboxEmpty, "Stay organized, never forget a follow-up", "Right-click any message and pick Create Reminder. We'll nudge you here when it's due.", cx).into_any_element();
        }
        let now = Utc::now();
        let cards: Vec<_> = reminders
            .into_iter()
            .map(|(due, message)| {
                let id = message.id.clone();
                // lint-allow(render-scan): one lookup by id per reminder you set, a handful, while the Inbox is open
                let place = match self.place_of(message.guild_id.as_deref(), &message.channel_id) {
                    // lint-allow(render-scan): the reminder's own server by id, as above
                    Some((Some(guild_id), channel)) => self.guilds.iter().find(|g| g.id == guild_id).map(|g| format!("#{} · {}", channel.name, g.name)).unwrap_or_default(),
                    Some((None, channel)) => channel.name,
                    None => String::new(),
                };
                let missing = self.reminders.is_missing(&id);
                let text = if missing { "A message you set a reminder for could not be found.".to_owned() } else if message.content.is_empty() { "Attachment".to_owned() } else { message.content.clone() };
                let (guild_id, channel_id, message_id) = (message.guild_id.clone(), message.channel_id.clone(), id.clone());
                let (edited, removed) = (message.clone(), message);
                let edit = ui::Button::new(SharedString::from(format!("reminder-edit-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::Clock).tooltip_text(if due > now { "Edit Reminder" } else { "Snooze Reminder" }).on_press(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let entries = this.reminder_times(&edited);
                    this.open_menu(e.position(), entries, cx);
                }));
                let remove = ui::Button::new(SharedString::from(format!("reminder-remove-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Remove Reminder").on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.clear_reminder(&removed, cx);
                    cx.notify(); // lint-allow(global-notify): the list draws in the Inbox popover and on its page
                }));
                let ink = if due > now { palette::muted(cx) } else { palette::warning_ink(cx) };
                let when = ui::row().gap_1().flex_1().text_size(ui::TEXT_XS).text_color(ink).child(Icon::new(Glyph::Clock).size(ui::ICON_XS).flex_none()).child(ui::line(due_line(due, now)));
                let key = SharedString::from(format!("reminder-{id}"));
                // Nothing to jump to, or to be reminded of again: only its removal is left.
                if missing {
                    let words = ui::clamped(text, 2).text_size(ui::TEXT_SM).text_color(palette::muted(cx));
                    return ui::Card::new(cx).id(key).p_3().gap_1().child(ui::row().gap_1().child(when).child(remove)).child(words).into_any_element();
                }
                ui::Card::interactive(key, cx)
                    .stacked()
                    .squircle(ui::RADIUS_LG)
                    .gap_1()
                    .child(ui::row().gap_1().child(when).child(edit).child(remove))
                    .child(ui::clamped(text, 2).text_size(ui::TEXT_SM).text_color(palette::text(cx)))
                    .child(ui::line(place).text_size(ui::TEXT_XS).text_color(palette::faint(cx)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_message(guild_id.clone(), &channel_id, message_id.clone(), window, cx)))
                    .into_any_element()
            })
            .collect();
        ui::col().gap_1p5().children(cards).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_off_it_is() {
        let now = Utc::now();
        let line = |minutes: i64| due_line(now + chrono::Duration::minutes(minutes), now);
        assert_eq!(line(1), "Reminder due in 1 minute");
        assert_eq!(line(125), "Reminder due in 2 hours");
        assert_eq!(line(-60), "Reminder due 1 hour ago");
        assert_eq!(line(3 * 24 * 60), "Reminder due in 3 days");
        assert_eq!(line(0), "Reminder due 1 minute ago");
    }
}
