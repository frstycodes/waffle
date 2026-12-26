// Who's here: the accounts already on this computer, each a row to go in as or to log out of, and a way to add another
// (design/rebrand/launch.html). One account alone is welcomed back by its face instead.
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{Animation, AnimationExt, AnyElement, App, Bounds, Context, FontWeight, KeyDownEvent, Pixels, SharedString, Window, canvas, div, prelude::*, px};

use super::{Entrance, Going};
use crate::{
    Status, Waffle,
    accounts::{Account, MAX},
    icons::Glyph,
    login::{self, first_name, frame},
    mascot::Mood,
    motion, palette,
    ui::{self, Squircle},
};

const ROW: f32 = 64.;
const FACE: f32 = 44.;
const ALONE: f32 = 88.;
const GAP: f32 = 8.;
// A row that isn't the one going in.
const PASSED_OVER: f32 = 0.4;
// How long a logged-out account's row takes to close up.
const CLOSING: Duration = Duration::from_millis(220);

// What the accounts look like while one of them is on its way in.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Waiting,
    Going { slow: bool },
    PassedOver,
}

impl Part {
    fn of(id: &str, going: Option<&Going>) -> Self {
        match going {
            None => Self::Waiting,
            Some(going) if going.who.as_deref() == Some(id) => Self::Going { slow: going.slow },
            Some(_) => Self::PassedOver,
        }
    }
}

// Where a face was last drawn.
pub type Seat = Rc<Cell<Bounds<Pixels>>>;

// A face in its seat, which stays behind as a ring once the face has gone.
pub fn seated(face: impl IntoElement, size: f32, away: bool, seat: Seat, cx: &App) -> gpui_kit::Div {
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .when(away, |seat| seat.border_1().border_color(palette::line_strong(cx)))
        .when(!away, |seat| seat.child(face))
        .child(canvas(move |bounds, _, _| seat.set(bounds), |_, _, _, _| {}).absolute().inset_0())
}

impl Waffle {
    pub(super) fn accounts_page(&mut self, entrance: Entrance, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(launch) = &self.first_launch else { return div().into_any_element() };
        launch.greeter.update(cx, |greeter, _| greeter.mood = Mood::Idle);
        let body = match self.prefs.accounts.as_slice() {
            [only] if !launch.expired(&only.id) => self.welcome_back(only.clone(), entrance, cx),
            _ => self.choose_account(entrance, cx),
        };
        let foot = login::promise("Your accounts are kept on this computer.", cx);
        let end = self.back_to_accounts(cx);
        let left = frame::Column { id: "first-launch-accounts", end, body, foot: foot.into_any_element() };
        frame::columns(left, frame::panel(window, cx).child(frame::ground()), entrance, window, cx)
    }

    fn welcome_back(&self, account: Account, entrance: Entrance, cx: &mut Context<Self>) -> AnyElement {
        let part = Part::of(&account.id, self.going());
        let (name, seat) = (first_name(&account.name).to_owned(), Seat::default());
        let face = seated(ui::Avatar::new(account.avatar.clone(), ALONE), ALONE, matches!(part, Part::Going { .. }), seat.clone(), cx);
        let saying = match part {
            Part::Going { slow: true } => Some("Waiting for Discord\u{2026}"),
            Part::Going { slow: false } => Some("Signing in\u{2026}"),
            Part::Waiting | Part::PassedOver => None,
        };
        let go = ui::Button::new("continue-as")
            .size(ui::ButtonSize::Lg)
            .w_full()
            .loading(saying)
            .child(ui::line(format!("Continue as {name}")))
            .on_hover(cx.listener(|this, over: &bool, _, cx| this.notice_row(*over, cx)))
            .on_click(cx.listener(move |this, _, window, cx| this.pick_account(account.clone(), seat.get(), window, cx)));
        let add = ui::Button::new("add-another")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Lg)
            .w_full()
            .disabled(part != Part::Waiting)
            .child("Add another account")
            .on_click(cx.listener(|this, _, _, cx| this.first_launch_turn(false, None, cx)));
        ui::col()
            .child(entrance.piece(0., div().pb_5().child(face)))
            .child(entrance.piece(1., frame::heading(format!("Welcome back, {name}"), "Waffle has a new look. The rest is as you left it.", cx)))
            .child(entrance.piece(2., ui::col().gap_2().child(go).child(add)))
            .into_any_element()
    }

    fn choose_account(&self, entrance: Entrance, cx: &mut Context<Self>) -> AnyElement {
        let accounts = self.prefs.accounts.clone();
        let many = accounts.len();
        let going = self.going().is_some();
        let rows: Vec<AnyElement> = accounts.into_iter().enumerate().map(|(i, account)| entrance.piece(1. + i as f32 * 0.6, self.account_seat(account, cx))).collect();
        let more = if many < MAX {
            let plus = ui::row().flex_none().size(px(FACE)).justify_center().rounded_full().bg(palette::hover(cx)).child(ui::Icon::new(Glyph::Plus).size(ui::ICON_LG));
            let add = ui::Card::interactive("add-another", cx)
                .flat()
                .w_full()
                .h(px(ROW))
                .p_2p5()
                .justify_start()
                .gap_3()
                .text_size(ui::TEXT_LEAD)
                .child(plus)
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Add another account"))
                .when(!going, |add| add.on_click(cx.listener(|this, _, _, cx| this.first_launch_turn(false, None, cx))));
            entrance.piece(1.4 + many as f32 * 0.6, div().opacity(if going { PASSED_OVER } else { 1. }).child(add))
        } else {
            let full = div().pt_2().text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(palette::muted(cx)).child("Five is Discord's limit. Log out of one to add another.");
            entrance.piece(4., full.opacity(if going { PASSED_OVER } else { 1. }))
        };
        ui::col()
            .child(entrance.piece(0., frame::heading("Choose an account", "New look, same accounts.", cx)))
            .children(rows)
            .child(more)
            .into_any_element()
    }

    // One account's row and the gap under it, which close up together once it has been logged out.
    fn account_seat(&self, account: Account, cx: &mut Context<Self>) -> AnyElement {
        let id = account.id.clone();
        let (asking, closing) = self.first_launch.as_ref().map_or((false, false), |launch| (launch.asking.as_deref() == Some(id.as_str()), launch.closing.as_deref() == Some(id.as_str())));
        let row = if asking { self.asking_row(account, cx) } else { self.picking_row(account, cx) };
        let slot = div().w_full().h(px(ROW + GAP)).child(row);
        if !closing {
            return slot.into_any_element();
        }
        let ease = motion::ease_out();
        slot.overflow_hidden()
            .with_animation(SharedString::from(format!("closing-{id}")), Animation::new(CLOSING).with_easing(move |t| ease.sample(t)), |slot, t| slot.h(px((ROW + GAP) * (1. - t))).opacity(1. - t))
            .into_any_element()
    }

    fn picking_row(&self, account: Account, cx: &mut Context<Self>) -> AnyElement {
        let part = Part::of(&account.id, self.going());
        let expired = self.first_launch.as_ref().is_some_and(|launch| launch.expired(&account.id));
        let seat = Seat::default();
        let face = seated(ui::Avatar::new(account.avatar.clone(), FACE), FACE, matches!(part, Part::Going { .. }), seat.clone(), cx);
        let last = self.prefs.account.as_deref() == Some(account.id.as_str());
        let note = match part {
            Part::Going { slow: true } => Some(("Waiting for Discord\u{2026}", palette::muted(cx))),
            Part::Going { slow: false } => Some(("Signing in\u{2026}", palette::muted(cx))),
            _ if expired => Some(("Needs signing in again", palette::warning_ink(cx))),
            _ => last.then(|| ("Last used", palette::muted(cx))),
        };
        let who = ui::col()
            .flex_1()
            .child(ui::truncating(SharedString::from(format!("account-name-{}", account.id)), account.name.clone()).text_size(ui::TEXT_LEAD).line_height(ui::LINE_LEAD).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .children(note.map(|(note, ink)| ui::line(note).text_size(ui::TEXT_DETAIL).line_height(ui::LINE_DETAIL).text_color(ink)));
        let id = account.id.clone();
        let out = (part == Part::Waiting).then(|| {
            ui::Button::new(SharedString::from(format!("log-out-{id}")))
                .variant(ui::ButtonVariant::Secondary)
                .size(ui::ButtonSize::IconSm)
                .icon(Glyph::DoorExit)
                .tooltip_text(format!("Log out of {}", account.name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ask_to_log_out(Some(id.clone()), cx);
                }))
        });
        let row = ui::Card::interactive(SharedString::from(format!("account-{}", account.id)), cx).washed(cx).w_full().h(px(ROW)).p_2p5().pr_3().gap_3().child(face).child(who).children(out);
        if part != Part::Waiting {
            return div().opacity(if part == Part::PassedOver { PASSED_OVER } else { 1. }).child(row).into_any_element();
        }
        row.on_hover(cx.listener(|this, over: &bool, _, cx| this.notice_row(*over, cx)))
            .on_click(cx.listener(move |this, _, window, cx| this.pick_account(account.clone(), seat.get(), window, cx)))
            .into_any_element()
    }

    fn asking_row(&self, account: Account, cx: &mut Context<Self>) -> AnyElement {
        let strong = palette::strong(cx);
        let question = ui::row()
            .flex_1()
            .gap_1()
            .font_weight(FontWeight::MEDIUM)
            .text_color(strong)
            .child(div().flex_none().child("Log out of"))
            .child(ui::row().child(ui::truncating("log-out-name", account.name.clone())).child(div().flex_none().child("?")));
        let id = account.id;
        ui::row()
            .bg(palette::hover(cx))
            .squircle(ui::RADIUS_LG)
            .h(px(ROW))
            .pl_4()
            .pr_3()
            .gap_2()
            .child(question)
            .child(ui::Button::new("log-out-keep").variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.ask_to_log_out(None, cx))))
            .child(ui::Button::new("log-out-now").variant(ui::ButtonVariant::Destructive).child("Log out").on_click(cx.listener(move |this, _, _, cx| this.log_out_here(id.clone(), cx))))
            .into_any_element()
    }

    fn going(&self) -> Option<&Going> {
        self.first_launch.as_ref()?.going.as_ref()
    }

    // The dog pricks its ears at a row under the pointer.
    fn notice_row(&self, over: bool, cx: &mut Context<Self>) {
        if let Some(launch) = self.first_launch.as_ref().filter(|_| over && !cx.reduce_motion()) {
            launch.greeter.update(cx, |greeter, _| greeter.notice());
        }
    }

    fn ask_to_log_out(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let Some(launch) = &mut self.first_launch else { return };
        launch.asking = id;
        // lint-allow(global-notify): the accounts fill the window; no column is drawn under them
        cx.notify();
    }

    fn log_out_here(&mut self, id: String, cx: &mut Context<Self>) {
        let still = cx.reduce_motion();
        let Some(launch) = self.first_launch.as_mut().filter(|launch| launch.closing.is_none()) else { return };
        launch.closing = Some(id.clone());
        let demo = self.demo_guard(cx);
        self.after(if still { Duration::ZERO } else { CLOSING }, cx, move |this, cx| {
            match demo {
                true => this.prefs.accounts.retain(|account| account.id != id),
                false => _ = this.log_out_of(&id),
            }
            if let Some(launch) = &mut this.first_launch {
                (launch.asking, launch.closing) = (None, None);
            }
            if this.prefs.accounts.is_empty() {
                return this.first_launch_turn(false, None, cx);
            }
            // lint-allow(global-notify): the accounts fill the window; no column is drawn under them
            cx.notify();
        });
        // lint-allow(global-notify): the accounts fill the window; no column is drawn under them
        cx.notify();
    }

    // The header's way back: to the accounts from signing in, or out of a sign-in Discord isn't answering.
    pub(super) fn back_to_accounts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let launch = self.first_launch.as_ref()?;
        let button = |id: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Ghost);
        if let Some(going) = &launch.going {
            let stuck = going.slow && !going.entered;
            return stuck.then(|| button("stop-going").child("Cancel").on_click(cx.listener(|this, _, _, cx| this.stop_going(cx))).into_any_element());
        }
        if launch.choosing || self.prefs.accounts.is_empty() {
            return None;
        }
        let label = match self.prefs.accounts.as_slice() {
            [only] => format!("Back to {}", first_name(&only.name)),
            _ => "Back to accounts".to_owned(),
        };
        Some(button("back-to-accounts").child(ui::line(label)).on_click(cx.listener(|this, _, _, cx| this.first_launch_turn(true, None, cx))).into_any_element())
    }

    pub(super) fn stop_going(&mut self, cx: &mut Context<Self>) {
        let choosing = self.choosing_account();
        self.sign_in(cx);
        if choosing {
            self.wait_for_a_choice(cx);
        }
    }

    // The arrows move along the page's controls; Esc takes back a question, then the page.
    pub(super) fn first_launch_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(launch) = self.first_launch.as_ref().filter(|launch| launch.going.is_none()) else { return };
        let plain = !event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "down" if plain && launch.choosing => window.focus_next(cx),
            "up" if plain && launch.choosing => window.focus_prev(cx),
            "escape" if launch.asking.is_some() => self.ask_to_log_out(None, cx),
            "escape" if !launch.choosing && !self.prefs.accounts.is_empty() && matches!(self.status, Status::SignedOut(_)) => self.first_launch_turn(true, None, cx),
            _ => {}
        }
    }
}
