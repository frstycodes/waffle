// Signing in with an email and password, then a two-factor code where the account asks for one. A view of its own, so
// typing redraws the form alone. The password stays in its field until it's sent, and goes with the form.
use std::{cell::Cell, rc::Rc};

use futures::{StreamExt, channel::mpsc::{UnboundedReceiver, UnboundedSender}};
use gpui_kit::{
    AnyElement, Bounds, Context, Entity, EventEmitter, Focusable, Pixels, Render, SharedString, Subscription, Task, Window,
    component::input::{Input, InputEvent, InputState},
    canvas, div,
    prelude::*,
};

use super::{Way, Words, frame, ways};
use crate::{
    auth::password::{self, CodeKind, Field, Refusal, Reply, Ticket},
    captcha::Page,
    icons::Glyph,
    palette, ui,
};

pub enum FormEvent {
    SignedIn(String),
    UsePhone,
    // Whether a hidden password is being typed; the dog shuts its eyes meanwhile.
    LookAway,
}

enum Step {
    Login,
    Code { ticket: Ticket, kind: CodeKind, texted: Option<SharedString> },
}

pub struct Form {
    login: Entity<InputState>,
    password: Entity<InputState>,
    code: Entity<InputState>,
    shown: bool,
    step: Step,
    refusal: Option<Refusal>,
    // Where a captcha goes to be shown.
    captchas: UnboundedSender<Page>,
    words: Words,
    // Signed in, with the button still saying so until the app opens, and where that button is.
    entering: bool,
    go_at: Rc<Cell<Bounds<Pixels>>>,
    // The exchange under way; dropping it stops listening for its answer.
    asking: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<FormEvent> for Form {}

const FORGOT: &str = "https://discord.com/login";

impl Form {
    pub fn new(captchas: UnboundedSender<Page>, words: Words, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let login = cx.new(|cx| InputState::new(window, cx));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let code = cx.new(|cx| InputState::new(window, cx).validate(|text, _| text.chars().count() <= CodeKind::Backup.digits() + 1));
        let subscriptions = [
            cx.subscribe_in(&login, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.password.update(cx, |password, cx| password.focus(window, cx)),
                InputEvent::Change => this.forgive(cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.subscribe_in(&password, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => this.forgive(cx),
                InputEvent::Focus | InputEvent::Blur => cx.emit(FormEvent::LookAway),
            }),
            cx.subscribe_in(&code, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => this.code_typed(window, cx),
                // The cells are drawn here, so the one to type next follows the field's focus.
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
        ];
        login.update(cx, |login, cx| login.focus(window, cx));
        Self { login, password, code, shown: false, step: Step::Login, refusal: None, captchas, words, entering: false, go_at: Rc::default(), asking: None, _subscriptions: subscriptions }
    }

    // Discord has let them in: the button waits, and says where it is.
    pub fn enter(&mut self, cx: &mut Context<Self>) -> Bounds<Pixels> {
        self.entering = true;
        cx.notify();
        self.go_at.get()
    }

    pub fn hides_typing(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        matches!(self.step, Step::Login) && !self.shown && self.password.focus_handle(cx).is_focused(window)
    }

    // Typing again takes back what was said about the last try.
    fn forgive(&mut self, cx: &mut Context<Self>) {
        if self.refusal.take().is_some() {
            cx.notify();
        }
    }

    // A code of digits goes out by itself once it's whole.
    fn code_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refusal = None;
        if let Step::Code { kind: kind @ (CodeKind::App | CodeKind::Sms), .. } = self.step
            && self.typed_code(cx).len() == kind.digits()
        {
            self.submit(window, cx);
        }
        cx.notify();
    }

    fn typed_code(&self, cx: &Context<Self>) -> String {
        self.code.read(cx).value().chars().filter(|c| c.is_alphanumeric()).collect()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let replies = match &self.step {
            Step::Login => {
                let (login, password) = (self.login.read(cx).value().trim().to_owned(), self.password.read(cx).value().to_string());
                if login.is_empty() {
                    return self.refuse(Field::Login, "Enter your email or phone number", window, cx);
                }
                if password.is_empty() {
                    return self.refuse(Field::Password, "Enter your password", window, cx);
                }
                password::log_in(login, password)
            }
            Step::Code { ticket, kind, .. } => {
                let code = self.typed_code(cx);
                if code.len() < kind.digits() {
                    return self.refuse(Field::Code, format!("The code has {} characters", kind.digits()), window, cx);
                }
                password::verify(ticket.clone(), *kind, code)
            }
        };
        self.ask(replies, window, cx);
    }

    fn refuse(&mut self, field: Field, text: impl Into<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.answered(Reply::Refused(Refusal { field: Some(field), text: text.into() }), window, cx);
    }

    fn ask(&mut self, mut replies: UnboundedReceiver<Reply>, window: &mut Window, cx: &mut Context<Self>) {
        self.refusal = None;
        self.asking = Some(cx.spawn_in(window, async move |this, cx| {
            while let Some(reply) = replies.next().await {
                if this.update_in(cx, |this, window, cx| this.answered(reply, window, cx)).is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn answered(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let reply = match reply {
            Reply::Captcha(page) => return drop(self.captchas.unbounded_send(page)),
            reply => reply,
        };
        self.asking = None;
        match reply {
            Reply::Captcha(_) => {}
            Reply::SignedIn(token) => cx.emit(FormEvent::SignedIn(token)),
            Reply::Code(ticket) => {
                // Discord offers the app first; an account with only texts or backup codes starts there.
                let kind = ticket.kinds.first().copied().unwrap_or(CodeKind::App);
                self.password.update(cx, |password, cx| password.set_value("", window, cx));
                self.step = Step::Code { ticket, kind, texted: None };
                self.switch_code(kind, window, cx);
            }
            Reply::Texted(phone) => {
                if let Step::Code { texted, .. } = &mut self.step {
                    *texted = Some(phone.into());
                }
            }
            Reply::Refused(refusal) => {
                let field = match refusal.field {
                    Some(Field::Login) => Some(&self.login),
                    Some(Field::Password) => Some(&self.password),
                    Some(Field::Code) => Some(&self.code),
                    None => None,
                };
                if let Some(field) = field.cloned() {
                    field.update(cx, |field, cx| field.focus(window, cx));
                }
                self.refusal = Some(refusal);
            }
        }
        cx.notify();
    }

    // Changes which code is asked for; a text goes out as soon as texts are picked.
    fn switch_code(&mut self, to: CodeKind, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Code { ticket, kind, texted } = &mut self.step else { return };
        *kind = to;
        let text = (to == CodeKind::Sms && texted.is_none()).then(|| ticket.clone());
        self.refusal = None;
        self.code.update(cx, |code, cx| {
            code.set_value("", window, cx);
            code.focus(window, cx);
        });
        if let Some(ticket) = text {
            self.ask(password::text_me(ticket), window, cx);
        }
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.step, self.refusal, self.asking) = (Step::Login, None, None);
        self.password.update(cx, |password, cx| password.focus(window, cx));
        cx.notify();
    }

    fn said(&self, field: Field) -> Option<&str> {
        self.refusal.as_ref().filter(|r| r.field == Some(field)).map(|r| r.text.as_str())
    }

    // A field with room kept under it for what's wrong, so an error never moves the form.
    fn slot(&self, field: Field, cx: &Context<Self>) -> gpui_kit::Div {
        div().w_full().min_h_6().pt_1().children(self.said(field).map(|text| ui::FieldError::new(text.to_owned(), cx)))
    }

    fn login_step(&self, cx: &mut Context<Self>) -> AnyElement {
        let form = cx.entity().downgrade();
        let busy = self.busy();
        let (login_focus, password_focus) = (self.login.focus_handle(cx), self.password.focus_handle(cx));
        let eye = ui::Button::new("show-password")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::IconXs)
            .icon(if self.shown { Glyph::EyeSlash } else { Glyph::Eye })
            .tooltip_text(if self.shown { "Hide password" } else { "Show password" })
            .on_click(cx.listener(|this, _, window, cx| {
                this.shown = !this.shown;
                let masked = !this.shown;
                this.password.update(cx, |password, cx| password.set_masked(masked, window, cx));
                cx.emit(FormEvent::LookAway);
                cx.notify();
            }));
        let login = ui::Field::new("Email or phone number", cx)
            .child(ui::Input::new("login-name", Input::new(&self.login), &login_focus).error(self.said(Field::Login).is_some()).disabled(busy));
        let password = ui::Field::new("Password", cx).child(
            ui::Input::new("login-password", Input::new(&self.password), &password_focus).trailing(eye).error(self.said(Field::Password).is_some()).disabled(busy),
        );
        let forgot = ui::Button::new("forgot-password").variant(ui::ButtonVariant::Link).px_0().child("Forgot your password?").tooltip_text("Opens in your browser").on_click(|_, _, cx| cx.open_url(FORGOT));
        ui::col()
            .child(frame::heading(self.words.title.clone(), self.words.why.clone(), cx))
            .child(ways(Way::Password, move |_, cx| {
                form.update(cx, |_, cx| cx.emit(FormEvent::UsePhone)).ok();
            }))
            .child(ui::col().pt_4().child(login).child(self.slot(Field::Login, cx)).child(password).child(self.slot(Field::Password, cx)))
            .child(ui::row().pt_2().justify_between().child(forgot).child(self.go("Log in", cx)))
            .into_any_element()
    }

    fn go(&self, label: &'static str, cx: &mut Context<Self>) -> gpui_kit::Div {
        let at = self.go_at.clone();
        let button = ui::Button::new("login-go").size(ui::ButtonSize::Lg).loading(self.busy().then_some("Signing in\u{2026}")).child(label).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        div().relative().flex_none().child(button).child(canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {}).absolute().inset_0())
    }

    fn busy(&self) -> bool {
        self.asking.is_some() || self.entering
    }

    fn code_step(&self, kinds: &[CodeKind], kind: CodeKind, texted: Option<&SharedString>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let detail: SharedString = match (kind, texted) {
            (CodeKind::App, _) => "Enter the 6-digit code from your authenticator app.".into(),
            (CodeKind::Sms, Some(phone)) => format!("Enter the 6-digit code Discord texted to {phone}.").into(),
            (CodeKind::Sms, None) => "Discord is texting you a 6-digit code.".into(),
            (CodeKind::Backup, _) => "Enter one of the 8-character backup codes you saved.".into(),
        };
        let focus = self.code.focus_handle(cx);
        let wrong = self.said(Field::Code).is_some();
        let field = match kind {
            CodeKind::Backup => ui::Input::new("login-backup-code", Input::new(&self.code), &focus).error(wrong).into_any_element(),
            CodeKind::App | CodeKind::Sms => {
                let typed: Vec<char> = self.typed_code(cx).chars().collect();
                let next = typed.len().min(kind.digits() - 1);
                let focused = focus.is_focused(window);
                let cells = (0..kind.digits()).map(|i| ui::InputOTP::slot(typed.get(i).copied(), focused && i == next, cx).when(wrong, |cell| cell.border_color(palette::danger_ink(cx))));
                // The cells show what a clear field over them takes, so paste, undo and the keyboard work as in any other.
                div().relative().child(ui::row().gap_2().children(cells)).child(div().absolute().inset_0().opacity(0.).child(Input::new(&self.code).appearance(false).size_full())).into_any_element()
            }
        };
        let others = kinds.iter().filter(|other| **other != kind).map(|&other| {
            let label = match other {
                CodeKind::App => "Use your authenticator app",
                CodeKind::Sms => "Text me a code",
                CodeKind::Backup => "Use a backup code",
            };
            ui::Button::new(label).variant(ui::ButtonVariant::Link).px_0().child(label).on_click(cx.listener(move |this, _, window, cx| this.switch_code(other, window, cx)))
        });
        let others = ui::col().items_start().gap_2().children(others.collect::<Vec<_>>());
        ui::col()
            .child(frame::heading("One more check", detail, cx))
            .child(field)
            .child(self.slot(Field::Code, cx))
            .child(others)
            .child(
                ui::row()
                    .pt_6()
                    .justify_between()
                    .child(ui::Button::new("login-back").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Lg).child("Back").on_click(cx.listener(|this, _, window, cx| this.back(window, cx))))
                    .child(self.go("Verify code", cx)),
            )
            .into_any_element()
    }

    #[cfg(debug_assertions)]
    pub fn demo(&mut self, scene: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.login.update(cx, |login, cx| login.set_value("robin@example.com", window, cx));
        match scene {
            "login-code" => {
                self.answered(Reply::Code(Ticket::demo()), window, cx);
                self.code.update(cx, |code, cx| code.set_value("482", window, cx));
            }
            "login-refused" => {
                self.password.update(cx, |password, cx| password.set_value("not the one", window, cx));
                self.refuse(Field::Password, "Login or password is invalid.", window, cx);
            }
            _ => {}
        }
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("LoginForm");
        let step = match &self.step {
            Step::Login => self.login_step(cx),
            Step::Code { ticket, kind, texted } => {
                let (kinds, kind, texted) = (ticket.kinds.clone(), *kind, texted.clone());
                self.code_step(&kinds, kind, texted.as_ref(), window, cx)
            }
        };
        let whole = self.refusal.as_ref().filter(|r| r.field.is_none()).map(|r| div().pt_4().child(ui::FieldError::new(r.text.clone(), cx)));
        ui::col().w_full().child(step).children(whole)
    }
}
