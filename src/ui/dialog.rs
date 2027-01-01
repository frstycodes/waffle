// Dialogs: a card over the scrim that pops from its centre and, whenever its content changes (a tab
// switch, a list filling in), springs to its new height instead of snapping.
use std::time::Duration;

use gpui_kit::{
    AnimationElement, AnimationExt, AnyElement, App, Div, ElementId, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, ScrollHandle, Stateful, StatefulInteractiveElement, Styled, Window,
    base::{FocusTrapElement as _, Spring, spring},
    div, prelude::FluentBuilder, px,
};

use super::{
    DUR_PANEL, DUR_POP, RADIUS_XL, Squircle,
    control::part,
    focus_layer::{HeldContent, LayerKind, hold, mark},
    shadow_pop,
};
use crate::{motion, palette};

// Fast and critically damped: a resize never overshoots, and a change mid-flight retargets from the live height.
const RESIZE: Spring = Spring::new(Duration::from_millis(150)).with_epsilon(0.5);
// Glass has a little give.
const GIVING: Spring = Spring::new(Duration::from_millis(180)).with_damping(0.75).with_epsilon(0.5);
// In device pixels: over the one that rounding moves a height by, under the two of a real change.
const REDRAWN_DRIFT: f32 = 1.5;

// Share of the window a dialog may fill before its own scroller takes over.
const MAX_HEIGHT: f32 = 0.92;

// The padding a glass dialog's body keeps, its edge's rounded part.
const GLASS_PADDING: f32 = 10.;

/// A dialog's card around `body`, `width` wide. The card owns the height: it measures `body` each
/// layout and springs to it, clipping while it travels. Reduced motion lands on the new height at once.
/// `body` is laid out at its natural height (capped to the window), so a scroller inside it must carry
/// its own `max_h` or `flex_1().min_h_0()`.
pub fn dialog(id: impl Into<ElementId>, width: f32, body: Div, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let held = hold(&id, LayerKind::Dialog, window, cx);
    dialog_card(id, width, body, Some(held), false, window, cx)
}

/// The same dialog in glass, for one that floats over the app with no scrim (a command palette).
// Keywords: glass dialog, command palette, spotlight, quick switcher, cmd k
pub fn dialog_glass(id: impl Into<ElementId>, width: f32, body: Div, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = id.into();
    let held = hold(&id, LayerKind::Dialog, window, cx);
    dialog_card(id, width, body, Some(held), super::glass_on(), window, cx)
}

// `held`: the layer's container and rest, for a dialog that has the keyboard.
fn dialog_card(id: ElementId, width: f32, body: Div, held: Option<(FocusHandle, FocusHandle)>, glass: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let measured = window.use_keyed_state(part(&id, "measured"), cx, |_, _| None::<f32>);
    let height = measured.read(cx).map(|target| spring(part(&id, "height"), target, if glass { GIVING } else { RESIZE }, window, cx));
    let cap = f32::from(window.viewport_size().height) * MAX_HEIGHT;
    let (container, rest) = held.unzip();
    let card = div()
        .w(px(width))
        .when_some(height, |d, h| d.h(px(h)))
        .overflow_hidden()
        .flex()
        .flex_col()
        .squircle(RADIUS_XL)
        .map(|card| match glass {
            true => super::lip(super::glazed(card, super::GlassVariant::Menu, cx), GLASS_PADDING),
            false => card.bg(palette::surface(palette::Level::Raised, cx)).shadow(shadow_pop(cx)),
        })
        .text_size(px(14.))
        .text_color(palette::text(cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(body.flex_none().max_h(px(cap)).children(rest.as_ref().map(mark)))
        .on_children_prepainted(move |bounds, window, cx| {
            let Some(body) = bounds.first() else { return };
            let next = f32::from(body.size.height);
            // The card is centred, so its height decides which pixels the body's edges round to, and the body measures
            // one device pixel more or less for it: followed, that would move the card on every redraw.
            let rounding = REDRAWN_DRIFT / window.scale_factor();
            measured.update(cx, |h, cx| {
                if h.is_none_or(|h| (h - next).abs() > rounding) {
                    *h = Some(next);
                    cx.notify();
                }
            })
        })
        .id(id.clone());
    match container {
        Some(container) if glass => {
            let card = card.transform_origin(gpui_kit::point(gpui_kit::relative(0.5), gpui_kit::relative(0.5))).focus_trap(part(&id, "trap"), &container);
            super::springy::rise_from(card, part(&id, "pop"), std::time::Duration::ZERO, 0.95, DUR_PANEL, false).into_any_element()
        }
        Some(container) => pop(&id, card.focus_trap(part(&id, "trap"), &container)).into_any_element(),
        None => pop(&id, card).into_any_element(),
    }
}

// Pops from the centre: scale 0.95 with its fade (CSS `pop`).
fn pop<E: IntoElement + Styled + 'static>(id: &ElementId, card: E) -> AnimationElement<E> {
    card.with_animation(part(id, "pop"), gpui_kit::Animation::new(DUR_PANEL), |card, t| {
        let t = motion::ease_out().sample(t);
        card.opacity(t).scale(0.95 + 0.05 * t)
    })
}

/// A dialog of a fixed size whose content may draw past its edge (a profile's frame over the full profile): the
/// same card, shadow and pop as `dialog`, without the height spring, which needs the card to clip.
// Keywords: unclipped dialog, fixed size dialog, overflowing dialog, frame dialog, modal without clipping
pub fn dialog_fixed(id: impl Into<ElementId>, width: f32, height: f32, body: impl IntoElement, cx: &App) -> AnimationElement<Stateful<Div>> {
    let id = id.into();
    let card = div()
        .w(px(width))
        .h(px(height))
        .flex()
        .flex_col()
        .squircle(RADIUS_XL)
        .bg(palette::surface(palette::Level::Raised, cx))
        .shadow(shadow_pop(cx))
        .text_size(px(14.))
        .text_color(palette::text(cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(HeldContent { id: part(&id, "held"), content: body.into_any_element(), fill: true })
        .id(id.clone());
    pop(&id, card)
}

// How far a scrolling dialog's fields reach past the body's inset so their focus rings aren't cut.
const RING_ROOM: f32 = 4.;

/// The part of a dialog between its fixed header and footer that scrolls when the window is too short,
/// fading out at whichever edge has more beyond it. Children stack 16px apart, as in `dialog_body`.
pub fn dialog_scroll(id: impl Into<ElementId>, children: impl IntoIterator<Item = AnyElement>, window: &mut Window, cx: &mut App) -> Div {
    let id = id.into();
    let handle = window.use_keyed_state(part(&id, "scroll"), cx, |_, _| ScrollHandle::new()).read(cx).clone();
    let list = div()
        .id(id)
        .flex_1()
        .min_h_0()
        .mx(px(-RING_ROOM))
        .px(px(RING_ROOM))
        .overflow_y_scroll()
        .scroll_fade(crate::ui::SCROLL_FADE)
        .track_scroll(&handle)
        .child(div().w_full().py(px(RING_ROOM)).flex().flex_col().gap(px(16.)).children(children));
    div().relative().flex_1().min_h_0().flex().flex_col().my(px(-RING_ROOM)).child(list)
}

/// A dialog's usual body: 24px in, sections 16px apart.
pub fn dialog_body() -> Div {
    div().p(px(24.)).flex().flex_col().gap(px(16.))
}

/// Dims the window behind `dialog` and centres it. `backdrop` is the caller's full-window catcher,
/// which decides what a click outside does.
pub fn modal(backdrop: Stateful<Div>, dialog: impl IntoElement, cx: &App) -> AnyElement {
    let scrim = palette::scrim(cx);
    backdrop
        .flex()
        .items_center()
        .justify_center()
        .child(dialog)
        .with_animation("scrim-in", gpui_kit::Animation::new(DUR_POP), move |backdrop, t| backdrop.bg(scrim.opacity(scrim.a * t)))
        .into_any_element()
}

// shadcn's names for the above.

/// A dialog's card around `body`, `width` wide. The card owns the height: it measures `body` each
/// layout and springs to it, clipping while it travels. Reduced motion lands on the new height at once.
/// `body` is laid out at its natural height (capped to the window), so a scroller inside it must carry
/// its own `max_h` or `flex_1().min_h_0()`.
// Keywords: unclipped dialog, fixed size dialog, overflowing dialog, frame dialog, modal without clipping, shadcn
pub struct Dialog;

impl Dialog {
    /// A dialog's card around `body`, `width` wide. The card owns the height: it measures `body` each
    /// layout and springs to it, clipping while it travels. Reduced motion lands on the new height at once.
    /// `body` is laid out at its natural height (capped to the window), so a scroller inside it must carry
    /// its own `max_h` or `flex_1().min_h_0()`.
    pub fn new(id: impl Into<ElementId>, width: f32, body: Div, window: &mut Window, cx: &mut App) -> AnyElement {
        super::dialog(id, width, body, window, cx)
    }

    /// The same dialog in glass, for one that floats over the app with no scrim (a command palette).
    pub fn glass(id: impl Into<ElementId>, width: f32, body: Div, window: &mut Window, cx: &mut App) -> AnyElement {
        super::dialog_glass(id, width, body, window, cx)
    }

    /// The same card as a picture of a dialog inside a page: it leaves the keyboard where it is.
    pub fn sample(id: impl Into<ElementId>, width: f32, body: Div, window: &mut Window, cx: &mut App) -> AnyElement {
        dialog_card(id.into(), width, body, None, false, window, cx)
    }

    /// A dialog of a fixed size whose content may draw past its edge (a profile's frame over the full profile): the
    /// same card, shadow and pop as `dialog`, without the height spring, which needs the card to clip.
    // Keywords: unclipped dialog, fixed size dialog, overflowing dialog, frame dialog, modal without clipping
    pub fn fixed(id: impl Into<ElementId>, width: f32, height: f32, body: impl IntoElement, cx: &App) -> AnimationElement<Stateful<Div>> {
        super::dialog_fixed(id, width, height, body, cx)
    }

    /// A card drawn by its caller (a file's preview) held as a dialog is: it takes the keyboard, keeps Tab inside and
    /// gives the keyboard back.
    pub fn bare(id: impl Into<ElementId>, card: impl IntoElement) -> impl IntoElement {
        HeldContent { id: id.into(), content: card.into_any_element(), fill: false }
    }

    /// Whether a dialog has the keyboard, with no dropdown open in it: then Esc is the dialog's.
    pub fn has_keyboard(window: &Window, cx: &App) -> bool {
        super::focus_layer::dialog_has_keyboard(window, cx)
    }

    /// Whether the dialog itself has the keyboard, no field or button in it: then Enter confirms it.
    pub fn at_rest(window: &Window, cx: &App) -> bool {
        super::focus_layer::dialog_at_rest(window, cx)
    }

    /// Dims the window behind `dialog` and centres it. `backdrop` is the caller's full-window catcher,
    /// which decides what a click outside does.
    pub fn modal(backdrop: Stateful<Div>, dialog: impl IntoElement, cx: &App) -> AnyElement {
        super::modal(backdrop, dialog, cx)
    }
}

/// A dialog's actions: at the end of the row, Cancel before the action, each at its own width.
// Keywords: dialogfooter, dialog actions, modal buttons, cancel confirm row, footer, shadcn
pub struct DialogFooter;

impl DialogFooter {
    /// A dialog's actions: at the end of the row, Cancel before the action, each at its own width.
    pub fn new() -> Div {
        super::row().items_stretch().justify_end().gap_2()
    }
}

/// A dialog's usual body: 24px in, sections 16px apart.
// Keywords: dialogcontent, shadcn
pub struct DialogContent;

impl DialogContent {
    /// A dialog's usual body: 24px in, sections 16px apart.
    pub fn new() -> Div {
        super::dialog_body()
    }

    /// The part of a dialog between its fixed header and footer that scrolls when the window is too short,
    /// fading out at whichever edge has more beyond it. Children stack 16px apart, as in `dialog_body`.
    pub fn scroll(id: impl Into<ElementId>, children: impl IntoIterator<Item = AnyElement>, window: &mut Window, cx: &mut App) -> Div {
        super::dialog_scroll(id, children, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{Context, Render, TestAppContext, VisualTestContext, size};

    use super::*;

    struct Host {
        // Its content's width over its height, which puts the height between pixels.
        shape: f32,
        card: Rc<Cell<f32>>,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let height = self.card.clone();
            let card = dialog("dialog", 300., dialog_body().child(div().w_full().aspect_ratio(self.shape)), window, cx);
            let backdrop = div().absolute().inset_0().on_children_prepainted(move |bounds, _, _| height.set(bounds[0].size.height.into()));
            modal(backdrop.id("backdrop"), card, cx)
        }
    }

    fn frames(count: usize, cx: &mut VisualTestContext) {
        for _ in 0..count {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.simulate_frame_request();
            cx.run_until_parked();
        }
    }

    // Centred, a dialog's edges land between pixels, and its body measures a pixel more or less as its height changes:
    // following that, every redraw (a hover, a picture arriving) would move it again.
    #[gpui_kit::test]
    fn a_settled_dialog_keeps_still_while_it_redraws(cx: &mut TestAppContext) {
        cx.update(gpui_kit::component::init);
        let card = Rc::new(Cell::new(0.));
        let seen = card.clone();
        let (host, cx) = cx.add_window_view(|_, _| Host { shape: 2., card: seen });
        for height in [700., 700.5, 701., 701.5] {
            cx.simulate_resize(size(px(900.), px(height)));
            for step in 0..12 {
                host.update(cx, |host, cx| {
                    host.shape = 2. - step as f32 * 0.037;
                    cx.notify();
                });
                let mut redraw = || {
                    host.update(cx, |_, cx| cx.notify());
                    frames(20, cx);
                    card.get()
                };
                redraw();
                redraw();
                let settled = redraw();
                let after: Vec<f32> = (0..4).map(|_| redraw()).collect();
                assert!(after.iter().all(|height| *height == settled), "{settled} tall, then {after:?}, in a {height} window at step {step}");
            }
        }
    }
}
