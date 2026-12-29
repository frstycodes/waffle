// How a glass control answers the pointer, as iOS's glass buttons do: it lights up under the pointer, swells while it's
// held, leans after a drag and springs back when it's let go. Measured frame by frame off iOS 27's own glass buttons:
// both springs (a response near a third of a second, 12% past on the way in, 31% on the way out) and the light, turned
// down to a third of theirs (3% white over the whole control). It grows by 16pt, whatever its size. The
// lean is a touch more than iOS's.
use std::time::Instant;

use gpui_kit::{
    AnyElement, App, Bounds, Div, ElementId, Entity, Hitbox, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Size, StyleRefinement, Styled, Window, canvas, div,
    point, px,
};

use super::{control::{hover_fade, part}, shadow, stretch};

const SWELL: f32 = 16.;
// iOS's smallest button. Ones smaller than that grow by as large a part of themselves as it does, not by all 16.
const SMALLEST: f32 = 44.;
const LEAN: f32 = 3.;
const STRETCH: f32 = 4.;
const SQUEEZE: f32 = 2.;
// How far the pointer has to go for half of all that.
const REACH: f32 = 60.;

const PRESS: Spring = Spring { response: 0.27, damping: 0.56 };
const RELEASE: Spring = Spring { response: 0.33, damping: 0.35 };

const SPOT_HOVER: f32 = 0.09;
const SPOT_HELD: f32 = 0.1;
const FLAT_HELD: f32 = 0.03;
// The same over pale glass, which has less left to lighten.
const PALE_SPOT: f32 = 0.08;
const PALE_FLAT: f32 = 0.12;

#[derive(Clone, Copy)]
struct Spring {
    response: f32,
    damping: f32,
}

#[derive(Clone, Copy, Default)]
struct Moving {
    at: f32,
    speed: f32,
}

impl Moving {
    fn step(&mut self, to: f32, spring: Spring, seconds: f32) {
        let w = std::f32::consts::TAU / spring.response;
        let steps = (seconds * 1000.).ceil().max(1.);
        let dt = seconds / steps;
        for _ in 0..steps as usize {
            self.speed += (w * w * (to - self.at) - 2. * spring.damping * w * self.speed) * dt;
            self.at += self.speed * dt;
        }
        if self.near(to) {
            *self = Self { at: to, speed: 0. };
        }
    }

    fn near(&self, to: f32) -> bool {
        (self.at - to).abs() < 0.002 && self.speed.abs() < 0.02
    }
}

#[derive(Default)]
struct Elastic {
    bounds: Option<Bounds<Pixels>>,
    pointer: Point<Pixels>,
    from: Option<Point<Pixels>>,
    swell: Moving,
    lean: [Moving; 2],
    last: Option<Instant>,
}

// Where a glass control is this frame: its scale, its move, and the light on it, which goes under its content.
pub(super) struct Feel {
    scale: (f32, f32),
    lean: Point<Pixels>,
    light: Option<AnyElement>,
}

impl Feel {
    pub(super) fn apply<E: Styled + ParentElement>(self, el: E) -> E {
        stretch(el, self.scale.0, self.scale.1).translate(self.lean).children(self.light)
    }
}

// `hover` and `held` are how far the control's own hover and press have faded in; `shape` is where its corners come from.
pub(super) fn feel(id: &ElementId, pressed: bool, hover: f32, held: f32, shape: &StyleRefinement, window: &mut Window, cx: &mut App) -> Feel {
    let still = cx.reduce_motion();
    let state = window.use_keyed_state(part(id, "elastic"), cx, |_, _| Elastic::default());
    let near = pressed || hover > 0. || held > 0.;
    let mouse = window.mouse_position();
    let (moving, swell, lean, bounds, pointer) = state.update(cx, |s, _| {
        if hover >= 0.5 || pressed {
            s.pointer = mouse;
        }
        s.from = pressed.then(|| s.from.unwrap_or(mouse));
        let pull = s.from.map_or([0.; 2], |from| [f32::from(mouse.x - from.x), f32::from(mouse.y - from.y)].map(rubber));
        let target = if pressed { 1. } else { 0. };
        let now = Instant::now();
        let seconds = s.last.map_or(0., |last| (now - last).as_secs_f32().min(1. / 30.));
        let spring = if pressed { PRESS } else { RELEASE };
        s.swell.step(target, spring, seconds);
        for (axis, to) in s.lean.iter_mut().zip(pull) {
            axis.step(to, spring, seconds);
        }
        let moving = !still && !(s.swell.near(target) && s.lean.iter().zip(pull).all(|(axis, to)| axis.near(to)));
        s.last = moving.then_some(now);
        (moving, s.swell.at, s.lean.map(|axis| axis.at), s.bounds, s.pointer)
    });
    if moving {
        window.request_animation_frame();
    }
    let (scale, lean) = match bounds.filter(|_| !still) {
        Some(bounds) => scaled(f32::from(bounds.size.width), f32::from(bounds.size.height), swell, lean),
        None => ((1., 1.), Point::default()),
    };
    Feel { scale, lean, light: near.then(|| light(&state, bounds, pointer, hover, held, shape)) }
}

fn rubber(moved: f32) -> f32 {
    moved / (moved.abs() + REACH)
}

fn scaled(width: f32, height: f32, swell: f32, lean: [f32; 2]) -> ((f32, f32), Point<Pixels>) {
    let grown = 1. + SWELL * swell / width.max(height).max(SMALLEST);
    let axis = |side: f32, along: f32, across: f32| grown + (STRETCH * along.abs() - SQUEEZE * across.abs()) / side.max(1.);
    ((axis(width, lean[0], lean[1]), axis(height, lean[1], lean[0])), point(px(LEAN * lean[0]), px(LEAN * lean[1])))
}

fn light(state: &Entity<Elastic>, bounds: Option<Bounds<Pixels>>, pointer: Point<Pixels>, hover: f32, held: f32, shape: &StyleRefinement) -> AnyElement {
    let state = state.clone();
    // Follows the pointer past the control's edge too, for as long as it's held.
    let watch = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            state.update(cx, |s, _| s.bounds = Some(bounds));
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                state.update(cx, |s, cx| {
                    if phase.capture() && s.pointer != event.position {
                        s.pointer = event.position;
                        cx.notify();
                    }
                });
            });
        },
    )
    .absolute()
    .size_full();
    let spot = bounds.map(|bounds| (pointer - bounds.origin, bounds.size));
    lit(spot, hover, held, shape).child(watch).into_any_element()
}

// The light alone, over glass with corners like `shape`'s: even over all of it while held, with a spot at the pointer.
fn lit(spot: Option<(Point<Pixels>, Size<Pixels>)>, hover: f32, held: f32, shape: &StyleRefinement) -> Div {
    let white = gpui_kit::white();
    let pale = shape.glass.is_some_and(|glass| glass.tint[..3].iter().all(|channel| *channel > 0.9));
    let (spot_held, flat) = if pale { (PALE_SPOT, PALE_FLAT) } else { (SPOT_HELD, FLAT_HELD) };
    let spot = spot.map(|(at, size)| {
        let reach = f32::from(size.width.min(size.height));
        let strength = SPOT_HOVER * hover + (spot_held - SPOT_HOVER) * held;
        // The shadow's blur is a sigma.
        div().absolute().left(at.x).top(at.y).size(px(1.)).rounded_full().shadow(vec![shadow(white.opacity(strength), 0., 0., reach * 0.3, reach * 0.45, false)])
    });
    let mut layer = div().absolute().inset_0().overflow_hidden().bg(white.opacity(flat * held)).children(spot);
    layer.style().corner_radii = shape.corner_radii.clone();
    layer.style().corner_shape = shape.corner_shape;
    layer
}

// How a whole surface (a menu, a toolbar, the composer) answers: it doesn't swell, and holds still while the pointer is
// inside it, so choosing a row or selecting text never moves it. Dragged past its edge it leans and stretches after the
// pointer and narrows as much. Measured off iOS 27's menu: 61pt past the edge moves it 4.5pt and adds 5, 140pt 9 and 6.
const GIVE: (f32, f32) = (20., 180.);
const PULL: (f32, f32) = (8., 45.);
// The menu's own shorter side; smaller and larger surfaces give less.
const GIVES_MOST: f32 = 195.;
// A surface's hover light is a hint of a button's: people read under it.
const SURFACE_HOVER: f32 = 0.4;
const SETTLE: Spring = Spring { response: 0.33, damping: 0.8 };
// A surface whose content changes height grows or shrinks to it: it passes its mark by a twentieth.
const RESIZE: Spring = Spring { response: 0.3, damping: 0.69 };

#[derive(Default)]
struct Surface {
    bounds: Option<Bounds<Pixels>>,
    pointer: Point<Pixels>,
    over: bool,
    held: bool,
    past: [Moving; 2],
    last: Option<Instant>,
    window: Size<Pixels>,
    // How far its top and bottom still are from where it was laid out, after its content changed height.
    edges: [Moving; 2],
    resized: Option<Instant>,
}

// Where a surface is this frame and the light on it.
pub(super) struct Give {
    state: Entity<Surface>,
    pub(super) scale: (f32, f32),
    pub(super) shift: Point<Pixels>,
    hover: f32,
    held: f32,
    // Glass: it answers the pointer. A solid surface only changes size.
}

pub(super) fn give(id: &ElementId, window: &mut Window, cx: &mut App) -> Give {
    let still = cx.reduce_motion();
    let state = window.use_keyed_state(part(id, "give"), cx, |_, _| Surface::default());
    let (over, held) = (state.read(cx).over, state.read(cx).held);
    let hover = hover_fade(part(id, "give-over"), over || held, window, cx);
    let glow = hover_fade(part(id, "give-held"), held, window, cx);
    let (moving, scale, shift) = state.update(cx, |s, _| {
        let Some(bounds) = s.bounds.filter(|_| !still) else { return (false, (1., 1.), Point::default()) };
        let past = |at: Pixels, from: Pixels, to: Pixels| if held { f32::from(at - at.clamp(from, to)) / 100. } else { 0. };
        let target = [past(s.pointer.x, bounds.left(), bounds.right()), past(s.pointer.y, bounds.top(), bounds.bottom())];
        let now = Instant::now();
        let seconds = s.last.map_or(0., |last| (now - last).as_secs_f32().min(1. / 30.));
        let spring = if held { PRESS } else { SETTLE };
        for (axis, to) in s.past.iter_mut().zip(target) {
            axis.step(to, spring, seconds);
        }
        let moving = !s.past.iter().zip(target).all(|(axis, to)| axis.near(to));
        s.last = moving.then_some(now);
        let (scale, shift) = given(f32::from(bounds.size.width), f32::from(bounds.size.height), s.past.map(|axis| axis.at * 100.));
        (moving, scale, shift)
    });
    if moving {
        window.request_animation_frame();
    }
    Give { state, scale, shift, hover, held: glow }
}

fn given(width: f32, height: f32, past: [f32; 2]) -> ((f32, f32), Point<Pixels>) {
    let short = width.min(height).max(1.);
    let share = (short / GIVES_MOST).min(GIVES_MOST / short);
    let eased = |past: f32, (most, half): (f32, f32)| share * most * past / (past.abs() + half);
    let longer = [eased(past[0].abs(), PULL) / width.max(1.), eased(past[1].abs(), PULL) / height.max(1.)];
    ((1. + longer[0] - longer[1], 1. + longer[1] - longer[0]), point(px(eased(past[0], GIVE)), px(eased(past[1], GIVE))))
}

// How far a new height leaves the old top and bottom edges behind; nothing when it only moved.
fn travelled(before: Bounds<Pixels>, now: Bounds<Pixels>) -> [f32; 2] {
    let grown = f32::from(now.size.height - before.size.height);
    let (top, bottom) = (f32::from(before.top() - now.top()), f32::from(before.bottom() - now.bottom()));
    match (grown.abs() < 0.5, top.abs() - bottom.abs()) {
        (true, _) => [0.; 2],
        (_, more) if more.abs() < 1. => [grown / 2., -grown / 2.],
        (_, more) if more > 0. => [grown, 0.],
        _ => [0., -grown],
    }
}

impl Give {
    pub(super) fn still(&self) -> bool {
        self.scale == (1., 1.) && self.shift == Point::default()
    }

    // The light for glass drawn at `bounds`, none while nothing touches it.
    pub(super) fn light(&self, bounds: Bounds<Pixels>, shape: &StyleRefinement, cx: &App) -> Option<Div> {
        (self.hover > 0. || self.held > 0.).then(|| lit(Some((self.state.read(cx).pointer - bounds.origin, bounds.size)), self.hover * SURFACE_HOVER, self.held, shape))
    }

    pub(super) fn placed(&self, bounds: Bounds<Pixels>, cx: &mut App) {
        self.state.update(cx, |s, _| s.bounds = Some(bounds));
    }

    // `placed` for a surface that takes a new height smoothly: how far its top and bottom are from `bounds` this frame. The
    // edge that moved is the one that travels; scrolled, dragged or in a window being resized, it stays with its content.
    pub(super) fn resized(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> [Pixels; 2] {
        let (still, view) = (cx.reduce_motion(), window.viewport_size());
        let (moving, edges) = self.state.update(cx, |s, _| {
            let before = s.bounds.replace(bounds).filter(|_| s.window == view);
            s.window = view;
            if still {
                s.edges = Default::default();
            } else if let Some(before) = before {
                for (edge, moved) in s.edges.iter_mut().zip(travelled(before, bounds)) {
                    edge.at += moved / 100.;
                }
            }
            let now = Instant::now();
            let seconds = s.resized.map_or(0., |last| (now - last).as_secs_f32().min(1. / 30.));
            for edge in &mut s.edges {
                edge.step(0., RESIZE, seconds);
            }
            let moving = s.edges.iter().any(|edge| edge.at != 0. || edge.speed != 0.);
            s.resized = moving.then_some(now);
            (moving, s.edges.map(|edge| px(edge.at * 100.)))
        });
        if moving {
            window.request_animation_frame();
        }
        edges
    }

    // Follows the pointer over the surface, and past its edge for as long as a press that began on it lasts.
    pub(super) fn watch(&self, hitbox: Hitbox, window: &mut Window) {
        let (down, up, state) = (self.state.clone(), self.state.clone(), self.state.clone());
        let pressed = hitbox.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.capture() && event.button == MouseButton::Left && pressed.is_hovered(window) {
                down.update(cx, |s, cx| {
                    (s.held, s.pointer) = (true, event.position);
                    cx.notify();
                });
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && event.button == MouseButton::Left && up.read(cx).held {
                up.update(cx, |s, cx| {
                    s.held = false;
                    cx.notify();
                });
            }
        });
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            let over = hitbox.is_hovered(window);
            state.update(cx, |s, cx| {
                // A release outside the window never arrives; the next move without the button says so.
                let held = s.held && event.pressed_button == Some(MouseButton::Left);
                if (over || held || s.over || s.held) && (s.over, s.held, s.pointer) != (over, held, event.position) {
                    (s.over, s.held) = (over, held);
                    if over || held {
                        s.pointer = event.position;
                    }
                    cx.notify();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(spring: Spring, from: f32, to: f32) -> (f32, f32, f32) {
        let mut m = Moving { at: from, speed: 0. };
        let (mut least, mut most) = (from, from);
        // The release takes a little over a second to come to rest.
        for _ in 0..180 {
            m.step(to, spring, 1. / 120.);
            (least, most) = (least.min(m.at), most.max(m.at));
        }
        (least, most, m.at)
    }

    #[test]
    fn the_springs_pass_their_mark_as_far_as_ios_does_and_land() {
        let (_, most, end) = run(PRESS, 0., 1.);
        assert!((1.09..1.15).contains(&most) && end == 1., "{most} {end}");
        let (least, _, end) = run(RELEASE, 1., 0.);
        assert!((-0.35..-0.26).contains(&least) && end == 0., "{least} {end}");
    }

    #[test]
    fn a_surface_gives_as_far_as_ios_menus_do() {
        let ((wider, _), right) = given(251., 188., [61., 0.]);
        assert!((4. ..5.6).contains(&((wider - 1.) * 251.)) && (4. ..5.6).contains(&f32::from(right.x)));
        let ((narrower, taller), down) = given(251., 188., [0., 140.]);
        assert!((5. ..7.).contains(&((taller - 1.) * 188.)) && (-9. ..-5.).contains(&((narrower - 1.) * 251.)) && (7.5..9.5).contains(&f32::from(down.y)));
        assert!(f32::from(given(700., 54., [0., 140.]).1.y) < 3., "a bar barely moves");
        assert_eq!(given(251., 188., [0.; 2]), ((1., 1.), Point::default()));
    }

    #[test]
    fn a_new_height_moves_the_edge_that_isnt_held() {
        let at = |top: f32, height: f32| Bounds::new(point(px(0.), px(top)), gpui_kit::size(px(200.), px(height)));
        assert_eq!(travelled(at(100., 50.), at(0., 150.)), [100., 0.], "up from its foot");
        assert_eq!(travelled(at(0., 150.), at(0., 50.)), [0., 100.], "back to its top");
        assert_eq!(travelled(at(50., 100.), at(0., 200.)), [50., -50.], "from its middle");
        assert_eq!(travelled(at(0., 50.), at(300., 50.)), [0., 0.], "scrolled");
    }

    #[test]
    fn glass_passes_its_new_height_a_little() {
        let (least, ..) = run(RESIZE, 1., 0.);
        assert!((-0.08..-0.03).contains(&least), "{least}");
    }

    #[test]
    fn a_held_button_grows_by_what_ios_adds() {
        let grown = |width, height| scaled(width, height, 1., [0.; 2]).0.0;
        assert!(((grown(140., 44.) - 1.) * 140. - 16.).abs() < 0.01);
        assert_eq!(grown(32., 32.), grown(44., 44.));
    }

    #[test]
    fn a_long_drag_stretches_along_itself_and_no_further_than_its_limits() {
        let ((x, y), lean) = scaled(40., 40., 1., [rubber(10_000.), 0.]);
        assert!(x > y && x < 1. + SWELL / SMALLEST + STRETCH / 40. + 0.001 && f32::from(lean.x) < LEAN);
    }
}
