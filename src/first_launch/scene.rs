// The intro, drawn (design/rebrand/intro.js). A ball bounces through the dark, Waffle runs after it, so long that its body
// fills the window, the eye opens, the camera pulls back to the logo, the ball lands on its nose and floods everything
// with colour, and the colour draws in to the sign-in screen's own panel. Every frame is worked out from `t` alone, on
// `beat`, the clock the sound is written on (design/rebrand/sound/score.py).
use std::f32::consts::{PI, TAU};

use gpui_kit::{Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point, PostEffect, Ripple, Window, fill, point, px, size};

use super::{
    ease::{Spot, in_out, knock, mix, mix_all, out, part, smooth, spring, swell},
    letters,
    runner::{self, REEL},
};
use crate::mascot::dog::{self, Edge, Pose};

// Seconds to a beat.
pub const BEAT: f32 = 0.45;

pub mod beat {
    pub const BOUNCES: [f32; 3] = [1., 2., 3.];
    pub const HUSH: f32 = 11.;
    pub const EYE: f32 = 12.;
    pub const BLINK: f32 = 12.8;
    pub const PULL: f32 = 13.5;
    pub const LOGO: f32 = 15.;
    pub const BOOP: f32 = 17.;
    pub const NAME: f32 = 17.75;
    pub const LETTER: f32 = 0.25;
    pub const BARKS: [f32; 2] = [20., 20.5];
    pub const SETTLE: f32 = 21.5;
    // The sign-in's own column starts coming up in what's left of the page.
    pub const PAGE: f32 = 22.65;
    pub const SETTLED: f32 = 23.;
}

// The window it was drawn at; it is scaled to fit any other, and what crosses crosses all of it.
const DRAWN_AT: (f32, f32) = (1200., 761.);

struct Pass {
    // Beats.
    from: f32,
    to: f32,
    leftwards: bool,
    // Pixels to a unit, how far down the window the body is, and how thick.
    unit: f32,
    down: f32,
    thick: f32,
    last: bool,
}

const fn pass(from: f32, to: f32, leftwards: bool, unit: f32, down: f32) -> Pass {
    Pass { from, to, leftwards, unit, down, thick: 25., last: false }
}

// Each time it crosses it is nearer.
const PASSES: [Pass; 6] = [
    pass(4., 7., false, 3.2, 0.62),
    pass(6.9, 8.4, true, 4.8, 0.38),
    pass(8.3, 9.4, false, 7., 0.75),
    pass(9.3, 10.1, true, 10.5, 0.27),
    pass(10., 10.6, false, 16., 0.6),
    Pass { from: 10.25, to: 10.8, leftwards: true, unit: 40., down: 0.5, thick: 44., last: true },
];

// Where the logo and the name stand on their own: a corner and pixels to a unit.
const ALONE: [f32; 3] = [442., 142., 3.16];
const NAME_ALONE: [f32; 3] = [463., 520., 0.9];
const EYE: Spot = (70.2, 16.8);
const NOSE: Spot = (83.6, 10.7);
const BALL: f32 = 26.;

// The last screen's own places, which this one ends in: pixels, in the window.
#[derive(Clone, Copy)]
pub struct Home {
    pub dog: [f32; 3],
    pub name: [f32; 3],
    pub panel: [f32; 4],
}

#[derive(Clone, Copy)]
pub struct Inks {
    pub ground: Hsla,
    pub dog: Hsla,
    pub night: Hsla,
    // The name on the page, off the panel.
    pub name: Hsla,
}

#[derive(Clone, Copy)]
pub struct Scene {
    t: f32,
    b: f32,
    home: Home,
    inks: Inks,
    // Everything below is in the drawing's own pixels, `scale` of the window's to each: the window's size, and where the
    // middle 1200 by 761 of it starts.
    scale: f32,
    wide: f32,
    high: f32,
    corner: Spot,
}

// Paints shapes given in the drawing's own pixels.
struct Brush<'a> {
    window: &'a mut Window,
    at: Point<Pixels>,
    scale: f32,
}

impl Brush<'_> {
    fn place(&self, (x, y): Spot) -> Point<Pixels> {
        self.at + point(px(x * self.scale), px(y * self.scale))
    }

    fn draw(&mut self, path: PathBuilder, ink: Hsla) {
        if let Ok(path) = path.build() {
            self.window.paint_path(path, ink);
        }
    }

    fn line(&self, path: &mut PathBuilder, spots: impl IntoIterator<Item = Spot>, closed: bool) {
        for (i, spot) in spots.into_iter().enumerate() {
            if i == 0 { path.move_to(self.place(spot)) } else { path.line_to(self.place(spot)) }
        }
        if closed {
            path.close();
        }
    }

    // A chain of curves through the middles between its handles.
    fn curves(&self, path: &mut PathBuilder, handles: impl Fn(usize) -> Spot, count: usize) {
        let middle = |i: usize| {
            let (a, b) = (handles(i % count), handles((i + 1) % count));
            self.place(((a.0 + b.0) / 2., (a.1 + b.1) / 2.))
        };
        path.move_to(middle(count - 1));
        for i in 0..count {
            path.curve_to(middle(i), self.place(handles(i)));
        }
        path.close();
    }

    fn ellipse(&mut self, middle: Spot, rx: f32, ry: f32, ink: Hsla, line: Option<f32>) {
        let mut path = line.map_or_else(PathBuilder::fill, |width| PathBuilder::stroke(px(width * self.scale)));
        let (left, right, radii) = (self.place((middle.0 - rx, middle.1)), self.place((middle.0 + rx, middle.1)), point(px(rx * self.scale), px(ry * self.scale)));
        path.move_to(left);
        path.arc_to(radii, Pixels::ZERO, false, true, right);
        path.arc_to(radii, Pixels::ZERO, false, true, left);
        path.close();
        self.draw(path, ink);
    }

    fn dog(&mut self, [x, y, unit]: [f32; 3], ink: Hsla, (pose, lift): (Pose, f32)) {
        let at = self.place((x, y - lift * unit));
        dog::paint(self.window, at, unit * self.scale, ink, pose);
    }

    fn fill(&mut self, wide: f32, high: f32, ink: Hsla) {
        let all = Bounds { origin: self.at, size: size(px(wide * self.scale), px(high * self.scale)) };
        self.window.paint_quad(fill(all, ink));
    }
}

impl Scene {
    pub fn new(t: f32, window: (f32, f32), home: Home, inks: Inks) -> Self {
        let scale = (window.0 / DRAWN_AT.0).min(window.1 / DRAWN_AT.1);
        let (wide, high) = (window.0 / scale, window.1 / scale);
        Self { t, b: t / BEAT, home, inks, scale, wide, high, corner: ((wide - DRAWN_AT.0) / 2., (high - DRAWN_AT.1) / 2.) }
    }

    fn brush<'a>(&self, window: &'a mut Window, at: Point<Pixels>) -> Brush<'a> {
        Brush { window, at, scale: self.scale }
    }

    // How far the picture has drawn in to the sign-in screen.
    fn settled(&self) -> f32 {
        in_out(part(self.b, beat::SETTLE, beat::SETTLED), 4)
    }

    // Whether the page under it shows round the panel.
    pub fn opens(&self) -> bool {
        self.settled() > 0.
    }

    // The panel as it draws in: its place in the window and how much of its corner it has.
    pub fn panel(&self) -> ([f32; 4], f32) {
        let whole = [0., 0., self.wide * self.scale, self.high * self.scale];
        let s = self.settled();
        (mix_all(whole, self.home.panel, s), (s * 2.5).min(1.))
    }

    // Under the panel: the dark and everything that runs through it, or the name over the page.
    pub fn paint_under(&self, window: &mut Window, at: Point<Pixels>) {
        let (b, inks) = (self.b, self.inks);
        if self.opens() {
            return self.name(window, at, inks.name);
        }
        let mut brush = self.brush(window, at);
        brush.fill(self.wide, self.high, inks.night);
        if b < beat::HUSH {
            // The nearer it is the harder it lands.
            let heavy = part(b, 9., beat::HUSH).powi(2) * 7. * self.scale;
            brush.at += point(px((self.t * 71.).sin() * heavy), px((self.t * 83.).cos() * heavy));
            self.ball_in(&mut brush);
            for (i, pass) in PASSES.iter().enumerate() {
                if i > 0 {
                    self.chased(&mut brush, pass);
                }
                self.crossing(&mut brush, pass);
            }
        } else if b < beat::BOOP {
            self.pull_back(&mut brush);
            if b > 16. {
                let (k, r, nose) = (part(b, 16., beat::BOOP), 30., self.nose());
                ball(&mut brush, (nose.0 + 60. * (1. - k), mix(-60., nose.1 - r, k * k)), r, 0., -k * 3., 0., inks);
            }
        } else if self.flood() < self.reach() {
            brush.dog(self.alone(), inks.ground, self.posture());
        }
    }

    // On the panel: the flood, the logo in its own colour and the name.
    pub fn paint_over(&self, window: &mut Window, at: Point<Pixels>) {
        if self.b < beat::BOOP {
            return;
        }
        let (inks, nose, flood) = (self.inks, self.nose(), self.flood());
        let from = (nose.0, nose.1 - 20.);
        let flooding = flood < self.reach();
        let mut brush = self.brush(window, at);
        if flooding {
            brush.ellipse(from, flood, flood, inks.ground, None);
        } else if !self.opens() {
            brush.fill(self.wide, self.high, inks.ground);
        }
        // A second, fainter ring on the first one's heels.
        let ring = part(self.b, beat::BOOP + 0.25, beat::BOOP + 2.);
        if ring > 0. && ring < 1. {
            let r = 1250. * self.span() * out(ring);
            brush.ellipse(nose, r, r, gpui_kit::white().opacity(0.5 * (1. - ring).powi(2)), Some(46. * (1. - ring)));
        }
        if flooding {
            return self.dog_within(&mut brush, from, flood);
        }
        let home = self.home.dog.map(|v| v / self.scale);
        brush.dog(mix_all(self.alone(), home, self.settled()), inks.dog, self.posture());
        let ([x, y, w, h], _) = self.panel();
        let panel = Bounds { origin: at + point(px(x), px(y)), size: size(px(w), px(h)) };
        window.with_content_mask(Some(ContentMask { bounds: panel }), |window| self.name(window, at, inks.dog));
    }

    // With reduced motion it's only the finished logo.
    pub fn paint_still(&self, window: &mut Window, at: Point<Pixels>) {
        let mut brush = self.brush(window, at);
        brush.fill(self.wide, self.high, self.inks.ground);
        brush.dog(self.alone(), self.inks.dog, (Pose::REST, 0.));
        let [x, y, scale] = self.name_alone();
        letters::paint(window, at + point(px(x), px(y)), scale, self.inks.dog, |_| Some(letters::Drop { above: 0., squash: 0., shown: 1. }));
    }

    // The window moves in a wave where the ball lands.
    pub fn ripple(&self, factor: f32) -> Option<PostEffect> {
        const LENGTH: f32 = 1.5;
        let t = self.t - beat::BOOP * BEAT;
        if !(0. ..LENGTH).contains(&t) {
            return None;
        }
        let (nose, scale) = (self.nose(), self.scale * factor);
        let left = 1. - smooth(part(t, 1., LENGTH));
        let ripple = Ripple { origin: point(px(nose.0 * self.scale), px(nose.1 * self.scale)).scale(factor), time: t, amplitude: 13. * left * scale, frequency: 15., decay: 4.2, speed: 1700. * scale, light: 0.07 * left };
        Some(PostEffect { ripple: Some(ripple), edge_light: None })
    }

    fn alone(&self) -> [f32; 3] {
        [ALONE[0] + self.corner.0, ALONE[1] + self.corner.1, ALONE[2]]
    }

    // In the window's pixels.
    fn name_alone(&self) -> [f32; 3] {
        [(NAME_ALONE[0] + self.corner.0) * self.scale, (NAME_ALONE[1] + self.corner.1) * self.scale, NAME_ALONE[2] * self.scale]
    }

    // The top of its nose, where the ball lands.
    fn nose(&self) -> Spot {
        let [x, y, unit] = self.alone();
        (x + NOSE.0 * unit, y + NOSE.1 * unit)
    }

    // How much wider than the drawing the window is, corner to corner.
    fn span(&self) -> f32 {
        self.wide.hypot(self.high) / DRAWN_AT.0.hypot(DRAWN_AT.1)
    }

    fn flood(&self) -> f32 {
        30. + 1500. * self.span() * out(part(self.b, beat::BOOP, beat::BOOP + 1.7)).powf(1.25)
    }

    // By then it's past every corner.
    fn reach(&self) -> f32 {
        1400. * self.span()
    }

    // What the dog itself is doing, whatever it's drawn on, and how far off the ground.
    fn posture(&self) -> (Pose, f32) {
        let b = self.b;
        let since = |at: f32| self.t - at * BEAT;
        let bark: f32 = beat::BARKS.iter().map(|&at| knock(since(at) + 0.04, 2.4, 7.).max(0.)).sum();
        let look = smooth(part(b, 15.5, 16.2)) * (1. - part(b, beat::BOOP, beat::BOOP + 0.05));
        let wag = swell(b, beat::BARKS[0], beat::BARKS[0] + 2.6).powi(2);
        let pose = Pose {
            nod: -11. * look + 13. * knock(since(beat::BOOP), 3., 7.) - 13. * bark,
            ear: -26. * knock(since(14.75), 2.6, 5.) - 12. * look + 24. * knock(since(beat::BOOP), 2.8, 5.5) + 26. * bark,
            paw: 12. * bark,
            tail: 15. * wag * (self.t * 34.).sin() + 10. * knock(since(14.8), 3., 5.),
            hind: -8. * bark,
            blink: swell(b, beat::BOOP, beat::BOOP + 0.45),
            ..Pose::REST
        };
        (pose, 7.5 * bark)
    }

    fn ball_in(&self, brush: &mut Brush) {
        const HIGH: f32 = 250.;
        let b = self.b;
        if b > 4.2 {
            return;
        }
        let (floor, hop) = (0.62 * DRAWN_AT.1 + 118. + self.corner.1, self.wide / 4.);
        let u = if b < 1. { b } else { b.fract() };
        let y = floor - BALL - if b < 1. { (1. - u * u) * (620. + self.corner.1) } else { 4. * HIGH * u * (1. - u) };
        let near = if b < 0.9 { 0. } else { u.min(1. - u) };
        let squash = if near < 0.07 && b > 0.9 { 0.3 * (1. - near / 0.07) } else { 0. };
        // What it lands on, only there while it does.
        for at in beat::BOUNCES {
            let k = part(b, at, at + 0.9);
            if k > 0. && k < 1. {
                brush.ellipse((hop * at, floor), BALL + 130. * out(k), 5. + 17. * out(k), self.inks.ground.opacity((1. - k).powi(2) * 0.5), Some(3. * (1. - k) + 0.5));
            }
        }
        ball(brush, (hop * b, y), BALL, squash, b * 2.4, 0., self.inks);
    }

    // How far through a pass it is, and where its nose has got to in the pass's own units.
    fn along(&self, pass: &Pass) -> (f32, f32) {
        let k = (self.b - pass.from) / (pass.to - pass.from);
        (k, mix(-6., self.wide / pass.unit + runner::REACH - runner::CUT + 4., k))
    }

    // The ball just ahead of its nose, once it has turned round.
    fn chased(&self, brush: &mut Brush, pass: &Pass) {
        let (k, head) = self.along(pass);
        if !(-0.4..=1.).contains(&k) || pass.unit > 20. {
            return;
        }
        let unit = pass.unit;
        let (x, bob) = ((head + 26.) * unit, (head / 24.).sin().abs() * 34. * unit * 0.8);
        let (x, way) = if pass.leftwards { (self.wide - x, -1.) } else { (x, 1.) };
        ball(brush, (x, pass.down * self.high + 22. * unit - bob), 7. * unit, 0., head / 14. * way, 5. + unit * 0.55, self.inks);
    }

    fn crossing(&self, brush: &mut Brush, pass: &Pass) {
        let (k, head) = self.along(pass);
        // Once it has crossed, its body stays: it has no end.
        if k <= 0. {
            return;
        }
        let (unit, wide, middle) = (pass.unit, self.wide / pass.unit, REEL.middle);
        let stride = head / runner::STRIDE;
        let frame = REEL.at(stride);
        let at = head - runner::REACH;
        let join = at + runner::CUT + 3.;
        let place = |(x, y): Spot| {
            let x = x * unit;
            (if pass.leftwards { self.wide - x } else { x }, pass.down * self.high + (y - middle) * unit)
        };
        // The body ripples behind the shoulders, less the further back it is.
        let edge = |x: f32, end: f32, own: f32| {
            let s = join - x;
            let near = smooth((1. - s / if pass.last { 14. } else { 120. }).clamp(0., 1.));
            let sway = (s / 17. - stride * TAU).sin() * 2. * smooth((s / 90.).clamp(0., 1.));
            place((x, mix(middle + end * pass.thick / 2. + sway, own, near)))
        };
        let body: Vec<Spot> = if join > -4. {
            let to = join.min(wide + 6.);
            let steps = ((to + 6.) / (14. / unit).max(2.)).ceil().max(1.) as usize;
            let xs = (0..=steps).map(|i| mix(-6., to, i as f32 / steps as f32));
            xs.clone().map(|x| edge(x, -1., frame.top)).chain(xs.rev().map(|x| edge(x, 1., frame.foot))).collect()
        } else {
            Vec::new()
        };
        let shown = at + runner::CUT < wide;
        let shape = |brush: &Brush, mut path: PathBuilder, of_body: bool| {
            if of_body {
                brush.line(&mut path, body.iter().copied(), true);
            } else {
                for outline in &frame.outlines {
                    brush.curves(&mut path, |i| place((outline[i].0 + at, outline[i].1)), outline.len());
                }
            }
            path
        };
        // Every edge keeps a line of the dark round it, so what it crosses in front of stays apart.
        // lint-allow(raw-px): as wide as the dog is drawn large
        let gap = px(2. * (5. + unit * 0.55) * brush.scale);
        for of_body in [true, false] {
            if if of_body { !body.is_empty() } else { shown } {
                let path = shape(brush, PathBuilder::stroke(gap), of_body);
                brush.draw(path, self.inks.night);
            }
        }
        for of_body in [true, false] {
            if if of_body { !body.is_empty() } else { shown } {
                let path = shape(brush, PathBuilder::fill(), of_body);
                brush.draw(path, self.inks.ground);
            }
        }
        if shown {
            brush.ellipse(place((at + frame.eye.0, frame.eye.1)), runner::EYE * unit, runner::EYE * unit, self.inks.night, None);
        }
    }

    // From an eye that fills the window back to the whole logo.
    fn pull_back(&self, brush: &mut Brush) {
        let (b, inks) = (self.b, self.inks);
        let [x, y, far] = self.alone();
        let near = self.wide.hypot(self.high) / 2. / 5.1;
        let k = in_out(part(b, beat::PULL, beat::LOGO), 4);
        let unit = near * (far / near).powf(k);
        // It drifts to its place at the same rate the rest shrinks.
        let go = (near - unit) / (near - far);
        let eye = (mix(self.wide / 2., x + EYE.0 * far, go), mix(self.high / 2., y + EYE.1 * far, go));
        if k > 0. {
            return brush.dog([eye.0 - EYE.0 * unit, eye.1 - EYE.1 * unit, unit], inks.ground, self.posture());
        }
        brush.fill(self.wide, self.high, inks.ground);
        let since = self.t - beat::EYE * BEAT;
        if since > 0. {
            let shut = swell(b, beat::BLINK, beat::BLINK + 0.45).powf(0.7);
            let (wide, open) = (spring(since, 2.6, 0.8), spring(since - 0.05, 2.1, 0.62) * (1. - shut));
            let r = Pose::REST.eye * unit;
            brush.ellipse(eye, r * wide, (r * open).max(4.) * (since / 0.06).min(1.), inks.night, None);
        }
    }

    // The logo in its own colour, only as far as the flood has got.
    fn dog_within(&self, brush: &mut Brush, middle: Spot, r: f32) {
        let ([x, y, unit], (pose, lift)) = (self.alone(), self.posture());
        let place = |(a, b): Spot| (x + a * unit, y + (b - lift) * unit);
        let outline = dog::outline(pose);
        let eye = (outline.eye.0 as f32, outline.eye.1 as f32);
        let eye: Vec<Spot> = circle(eye, pose.eye, (pose.eye * (1. - pose.blink)).max(0.35)).map(place).collect();
        let body: Vec<Spot> = flat(&outline).into_iter().map(place).collect();
        let mut path = PathBuilder::fill();
        for shape in [body, eye] {
            brush.line(&mut path, inside(shape, middle, r), true);
        }
        brush.draw(path, self.inks.dog);
    }

    fn name(&self, window: &mut Window, at: Point<Pixels>, ink: Hsla) {
        let b = self.b;
        // It goes left before it goes up, clear of the dog's hind legs.
        let aside = in_out(part(b, beat::SETTLE - 0.25, beat::SETTLED - 0.3), 4);
        let up = in_out(part(b, beat::SETTLE + 0.15, beat::SETTLED + 0.1), 4);
        let (alone, home) = (self.name_alone(), self.home.name);
        let spot = point(px(mix(alone[0], home[0], aside)), px(mix(alone[1], home[1], up)));
        letters::paint(window, at + spot, mix(alone[2], home[2], aside), ink, |i| {
            let since = self.t - (beat::NAME + i as f32 * beat::LETTER) * BEAT + 0.06;
            // Each drops in from above and squashes where it lands.
            let fall = (since / 0.11).clamp(0., 1.);
            (since > 0.).then(|| letters::Drop { above: (1. - fall * fall) * 150., squash: knock(since - 0.11, 3.4, 11.) * 0.3, shown: (since / 0.05).min(1.) })
        });
    }
}

// A tennis ball, `turn` radians round, flattened by `squash` onto what it's on, with a ring of the dark `gap` wide.
fn ball(brush: &mut Brush, (x, y): Spot, r: f32, squash: f32, turn: f32, gap: f32, inks: Inks) {
    // Where a seam's own circle is, how big, and how much of it is on the ball.
    const SEAM: (f32, f32, f32) = (1.42, 1.02, 0.782);
    const STEPS: usize = 12;
    let (wide, tall, y) = (1. + squash * 0.55, 1. - squash, y + r * squash);
    if gap > 0. {
        brush.ellipse((x, y), (r + gap) * wide, (r + gap) * tall, inks.night, None);
    }
    brush.ellipse((x, y), r * wide, r * tall, inks.ground, None);
    let (sin, cos) = turn.sin_cos();
    for side in [0., PI] {
        let mut path = PathBuilder::stroke(px(r * 0.15 * brush.scale));
        let seam = (0..=STEPS).map(|i| {
            let (s, c) = (PI + side + mix(-SEAM.2, SEAM.2, i as f32 / STEPS as f32)).sin_cos();
            let (a, b) = ((SEAM.0 * side.cos() + SEAM.1 * c) * r, SEAM.1 * s * r);
            (x + (a * cos - b * sin) * wide, y + (a * sin + b * cos) * tall)
        });
        brush.line(&mut path, seam, false);
        brush.draw(path, inks.dog);
    }
}

fn circle(middle: Spot, rx: f32, ry: f32) -> impl Iterator<Item = Spot> {
    const SIDES: usize = 32;
    (0..SIDES).map(move |i| {
        let (s, c) = (i as f32 / SIDES as f32 * TAU).sin_cos();
        (middle.0 + rx * c, middle.1 + ry * s)
    })
}

// The dog's outline as short straight sides.
fn flat(outline: &dog::Outline) -> Vec<Spot> {
    const TURN: f64 = 0.12;
    let mut at = outline.from;
    let mut spots = vec![at];
    for &edge in &outline.edges {
        match edge {
            Edge::Line(to) => {
                spots.push(to);
                at = to;
            }
            Edge::Arc { radius, large, sweep, to } => {
                let (dx, dy) = (to.0 - at.0, to.1 - at.1);
                let half = (dx.hypot(dy) / 2.).max(f64::EPSILON);
                let off = (radius * radius - half * half).max(0.).sqrt() * if large == sweep { -1. } else { 1. };
                let middle = ((at.0 + to.0) / 2. - dy / (2. * half) * off, (at.1 + to.1) / 2. + dx / (2. * half) * off);
                let from = (at.1 - middle.1).atan2(at.0 - middle.0);
                let round = ((to.1 - middle.1).atan2(to.0 - middle.0) - from).rem_euclid(std::f64::consts::TAU);
                let round = if sweep { round } else { round - std::f64::consts::TAU };
                let steps = (round.abs() / TURN).ceil().max(1.);
                spots.extend((1..=steps as usize).map(|i| {
                    let (s, c) = (from + round * i as f64 / steps).sin_cos();
                    (middle.0 + radius * c, middle.1 + radius * s)
                }));
                at = to;
            }
        }
    }
    spots.into_iter().map(|(x, y)| (x as f32, y as f32)).collect()
}

// What of a shape is inside a circle: cut along each side of a many-sided one in turn.
fn inside(shape: Vec<Spot>, middle: Spot, r: f32) -> Vec<Spot> {
    let sides: Vec<Spot> = circle(middle, r, r).collect();
    (0..sides.len()).fold(shape, |shape, i| {
        let (a, b) = (sides[i], sides[(i + 1) % sides.len()]);
        let within = |p: Spot| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        let mut left = Vec::with_capacity(shape.len());
        for (j, &to) in shape.iter().enumerate() {
            let from = shape[(j + shape.len() - 1) % shape.len()];
            let (was, now) = (within(from), within(to));
            if (was >= 0.) != (now >= 0.) {
                let k = was / (was - now);
                left.push((mix(from.0, to.0, k), mix(from.1, to.1, k)));
            }
            if now >= 0. {
                left.push(to);
            }
        }
        left
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(shape: &[Spot]) -> f32 {
        shape.iter().zip(shape.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f32>().abs() / 2.
    }

    #[test]
    fn a_shape_is_cut_to_the_circle() {
        let square = vec![(-10., -10.), (10., -10.), (10., 10.), (-10., 10.)];
        assert!((area(&inside(square.clone(), (0., 0.), 100.)) - 400.).abs() < 1e-3);
        assert!((area(&inside(square.clone(), (0., 0.), 5.)) / (PI * 25.) - 1.).abs() < 0.01);
        assert!((area(&inside(square, (10., 0.), 5.)) / (PI * 12.5) - 1.).abs() < 0.01);
    }

    #[test]
    fn the_flat_outline_is_the_logo() {
        let spots = flat(&dog::outline(Pose::REST));
        let right = spots.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let foot = spots.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        assert!((90. ..95.).contains(&right) && (91. ..95.).contains(&foot), "{right} {foot}");
        // No side jumps: every arc went the short way it was meant to.
        assert!(spots.windows(2).all(|p| (p[0].0 - p[1].0).hypot(p[0].1 - p[1].1) < 30.));
    }

    #[test]
    fn it_fills_the_window_before_the_hush_whatever_its_shape() {
        for size in [(940., 520.), (1200., 761.), (2560., 1080.), (1000., 1100.)] {
            let ink = gpui_kit::black();
            let home = Home { dog: [0.; 3], name: [0.; 3], panel: [0.; 4] };
            let scene = Scene::new(beat::HUSH * BEAT, size, home, Inks { ground: ink, dog: ink, night: ink, name: ink });
            let last = &PASSES[PASSES.len() - 1];
            assert!((last.thick / 2. - 2.) * last.unit > scene.high / 2., "{size:?}");
            assert!(scene.along(last).1 - runner::REACH + runner::CUT > scene.wide / last.unit, "{size:?}");
            assert!(scene.reach() > scene.wide.hypot(scene.high) / 2. + 300., "{size:?}");
        }
    }
}
