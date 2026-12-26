// Who has the keyboard. A dialog, or a dropdown's list, takes it when it opens, keeps Tab inside, takes it back when
// nothing in it has it (a field that blurred), and returns it to what had it when the layer closes. The last one
// opened is in front, so a list inside a dialog hears a key before the dialog does.
use std::collections::HashMap;

use gpui_kit::{AnyElement, App, Div, ElementId, FocusHandle, Global, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled, Subscription, WeakFocusHandle, Window, WindowId, base::FocusTrapElement as _, div, prelude::FluentBuilder};

use super::control::part;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum LayerKind {
    Dialog,
    Dropdown,
}

struct Layer {
    kind: LayerKind,
    window: WindowId,
    container: WeakFocusHandle,
    rest: WeakFocusHandle,
    // Where the keyboard goes back to: what had it, then what the layer under this one would have given it back to.
    restores: Vec<WeakFocusHandle>,
}

#[derive(Default)]
struct Layers {
    // In the order they opened.
    open: Vec<Layer>,
    // The last element on screen to have the keyboard: a dialog's field can take it before the dialog first draws.
    last: HashMap<WindowId, WeakFocusHandle>,
}

impl Global for Layers {}

struct Held {
    container: FocusHandle,
    rest: FocusHandle,
    _release: Subscription,
}

/// Remembers what has the keyboard, for a layer whose own field takes it before the layer draws. The app's root calls
/// it as it draws.
// Keywords: keyboard, focus, restore, dialog, dropdown
pub fn note_focus(window: &Window, cx: &mut App) {
    let Some(focused) = window.focused(cx).filter(|f| f.is_rendered(window)) else { return };
    let id = window.window_handle().window_id();
    let known = cx.try_global::<Layers>().and_then(|l| l.last.get(&id)).and_then(WeakFocusHandle::upgrade);
    if known.as_ref() != Some(&focused) {
        cx.default_global::<Layers>().last.insert(id, focused.downgrade());
    }
}

/// The layer `id`'s two handles: its `container`, and `rest`, which has the keyboard while no control in it does. A
/// dialog marks `rest` inside its body (`mark`), so the body's own key handlers hear keys then; a list rests on itself.
pub(super) fn hold(id: &ElementId, kind: LayerKind, window: &mut Window, cx: &mut App) -> (FocusHandle, FocusHandle) {
    let mut opened = None;
    let state = window.use_keyed_state(part(id, "focus"), cx, |window, cx| {
        let container = cx.focus_handle();
        let rest = if kind == LayerKind::Dialog { cx.focus_handle() } else { container.clone() };
        opened = Some(window.focused(cx));
        let release = cx.on_release_in(window, |held: &mut Held, window, cx| let_go(held, window, cx));
        Held { container, rest, _release: release }
    });
    let (container, rest) = state.read_with(cx, |held, _| (held.container.clone(), held.rest.clone()));
    match opened {
        Some(focused) => take(kind, focused, &container, &rest, window, cx),
        None => reclaim(&container, &rest, window, cx),
    }
    (container, rest)
}

fn take(kind: LayerKind, focused: Option<FocusHandle>, container: &FocusHandle, rest: &FocusHandle, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let layers = cx.default_global::<Layers>();
    // The layer around this one, when both open in the same draw: it has the keyboard but isn't on screen yet.
    let around = focused.as_ref().and_then(|f| layers.open.iter().find(|l| l.rest.upgrade().as_ref() == Some(f)));
    // Not on screen yet either: a field of this very layer, focused by whoever opened it.
    let own_field = around.is_none() && focused.as_ref().is_some_and(|f| !f.is_rendered(window));
    let had = match own_field {
        true => layers.last.get(&id).cloned(),
        false => focused.as_ref().map(FocusHandle::downgrade),
    };
    let under = around.or_else(|| had.as_ref().and_then(WeakFocusHandle::upgrade).and_then(|had| layers.open.iter().rev().find(|l| l.container.upgrade().is_some_and(|c| c.contains(&had, window))))).map(|l| l.restores.clone());
    let restores = had.into_iter().chain(under.unwrap_or_default()).collect();
    layers.open.push(Layer { kind, window: id, container: container.downgrade(), rest: rest.downgrade(), restores });
    if own_field {
        return;
    }
    window.focus(rest, cx);
    // It was on screen and is this layer's too (one field shared by two dialogs): it keeps the keyboard.
    if let Some(focused) = focused {
        let (container, rest) = (container.clone(), rest.clone());
        window.defer(cx, move |window, cx| {
            if rest.is_focused(window) && focused != rest && container.contains(&focused, window) {
                window.focus(&focused, cx);
            }
        });
    }
}

// The front layer takes the keyboard back once nothing has it, or it fell to something the layer sits in.
fn reclaim(container: &FocusHandle, rest: &FocusHandle, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let front = cx.try_global::<Layers>().and_then(|l| l.open.iter().rev().find(|l| l.window == id)).and_then(|l| l.container.upgrade());
    if front.as_ref() != Some(container) {
        return;
    }
    if window.focused(cx).is_none_or(|f| f != *rest && f.contains(container, window)) {
        window.focus(rest, cx);
    }
}

fn let_go(held: &mut Held, window: &mut Window, cx: &mut App) {
    let layers = cx.default_global::<Layers>();
    let Some(at) = layers.open.iter().position(|l| l.container.upgrade().as_ref() == Some(&held.container)) else { return };
    let layer = layers.open.remove(at);
    let Some(back) = layer.restores.iter().filter_map(WeakFocusHandle::upgrade).find(|h| h.is_rendered(window)) else { return };
    // Something still on screen took it since (the action's own field): that keeps it.
    if window.focused(cx).is_none_or(|f| !f.is_rendered(window) || f.contains(&back, window)) {
        window.focus(&back, cx);
    }
}

// The innermost layer around what has the keyboard, and whether the layer itself has it rather than a control in it.
fn front(window: &Window, cx: &App) -> Option<(LayerKind, bool)> {
    let layers = cx.try_global::<Layers>()?;
    layers.open.iter().rev().find(|l| l.container.upgrade().is_some_and(|c| c.contains_focused(window, cx))).map(|l| (l.kind, l.rest.upgrade().is_some_and(|r| r.is_focused(window))))
}

pub(super) fn dialog_has_keyboard(window: &Window, cx: &App) -> bool {
    matches!(front(window, cx), Some((LayerKind::Dialog, _)))
}

pub(super) fn dialog_at_rest(window: &Window, cx: &App) -> bool {
    matches!(front(window, cx), Some((LayerKind::Dialog, true)))
}

// An unseen spot that has the keyboard while no control beside it does.
pub(super) fn mark(rest: &FocusHandle) -> Div {
    div().absolute().size_0().track_focus(rest)
}

// Content that isn't `dialog`'s body, held the same way.
#[derive(IntoElement)]
pub(super) struct HeldContent {
    pub(super) id: ElementId,
    pub(super) content: AnyElement,
    pub(super) fill: bool,
}

impl RenderOnce for HeldContent {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (container, rest) = hold(&self.id, LayerKind::Dialog, window, cx);
        div().when(self.fill, |d| d.size_full()).child(mark(&rest)).child(self.content).focus_trap(part(&self.id, "trap"), &container)
    }
}

#[cfg(test)]
mod tests;
