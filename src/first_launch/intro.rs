// The intro's own view: it keeps time with its sound, draws a frame each time the display asks for one, and says when the
// page under it should come up and when it's over. Esc or Skip goes straight to the sign-in screen settling into place.
use std::{sync::Arc, time::{Duration, Instant}};

use gpui_kit::{AnyElement, Context, FocusHandle, IntoElement, KeyDownEvent, Render, WeakEntity, Window, WindowControlArea, canvas, div, prelude::*, px};

use super::scene::{BEAT, Home, Inks, Scene, beat};
use crate::{
    Waffle,
    login::frame,
    palette,
    sounds::{self, Score},
    ui::{self, Squircle},
};

const SCORE: &[u8] = include_bytes!("../../assets/sounds/first_launch/intro.ogg");
// The end of it alone, for reduced motion: the band's last bars and one bark.
const CALM: &[u8] = include_bytes!("../../assets/sounds/first_launch/calm.ogg");

// With no sound by now (no speakers, a device that won't open) the picture goes on without it.
const PATIENCE: Duration = Duration::from_millis(900);
const SETTLE: f32 = beat::SETTLE * BEAT;
const PAGE: f32 = beat::PAGE * BEAT;
const OVER: f32 = beat::SETTLED * BEAT + 0.1;
// With reduced motion the logo holds, then the page fades in over it.
const STILL_PAGE: f32 = 1.6;
const STILL_OVER: f32 = 2.;

// The time by the sound, or by the clock where there's no sound to go by.
struct Clock {
    score: Arc<Score>,
    asked: Instant,
    from: f32,
    silent: Option<Instant>,
}

impl Clock {
    fn start(still: bool, from: f32, muted: bool) -> Self {
        let score = sounds::play_score(if still { CALM } else { SCORE }, Duration::from_secs_f32(from), muted);
        Self { score, asked: Instant::now(), from, silent: None }
    }

    fn now(&mut self) -> f32 {
        let started = match (self.silent, self.score.started()) {
            (Some(at), _) | (None, Some(at)) => Some(at),
            (None, None) if self.asked.elapsed() > PATIENCE => {
                // Too late to keep time with: it would only play against the picture.
                self.score.end();
                Some(*self.silent.insert(Instant::now()))
            }
            (None, None) => None,
        };
        self.from + started.map_or(0., |at| at.elapsed().as_secs_f32())
    }
}

pub struct Intro {
    waffle: WeakEntity<Waffle>,
    focus: FocusHandle,
    clock: Clock,
    still: bool,
    muted: bool,
    page: bool,
    over: bool,
}

impl Intro {
    pub fn new(waffle: WeakEntity<Waffle>, muted: bool, cx: &mut Context<Self>) -> Self {
        let still = cx.reduce_motion();
        Self { waffle, focus: cx.focus_handle(), clock: Clock::start(still, 0., muted), still, muted, page: false, over: false }
    }

    fn mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.clock.score.mute(self.muted);
        let muted = self.muted;
        let waffle = self.waffle.clone();
        cx.defer(move |cx| {
            waffle.update(cx, |waffle, _| waffle.mute_first_launch(muted)).ok();
        });
        cx.notify();
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        let to = if self.still { STILL_PAGE } else { SETTLE };
        if self.clock.now() >= to {
            return;
        }
        self.clock.score.end();
        self.clock = Clock::start(self.still, to, self.muted);
        cx.notify();
    }

    // Tells the app, once each, that the page can start coming up and that the intro has gone.
    fn report(&mut self, t: f32, cx: &mut Context<Self>) {
        let (page, over) = if self.still { (STILL_PAGE, STILL_OVER) } else { (PAGE, OVER) };
        let (came, went) = (!self.page && t >= page, !self.over && t >= over);
        self.page |= came;
        self.over |= went;
        if came || went {
            let waffle = self.waffle.clone();
            cx.defer(move |cx| {
                waffle.update(cx, |waffle, cx| waffle.first_launch_page(went, cx)).ok();
            });
        }
    }
}

// The sign-in screen's own places in this window, which the last frame ends in.
fn home(window: &Window) -> Home {
    let panel = frame::panel_rect(window);
    Home { dog: frame::dog_place(panel), name: frame::name_place(window), panel }
}

pub(super) fn inks(cx: &gpui_kit::App) -> Inks {
    let (ground, dog) = palette::icon_inks();
    Inks { ground, dog, night: ui::mix(dog, gpui_kit::black(), 0.38), name: palette::logo_ink(cx) }
}

impl Render for Intro {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("First launch");
        let t = super::held().unwrap_or(self.clock.now());
        self.report(t, cx);
        if self.over {
            window.set_post_effect(None);
            return div().into_any_element();
        }
        window.request_animation_frame();
        if !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        let size = window.viewport_size();
        let scene = Scene::new(t, (f32::from(size.width), f32::from(size.height)), home(window), inks(cx));
        let settling = t >= if self.still { STILL_PAGE } else { SETTLE };
        let drawing = if self.still {
            let left = 1. - super::ease::smooth(super::ease::part(t, STILL_PAGE, STILL_OVER));
            layer(move |window, at| scene.paint_still(window, at)).opacity(left).into_any_element()
        } else {
            window.set_post_effect(scene.ripple(window.scale_factor()));
            moving(scene)
        };
        // lint-allow(raw-floating): ui::Popover::floating places a card; this is the whole window, over the sign-in screen it turns into
        div()
            .id("first-launch-intro")
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .occlude()
            // lint-allow(titlebar-clearance): a picture that only drags the window; its buttons are at the foot
            .window_control_area(WindowControlArea::Drag)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.skip(cx);
                }
            }))
            .child(drawing)
            .when(!settling, |intro| intro.child(self.controls(cx)))
            .into_any_element()
    }
}

impl Intro {
    fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let button = |id, label: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Secondary).scope(ui::ButtonScope::Media).child(label);
        ui::row()
            .absolute()
            .right_6()
            .bottom_6()
            .gap_2()
            .occlude()
            .text_size(ui::TEXT_SM)
            .child(button("first-launch-mute", if self.muted { "Unmute" } else { "Mute" }).on_click(cx.listener(|this, _, _, cx| this.mute(cx))))
            .child(button("first-launch-skip", "Skip intro").on_click(cx.listener(|this, _, _, cx| this.skip(cx))))
            .into_any_element()
    }
}

fn layer(paint: impl FnOnce(&mut Window, gpui_kit::Point<gpui_kit::Pixels>) + 'static) -> gpui_kit::Canvas<()> {
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(window, bounds.origin)).absolute().inset_0()
}

fn moving(scene: Scene) -> AnyElement {
    let panel = scene.opens().then(|| {
        let ([x, y, w, h], corner) = scene.panel();
        // lint-allow(custom-mark): ui::badged marks a corner; this is the window's whole colour shrinking into the sign-in's panel
        div()
            .absolute()
            // lint-allow(raw-px): on its way from the whole window to the sign-in's panel
            .left(px(x))
            // lint-allow(raw-px): on its way from the whole window to the sign-in's panel
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .squircle(ui::RADIUS_XL * corner)
            .bg(palette::icon_inks().0)
    });
    div().absolute().inset_0().child(layer(move |window, at| scene.paint_under(window, at))).children(panel).child(layer(move |window, at| scene.paint_over(window, at))).into_any_element()
}
