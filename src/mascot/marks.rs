// The dog's two small marks in the chat: the paw prints beside who's typing, and the dog carrying the count of new
// messages on the unread line.
use std::time::Duration;

use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, ElementId, FontWeight, Hsla, IntoElement, PathBuilder, Pixels, Point, RenderOnce, SharedString, StyleRefinement, Window, canvas, div, point, prelude::*, px};

use super::dog::{self, Pose};
use crate::{palette, ui};

// The paw prints' box, and its own units to a pixel.
const PAWS: (f32, f32) = (47., 20.);
const PAW_UNIT: f32 = 0.5875;
const PRINTS: usize = 3;
const WALK: Duration = Duration::from_millis(1400);
// How much later each print lands than the one before, of a walk.
const STEP: f32 = 0.22 / 1.4;
const FAINT: f32 = 0.2;

// Three paw prints landing one after another: someone's typing.
pub fn paws(id: impl Into<ElementId>, ink: Hsla, cx: &App) -> AnyElement {
    let place = StyleRefinement::default().w(px(PAWS.0)).h(px(PAWS.1)).flex_none();
    if cx.reduce_motion() {
        return prints(ink, |_| (1., 1.)).into_any_element();
    }
    ui::Looping::new(id, place, WALK, ink, |&ink, t| prints(ink, move |i| print(t - i as f32 * STEP)).into_any_element()).into_any_element()
}

// A print's opacity and size `t` through the walk: it presses down, stays, and fades.
fn print(t: f32) -> (f32, f32) {
    let t = t.rem_euclid(1.);
    let ease = |from: f32, to: f32| 1. - (1. - ((t - from) / (to - from)).clamp(0., 1.)).powi(2);
    match t {
        t if t < 0.09 => (FAINT + (1. - FAINT) * ease(0., 0.09), 1.18 - 0.18 * ease(0., 0.09)),
        t if t < 0.52 => (1., 1.),
        _ => (1. - (1. - FAINT) * ease(0.52, 0.8), 1.),
    }
}

fn prints(ink: Hsla, at: impl Fn(usize) -> (f32, f32) + 'static) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        for i in 0..PRINTS {
            let (alpha, size) = at(i);
            // Left foot, right foot.
            let middle = bounds.origin + point(px((11. + 27. * i as f32) * PAW_UNIT), px(if i % 2 == 0 { 24. } else { 10. } * PAW_UNIT));
            paint_paw(window, middle, PAW_UNIT * size, ink.opacity(alpha));
        }
    })
    .w(px(PAWS.0))
    .h(px(PAWS.1))
    .flex_none()
}

// The pad, as its cubic curves: (first handle, second handle, end), from (0, 1.6).
const PAD: [[(f32, f32); 3]; 6] = [
    [(-3.5, 1.6), (-6.7, 4.5), (-6.7, 7.8)],
    [(-6.7, 10.2), (-4.9, 11.5), (-2.8, 11.5)],
    [(-1.7, 11.5), (-0.9, 11.), (0., 11.)],
    [(0.9, 11.), (1.7, 11.5), (2.8, 11.5)],
    [(4.9, 11.5), (6.7, 10.2), (6.7, 7.8)],
    [(6.7, 4.5), (3.5, 1.6), (0., 1.6)],
];
// Each toe's middle and lean, in degrees.
const TOES: [(f32, f32, f32); 4] = [(-8.6, 1.2, -26.), (-3.3, -4.6, -8.), (3.3, -4.6, 8.), (8.6, 1.2, 26.)];
const TOE: (f32, f32) = (2.5, 3.5);

// A paw print walking to the right, its middle at `at`.
fn paint_paw(window: &mut Window, at: Point<Pixels>, unit: f32, ink: Hsla) {
    let place = |(x, y): (f32, f32)| at + point(px(-y * unit), px(x * unit));
    let mut path = PathBuilder::fill();
    path.move_to(place((0., 1.6)));
    for [a, b, to] in PAD {
        path.cubic_bezier_to(place(to), place(a), place(b));
    }
    path.close();
    for (x, y, lean) in TOES {
        let (s, c) = lean.to_radians().sin_cos();
        let radii = point(px(TOE.0 * unit), px(TOE.1 * unit));
        let end = |way: f32| place((x - s * TOE.1 * way, y + c * TOE.1 * way));
        path.move_to(end(1.));
        path.arc_to(radii, px(lean + 90.), false, true, end(-1.));
        path.arc_to(radii, px(lean + 90.), false, true, end(1.));
        path.close();
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

// The dog on the unread line, stretched to hold its label.
const DOG_HEIGHT: f32 = 48.;
const DOG_UNIT: f32 = DOG_HEIGHT / 70.;
// The part of the logo's units its box shows: from here, and this much past the head.
const DOG_FROM: (f32, f32) = (4., 32.);
const DOG_PAST: f32 = 92.;
// Room either side of the label, together.
const LABEL_ROOM: f32 = 28.;
// How far the head has come down from the logo, and how much of its arc the back keeps: nearly level.
const LEVEL: Pose = Pose { y: 36., bend: 0.12, eye: 3.4, ..Pose::REST };
const WAG_AFTER: f32 = 0.26;
const WAG: f32 = 1.1;

#[derive(IntoElement)]
pub struct UnreadDog {
    label: SharedString,
}

impl UnreadDog {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into() }
    }
}

impl RenderOnce for UnreadDog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut style = window.text_style();
        style.font_weight = FontWeight::BOLD;
        let run = style.to_run(self.label.len());
        let label = f32::from(window.text_system().shape_line(self.label.clone(), ui::TEXT_XS, &[run], None).width);
        let stretch = (label + LABEL_ROOM) / DOG_UNIT - 48.;
        let dog = move |pose: Pose| {
            canvas(|_, _, _| {}, move |bounds, _, window, _| {
                dog::paint(window, bounds.origin - point(px(DOG_FROM.0 * DOG_UNIT), px(DOG_FROM.1 * DOG_UNIT)), DOG_UNIT, palette::alert(), Pose { x: stretch, ..pose });
            })
            .absolute()
            .inset_0()
        };
        let body = div().absolute().inset_0();
        let body = if cx.reduce_motion() {
            body.child(dog(LEVEL)).into_any_element()
        } else {
            // Once, when the line comes into view: it's pleased to see you.
            body.with_animation("unread-wag", Animation::new(Duration::from_secs_f32(WAG_AFTER + WAG)), move |body, t| body.child(dog(wag((t * (WAG_AFTER + WAG) - WAG_AFTER) / WAG)))).into_any_element()
        };
        div().relative().flex_none().w(px((stretch + DOG_PAST) * DOG_UNIT)).h(px(DOG_HEIGHT)).child(body).child(
            // The torso's middle.
            ui::row()
                .absolute()
                .top(px((LABEL_AT - LABEL_HEIGHT / 2.) * DOG_UNIT))
                .h(px(LABEL_HEIGHT * DOG_UNIT))
                .left(px((stretch / 2. + 43. - LABEL_WIDTH / 2.) * DOG_UNIT))
                .w(px(LABEL_WIDTH * DOG_UNIT))
                .justify_center()
                .text_size(ui::TEXT_XS)
                .font_weight(FontWeight::BOLD)
                .text_color(gpui_kit::white())
                .child(self.label),
        )
    }
}

// The label's middle down the dog's box, and the box its line is centred in, in the logo's units.
const LABEL_AT: f32 = 42.;
const LABEL_WIDTH: f32 = 100.;
const LABEL_HEIGHT: f32 = 24.;

fn wag(t: f32) -> Pose {
    if !(0. ..1.).contains(&t) {
        return LEVEL;
    }
    let much = (6. * t).min(1.) * (1. - t).powf(1.5);
    Pose { tail: 14. * much * (34. * t).sin(), ear: 9. * much * (17. * t).sin(), ..LEVEL }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wag_starts_and_ends_at_rest() {
        assert_eq!(wag(-0.2), LEVEL);
        assert_eq!(wag(1.), LEVEL);
        assert!((wag(0.001).tail).abs() < 0.1 && (wag(0.999).tail).abs() < 0.1);
        assert!((0..100).any(|i| wag(i as f32 / 100.).tail.abs() > 5.));
    }

    #[test]
    fn a_print_presses_stays_and_fades() {
        assert_eq!(print(0.3), (1., 1.));
        assert!((print(0.).0 - FAINT).abs() < 1e-3 && (print(0.9).0 - FAINT).abs() < 1e-3);
        assert!(print(0.).1 > 1.1);
    }
}
