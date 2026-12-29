// Any colour at all: a square of its shades, a strip of hues and the hex itself.
use std::rc::Rc;

use gpui_kit::{
    App, AppContext, Bounds, Context, Div, DragMoveEvent, ElementId, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, RenderOnce,
    Stateful, StatefulInteractiveElement, Styled, Subscription, Window, black, canvas,
    component::input::{Input, InputEvent, InputState},
    div, linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative, transparent_black, white,
};

use super::{
    RADIUS_MD, Squircle as _,
    control::{Ring, focus_stop, part},
};
use crate::palette;

mod sampler;

type OnValueChange = Rc<dyn Fn(u32, &mut Window, &mut App) + 'static>;
type OnPick = Rc<dyn Fn((f32, f32), &mut Window, &mut App) + 'static>;

const SQUARE: f32 = 160.;
const STRIP: f32 = 12.;
const THUMB: f32 = 14.;
const HEX: f32 = 120.;
// The hues at the ends of the strip's six stretches.
const HUES: [u32; 7] = [0xFF0000, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF, 0xFF0000];

// A colour picked from a square (across: how strong, up: how bright), a strip of hues, or typed as hex.
// `.on_value_change` hears every move as 0xRRGGBB. Arrow keys step the part that has focus, shift for 10%.
// Keywords: color picker, colour picker, custom colour, hue, saturation, hex, rgb, swatch, eyedropper
#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    value: u32,
    on_value_change: Option<OnValueChange>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), value: 0, on_value_change: None }
    }

    pub fn value(mut self, value: u32) -> Self {
        self.value = value;
        self
    }

    pub fn on_value_change(mut self, change: impl Fn(u32, &mut Window, &mut App) + 'static) -> Self {
        self.on_value_change = Some(Rc::new(change));
        self
    }
}

struct PickerState {
    // Kept apart from the value: a grey has no hue of its own, so the strip would jump to red.
    hsv: Hsv,
    hex: Entity<InputState>,
    change: Option<OnValueChange>,
    _typing: Subscription,
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let value = self.value;
        let state = window.use_keyed_state(part(&self.id, "color"), cx, |window, cx| {
            let hex = cx.new(|cx| InputState::new(window, cx).default_value(hex_of(value)));
            let typing = cx.subscribe_in(&hex, window, |this: &mut PickerState, input, event: &InputEvent, window, cx: &mut Context<PickerState>| {
                if matches!(event, InputEvent::Change)
                    && let Some(color) = parse_hex(&input.read(cx).value())
                    && let Some(change) = this.change.clone()
                {
                    change(color, window, cx);
                }
            });
            PickerState { hsv: Hsv::of(value), hex, change: None, _typing: typing }
        });
        let hex = state.read(cx).hex.clone();
        let focus = hex.focus_handle(cx);
        let change = self.on_value_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        state.update(cx, |s, _| {
            s.change = Some(change.clone());
            if s.hsv.rgb() != value {
                s.hsv = Hsv::of(value);
            }
        });
        if !focus.is_focused(window) && parse_hex(&hex.read(cx).value()) != Some(value) {
            hex.update(cx, |input, cx| input.set_value(hex_of(value), window, cx));
        }
        let hsv = state.read(cx).hsv;
        let set = |to: fn(Hsv, (f32, f32)) -> Hsv| -> OnPick {
            let (state, change) = (state.clone(), change.clone());
            Rc::new(move |at, window, cx| {
                let next = to(state.read(cx).hsv, at);
                state.update(cx, |s, cx| {
                    s.hsv = next;
                    cx.notify();
                });
                change(next.rgb(), window, cx);
            })
        };
        let hue = palette::data_color(Hsv { hue: hsv.hue, strength: 1., bright: 1. }.rgb());
        let square = area(part(&self.id, "square"), (hsv.strength, 1. - hsv.bright), set(|c, (x, y)| Hsv { strength: x, bright: 1. - y, ..c }), window, cx)
            .h(px(SQUARE))
            .squircle(RADIUS_MD)
            .overflow_hidden()
            .bg(linear_gradient(90., linear_color_stop(white(), 0.), linear_color_stop(hue, 1.)))
            .child(div().absolute().inset_0().bg(linear_gradient(180., linear_color_stop(transparent_black(), 0.), linear_color_stop(black(), 1.))))
            .child(thumb((hsv.strength, 1. - hsv.bright), palette::data_color(value)));
        let stretch = |at: usize| div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(palette::data_color(HUES[at]), 0.), linear_color_stop(palette::data_color(HUES[at + 1]), 1.)));
        let strip = area(part(&self.id, "hue"), (hsv.hue, 0.5), set(|c, (x, _)| Hsv { hue: x, ..c }), window, cx)
            .h(px(STRIP))
            .child(super::row().size_full().rounded_full().overflow_hidden().children((0..HUES.len() - 1).map(stretch)))
            .child(thumb((hsv.hue, 0.5), hue));
        let field = super::Input::new(part(&self.id, "hex"), Input::new(&hex).appearance(false), &focus);
        super::col().gap_3().child(square).child(strip).child(super::row().gap_2().child(div().w(px(HEX)).child(field)).children(sampler::SUPPORTED.then(|| from_screen(part(&self.id, "screen"), change))))
    }
}

fn from_screen(id: ElementId, change: OnValueChange) -> impl IntoElement {
    super::Button::new(id).variant(super::ButtonVariant::Secondary).child("Pick from screen").on_click(move |_, window, cx| {
        let (answer, change) = (sampler::pick(), change.clone());
        window
            .spawn(cx, async move |cx| {
                if let Ok(Some(color)) = answer.await {
                    cx.update(|window, cx| change(color, window, cx)).ok();
                }
            })
            .detach(); // lint-allow(detached-task): ends with the system's magnifier, once a colour is chosen or it's put away
    })
}

// Where the picked point is: a white ring around its colour, which reads on any colour under it.
fn thumb((x, y): (f32, f32), color: gpui_kit::Hsla) -> Div {
    div().absolute().left(relative(x)).top(relative(y)).ml(px(-THUMB / 2.)).mt(px(-THUMB / 2.)).size(px(THUMB)).rounded_full().bg(color).border_2().border_color(white()).shadow_sm()
}

#[derive(Clone)]
struct AreaDrag(ElementId);

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

struct AreaState {
    focus: FocusHandle,
    bounds: Option<Bounds<Pixels>>,
}

// A box whose pressed, dragged or stepped-to point is `pick`ed as shares of its width and height.
fn area(id: ElementId, now: (f32, f32), pick: OnPick, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let state = window.use_keyed_state(part(&id, "area"), cx, |_, cx| AreaState { focus: cx.focus_handle().tab_stop(true), bounds: None });
    let focus = state.read(cx).focus.clone();
    let (press, drag, key) = (pick.clone(), pick.clone(), pick);
    let measured = state.clone();
    focus_stop(div().id(id.clone()), Ring::Inside)
        .track_focus(&focus)
        .relative()
        .w_full()
        .flex_none()
        .cursor_crosshair()
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            window.focus(&focus, cx);
            if let Some(bounds) = state.read(cx).bounds {
                press(at(e.position, bounds), window, cx);
            }
        })
        .on_drag(AreaDrag(id.clone()), |_, _, _, cx| cx.new(|_| Nothing))
        .on_drag_move(move |e: &DragMoveEvent<AreaDrag>, window, cx| {
            if e.drag(cx).0 == id {
                drag(at(e.event.position, e.bounds), window, cx);
            }
        })
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            let step = if e.keystroke.modifiers.shift { 0.1 } else { 0.01 };
            let (dx, dy) = match e.keystroke.key.as_str() {
                "left" => (-step, 0.),
                "right" => (step, 0.),
                "up" => (0., -step),
                "down" => (0., step),
                _ => return,
            };
            cx.stop_propagation();
            key(((now.0 + dx).clamp(0., 1.), (now.1 + dy).clamp(0., 1.)), window, cx);
        })
        .map(|d| d.child(canvas(move |bounds, _, cx| measured.update(cx, |s, _| s.bounds = Some(bounds)), |_, _, _, _| {}).absolute().size_full()))
}

fn at(point: Point<Pixels>, bounds: Bounds<Pixels>) -> (f32, f32) {
    let share = |from: Pixels, along: Pixels| (f32::from(from) / f32::from(along).max(1.)).clamp(0., 1.);
    (share(point.x - bounds.left(), bounds.size.width), share(point.y - bounds.top(), bounds.size.height))
}

// Hue, saturation and value, each 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsv {
    hue: f32,
    strength: f32,
    bright: f32,
}

impl Hsv {
    fn of(color: u32) -> Self {
        let [_, r, g, b] = color.to_be_bytes().map(|c| f32::from(c) / 255.);
        let (top, low) = (r.max(g).max(b), r.min(g).min(b));
        let span = top - low;
        let sixth = match () {
            _ if span == 0. => 0.,
            _ if top == r => ((g - b) / span).rem_euclid(6.),
            _ if top == g => (b - r) / span + 2.,
            _ => (r - g) / span + 4.,
        };
        Hsv { hue: sixth / 6., strength: if top == 0. { 0. } else { span / top }, bright: top }
    }

    fn rgb(self) -> u32 {
        let channel = |n: f32| {
            let k = (n + self.hue * 6.).rem_euclid(6.);
            let c = self.bright - self.bright * self.strength * k.min(4. - k).clamp(0., 1.);
            (c * 255.).round() as u32
        };
        channel(5.) << 16 | channel(3.) << 8 | channel(1.)
    }
}

fn hex_of(color: u32) -> String {
    format!("#{color:06X}")
}

// "#1abc9c" or "1ABC9C"; anything else is still being typed.
fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_comes_back_the_same() {
        for color in [0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x1ABC9C, 0x95A5A6, 0xE91E63, 0x272727] {
            assert_eq!(Hsv::of(color).rgb(), color, "{color:06x}");
        }
    }

    #[test]
    fn hex_waits_for_six_digits() {
        assert_eq!((parse_hex("#1abc9C"), parse_hex(" 1abc9c ")), (Some(0x1ABC9C), Some(0x1ABC9C)));
        assert_eq!((parse_hex("#1ab"), parse_hex("zzzzzz"), parse_hex("+12345")), (None, None, None));
    }
}
