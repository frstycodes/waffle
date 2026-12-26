// Offline, the whole window turns into the connecting screen, as Discord's does: the dog running, "Connecting…",
// and after a while Discord's trouble line. A blip shows nothing; once the gateway is back the dog jumps into the
// logo and the screen fades to the app. The gateway retries on its own, so the screen has nothing to press. Its own view, so its
// timers redraw this screen and not the app.
use std::time::Duration;

use gpui_kit::{Animation, AnimationExt, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Task, Window, div, prelude::*, px};

use crate::{Waffle, mascot::{self, Runner}, motion, palette, ui};

// A drop shorter than this (a resume after sleep, a hiccup) shows nothing.
const GRACE: Duration = Duration::from_millis(1500);
// From the drop until Discord's "having trouble" line.
const TROUBLE: Duration = Duration::from_secs(10);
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
    // Back online: the dog jumps into the logo.
    Landing,
    // Then the screen fades out and hides.
    Back,
}

pub(crate) struct ConnectionNotice {
    phase: Phase,
    dog: Runner,
    _timer: Option<Task<()>>,
}

impl ConnectionNotice {
    fn lost(&mut self, cx: &mut Context<Self>) {
        let Some((phase, first)) = on_lost(self.phase) else { return };
        self.dog = Runner::new(0.);
        self.set(phase, cx);
        self._timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(first).await;
            this.update(cx, |this, cx| this.set(Phase::Connecting, cx)).ok();
            cx.background_executor().timer(TROUBLE.saturating_sub(first)).await;
            this.update(cx, |this, cx| this.set(Phase::Trouble, cx)).ok();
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
        let (title, detail) = match self.phase {
            Phase::Hidden | Phase::Dropped => return div().into_any_element(),
            Phase::Connecting | Phase::Landing | Phase::Back => ("Connecting…", None),
            Phase::Trouble => ("Looks like we’re having trouble connecting…", Some("Check your internet connection. Waffle keeps trying and picks up where you left off.")),
        };
        let leaving = self.phase == Phase::Back;
        let text = ui::col()
            .w(px(TEXT_WIDTH))
            .max_w_full()
            .items_center()
            .gap_1()
            .text_center()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
            .children(detail.map(|d| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(SharedString::from(d))));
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
            .child(text);
        let fade = Animation::new(ui::DUR_POP).with_easing(|t| motion::ease_out().sample(t));
        let id = if leaving { "connection-leave" } else { "connection-enter" };
        screen.with_animation(id, fade, move |s, t| s.opacity(if leaving { 1. - t } else { t })).into_any_element()
    }
}

impl Waffle {
    pub(crate) fn connection_notice(&mut self, cx: &mut Context<Self>) -> Entity<ConnectionNotice> {
        self.parts.connection.get_or_insert_with(|| cx.new(|_| ConnectionNotice { phase: Phase::Hidden, dog: Runner::new(0.), _timer: None })).clone()
    }

    pub(crate) fn connection_lost(&mut self, cx: &mut Context<Self>) {
        self.connection_notice(cx).update(cx, |notice, cx| notice.lost(cx));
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
        Phase::Landing | Phase::Back => Some((Phase::Connecting, Duration::ZERO)),
        Phase::Hidden => Some((Phase::Dropped, GRACE)),
    }
}

// Back online: take the screen away if it was shown, else nothing to undo.
fn on_restored(phase: Phase) -> Phase {
    match phase {
        Phase::Connecting | Phase::Trouble => Phase::Landing,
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
        assert_eq!(on_lost(Phase::Trouble), None, "a second drop event keeps the timers running");
        assert_eq!(on_lost(Phase::Back), Some((Phase::Connecting, Duration::ZERO)));
    }
}
