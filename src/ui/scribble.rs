// A pen line that writes itself, for someone typing: the unread line's squiggle and the jump's marker, in small.
use std::{sync::LazyLock, time::Duration};

use gpui_kit::{AnyElement, App, Bounds, ElementId, Hsla, IntoElement, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, StrokeOptions, StyleRefinement, Window, base::Easing, canvas, point, prelude::*, px};

use super::Looping;

const SIZE: (f32, f32) = (34., 12.);
const PEN: f32 = 2.;
const CYCLE: Duration = Duration::from_millis(2200);
// Where in a cycle the line is whole, starts lifting off from its beginning, and is gone.
const WRITTEN: f32 = 0.48;
const LIFTS: f32 = 0.62;
const GONE: f32 = 0.92;

// The hand: uneven waves as cubic curves (first handle, second handle, end), from START.
const START: (f32, f32) = (1.5, 8.2);
const WAVES: [[(f32, f32); 3]; 9] = [
    [(3., 4.4), (5., 2.2), (6.3, 3.1)],
    [(8., 4.3), (5.4, 9.6), (7.6, 9.8)],
    [(9.9, 10.), (10.6, 3.6), (12.8, 3.4)],
    [(14.8, 3.2), (12.6, 9.), (14.7, 9.3)],
    [(17., 9.6), (17.4, 4.6), (19.3, 4.6)],
    [(21.2, 4.6), (19.6, 8.7), (21.5, 8.8)],
    [(23.7, 8.9), (24., 5.), (25.8, 5.2)],
    [(27.4, 5.4), (26.6, 8.3), (28.4, 8.2)],
    [(30., 8.1), (31., 6.6), (32.3, 5.4)],
];
const STEPS: usize = 16;

// A small pen line that writes itself, lifts off from its beginning and starts again: someone is typing. It rests
// whole when motion is reduced.
// Keywords: scribble, typing indicator, is typing, pen line, handwriting, writing, squiggle loader, live mark
pub fn scribble(id: impl Into<ElementId>, ink: Hsla, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return drawn(ink, (0., 1.)).into_any_element();
    }
    let place = StyleRefinement::default().w(px(SIZE.0)).h(px(SIZE.1)).flex_none();
    Looping::new(id, place, CYCLE, ink, |&ink, t| drawn(ink, span(t)).into_any_element()).into_any_element()
}

// The part of the line on the page `t` through a cycle, as shares of its length.
fn span(t: f32) -> (f32, f32) {
    let write = Easing::cubic_bezier(0.35, 0.1, 0.4, 1.).expect("valid bezier");
    let lift = Easing::cubic_bezier(0.5, 0., 0.6, 1.).expect("valid bezier");
    let through = |from: f32, to: f32| ((t - from) / (to - from)).clamp(0., 1.);
    (lift.sample(through(LIFTS, GONE)), write.sample(through(0., WRITTEN)))
}

fn drawn(ink: Hsla, span: (f32, f32)) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(window, bounds, span, ink)).w(px(SIZE.0)).h(px(SIZE.1)).flex_none()
}

// The line as points, each with how far along it lies (0..1).
static LINE: LazyLock<Vec<(f32, (f32, f32))>> = LazyLock::new(|| {
    let mut line = vec![(0., START)];
    let (mut from, mut last, mut length) = (START, START, 0.);
    for [a, b, to] in WAVES {
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let u = 1. - t;
            let on = |p: f32, a: f32, b: f32, q: f32| u * u * u * p + 3. * u * u * t * a + 3. * u * t * t * b + t * t * t * q;
            let at = (on(from.0, a.0, b.0, to.0), on(from.1, a.1, b.1, to.1));
            length += (at.0 - last.0).hypot(at.1 - last.1);
            line.push((length, at));
            last = at;
        }
        from = to;
    }
    line.iter_mut().for_each(|(along, _)| *along /= length);
    line
});

// Where the pen is `along` the line.
fn pen(along: f32) -> (f32, f32) {
    let next = LINE.partition_point(|(at, _)| *at < along).clamp(1, LINE.len() - 1);
    let ((a, p), (b, q)) = (LINE[next - 1], LINE[next]);
    let t = ((along - a) / (b - a)).clamp(0., 1.);
    (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
}

fn paint(window: &mut Window, bounds: Bounds<Pixels>, (from, to): (f32, f32), ink: Hsla) {
    if to - from < 0.005 {
        return;
    }
    let at = |(x, y): (f32, f32)| bounds.origin + point(px(x), px(y));
    let round = StrokeOptions { line_width: PEN, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let mut path = PathBuilder::stroke(px(PEN)).with_style(PathStyle::Stroke(round));
    path.move_to(at(pen(from)));
    for (_, spot) in LINE.iter().filter(|(along, _)| (from..to).contains(along)) {
        path.line_to(at(*spot));
    }
    path.line_to(at(pen(to)));
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_writes_holds_and_lifts_off() {
        assert_eq!(span(0.), (0., 0.));
        assert_eq!(span(0.55), (0., 1.));
        assert_eq!(span(0.95), (1., 1.));
        assert!((0..100).all(|i| span(i as f32 / 100.).0 <= span(i as f32 / 100.).1));
    }

    #[test]
    fn the_pen_runs_the_whole_line_inside_its_box() {
        let last = WAVES[WAVES.len() - 1][2];
        assert_eq!(pen(0.), START);
        assert!((pen(1.).0 - last.0).abs() < 1e-3 && (pen(1.).1 - last.1).abs() < 1e-3);
        let edge = PEN / 2.;
        assert!(LINE.iter().all(|(_, (x, y))| (edge..=SIZE.0 - edge).contains(x) && (edge..=SIZE.1 - edge).contains(y)));
    }
}
