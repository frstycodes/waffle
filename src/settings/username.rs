//! "Change your username": the new name, checked with Discord as you type, and the password it asks for.
use std::time::Duration;

use gpui_kit::{
    AppContext as _, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Task, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    div,
};
use serde_json::{Value, json};

use crate::{Waffle, admin_dialog, discord::Method, icons::Glyph, palette, ui};

const SHORTEST: usize = 2;
const LONGEST: usize = 32;
// Typing rests this long before a name is checked.
const CHECK_AFTER: Duration = Duration::from_millis(800);
// The wait after a 429 that doesn't say how long.
const TOO_FAST_WAIT: f64 = 7.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    Untouched,
    Checking,
    Free,
    Taken,
    Invalid(&'static str),
    TooFast,
    // Discord didn't answer: saving asks it anyway.
    Unknown,
}

impl Check {
    fn line(self) -> Option<&'static str> {
        match self {
            Check::Untouched => Some("Please only use numbers, letters, underscores _ , or periods."),
            Check::Checking => Some("Checking if username is available"),
            Check::Free => Some("Username is available. Nice!"),
            Check::Taken => Some("Username is unavailable. Try adding numbers, letters, underscores _ , or periods."),
            Check::Invalid(why) => Some(why),
            Check::TooFast => Some("Too fast! Wait a bit and try again."),
            Check::Unknown => None,
        }
    }

    fn blocks(self) -> bool {
        matches!(self, Check::Untouched | Check::Taken | Check::Invalid(_))
    }

    fn wrong(self) -> bool {
        matches!(self, Check::Taken | Check::Invalid(_) | Check::TooFast)
    }
}

fn problem(name: &str) -> Option<&'static str> {
    match () {
        _ if !(SHORTEST..=LONGEST).contains(&name.chars().count()) => Some("This must be 2-32 characters."),
        _ if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.')) => Some("Please only use numbers, letters, underscores _ , or periods."),
        _ if name.contains("..") => Some("Username cannot contain repeating dots."),
        _ => None,
    }
}

// What `/users/@me/pomelo-attempt` said, and how long to wait before asking again.
fn answer(status: u16, body: &Value) -> (Check, Option<Duration>) {
    match (status, body["taken"].as_bool()) {
        (429, _) => (Check::TooFast, Some(Duration::from_secs_f64(body["retry_after"].as_f64().unwrap_or(TOO_FAST_WAIT).clamp(0., 600.)))),
        (200..300, Some(true)) => (Check::Taken, None),
        (200..300, Some(false)) => (Check::Free, None),
        _ => (Check::Unknown, None),
    }
}

pub(crate) struct UsernameDialog {
    waffle: WeakEntity<Waffle>,
    current: String,
    name: Entity<InputState>,
    password: Entity<InputState>,
    shown: bool,
    check: Check,
    checking: Option<Task<()>>,
    saving: bool,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl UsernameDialog {
    fn typed(&self, cx: &gpui_kit::App) -> String {
        self.name.read(cx).value().trim().to_lowercase()
    }

    fn renamed(&mut self, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        (self.checking, self.error) = (None, None);
        self.check = match problem(&name) {
            _ if name == self.current => Check::Untouched,
            Some(why) => Check::Invalid(why),
            None => Check::Checking,
        };
        if self.check == Check::Checking {
            self.ask(name, cx);
        }
        // lint-allow(global-notify): this is the dialog's own view, not the app
        cx.notify();
    }

    // Dropped by the next keystroke, which asks again.
    fn ask(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(client) = self.waffle.read_with(cx, |w, _| w.client.clone()).ok().flatten() else { return };
        self.checking = Some(cx.spawn(async move |this, cx| {
            let mut wait = Some(CHECK_AFTER);
            while let Some(pause) = wait {
                cx.background_executor().timer(pause).await;
                let said = client.call_raw(Method::POST, "/users/@me/pomelo-attempt".into(), Some(json!({ "username": name }))).await;
                let (check, again) = said.map_or((Check::Unknown, None), |(status, body)| answer(status, &body));
                let told = this.update(cx, |this, cx| {
                    this.check = check;
                    cx.notify();
                });
                wait = again.filter(|_| told.is_ok());
            }
        }));
    }

    fn ready(&self, cx: &gpui_kit::App) -> bool {
        !self.check.blocks() && !self.password.read(cx).value().is_empty()
    }

    fn save(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.saving || !self.ready(cx) {
            return;
        }
        let Some(client) = self.waffle.read_with(cx, |w, _| w.client.clone()).ok().flatten() else { return };
        let patch = json!({ "username": self.typed(cx), "password": self.password.read(cx).value().to_string() });
        (self.saving, self.error) = (true, None);
        let waffle = self.waffle.clone();
        cx.spawn(async move |this, cx| {
            let result = client.modify_me(patch).await;
            match result {
                Ok(user) => {
                    waffle.update(cx, |waffle, cx| waffle.adopt_me(&user, cx)).ok();
                    this.update(cx, |this, cx| admin_dialog::close(&this.waffle, cx)).ok();
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        (this.saving, this.error) = (false, Some(error.into()));
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only WeakEntities
        .detach();
        cx.notify();
    }

    fn show_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = !self.shown;
        let masked = !self.shown;
        self.password.update(cx, |state, cx| state.set_masked(masked, window, cx));
        cx.notify();
    }
}

impl Render for UsernameDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("UsernameDialog");
        let ink = match self.check {
            Check::Free => palette::positive_ink(cx),
            check if check.wrong() => palette::danger_ink(cx),
            _ => palette::muted(cx),
        };
        // The line keeps its place while it's empty, so the password field never moves.
        let line = div().min_h(ui::LINE_XS).text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(ink).child(self.check.line().unwrap_or_default());
        let (name, password) = (self.name.read(cx).focus_handle(cx), self.password.read(cx).focus_handle(cx));
        let eye = ui::Button::new("username-password-eye")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconXs)
            .icon(if self.shown { Glyph::EyeSlash } else { Glyph::Eye })
            .tooltip_text(if self.shown { "Hide password" } else { "Show password" })
            .on_click(cx.listener(|this, _, window, cx| this.show_password(window, cx)));
        let ready = self.ready(cx);
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Change your username", "Enter a new username and your existing password.", cx))
            .child(ui::Field::new("Username", cx).child(ui::Input::new("username-new", Input::new(&self.name).appearance(false), &name).error(self.check.wrong())).child(line))
            .child(ui::Field::new("Current Password", cx).child(ui::Input::new("username-password", Input::new(&self.password).appearance(false), &password).trailing(eye)).children(self.error.clone().map(|e| ui::FieldError::new(e, cx))))
            .child(admin_dialog::actions(&self.waffle, "Done", ui::ButtonVariant::Default, ready, self.saving.then_some("Saving"), Self::save, cx))
    }
}

impl Waffle {
    pub(crate) fn change_username(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (waffle, current) = (cx.weak_entity(), self.my_account.username.clone());
        let view = cx.new(|cx| {
            let name = cx.new(|cx| InputState::new(window, cx).default_value(current.clone()));
            let password = cx.new(|cx| InputState::new(window, cx).masked(true));
            let subscriptions = [
                cx.subscribe_in(&name, window, |this: &mut UsernameDialog, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    InputEvent::Change => this.renamed(cx),
                    _ => {}
                }),
                cx.subscribe_in(&password, window, |this: &mut UsernameDialog, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    // lint-allow(global-notify): this is the dialog's own view, not the app
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }),
            ];
            name.update(cx, |state, cx| {
                state.focus(window, cx);
                state.select_all(window, cx);
            });
            UsernameDialog { waffle, current, name, password, shown: false, check: Check::Untouched, checking: None, saving: false, error: None, _subscriptions: subscriptions }
        });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_username(&mut self, scene: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.change_username(window, cx);
        let Some(form) = self.admin_form::<UsernameDialog>() else { return };
        form.update(cx, |form, cx| {
            let (name, check) = if scene.ends_with("-taken") { ("kiwi", Check::Taken) } else { ("kiwi.bird", Check::Free) };
            form.name.update(cx, |state, cx| state.set_value(name, window, cx));
            form.password.update(cx, |state, cx| state.set_value("not-a-password", window, cx));
            form.check = check;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_judged_before_discord_is_asked() {
        assert_eq!(problem("kiwi.bird_2"), None);
        assert_eq!(problem("k"), Some("This must be 2-32 characters."));
        assert_eq!(problem(&"k".repeat(33)), Some("This must be 2-32 characters."));
        assert_eq!(problem("kiwi bird"), Some("Please only use numbers, letters, underscores _ , or periods."));
        assert_eq!(problem("kiwi..bird"), Some("Username cannot contain repeating dots."));
    }

    #[test]
    fn a_rate_limit_asks_again_after_its_wait() {
        assert_eq!(answer(200, &json!({ "taken": true })), (Check::Taken, None));
        assert_eq!(answer(200, &json!({ "taken": false })), (Check::Free, None));
        assert_eq!(answer(429, &json!({ "retry_after": 2.0 })), (Check::TooFast, Some(Duration::from_secs(2))));
        assert_eq!(answer(429, &json!({})), (Check::TooFast, Some(Duration::from_secs(7))));
        assert_eq!(answer(500, &Value::Null), (Check::Unknown, None));
    }

    #[test]
    fn only_a_name_worth_sending_can_be_saved() {
        assert!(Check::Untouched.blocks() && Check::Taken.blocks() && Check::Invalid("").blocks());
        assert!(!Check::Free.blocks() && !Check::Unknown.blocks() && !Check::Checking.blocks());
    }
}
