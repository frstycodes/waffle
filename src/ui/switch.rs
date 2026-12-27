// shadcn/ui's Switch, as iOS draws it: a wide pill with a long capsule knob, the accent when on.
use std::{sync::atomic::{AtomicBool, Ordering}, time::Duration};

use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, Div, ElementId, InteractiveElement, Interactivity, IntoElement, MouseButton, ParentElement, RenderOnce, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    base::{Transition, transition},
    div, prelude::FluentBuilder, px,
};

use super::{DUR_POP, control, hover_fade, mix, shadow, stretch};
use super::Icon;
use crate::{icons::Glyph, motion, palette};

// The system switch's proportions (54 by 24 with a 32 by 20 knob, 2 in from the edge), a step smaller.
const TRACK: (f32, f32) = (50., 22.);
const KNOB: (f32, f32) = (30., 18.);
const INSET: f32 = 2.;

// Settings › Accessibility's switch indicators, read while laying out.
static SWITCH_ICONS: AtomicBool = AtomicBool::new(false);

pub fn set_switch_icons(on: bool) {
    SWITCH_ICONS.store(on, Ordering::Relaxed);
}

type ClickListener = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// A setting that applies at once. The knob springs across (300ms on the touch spring) while the track's fill
// fades to the accent, and while pressed it swells into glass. The caller toggles on `.on_click`.
// Keywords: switch, toggle switch, on off, setting, boolean, shadcn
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
            return track(self.base, &id, self.checked, false, window, cx).opacity(0.45).children(self.children).into_any_element();
        }
        let base = self.base.when_some(self.on_click, |base, listener| base.on_click(listener));
        let held = window.use_keyed_state(control::part(&id, "held"), cx, |_, _| false);
        let pressed = *held.read(cx);
        let (down, up, up_out) = (hold(&held, true, window), hold(&held, false, window), hold(&held, false, window));
        track(base, &id, self.checked, pressed, window, cx)
            .when(self.live, control::tab_stop)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, down)
            .on_mouse_up(MouseButton::Left, up)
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
        self.on_click = Some(Box::new(listener));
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

// The switch's track and knob, `pressed` coming from whoever holds it (the switch, or its toggle row).
pub(super) fn track<E: Styled + ParentElement>(base: E, id: &ElementId, on: bool, pressed: bool, window: &mut Window, cx: &mut App) -> E {
    let spring = || Transition::new(Duration::from_millis(300)).easing(motion::ease_spring());
    let travel = transition(control::part(id, "travel"), if on { 1. } else { 0. }, spring(), window, cx);
    let swell = transition(control::part(id, "swell"), if pressed { 1. } else { 0. }, spring(), window, cx);
    let fill = transition(control::part(id, "fill"), if on { 1. } else { 0. }, Transition::new(DUR_POP).easing(motion::ease_out()), window, cx);
    let glass = hover_fade(control::part(id, "glass"), pressed, window, cx);
    // White off; on, the ink that reads on the accent, which is dark where the accent is light.
    let rest = mix(gpui_kit::white(), palette::on_accent_mark(), fill.clamp(0., 1.));
    let knob = stretch(div().absolute().top(px(INSET)).left(px(INSET)).w(px(KNOB.0)).h(px(KNOB.1)).translate_x(px((TRACK.0 - KNOB.0 - 2. * INSET) * travel)), 1. + 0.25 * swell, 1. + 0.4 * swell)
        .rounded_full()
        .bg(mix(rest, rest.opacity(0.42), glass))
        .shadow(knob_glass(glass))
        .when(SWITCH_ICONS.load(Ordering::Relaxed), |k| k.flex().items_center().justify_center().child(switch_indicator(fill > 0.5)));
    // Off is a wash, so it stands out from whatever it's on, a hovered row too.
    base.w(px(TRACK.0)).h(px(TRACK.1)).flex_none().relative().rounded_full().bg(mix(palette::line_strong(cx), palette::accent_mark(), fill.clamp(0., 1.))).child(knob)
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
    vec![shadow(black.opacity(0.12), 0., 1., 3., 0., false)]
}

