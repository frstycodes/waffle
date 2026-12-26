// shadcn/ui's Slider with two thumbs (`value={[start, end]}`), drawn as a trimmer: a window over the content
// behind it, the parts outside dimmed.
use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext, Bounds, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Render, RenderOnce,
    StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px, relative,
};

use super::{
    RADIUS_SM,
    control::{Ring, focus_stop, part},
};
use crate::palette;

type OnValueChange = Rc<dyn Fn((f32, f32), &mut Window, &mut App) + 'static>;

const HANDLE: f32 = 12.;

// A range picked by dragging either end of a window laid over `content` (a strip of video frames, a waveform);
// the nearer handle follows a press anywhere on the track. Values are 0 to 1, kept at least `.min_gap` apart.
// Left and right move the handle last touched, shift for 10%.
// Keywords: range slider, trimmer, trim, clip, two thumbs, start and end, video trim, shadcn
#[derive(IntoElement)]
pub struct SliderRange {
    id: ElementId,
    value: (f32, f32),
    min_gap: f32,
    content: Option<AnyElement>,
    on_value_change: Option<OnValueChange>,
}

impl SliderRange {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), value: (0., 1.), min_gap: 0.01, content: None, on_value_change: None }
    }

    pub fn value(mut self, value: (f32, f32)) -> Self {
        self.value = value;
        self
    }

    pub fn min_gap(mut self, gap: f32) -> Self {
        self.min_gap = gap;
        self
    }

    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    pub fn on_value_change(mut self, change: impl Fn((f32, f32), &mut Window, &mut App) + 'static) -> Self {
        self.on_value_change = Some(Rc::new(change));
        self
    }
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Start,
    End,
}

struct RangeState {
    bounds: Option<Bounds<Pixels>>,
    held: End,
    focus: FocusHandle,
}

#[derive(Clone)]
struct RangeDrag(ElementId);

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

impl RenderOnce for SliderRange {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(part(&self.id, "range"), cx, |_, cx| RangeState { bounds: None, held: End::Start, focus: cx.focus_handle().tab_stop(true) });
        let (start, end) = (self.value.0.clamp(0., 1.), self.value.1.clamp(0., 1.));
        let gap = self.min_gap;
        let change = self.on_value_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        // Moves one end to `v`, never past the other end less the gap.
        let set = {
            let change = change.clone();
            move |which: End, v: f32, window: &mut Window, cx: &mut App| match which {
                End::Start => change((v.clamp(0., end - gap), end), window, cx),
                End::End => change((start, v.clamp(start + gap, 1.)), window, cx),
            }
        };
        let set = Rc::new(set);
        let (accent, dim) = (palette::accent_mark(), palette::scrim(cx));
        let handle = |at: f32, left: bool| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(HANDLE))
                .left(relative(at))
                .when(!left, |d| d.ml(px(-HANDLE)))
                .bg(accent)
                .when(left, |d| d.rounded_l(px(RADIUS_SM)))
                .when(!left, |d| d.rounded_r(px(RADIUS_SM)))
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(2.)).h(px(14.)).rounded_full().bg(palette::on_accent_mark()))
        };
        let drag_id = self.id.clone();
        let focus = state.read(cx).focus.clone();
        focus_stop(div().id(self.id.clone()), Ring::Inside)
            .track_focus(&focus)
            .relative()
            .w_full()
            .h_full()
            .cursor_ew_resize()
            .overflow_hidden()
            .rounded(px(RADIUS_SM))
            .children(self.content)
            .child(div().absolute().top_0().bottom_0().left_0().w(relative(start)).bg(dim))
            .child(div().absolute().top_0().bottom_0().right_0().w(relative(1. - end)).bg(dim))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(start))
                    .w(relative(end - start))
                    .border_y_2()
                    .border_color(accent),
            )
            .child(handle(start, true))
            .child(handle(end, false))
            .on_mouse_down(MouseButton::Left, {
                let (state, set) = (state.clone(), set.clone());
                move |e: &MouseDownEvent, window, cx| {
                    window.focus(&focus, cx);
                    let Some(bounds) = state.read(cx).bounds else {
                        return;
                    };
                    let v = at(e.position.x, bounds);
                    let which = if (v - start).abs() <= (v - end).abs() { End::Start } else { End::End };
                    state.update(cx, |s, _| s.held = which);
                    set(which, v, window, cx);
                }
            })
            .on_drag(RangeDrag(drag_id.clone()), |_, _, _, cx| cx.new(|_| Nothing))
            .on_drag_move({
                let (state, set) = (state.clone(), set.clone());
                move |e: &gpui_kit::DragMoveEvent<RangeDrag>, window, cx| {
                    if e.drag(cx).0 == drag_id {
                        let which = state.read(cx).held;
                        set(which, at(e.event.position.x, e.bounds), window, cx);
                    }
                }
            })
            .on_key_down({
                let (state, set) = (state.clone(), set.clone());
                move |e: &KeyDownEvent, window, cx| {
                    let step = if e.keystroke.modifiers.shift { 0.1 } else { 0.01 };
                    let delta = match e.keystroke.key.as_str() {
                        "left" => -step,
                        "right" => step,
                        _ => return,
                    };
                    cx.stop_propagation();
                    let which = state.read(cx).held;
                    let from = if which == End::Start { start } else { end };
                    set(which, from + delta, window, cx);
                }
            })
            .child(
                canvas(
                    {
                        let state = state.clone();
                        move |bounds, _, cx| state.update(cx, |s, _| s.bounds = Some(bounds))
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }
}

fn at(x: Pixels, bounds: Bounds<Pixels>) -> f32 {
    (f32::from(x - bounds.left()) / f32::from(bounds.size.width).max(1.)).clamp(0., 1.)
}
