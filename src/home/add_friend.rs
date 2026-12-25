// Add a friend, as one centred column rather than Discord's full-width form: the mascot (hopping once a request
// lands) over the heading, one card holding the username and an optional note, the requests you've sent right
// under it so you see yours arrive, and public servers as the other way in.
use gpui_kit::{
    AnyElement, Context, Entity, Focusable, FontWeight, Window,
    component::input::{Input, InputEvent, Textarea},
    div,
    prelude::*,
    px,
};
use serde_json::json;

use super::friends::heading_line;
use crate::{
    SearchState, Waffle,
    discord::{ApiError, Method, Relation},
    icons::Glyph,
    mascot::Mood,
    palette,
    part::Column,
    ui::{self, Icon, Squircle},
    user_menu::relations::{befriend_error, open_captcha_pages},
};

pub(crate) const MASCOT: &str = "add-friend-mascot-hit";

const WIDTH: f32 = 560.;
// Discord's caps on the username field and on a request's note.
const NAME_MAX: usize = 37;
const NOTE_MAX: usize = 120;

// Discord's refusal before asking: a username has only letters, digits, `_` and `.`.
fn plausible(username: &str) -> bool {
    username.chars().count() <= NAME_MAX && username.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
}

// What Discord stops the page for instead of writing under the field.
fn stop(error: &ApiError) -> Option<(&'static str, &'static str, &'static str)> {
    match error.status {
        429 => Some(("WOAH THERE. WAY TOO SPICY", "You're sending friend requests too quickly!", "Enter the chill zone")),
        403 => Some(("HOLD UP JUST A SEC.", "You're going to need to claim your account and verify your e-mail before you can send a friend request.", "Close")),
        _ => None,
    }
}

impl Waffle {
    pub(super) fn add_friend_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let empty = self.add_friend_input.read(cx).value().trim().is_empty();
        let note_len = self.add_friend_note.read(cx).value().chars().count();
        let poked = self.hovered.as_deref() == Some(MASCOT);
        let mood = if poked || matches!(self.add_friend_result, Some(Ok(_))) { Mood::Happy } else { Mood::Idle };
        // It hops under the pointer, squishes on press, and a click drops you into the username field.
        let mascot = ui::pressable(div().id(MASCOT), 0.9)
            .cursor_pointer()
            .child(crate::mascot::mascot_at("add-friend-mascot", mood, 1., cx))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.set_hovered(MASCOT, *hovered, cx)))
            .on_click(cx.listener(|this, _, window, cx| this.add_friend_input.update(cx, |input, cx| input.focus(window, cx))));
        let send = ui::Button::new("send-friend-request").flex_none().child("Send Friend Request").disabled(empty || note_len > NOTE_MAX).on_click(cx.listener(|this, _, window, cx| this.send_friend_request(window, cx)));
        let username_focus = self.add_friend_input.read(cx).focus_handle(cx);
        let note_focus = self.add_friend_note.read(cx).focus_handle(cx);
        let username = ui::row()
            .gap_2()
            .child(div().flex_1().min_w_0().child(ui::Input::new("add-friend-name", Input::new(&self.add_friend_input).appearance(false), &username_focus).leading(Icon::new(Glyph::At).size(ui::ICON_MD))))
            .child(send);
        let note = ui::Textarea::new("add-friend-note", Textarea::new(&self.add_friend_note).appearance(false).px_0().text_size(ui::TEXT_SM), &note_focus).error(note_len > NOTE_MAX);
        let hint = ui::FieldDescription::new("What you write here will also show up in your DM if you become friends.", Some(ui::FieldDescription::count(note_len, NOTE_MAX)), cx);
        let result = self.add_friend_result.clone().map(|result| {
            let (ink, text) = match result {
                Ok(text) => (palette::positive_ink(cx), text),
                Err(text) => (palette::danger_ink(cx), text),
            };
            div().text_size(ui::TEXT_SM).text_color(ink).child(text)
        });
        let sent: Vec<AnyElement> = self.relationships.iter().filter(|r| r.kind == Relation::Outgoing).map(|r| self.friend_row(r, cx)).collect();
        let sent = (!sent.is_empty()).then(|| ui::col().child(heading_line("Sent requests", sent.len(), cx)).children(sent));
        let explore = ui::Item::new("add-friend-explore", "Explore public servers", cx)
            .height(ui::RowHeight::Tall)
            .lead(ui::row().size_9().flex_none().squircle(ui::RADIUS_MD).bg(palette::positive_ink(cx)).text_color(gpui_kit::white()).justify_center().child(Icon::new(Glyph::Compass).size_5()))
            .subtitle("No username handy? Meet people around gaming, music, anime and more.")
            .trailing(div().text_color(palette::faint(cx)).child(Icon::new(Glyph::ChevronRight).size(ui::ICON_MD)))
            .on_click(|_, _, cx| cx.open_url("https://discord.com/servers"));
        let column = ui::col()
            .w_full()
            .max_w(px(WIDTH))
            .gap_6()
            .child(
                ui::col()
                    .items_center()
                    .gap_2()
                    .child(mascot)
                    .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(strong).child("Add Friend"))
                    .child(div().text_color(muted).child("You can add friends with their Discord username.")),
            )
            .child(ui::col().gap_2().child(ui::Card::new(cx).p_4().gap_3().child(username).child(note).child(hint)).children(result))
            .children(sent)
            .child(explore);
        ui::row().items_stretch().w_full().justify_center().pt_6().child(column).into_any_element()
    }

    pub(crate) fn on_add_friend_input(&mut self, _: &Entity<SearchState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { .. } => self.send_friend_request(window, cx),
            InputEvent::Change => {
                self.add_friend_result = None;
                self.redraw(Column::Main, cx);
            }
            _ => {}
        }
    }

    fn send_friend_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.add_friend_input.read(cx).value().trim().trim_start_matches('@').to_lowercase();
        let note: String = self.add_friend_note.read(cx).value().trim().to_owned();
        if username.is_empty() || note.chars().count() > NOTE_MAX {
            return;
        }
        if !plausible(&username) {
            self.add_friend_result = Some(Err("Hm, didn't work. Double check that the username is correct.".into()));
            return self.redraw(Column::Main, cx);
        }
        let Some(client) = self.client.clone() else { return };
        let captcha_url = open_captcha_pages(cx);
        cx.spawn_in(window, async move |this, cx| {
            let mut body = json!({ "username": username, "discriminator": null });
            if !note.is_empty() {
                body["note"] = json!(note);
            }
            let result = client.call_with_captcha(Method::POST, "/users/@me/relationships".into(), Some(body), captcha_url).await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(_) => {
                        // Typed over meanwhile, the field is about someone else already.
                        if this.add_friend_input.read(cx).value().trim().trim_start_matches('@').to_lowercase() == username {
                            this.add_friend_input.update(cx, |state, cx| state.set_value("", window, cx));
                            this.add_friend_note.update(cx, |state, cx| state.set_value("", window, cx));
                        }
                        this.add_friend_result = Some(Ok(format!("Success! Your friend request to {username} was sent.").into()));
                    }
                    Err(error) => match stop(&error) {
                        Some((title, line, button)) => this.notice(title, line, button, cx),
                        None => this.add_friend_result = Some(Err(befriend_error(&error, &username).into())),
                    },
                }
                this.redraw(Column::Main, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot request that ends when it returns, holding a WeakEntity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_possible_username_is_asked_about() {
        assert!(plausible("rosa.b_2"));
        assert!(!plausible("rosa#1234"));
        assert!(!plausible("rosa b"));
        assert!(!plausible(&"a".repeat(NAME_MAX + 1)));
    }

    #[test]
    fn rate_limits_and_unverified_accounts_stop_the_page() {
        let error = |status| ApiError { status, code: None, text: String::new() };
        assert_eq!(stop(&error(429)).map(|s| s.2), Some("Enter the chill zone"));
        assert!(stop(&error(403)).is_some());
        assert!(stop(&error(400)).is_none());
    }
}
