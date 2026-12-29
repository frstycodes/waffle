// What opens under a field: a select's list, a menu, a picker's panel, a calendar. It keeps the keyboard while open
// (Esc closes it alone, the arrows move through its rows), and opens upward, shortens or slides where the window has
// no room under the field.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, Bounds, Div, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, ScrollHandle, StatefulInteractiveElement, StyleRefinement, Styled, Window, base::FocusTrapElement as _, canvas, deferred, div,
    prelude::FluentBuilder, px,
};

use super::{
    FLOAT_EDGES, WINDOW_MARGIN,
    control::part,
    field::Align,
    focus_layer::{LayerKind, hold},
};

const GAP: f32 = 4.;
// How tall a list grows before it scrolls, and the least it is cut to in a short window.
const LIST_MAX: f32 = 280.;
const LIST_MIN: f32 = 80.;

pub(super) type OnDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

pub(super) enum DropBody {
    // A menu's rows, scrolled to `start`, where the arrows begin.
    Rows { rows: Vec<AnyElement>, start: usize },
    // The caller's own panel, whose rows are its own Tab stops.
    Panel(AnyElement, Box<Skin>),
    // Rows laid straight on the menu surface, for a panel that can only be built as it renders.
    Bare(AnyElement),
}

// A panel's glass and its corners, moved to the box the entrance shapes, so the glass fades in and stretches as one with what's on it.
pub(super) struct Skin(StyleRefinement);

impl Skin {
    pub(super) fn lift(panel: &mut impl Styled) -> Box<Self> {
        let mut skin = StyleRefinement::default();
        if let Some(glass) = panel.style().glass.take() {
            skin.glass = Some(glass);
            skin.corner_radii = panel.style().corner_radii.clone();
            skin.corner_shape = panel.style().corner_shape;
        }
        Box::new(Self(skin))
    }

    fn on(self, mut el: Div) -> Div {
        *el.style() = self.0;
        el
    }
}

#[derive(IntoElement)]
pub(super) struct DropLayer {
    pub(super) id: ElementId,
    pub(super) body: DropBody,
    // The trigger's height, at the top of the same relative parent.
    pub(super) trigger: f32,
    pub(super) align: Align,
    // None sizes it to its content; Some fills the trigger's width, at least this wide.
    pub(super) min_width: Option<f32>,
    pub(super) on_dismiss: OnDismiss,
}

#[derive(Default)]
struct Placed {
    trigger: Option<Bounds<Pixels>>,
    height: Option<Pixels>,
    // Decided once, so a list that shortens while it is searched doesn't jump across its field.
    up: Option<bool>,
    rows: Vec<FocusHandle>,
    scroll: ScrollHandle,
}

// Where a list `height` tall goes for a trigger from `top` to `bottom`: above it when only above has more room, how
// much room that side has, and how far to slide back over the trigger when neither side fits it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    up: bool,
    room: f32,
    slide: f32,
}

fn place(top: f32, bottom: f32, height: f32, window: f32, up: Option<bool>) -> Place {
    let below = window - f32::from(WINDOW_MARGIN) - bottom - GAP;
    let above = top - GAP - f32::from(FLOAT_EDGES.top);
    let up = up.unwrap_or(height > below && above > below);
    let room = if up { above } else { below };
    Place { up, room, slide: (height - room).max(0.) }
}

impl RenderOnce for DropLayer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (container, _) = hold(&self.id, LayerKind::Dropdown, window, cx);
        let start = if let DropBody::Rows { start, .. } = &self.body { *start } else { 0 };
        let state = window.use_keyed_state(part(&self.id, "placed"), cx, |_, _| {
            let placed = Placed::default();
            placed.scroll.scroll_to_item(start);
            placed
        });
        let at = {
            let s = state.read(cx);
            s.trigger.zip(s.height).map(|(t, h)| place(t.top().into(), t.bottom().into(), h.into(), window.viewport_size().height.into(), s.up))
        };
        if let Some(at) = at {
            state.update(cx, |s, _| s.up = Some(at.up));
        }
        let up = at.is_some_and(|at| at.up);
        let (panel, skin, rows, slide) = match self.body {
            DropBody::Panel(panel, skin) => (panel, skin, Vec::new(), at.map_or(0., |at| at.slide)),
            DropBody::Bare(panel) => (panel, Skin::lift(&mut super::surface(cx)), Vec::new(), at.map_or(0., |at| at.slide)),
            DropBody::Rows { rows, .. } => {
                let handles = state.update(cx, |s, cx| {
                    s.rows.resize_with(rows.len(), || cx.focus_handle());
                    s.rows.clone()
                });
                let max = at.map_or(LIST_MAX, |at| at.room.clamp(LIST_MIN, LIST_MAX));
                let rows = rows.into_iter().zip(&handles).map(|(row, handle)| div().w_full().flex_none().track_focus(handle).child(row));
                let mut list = super::surface(cx).id(part(&self.id, "list")).max_h(px(max)).overflow_y_scroll().scroll_fade(crate::ui::SCROLL_FADE).track_scroll(&state.read(cx).scroll).occlude().children(rows);
                let skin = Skin::lift(&mut list);
                (list.into_any_element(), skin, handles, 0.)
            }
        };
        let (close, trigger, scroll) = (self.on_dismiss.clone(), state.clone(), state.read(cx).scroll.clone());
        let on_dismiss = self.on_dismiss;
        let (measure, measure_trigger) = (state.clone(), state);
        let held = div()
            .on_key_down({
                let container = container.clone();
                move |e: &KeyDownEvent, window, cx| {
                    if e.keystroke.modifiers.modified() {
                        return;
                    }
                    match e.keystroke.key.as_str() {
                        "escape" => close(window, cx),
                        "down" | "up" | "home" | "end" if !rows.is_empty() => {
                            if let Some(row) = step(&rows, &container, start, &e.keystroke.key, window, cx) {
                                scroll.scroll_to_item(row);
                            }
                        }
                        // A focused row clicks on the key's release; it mustn't also submit the form behind.
                        "enter" | "space" => {}
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            })
            .child(panel)
            .focus_trap(part(&self.id, "trap"), &container);
        let offset = px(self.trigger + GAP - slide);
        let area = Rc::new(Cell::new(Bounds::default()));
        let measured = area.clone();
        let list = skin
            .on(div())
            .absolute()
            .map(|d| if up { d.bottom(offset) } else { d.top(offset) })
            .map(|d| match (self.min_width, self.align) {
                (None, _) => d.left_0(),
                (Some(w), Align::Start) => d.left_0().right_0().min_w(px(w)),
                (Some(w), Align::End) => d.right_0().min_w(px(w)),
            })
            .child(canvas(move |b, _, cx| {
                measured.set(b);
                measure.update(cx, |s, cx| changed(&mut s.height, b.size.height, cx))
            }, |_, _, _, _| {}).absolute().size_full())
            .child(held)
            .on_mouse_up_out(gpui_kit::MouseButton::Left, {
                // Rows of the page behind aren't this list's: the press that opened it ends there.
                let area = area.clone();
                move |up, _, _| {
                    if !area.get().contains(&up.position) {
                        super::press::forget();
                    }
                }
            })
            .on_mouse_down_out(move |event, window, cx| {
                // The trigger is outside the list too; its own click closes it, so closing here would reopen it.
                if !trigger.read(cx).trigger.is_some_and(|t| t.contains(&event.position)) {
                    on_dismiss(window, cx);
                }
            });
        let across = if self.min_width.is_some() && self.align == Align::End { 1. } else { 0.5 };
        let origin = gpui_kit::point(gpui_kit::relative(across), gpui_kit::relative(if up { 1. } else { 0. }));
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(self.trigger))
            .child(canvas(move |b, _, cx| measure_trigger.update(cx, |s, cx| changed(&mut s.trigger, b, cx)), |_, _, _, _| {}).absolute().size_full())
            .child(deferred(super::rise(list.transform_origin(origin), part(&self.id, "in"), std::time::Duration::ZERO)).with_priority(2))
    }
}

fn changed<T: PartialEq>(held: &mut Option<T>, now: T, cx: &mut gpui_kit::Context<Placed>) {
    if held.as_ref() != Some(&now) {
        *held = Some(now);
        cx.notify();
    }
}

// Moves the keyboard to the next row that takes it (labels and disabled rows don't), from `start` when none has it.
pub(super) fn step(rows: &[FocusHandle], container: &FocusHandle, start: usize, key: &str, window: &mut Window, cx: &mut App) -> Option<usize> {
    let n = rows.len();
    let at = rows.iter().position(|r| r.contains_focused(window, cx));
    let (first, back) = match (key, at) {
        ("home", _) => (0, false),
        ("end", _) => (n - 1, true),
        ("down", Some(i)) => ((i + 1) % n, false),
        ("up", Some(i)) => ((i + n - 1) % n, true),
        _ => (start.min(n - 1), key == "up"),
    };
    let had = window.focused(cx);
    let landed = (0..n).map(|k| if back { (first + n - k) % n } else { (first + k) % n }).find(|&i| {
        window.focus(&rows[i], cx);
        window.focus_next(cx);
        rows[i].contains_focused(window, cx) && !rows[i].is_focused(window)
    });
    if landed.is_none() {
        window.focus(had.as_ref().unwrap_or(container), cx);
    }
    landed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_opens_where_the_window_has_room_for_it() {
        // Room below.
        assert!(!place(100., 140., 200., 600., None).up);
        // 90 from the foot of a 600 tall window: more room above.
        let near_foot = place(470., 510., 200., 600., None);
        assert!(near_foot.up && near_foot.room >= 200. && near_foot.slide == 0.);
        // Neither side fits it: the bigger one, sliding back over the field to stay in the window.
        let short = place(180., 220., 320., 520., None);
        assert!(!short.up);
        assert_eq!(short.room, 520. - 8. - 220. - GAP);
        assert_eq!(short.slide, 320. - short.room);
        // The side holds once picked.
        assert!(place(470., 510., 40., 600., Some(true)).up);
    }
}
