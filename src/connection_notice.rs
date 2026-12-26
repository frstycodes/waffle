// Offline, the whole window turns into the connecting screen, as Discord's does: the dog running, "Connecting…" over a tip,
// and after a while Discord's trouble line: its own incident when it has one. A blip shows nothing; once the gateway is back the dog jumps into the
// logo and the screen fades to the app. The gateway retries on its own, so the screen has nothing to press, unless Discord refused us
// for good. Its own view, so its
// timers redraw this screen and not the app.
use std::time::Duration;

use gpui_kit::{Animation, AnimationExt, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Task, WeakEntity, Window, div, prelude::*, px};

use crate::{Waffle, mascot::{self, Runner}, motion, palette, status_page, ui};

// A drop shorter than this (a resume after sleep, a hiccup) shows nothing.
const GRACE: Duration = Duration::from_millis(1500);
const TIPS: [&str; 6] = [
    "Press Shift and Enter to start a new line in a message.",
    "Press the up arrow in an empty message box to edit your last message.",
    "Right-click a server to mark everything in it as read.",
    "Drop a file anywhere on a conversation to send it.",
    "Type a colon and a few letters to find an emoji.",
    "Press Escape to jump to the newest message and mark the channel read.",
];
// From the drop until Discord's "having trouble" line.
const TROUBLE: Duration = Duration::from_secs(10);
const SUPPORT_POSTS: &str = "https://twitter.com/discord_support";
const DOG: f32 = 128.;
// The dog's strip of the screen: room for the jump above it.
const STAGE_HEIGHT: f32 = 176.;
// The connecting screen's column of text.
const TEXT_WIDTH: f32 = 360.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Hidden,
    // Dropped, inside the grace period: not shown yet.
    Dropped,
    Connecting,
    Trouble,
    // Discord closed the connection for good: nothing retries until asked.
    Stopped,
    // Back online: the dog jumps into the logo.
    Landing,
    // Then the screen fades out and hides.
    Back,
}

pub(crate) struct ConnectionNotice {
    phase: Phase,
    waffle: WeakEntity<Waffle>,
    tip: &'static str,
    // What Discord says is wrong, once the trouble line shows.
    incident: Option<status_page::Incident>,
    dog: Runner,
    _timer: Option<Task<()>>,
}

impl ConnectionNotice {
    fn lost(&mut self, cx: &mut Context<Self>) {
        let Some((phase, first)) = on_lost(self.phase) else { return };
        self.tip = TIPS[rand::random::<usize>() % TIPS.len()];
        self.incident = None;
        self.dog = Runner::new(0.);
        self.set(phase, cx);
        self._timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(first).await;
            this.update(cx, |this, cx| this.set(Phase::Connecting, cx)).ok();
            cx.background_executor().timer(TROUBLE.saturating_sub(first)).await;
            this.update(cx, |this, cx| this.set(Phase::Trouble, cx)).ok();
            let incident = status_page::current_incident().await;
            this.update(cx, |this, cx| {
                this.incident = incident;
                cx.notify();
            })
            .ok();
        }));
    }

    fn restored(&mut self, cx: &mut Context<Self>) {
        let phase = on_restored(self.phase);
        if phase == self.phase {
            return;
        }
        self.set(phase, cx);
        self._timer = (phase == Phase::Landing).then(|| {
            self.dog.land();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(mascot::LANDING).await;
                this.update(cx, |this, cx| this.set(Phase::Back, cx)).ok();
                cx.background_executor().timer(ui::DUR_POP).await;
                this.update(cx, |this, cx| this.set(Phase::Hidden, cx)).ok();
            })
        });
    }

    fn stopped(&mut self, cx: &mut Context<Self>) {
        self._timer = None;
        self.set(Phase::Stopped, cx);
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        self.set(Phase::Connecting, cx);
        self.waffle
            .update(cx, |waffle, cx| match waffle.token.clone() {
                Some(token) => waffle.connect(token, cx),
                None => waffle.sign_in(cx),
            })
            .ok();
    }

    fn set(&mut self, phase: Phase, cx: &mut Context<Self>) {
        if self.phase != phase {
            self.phase = phase;
            cx.notify();
        }
    }
}

impl Render for ConnectionNotice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ConnectionNotice");
        let (title, detail): (SharedString, Option<SharedString>) = match (self.phase, &self.incident) {
            (Phase::Hidden | Phase::Dropped, _) => return div().into_any_element(),
            (Phase::Connecting | Phase::Landing | Phase::Back, _) => ("Connecting…".into(), Some(format!("Did you know? {}", self.tip).into())),
            (Phase::Trouble, Some(incident)) => (incident.name.clone().into(), Some(incident.update.clone().into())),
            (Phase::Trouble, None) => ("Looks like we’re having trouble connecting…".into(), Some("Check your internet connection. Waffle keeps trying and picks up where you left off.".into())),
            (Phase::Stopped, _) => ("Discord turned this connection down".into(), Some("Trying again may help. If it doesn’t, look for a newer version of Waffle.".into())),
        };
        let status = matches!(self.phase, Phase::Trouble | Phase::Stopped).then(|| ui::Button::new("connection-status").variant(ui::ButtonVariant::Secondary).child("Server Status").on_click(|_, _, cx| cx.open_url(status_page::PAGE)));
        let trouble = status.is_some().then(|| {
            let tweet = ui::Button::new("connection-tweet").variant(ui::ButtonVariant::Link).child("Tweet Us").on_click(|_, _, cx| cx.open_url(SUPPORT_POSTS));
            ui::row().gap_1p5().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Connection problems? Let us know!").child(tweet)
        });
        let again = (self.phase == Phase::Stopped).then(|| ui::Button::new("connection-again").child("Try Again").on_click(cx.listener(|this, _, _, cx| this.try_again(cx))));
        let leaving = self.phase == Phase::Back;
        let text = ui::col()
            .w(px(TEXT_WIDTH))
            .max_w_full()
            .items_center()
            .gap_1()
            .text_center()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
            .children(detail.map(|d| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(d)));
        let screen = ui::col()
            .id("connection-screen")
            .occlude()
            .absolute()
            .inset_0()
            .p_6()
            .items_center()
            .justify_center()
            .gap_6()
            .bg(palette::surface(palette::Level::Page, cx))
            // The window still drags by its top edge, as it does by the header this covers, short of Windows' caption buttons.
            // lint-allow(titlebar-clearance): ends at window_controls::WIDTH from the right; the traffic lights are native and draw over it
            .child(div().absolute().top_0().left_0().right(px(crate::window_controls::WIDTH)).h(px(crate::layout::HEADER_HEIGHT)).window_control_area(gpui_kit::WindowControlArea::Drag))
            .child(div().w_full().h(px(STAGE_HEIGHT)).flex_none().child(self.dog.draw(DOG, palette::logo_ink(cx), window, cx)))
            .child(text)
            .children((status.is_some() || again.is_some()).then(|| ui::row().gap_2().children(again).children(status)))
            .children(trouble);
        let fade = Animation::new(ui::DUR_POP).with_easing(|t| motion::ease_out().sample(t));
        let id = if leaving { "connection-leave" } else { "connection-enter" };
        screen.with_animation(id, fade, move |s, t| s.opacity(if leaving { 1. - t } else { t })).into_any_element()
    }
}

impl Waffle {
    pub(crate) fn connection_notice(&mut self, cx: &mut Context<Self>) -> Entity<ConnectionNotice> {
        let waffle = cx.weak_entity();
        self.parts.connection.get_or_insert_with(|| cx.new(|_| ConnectionNotice { phase: Phase::Hidden, waffle, tip: TIPS[0], incident: None, dog: Runner::new(0.), _timer: None })).clone()
    }

    pub(crate) fn connection_lost(&mut self, cx: &mut Context<Self>) {
        self.connection_notice(cx).update(cx, |notice, cx| notice.lost(cx));
    }

    // Discord refused the connection for good (its close codes 4010 to 4014).
    pub(crate) fn connection_stopped(&mut self, reason: String, cx: &mut Context<Self>) {
        eprintln!("gateway: stopped, {reason}");
        self.finish_splash(cx);
        self.connection_notice(cx).update(cx, |notice, cx| notice.stopped(cx));
    }

    pub(crate) fn connection_restored(&mut self, cx: &mut Context<Self>) {
        self.connection_notice(cx).update(cx, |notice, cx| notice.restored(cx));
    }
}

// A drop: the phase to show now and how long until the screen, or None if a drop is already under way.
// Dropped again while the screen is leaving brings it straight back, with no second grace.
fn on_lost(phase: Phase) -> Option<(Phase, Duration)> {
    match phase {
        Phase::Dropped | Phase::Connecting | Phase::Trouble => None,
        Phase::Landing | Phase::Back | Phase::Stopped => Some((Phase::Connecting, Duration::ZERO)),
        Phase::Hidden => Some((Phase::Dropped, GRACE)),
    }
}

// Back online: take the screen away if it was shown, else nothing to undo.
fn on_restored(phase: Phase) -> Phase {
    match phase {
        Phase::Connecting | Phase::Trouble | Phase::Stopped => Phase::Landing,
        Phase::Landing | Phase::Back => phase,
        Phase::Hidden | Phase::Dropped => Phase::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blip_shows_nothing_and_a_shown_drop_leaves() {
        assert_eq!(on_lost(Phase::Hidden), Some((Phase::Dropped, GRACE)));
        assert_eq!(on_restored(Phase::Dropped), Phase::Hidden, "back inside the grace period");
        assert_eq!(on_restored(Phase::Connecting), Phase::Landing);
        assert_eq!(on_restored(Phase::Trouble), Phase::Landing);
        assert_eq!(on_restored(Phase::Stopped), Phase::Landing, "trying again worked");
        assert_eq!(on_lost(Phase::Trouble), None, "a second drop event keeps the timers running");
        assert_eq!(on_lost(Phase::Back), Some((Phase::Connecting, Duration::ZERO)));
    }
}
