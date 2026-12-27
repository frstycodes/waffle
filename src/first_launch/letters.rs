// The name, a letter at a time (design/rebrand/waffle-name.svg): w, both fs and the l are strokes with round ends, drawn
// here as their outlines, so a letter can squash as it lands.
use gpui_kit::{FillOptions, FillRule, Hsla, PathBuilder, PathStyle, Pixels, Point, Window, point, px};

use super::ease::Spot;

// The top of the name's box, in its units, and the baseline a letter lands on.
const TOP: f32 = 4.;
const FLOOR: f32 = 92.;
// Half a stroke.
const H: f32 = 9.75;

#[derive(Clone, Copy)]
enum Ink {
    // Straight strokes, each from one spot to the next.
    Lines(&'static [&'static [Spot]]),
    // An f: its stem, and its bar from here to there.
    F(f32, Spot),
    Outline(&'static [Op]),
}

#[derive(Clone, Copy)]
enum Op {
    To(f32, f32),
    Line(f32, f32),
    // Radius, whether it's the long way round, clockwise, and where it ends.
    Arc(f32, bool, bool, f32, f32),
    Close,
}
use Op::{Arc, Close, Line, To};

// Each letter and the middle it squashes about.
const LETTERS: [(Ink, f32); 6] = [
    (Ink::Lines(&[&[(10., 46.), (24.5, 82.), (38.5, 50.), (52.5, 82.), (67., 46.)]]), 38.),
    (Ink::Outline(&A), 107.),
    (Ink::F(160., (152.5, 181.)), 165.),
    (Ink::F(197., (176., 211.)), 200.),
    (Ink::Lines(&[&[(233.5, 14.5), (233.5, 82.5)]]), 233.),
    (Ink::Outline(&E), 275.),
];

const A: [Op; 12] = [
    To(118.694, 36.962),
    Arc(7., false, false, 125.062, 36.593),
    Arc(9.75, false, true, 139.75, 45.),
    Line(139.75, 82.5),
    Arc(9.75, false, true, 124.783, 90.737),
    Arc(7., false, false, 118.308, 90.205),
    Arc(29., true, true, 118.694, 36.962),
    Close,
    // The counter, the other way round so it stays open.
    To(111.4, 63.5),
    Arc(7.4, true, false, 96.6, 63.5),
    Arc(7.4, true, false, 111.4, 63.5),
    Close,
];
const E: [Op; 14] = [
    To(303.994, 62.92),
    Arc(4., false, true, 299.995, 67.),
    Line(265., 67.),
    Arc(3.3, false, false, 265., 73.6),
    Line(287.349, 73.6),
    Arc(7.5, false, true, 291.656, 87.24),
    Arc(29., true, true, 303.994, 62.92),
    Close,
    To(263.171, 53.14),
    Arc(2.7, false, false, 265.3, 57.5),
    Line(284.7, 57.5),
    Arc(2.7, false, false, 286.829, 53.14),
    Arc(15., false, false, 263.171, 53.14),
    Close,
];

// One letter's moment: how far above its place it is, how squashed, and how much of it shows.
#[derive(Clone, Copy)]
pub struct Drop {
    pub above: f32,
    pub squash: f32,
    pub shown: f32,
}

// The name with its box's corner at `at`, `scale` pixels to a unit; a letter `dropped` hasn't let go of isn't drawn.
pub fn paint(window: &mut Window, at: Point<Pixels>, scale: f32, ink: Hsla, dropped: impl Fn(usize) -> Option<Drop>) {
    for (i, &(letter, middle)) in LETTERS.iter().enumerate() {
        let Some(drop) = dropped(i) else { continue };
        let (wide, tall) = (1. + drop.squash * 0.6, 1. - drop.squash);
        let mut path = PathBuilder::fill();
        path.style = PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero });
        let place = |(x, y): Spot| at + point(px((middle + (x - middle) * wide) * scale), px((FLOOR - drop.above + (y - FLOOR) * tall - TOP) * scale));
        let round = |r: f32| point(px(r * wide * scale), px(r * tall * scale));
        let mut draw = |ops: &[Op]| {
            for &op in ops {
                match op {
                    To(x, y) => path.move_to(place((x, y))),
                    Line(x, y) => path.line_to(place((x, y))),
                    Arc(r, large, sweep, x, y) => path.arc_to(round(r), Pixels::ZERO, large, sweep, place((x, y))),
                    Close => path.close(),
                }
            }
        };
        match letter {
            Ink::Outline(ops) => draw(ops),
            Ink::Lines(lines) => lines.iter().flat_map(|line| line.windows(2)).for_each(|ends| draw(&stroke(ends[0], ends[1]))),
            Ink::F(x, (from, to)) => {
                draw(&stem(x));
                draw(&stroke((from, 47.), (to, 47.)));
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, ink.opacity(drop.shown));
        }
    }
}

// A straight stroke with round ends, clockwise like every outline here, so where two cross stays filled.
fn stroke(from: Spot, to: Spot) -> [Op; 6] {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = dx.hypot(dy);
    let (nx, ny) = (dy / long * H, -dx / long * H);
    [
        To(from.0 + nx, from.1 + ny),
        Line(to.0 + nx, to.1 + ny),
        Arc(H, false, true, to.0 - nx, to.1 - ny),
        Line(from.0 - nx, from.1 - ny),
        Arc(H, false, true, from.0 + nx, from.1 + ny),
        Close,
    ]
}

// An f's stem, curling over to the right at its top.
fn stem(x: f32) -> [Op; 8] {
    const CURL: f32 = 15.;
    [
        To(x - H, 82.5),
        Line(x - H, 2. * CURL),
        Arc(CURL + H, false, true, x + CURL, CURL - H),
        Arc(H, false, true, x + CURL, CURL + H),
        Arc(CURL - H, false, false, x + H, 2. * CURL),
        Line(x + H, 82.5),
        Arc(H, false, true, x - H, 82.5),
        Close,
    ]
}
