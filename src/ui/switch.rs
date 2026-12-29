// shadcn/ui's Switch, as iOS draws it: a wide pill with a long capsule knob, the accent when on.
use std::{rc::Rc, sync::atomic::{AtomicBool, Ordering}, time::Duration};

use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Div, ElementId, Entity, HitboxBehavior, InteractiveElement, Interactivity, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    base::{Transition, transition},
    canvas, div, prelude::FluentBuilder, px,
};

use super::{DUR_POP, control, hover_fade, mix, shadow, stretch};
use super::Icon;
use crate::{icons::Glyph, motion, palette};

// macOS 27's own switch, measured: 54 by 24 with a 32 by 20 knob 2 in from the edge, which grows to 52 by 33 while held,
// the dark line round it included.
const TRACK: (f32, f32) = (54., 24.);
const KNOB: (f32, f32) = (32., 20.);
const HELD: (f32, f32) = (50., 31.);
const INSET: f32 = 2.;
const DIMMED: f32 = 0.45;

// Settings › Accessibility's switch indicators, read while laying out.
static SWITCH_ICONS: AtomicBool = AtomicBool::new(false);

pub fn set_switch_icons(on: bool) {
    SWITCH_ICONS.store(on, Ordering::Relaxed);
}

type ClickListener = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// A setting that applies at once. The knob springs across (300ms on the touch spring) while the track's fill
// fades to the accent. The knob is white off and, on, the ink that reads on the accent, which is dark where the accent is
// light; with glass on it swells into a clear lens while it's held. It can be
// dragged too: the knob follows the pointer and settles on the nearer side. The caller toggles on `.on_click`.
// Keywords: switch, toggle switch, on off, draggable, slide, setting, boolean, shadcn
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    base: Stateful<Div>,
    checked: bool,
    // Whether it has its own click. One that only shows its row's state leaves the keyboard to the row.
    live: bool,
    disabled: bool,
    on_click: Option<ClickListener>,
    children: Vec<AnyElement>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self { base: div().id(id.clone()), id, checked: false, live: false, disabled: false, on_click: None, children: Vec::new() }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    // Dimmed, and deaf to clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        if self.disabled {
            return track(self.base, &id, Track { on: self.checked, dimmed: true, ..Default::default() }, window, cx).children(self.children).into_any_element();
        }
        let base = self.base.when_some(self.on_click.clone(), |base, listener| base.on_click(move |event, window, cx| listener(event, window, cx)));
        let held = window.use_keyed_state(control::part(&id, "held"), cx, |_, _| false);
        let pressed = *held.read(cx);
        let (down, up, up_out) = (hold(&held, true, window), hold(&held, false, window), hold(&held, false, window));
        track(base, &id, Track { on: self.checked, pressed, drag: Some(Drag { click: self.on_click }), dimmed: false }, window, cx)
            .when(self.live, control::tab_stop)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, down)
            // In the capture phase: a drag that ends where it began keeps its release from everything else.
            .capture_any_mouse_up(up)
            .on_mouse_up_out(MouseButton::Left, up_out)
            .children(self.children)
            .into_any_element()
    }
}

impl Styled for Switch {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Switch {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for Switch {
    fn on_click(mut self, listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.live = true;
        self.on_click = Some(Rc::new(listener));
        self
    }
}

impl ParentElement for Switch {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

// A mouse listener that records whether the switch is held down.
pub(super) fn hold<E: 'static>(held: &gpui_kit::Entity<bool>, value: bool, window: &Window) -> impl Fn(&E, &mut Window, &mut App) + 'static {
    window.listener_for(held, move |h: &mut bool, _: &E, _, cx| {
        if *h != value {
            *h = value;
            cx.notify();
        }
    })
}

// A switch that can be dragged, and its own click, for a drag let go past the switch's edge.
pub(super) struct Drag {
    pub(super) click: Option<ClickListener>,
}

// Where a dragged knob is: the pointer's x where it was grabbed, and how far across it is once it has moved.
#[derive(Default)]
struct Grip {
    from: Option<Pixels>,
    at: Option<f32>,
}

const TRAVEL: f32 = TRACK.0 - KNOB.0 - 2. * INSET;
// A press that moves less than this is a click.
const SLOP: f32 = 3.;

// Follows a drag that starts on the track. A drag across lets the release through, so it lands as the click that toggles
// the switch or its row; one that comes back swallows it.
fn grip(state: &Entity<Grip>, on: bool, click: Option<ClickListener>) -> impl IntoElement + use<> {
    let state = state.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            let grab = state.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                    grab.update(cx, |grip, _| *grip = Grip { from: Some(event.position.x), at: None });
                }
            });
            let drag = state.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                let Some(from) = drag.read(cx).from.filter(|_| phase.capture()) else { return };
                let moved = f32::from(event.position.x - from);
                drag.update(cx, |grip, cx| {
                    let at = Some((if on { 1. } else { 0. } + moved / TRAVEL).clamp(0., 1.));
                    if (grip.at.is_some() || moved.abs() > SLOP) && grip.at != at {
                        grip.at = at;
                        cx.notify();
                    }
                });
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if !phase.bubble() || event.button != MouseButton::Left || state.read(cx).from.is_none() {
                    return;
                }
                let at = state.update(cx, |grip, cx| {
                    cx.notify();
                    std::mem::take(grip).at
                });
                let Some(at) = at else { return };
                if (at >= 0.5) == on {
                    cx.stop_propagation();
                } else if let Some(click) = click.as_ref().filter(|_| !bounds.contains(&event.position)) {
                    cx.stop_propagation();
                    click(&ClickEvent::default(), window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

// How a track is drawn; `pressed` comes from whoever holds it (the switch, or its toggle row).
#[derive(Default)]
pub(super) struct Track {
    pub(super) on: bool,
    pub(super) pressed: bool,
    pub(super) drag: Option<Drag>,
    pub(super) dimmed: bool,
}

// The switch's track and knob.
pub(super) fn track<E: Styled + ParentElement>(base: E, id: &ElementId, state: Track, window: &mut Window, cx: &mut App) -> E {
    let Track { on, pressed, drag, dimmed } = state;
    let spring = || Transition::new(Duration::from_millis(300)).easing(motion::ease_spring());
    let state = window.use_keyed_state(control::part(id, "grip"), cx, |_, _| Grip::default());
    let dragged = drag.is_some().then(|| state.read(cx).at).flatten();
    let rest = if on { 1. } else { 0. };
    // Under the pointer it's exactly where the pointer has it; let go, it springs from there.
    let follow = if dragged.is_some() { Transition::new(Duration::ZERO) } else { spring() };
    let travel = transition(control::part(id, "travel"), dragged.unwrap_or(rest), follow, window, cx);
    let swell = transition(control::part(id, "swell"), if pressed { 1. } else { 0. }, spring(), window, cx);
    let fill = transition(control::part(id, "fill"), dragged.map_or(rest, f32::round), Transition::new(DUR_POP).easing(motion::ease_out()), window, cx);
    let clear = hover_fade(control::part(id, "glass"), pressed, window, cx);
    let glass = super::glass_on();
    let grown = if glass { (HELD.0 / KNOB.0 - 1., HELD.1 / KNOB.1 - 1.) } else { (0.25, 0.4) };
    let ink = mix(gpui_kit::white(), palette::on_accent_mark(), fill.clamp(0., 1.));
    let knob = stretch(div().absolute().top(px(INSET)).left(px(INSET)).w(px(KNOB.0)).h(px(KNOB.1)).translate_x(px(TRAVEL * travel)), 1. + grown.0 * swell, 1. + grown.1 * swell)
        .rounded_full()
        .map(|k| match glass {
            // Dimmed as one picture: a see-through knob would show the track and its own shadow.
            _ if dimmed => k.bg(mix(super::theme::background(cx), ink, DIMMED)),
            true if clear > 0. => super::glass::thumb_glass(k, ink, clear, 0.),
            true => k.bg(ink).shadow(knob_shadow()),
            false => k.bg(mix(ink, ink.opacity(0.42), clear)).shadow(knob_glass(clear)),
        })
        .when(SWITCH_ICONS.load(Ordering::Relaxed), |k| k.flex().items_center().justify_center().child(switch_indicator(fill > 0.5)));
    base.w(px(TRACK.0)).h(px(TRACK.1)).flex_none().relative().rounded_full().bg(mix(palette::switch_off(cx), palette::accent_mark(), fill.clamp(0., 1.)).opacity(if dimmed { DIMMED } else { 1. }))
        .children(drag.map(|drag| grip(&state, on, drag.click)))
        .child(knob)
}

// "Show on/off indicators": a tick in the accent or a cross in dark ink, each on its own knob.
fn switch_indicator(on: bool) -> Icon {
    let (glyph, ink) = if on { (Glyph::Checkmark, palette::accent_mark()) } else { (Glyph::X, gpui_kit::black().opacity(0.6)) };
    Icon::new(glyph).size(px(12.)).text_color(ink)
}

// The knob's shadows, from resting (`t` 0) to pressed glass (`t` 1): a lit inner rim and a deeper drop.
fn knob_glass(t: f32) -> Vec<BoxShadow> {
    if t <= 0. {
        return knob_shadow();
    }
    let (white, black) = (gpui_kit::white(), gpui_kit::black());
    vec![
        shadow(white.opacity(0.7 * t), 0., 0., 0., t, true),
        shadow(white.opacity(0.9 * t), 0., t, t, 0., true),
        shadow(black.opacity(0.12 + 0.13 * t), 0., 1. + 3. * t, 3. + 9. * t, 0., false),
    ]
}

fn knob_shadow() -> Vec<BoxShadow> {
    let black = gpui_kit::black();
    vec![shadow(black.opacity(0.08), 0., 0.5, 0.75, 0., false), shadow(black.opacity(0.06), 0., 1., 5., 0., false)]
}

