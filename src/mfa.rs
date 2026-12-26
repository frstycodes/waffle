//! "Multi-Factor Authentication": the code Discord asks for before an action in a server that requires one. The code
//! goes to Discord and the proof it gives back goes with that one request; neither is kept.
use futures::StreamExt;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    div,
};
use serde_json::json;

use crate::{
    Waffle, admin_dialog,
    discord::{self, Challenge, CodeChallenge, CodeMethod, Method},
    ui,
};

const CODE_DIGITS: usize = 6;
const BACKUP_DIGITS: usize = 8;
// How long Discord makes you think before spending a backup code.
const BACKUP_WAIT: u8 = 10;

pub(crate) struct Mfa {
    waffle: WeakEntity<Waffle>,
    challenge: Option<CodeChallenge>,
    methods: Vec<CodeMethod>,
    // None while choosing another way.
    method: Option<CodeMethod>,
    code: Entity<InputState>,
    // Backup codes ask first: the seconds left before you may say yes. None once you have.
    slow_down: Option<u8>,
    _countdown: Option<Task<()>>,
    busy: bool,
    error: Option<SharedString>,
    _subscription: Subscription,
}

fn digits(method: CodeMethod) -> usize {
    match method {
        CodeMethod::App | CodeMethod::Sms => CODE_DIGITS,
        CodeMethod::Backup => BACKUP_DIGITS,
    }
}

// What was typed or pasted ("123 456", "abcd-1234") as the code Discord takes.
fn cleaned(typed: &str) -> String {
    typed.chars().filter(char::is_ascii_alphanumeric).collect()
}

fn label(method: CodeMethod) -> &'static str {
    match method {
        CodeMethod::App => "6-digit authentication code",
        CodeMethod::Sms => "6-digit authentication code",
        CodeMethod::Backup => "8-digit backup code",
    }
}

fn choice(method: CodeMethod) -> &'static str {
    match method {
        CodeMethod::App => "Use your authenticator app",
        CodeMethod::Sms => "Use a text message",
        CodeMethod::Backup => "Use a backup code",
    }
}

fn hint(method: CodeMethod) -> &'static str {
    match method {
        CodeMethod::App => "Enter the code from your authenticator app.",
        CodeMethod::Sms => "Enter the code we sent to your phone.",
        CodeMethod::Backup => "Enter Discord Backup Code",
    }
}

// The line under the warning: how long is left, then what to do.
fn wait_line(secs: u8) -> String {
    match secs {
        0 => "If you do not have access to any other methods, use the other button below to proceed.".into(),
        1 => "If you do not have access to any other methods, the button below will activate in 1 second.".into(),
        n => format!("If you do not have access to any other methods, the button below will activate in {n} seconds."),
    }
}

impl Mfa {
    fn submit(&mut self, cx: &mut Context<Self>) {
        let (Some(method), Some(ticket)) = (self.method, self.challenge.as_ref().map(|c| c.ticket.clone())) else { return };
        let code = cleaned(&self.code.read(cx).value());
        if self.busy || code.len() < digits(method) {
            return;
        }
        let Some(client) = self.waffle.read_with(cx, |w, _| w.client.clone()).ok().flatten() else { return };
        (self.busy, self.error) = (true, None);
        let body = json!({ "ticket": ticket, "mfa_type": method.wire(), "data": code });
        cx.spawn(async move |this, cx| {
            let answer = client.call(Method::POST, "/mfa/finish".into(), Some(body)).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match answer.map(|v| v["token"].as_str().map(str::to_owned)) {
                    Ok(Some(proof)) => {
                        if let Some(challenge) = this.challenge.take() {
                            let _ = challenge.reply.send(proof);
                        }
                        close(&this.waffle, cx);
                    }
                    Ok(None) => this.error = Some("Discord didn't accept that code. Try again.".into()),
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
        cx.notify();
    }

    fn choose(&mut self, method: CodeMethod, window: &mut Window, cx: &mut Context<Self>) {
        (self.method, self.error) = (Some(method), None);
        (self.slow_down, self._countdown) = (None, None);
        if method == CodeMethod::Backup {
            return self.ask_first(cx);
        }
        self.start_code(window, cx);
        if method == CodeMethod::Sms {
            self.text_me(cx);
        }
    }

    fn start_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.code.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    fn ask_first(&mut self, cx: &mut Context<Self>) {
        self.slow_down = Some(BACKUP_WAIT);
        self._countdown = Some(cx.spawn(async move |this, cx| {
            for left in (0..BACKUP_WAIT).rev() {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                let counted = this.update(cx, |this, cx| {
                    this.slow_down = Some(left);
                    cx.notify();
                });
                if counted.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn choose_another(&mut self, cx: &mut Context<Self>) {
        (self.method, self.error) = (None, None);
        (self.slow_down, self._countdown) = (None, None);
        cx.notify();
    }

    fn slow_down_view(&self, secs: u8, cancel: AnyElement, cx: &mut Context<Self>) -> gpui_kit::Div {
        let others = self.methods.len() > 1;
        let warning = "Backup codes can only be used one time each and are for emergency access to your account!";
        let way_back = others.then(|| div().child("If you have access to any of your other methods, select \u{201c}Verify with something else\u{201d} to go back."));
        let yes = ui::Button::new("mfa-backup-yes").disabled(secs > 0).child("I'm sure, use a backup code").on_click(cx.listener(|this, _, window, cx| {
            (this.slow_down, this._countdown) = (None, None);
            this.start_code(window, cx);
        }));
        let other = others.then(|| ui::Button::new("mfa-other").variant(ui::ButtonVariant::Link).child("Verify with something else").on_click(cx.listener(|this, _, _, cx| this.choose_another(cx))));
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Slow down! Are you sure?", warning, cx))
            .child(ui::col().gap_2().text_size(ui::TEXT_SM).children(way_back).child(wait_line(secs)))
            .children(other.map(|other| ui::row().child(other)))
            .child(ui::DialogFooter::new().child(cancel).child(yes))
    }

    fn text_me(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.waffle.read_with(cx, |w, _| w.client.clone()).ok().flatten() else { return };
        let Some(ticket) = self.challenge.as_ref().map(|c| c.ticket.clone()) else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = client.call(Method::POST, "/auth/mfa/sms/send".into(), Some(json!({ "ticket": ticket }))).await {
                this.update(cx, |this, cx| {
                    this.error = Some(error.into());
                    cx.notify();
                })
                .ok();
            }
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
    }
}

fn close(waffle: &WeakEntity<Waffle>, cx: &mut gpui_kit::App) {
    waffle.update(cx, |this, cx| this.close_mfa(cx)).ok();
}

impl Render for Mfa {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Mfa");
        let head = |text: &'static str, cx: &Context<Self>| admin_dialog::head("Multi-Factor Authentication", text, cx);
        let cancel = |_: &mut Context<Self>| {
            let waffle = self.waffle.clone();
            ui::Button::new("mfa-cancel").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(move |_, _, cx| close(&waffle, cx)).into_any_element()
        };
        let Some(method) = self.method else {
            let ways = self.methods.clone().into_iter().map(|m| ui::Button::new(m.wire()).variant(ui::ButtonVariant::Secondary).w_full().child(choice(m)).on_click(cx.listener(move |this, _, window, cx| this.choose(m, window, cx))));
            return ui::col().gap_4().child(head("Verify with something else", cx)).child(ui::col().gap_2().children(ways)).child(ui::DialogFooter::new().child(cancel(cx)));
        };
        if let Some(secs) = self.slow_down {
            let cancel = cancel(cx);
            return self.slow_down_view(secs, cancel, cx);
        }
        let focus = self.code.read(cx).focus_handle(cx);
        let ready = cleaned(&self.code.read(cx).value()).len() >= digits(method);
        let resend = (method == CodeMethod::Sms).then(|| ui::Button::new("mfa-resend").variant(ui::ButtonVariant::Link).child("Resend Code").on_click(cx.listener(|this, _, _, cx| this.text_me(cx))));
        let other = (self.methods.len() > 1).then(|| {
            ui::Button::new("mfa-other").variant(ui::ButtonVariant::Link).child("Verify with something else").on_click(cx.listener(|this, _, _, cx| this.choose_another(cx)))
        });
        let confirm = ui::Button::new("mfa-confirm").disabled(!ready || self.busy).loading(self.busy.then_some("Confirming")).child("Confirm").on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        ui::col()
            .gap_4()
            .child(head(hint(method), cx))
            .child(ui::Field::new(label(method), cx).child(ui::Input::new("mfa-code", Input::new(&self.code).appearance(false), &focus)))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .children((resend.is_some() || other.is_some()).then(|| ui::row().gap_4().children(resend).children(other)))
            .child(ui::DialogFooter::new().child(cancel(cx)).child(confirm))
    }
}

impl Waffle {
    // Requests that need you: a code opens the dialog, a captcha its page in the browser, as at sign-in.
    pub(crate) fn watch_challenges(&mut self, cx: &mut Context<Self>) {
        let mut challenges = discord::challenges();
        self.notices.challenges = Some(cx.spawn(async move |this, cx| {
            while let Some(challenge) = challenges.next().await {
                let alive = this.update(cx, |this, cx| match challenge {
                    Challenge::Captcha(page) => _ = this.captcha_opener(cx).unbounded_send(page),
                    Challenge::Code(challenge) => this.open_mfa(challenge, cx),
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    pub(crate) fn open_mfa(&mut self, challenge: CodeChallenge, cx: &mut Context<Self>) {
        let (this, main) = (cx.weak_entity(), self.main_window);
        // The main window's root is this view, so it can only be borrowed once this update ends.
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| this.update(cx, |this, cx| this.show_mfa(challenge, window, cx))).ok();
        });
    }

    fn show_mfa(&mut self, challenge: CodeChallenge, window: &mut Window, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let view = cx.new(|cx| {
            let code = cx.new(|cx| InputState::new(window, cx));
            let subscription = cx.subscribe_in(&code, window, |this: &mut Mfa, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                // lint-allow(global-notify): this is the dialog's own view, not the app
                _ => cx.notify(),
            });
            let methods = challenge.methods.clone();
            Mfa { waffle, challenge: Some(challenge), method: None, methods, code, slow_down: None, _countdown: None, busy: false, error: None, _subscription: subscription }
        });
        view.update(cx, |mfa, cx| {
            if let Some(first) = mfa.methods.first().copied() {
                mfa.choose(first, window, cx);
            }
        });
        #[cfg(debug_assertions)]
        if std::env::var("WAFFLE_DEMO").as_deref() == Ok("mfa-backup") {
            view.update(cx, |mfa, cx| mfa.choose(CodeMethod::Backup, window, cx));
        }
        self.notices.mfa = Some(view);
        cx.notify(); // lint-allow(global-notify): the dialog is built by the root render, over every column
    }

    pub(crate) fn mfa_open(&self) -> bool {
        self.notices.mfa.is_some()
    }

    pub(crate) fn close_mfa(&mut self, cx: &mut Context<Self>) {
        if self.notices.mfa.take().is_some() {
            cx.notify(); // lint-allow(global-notify): the dialog is built by the root render, over every column
        }
    }

    pub(crate) fn render_mfa(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.notices.mfa.clone()?;
        let body = ui::DialogContent::new()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_mfa(cx);
                    cx.stop_propagation();
                }
            }))
            .child(view);
        let backdrop = div().id("mfa-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_mfa(cx)));
        Some(ui::Dialog::modal(backdrop, ui::Dialog::new("mfa-dialog", ui::DIALOG_SM, body, window, cx), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_counts_down_to_the_button() {
        assert!(wait_line(BACKUP_WAIT).ends_with("in 10 seconds."));
        assert!(wait_line(1).ends_with("in 1 second."));
        assert!(wait_line(0).ends_with("to proceed."));
    }

    #[test]
    fn a_pasted_code_loses_its_spaces_and_dashes() {
        assert_eq!(cleaned(" 123 456 "), "123456");
        assert_eq!(cleaned("abcd-1234").len(), digits(CodeMethod::Backup));
    }
}
