// Signing in: the question on the left, the dog on its own colour on the right. With a phone (Discord's code), or with
// an email and password and, where the account asks for one, a two-factor code (design/rebrand/onboard.js).
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, ElementId, Entity, FontWeight, HighlightStyle, Pixels, SharedString, StyledText, Window, div,
    prelude::*, px,
};
use qrcode::{EcLevel, QrCode};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::User,
    icons::Glyph,
    mascot::Mood,
    motion, palette, ui,
    updater::Status,
};

pub mod frame;
mod password;
pub(crate) mod phone;
mod update;

pub use password::{Form, FormEvent};

#[derive(Clone)]
pub enum Login {
    Preparing,
    Qr(Rc<Modules>),
    Scanned(Box<User>),
    /// Discord wants a captcha, shown over this, and then takes a moment to answer.
    Checking,
    Failed(SharedString),
    Password(Entity<Form>),
}

pub struct Modules {
    width: usize,
    dark: Vec<bool>,
}

impl Modules {
    // A link as a code; None when it's too long for one.
    pub(crate) fn of(url: &str) -> Option<Self> {
        Self::encode(url).ok()
    }

    fn encode(url: &str) -> Result<Self, qrcode::types::QrError> {
        // High error correction, so the mark in the cleared centre doesn't cost a scan.
        let code = QrCode::with_error_correction_level(url.as_bytes(), EcLevel::H)?;
        Ok(Self { width: code.width(), dark: code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect() })
    }
}

impl Login {
    pub fn qr(url: &str) -> Self {
        match Modules::encode(url) {
            Ok(modules) => Login::Qr(Rc::new(modules)),
            Err(error) => Login::Failed(error.to_string().into()),
        }
    }
}

// The two ways in, as the tabs show them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Phone,
    Password,
}

// What it's asking, and why.
#[derive(Clone)]
pub struct Words {
    pub title: SharedString,
    pub why: SharedString,
}

impl Default for Words {
    fn default() -> Self {
        Self { title: "Sign in to Discord".into(), why: "Your servers and friends are already there, so there's nothing to set up again.".into() }
    }
}

// How the screen stands around the question.
pub struct Look {
    pub words: Words,
    // Opposite the name: the way back.
    pub back: Option<AnyElement>,
    pub entrance: frame::Entrance,
    // Whether it draws its own dog; the first launch has one of its own.
    pub dog: bool,
    // Where the scanned face is, and whether it has left.
    pub seat: Rc<Cell<Bounds<Pixels>>>,
    pub away: bool,
}

impl Look {
    // Signing in from the app; `back` is the account to return to while adding another.
    pub fn plain(back: Option<crate::accounts::Account>, cx: &mut Context<Waffle>) -> Self {
        let back = back.map(|account| {
            let label = format!("Back to {}", first_name(&account.name));
            let button = ui::Button::new("back-to-account").variant(ui::ButtonVariant::Ghost).child(ui::line(label));
            button.on_click(cx.listener(move |this, _, window, cx| this.switch_account(account.id.clone(), window, cx))).into_any_element()
        });
        Self { words: Words::default(), back, entrance: frame::Entrance::NONE, dog: true, seat: Rc::default(), away: false }
    }
}

// What the dog beside it makes of it.
pub fn mood(login: &Login, window: &Window, cx: &App) -> Mood {
    match login {
        Login::Preparing | Login::Checking => Mood::Waiting,
        Login::Scanned(_) => Mood::Happy,
        Login::Password(form) if form.read(cx).hides_typing(window, cx) => Mood::Shy,
        Login::Qr(_) | Login::Failed(_) | Login::Password(_) => Mood::Idle,
    }
}

// `update`: the updater's status, offered here too, so a build that can't sign in can still be replaced.
pub fn render(login: &Login, look: Look, update: &Status, window: &mut Window, cx: &mut Context<Waffle>) -> AnyElement {
    let Look { words, back, entrance, dog, seat, away } = look;
    let body = match login {
        Login::Password(form) => form.clone().into_any_element(),
        Login::Preparing | Login::Qr(_) => phone_way(login, words, entrance, cx),
        Login::Scanned(user) => scanned(user, seat, away, cx),
        Login::Checking => checking(cx),
        Login::Failed(reason) => failed(reason, cx),
    };
    let kept = match login {
        Login::Password(_) => "Your password only ever goes to Discord.",
        _ => "Waffle never sees your password.",
    };
    let foot = ui::col().children(update::update_notice(update, matches!(login, Login::Failed(_)), cx)).child(promise(kept, cx));
    let beside = if dog { frame::dog("login-dog", mood(login, window, cx), cx) } else { frame::ground().into_any_element() };
    let panel = frame::panel(window, cx).child(beside);
    let left = frame::Column { id: "login", end: back, body, foot: foot.into_any_element() };
    frame::columns(left, panel, entrance, window, cx)
}

// The line at the foot: what happens to what you give it.
pub fn promise(text: &'static str, cx: &App) -> gpui_kit::Div {
    ui::row().gap_1p5().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_SM).flex_none()).child(div().flex_1().min_w_0().child(text))
}

fn phone_way(login: &Login, words: Words, entrance: frame::Entrance, cx: &mut Context<Waffle>) -> AnyElement {
    let this = cx.entity().downgrade();
    let code = match login {
        Login::Qr(modules) => arrive("card-qr", phone::qr_card(modules.clone(), cx)),
        _ => arrive("card-preparing", phone::blank_card()),
    };
    let ways = ways(Way::Phone, move |window, cx| {
        // lint-allow(waffle-notify): the other way in replaces the whole sign-in screen
        this.update(cx, |this, cx| this.sign_in_with_password(window, cx)).ok();
    });
    ui::col()
        .child(entrance.piece(0., frame::heading(words.title, words.why, cx)))
        .child(entrance.piece(1., ways))
        .child(entrance.piece(2., ui::row().pt_6().gap_5().child(code).child(phone::steps(cx).flex_1())))
        .into_any_element()
}

// The two ways in, side by side; `other` runs when the one not shown is picked.
fn ways(now: Way, other: impl Fn(&mut Window, &mut gpui_kit::App) + 'static) -> ui::Tabs {
    ui::Tabs::new("login-ways").stretch().labels(&["Phone", "Password"]).value(now as usize).on_value_change(move |i, window, cx| {
        if i != now as usize {
            other(window, cx);
        }
    })
}

fn scanned(user: &User, seat: Rc<Cell<Bounds<Pixels>>>, away: bool, cx: &mut Context<Waffle>) -> AnyElement {
    ui::col()
        .items_start()
        .child(div().pb_6().child(arrive("card-scanned", phone::avatar_pop(user, seat, away, cx))))
        .child(frame::heading(format!("Hi, {}!", first_name(&user.name)), "Approve the sign-in on your phone to finish.", cx))
        .child(phone::waiting("scanned-wait", "Check your phone", cx))
        .child(div().pt_4().child(ui::Button::new("new-code").variant(ui::ButtonVariant::Link).px_0().child("Not you? Get a new code").on_click(cx.listener(|this, _, _, cx| this.sign_in(cx)))))
        .into_any_element()
}

fn checking(cx: &mut Context<Waffle>) -> AnyElement {
    ui::col()
        .items_start()
        .child(frame::heading("Almost there", "Discord has one quick check, then you're in.", cx))
        .child(phone::waiting("checking-wait", "Finishing sign-in\u{2026}", cx))
        .into_any_element()
}

// What happened in plain words, then the system's own reason verbatim.
fn failed(reason: &SharedString, cx: &mut Context<Waffle>) -> AnyElement {
    let said = HighlightStyle { color: Some(palette::text(cx)), font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
    ui::col()
        .items_start()
        .child(frame::heading("Sign-in didn't finish", "Sign-in stopped before it was approved. Get a new code and scan it again.", cx))
        .child(div().w_full().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).child(StyledText::new(format!("{REASON}{reason}")).with_highlights([(REASON.len()..REASON.len() + reason.len(), said)])))
        .child(div().pt_4().child(ui::Button::new("retry").size(ui::ButtonSize::Lg).child(Icon::new(Glyph::TryAgain).size(ui::ICON_MD)).child("Try again").on_click(cx.listener(|this, _, _, cx| this.sign_in(cx)))))
        .into_any_element()
}

// GAP: the design reads "Discord said:", but auth.rs's errors also come from the network and the
// captcha page, so the label doesn't name a source.
const REASON: &str = "Reason: ";

// What to call someone: a short name whole ("not kiwi"), a long one by its first word.
pub fn first_name(name: &str) -> &str {
    const SHORT: usize = 16;
    let name = name.trim();
    if name.chars().count() <= SHORT { name } else { name.split_whitespace().next().unwrap_or(name) }
}

// Each phase's card arrives from 12px below and scale 0.97, fading in on the spring.
fn arrive(id: impl Into<ElementId>, card: impl IntoElement) -> AnyElement {
    let spring = motion::ease_spring();
    div()
        .child(card)
        .with_animation(id, Animation::new(Duration::from_millis(260)).with_easing(move |t| spring.sample(t)), |el, t| {
            // lint-allow(raw-px): the rise's distance is computed from the animation's progress.
            el.translate_y(px(12. * (1. - t))).scale(0.97 + 0.03 * t).opacity(t.clamp(0., 1.))
        })
        .into_any_element()
}
