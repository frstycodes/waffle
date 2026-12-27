// The update card's picture, as design/explore-update-card.html has it: hills under a low sun, and the dog after its ball.
// It holds still until the pointer is on it or the update is installing, and only then draws frames, in this view alone.
use std::time::Instant;

use gpui_kit::{App, Bounds, Context, Hsla, PathBuilder, Pixels, Point, Window, canvas, div, fill, point, prelude::*, px, size};

use crate::{coat::Coat, illustration, mascot, palette};

// Every length is in pixels from the card's top; things are placed from its right edge, so a narrow sidebar loses hills, not the dog.
const FLOOR: f32 = 119.;
// One stretch of hills, which then repeats.
const STRETCH: f32 = 292.;
// The dog: pixels to a unit of it, where its box starts, and its feet on the ground.
const DOG: f32 = 0.7;
const DOG_LEFT: f32 = 200.;
const DOG_FEET: (f32, f32) = (120., 105.);
const SUN: (f32, f32, f32) = (60., 84., 34.);
const BALL: (f32, f32, f32) = (56., 110., 9.);
const BOUNCE: f32 = 30.;
const SEAM: f32 = 1.7;
// How fast each layer goes by, the ground being 1.
const FAR: f32 = 0.16;
const NEAR: f32 = 0.42;

// Seconds to a stride, and how much ground one covers.
const STRIDE: f32 = 0.52;
const GROUND_PER_STRIDE: f32 = 122. * DOG;
// The stretched-out moment of a stride it rests in.
const REST: f32 = 0.62;
const INSTALLING: f32 = 1.25;
// Slowing down, it keeps at least this pace until it's back in that moment.
const SLOWEST: f32 = 0.45;
// How quickly it takes up a new pace, a second.
const EAGER: f32 = 7.;
const LONGEST_FRAME: f32 = 0.05;

pub struct Scene {
    installing: bool,
    hovered: bool,
    // How far through a stride, how much ground has gone by, and how fast it's going (1 is a run).
    stride: f32,
    ground: f32,
    pace: f32,
    last: Option<Instant>,
    shades: Option<(Coat, bool, Shades)>,
}

#[derive(Clone, Copy)]
struct Shades {
    sky: Hsla,
    sun: Hsla,
    far: Hsla,
    near: Hsla,
    ground: Hsla,
    ball: Hsla,
    seam: Hsla,
}

impl Shades {
    fn worn(cx: &App) -> Self {
        let ink = |dark, light| illustration::ink(if palette::is_dark(cx) { dark } else { light }, cx);
        let ball = if palette::is_dark(cx) { ink("p", "p") } else { palette::accent_mark() };
        Self { sky: ink("v", "v"), sun: ink("d", "p"), far: ink("k", "gr"), near: ink("d", "l"), ground: ink("b", "b"), ball, seam: ink("b", "p") }
    }
}

// The line under the title, on the sky.
pub fn quiet_ink(cx: &App) -> Hsla {
    illustration::ink(if palette::is_dark(cx) { "m" } else { "k" }, cx)
}

impl Scene {
    pub fn new(installing: bool) -> Self {
        Self { installing, hovered: false, stride: REST, ground: 0., pace: 0., last: None, shades: None }
    }

    pub fn install(&mut self, cx: &mut Context<Self>) {
        self.installing = true;
        cx.notify();
    }

    fn wanted(&self) -> f32 {
        match (self.installing, self.hovered) {
            (true, _) => INSTALLING,
            (false, true) => 1.,
            (false, false) => 0.,
        }
    }

    // Moves on by `dt` seconds.
    fn step(&mut self, dt: f32) {
        let want = self.wanted();
        self.pace += (want - self.pace) * (dt * EAGER).min(1.);
        let strides = |pace: f32| dt / STRIDE * pace;
        if want == 0. && self.pace < SLOWEST {
            self.pace = SLOWEST;
            let left = (REST - self.stride).rem_euclid(1.);
            if left <= strides(SLOWEST) {
                self.ground += left * GROUND_PER_STRIDE;
                (self.stride, self.pace) = (REST, 0.);
                return;
            }
        }
        self.stride = (self.stride + strides(self.pace)).rem_euclid(1.);
        self.ground += strides(self.pace) * GROUND_PER_STRIDE;
    }
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("UpdateScene");
        let moving = !cx.reduce_motion() && (self.pace > 0. || self.wanted() > 0.);
        if moving {
            let now = Instant::now();
            let dt = self.last.map_or(0., |last| now.duration_since(last).as_secs_f32().min(LONGEST_FRAME));
            self.step(dt);
            self.last = Some(now);
            window.request_animation_frame();
        } else {
            self.last = None;
        }
        let worn = (palette::coat(), palette::is_dark(cx));
        let shades = match self.shades {
            Some((coat, dark, shades)) if (coat, dark) == worn => shades,
            _ => self.shades.insert((worn.0, worn.1, Shades::worn(cx))).2,
        };
        let (stride, ground, ink) = (self.stride, self.ground, palette::logo_ink(cx));
        div()
            .id("update-scene")
            .size_full()
            .bg(shades.sky)
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if this.hovered != *over {
                    this.hovered = *over;
                    cx.notify();
                }
            }))
            .child(canvas(|_, _, _| {}, move |bounds, _, window, _| paint(bounds, shades, ink, stride, ground, window)).size_full())
    }
}

fn paint(bounds: Bounds<Pixels>, shades: Shades, ink: Hsla, stride: f32, ground: f32, window: &mut Window) {
    let wide = f32::from(bounds.size.width);
    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
    // lint-allow(raw-px): the sun's and the ball's radii, in the drawing's own lengths
    let disc = |(x, y): (f32, f32), r: f32, color: Hsla, window: &mut Window| window.paint_quad(fill(Bounds::new(at(x - r, y - r), size(px(2. * r), px(2. * r))), color).corner_radii(px(r)));

    disc((wide - SUN.0, SUN.1), SUN.2, shades.sun, window);
    hills(bounds, ground * FAR, far_hill, shades.far, window);
    hills(bounds, ground * NEAR, near_hill, shades.near, window);
    window.paint_quad(fill(Bounds::new(at(0., FLOOR), size(bounds.size.width, bounds.size.height - px(FLOOR))), shades.ground));
    for (x, scale) in [(34., 0.62), (118., 0.42), (266., 0.55)] {
        // A tuft is 27 wide, so it's whole before it comes in and after it goes.
        let mut x = (x - ground).rem_euclid(STRETCH) - TUFT;
        while x < wide + TUFT {
            tuft(at(x, FLOOR + 2.), scale, shades.ground, window);
            x += STRETCH;
        }
    }

    let up = (std::f32::consts::PI * (stride + 0.13)).sin().abs();
    let ball = (wide - BALL.0 + 6. * (ground / 90.).sin(), BALL.1 - BOUNCE * up);
    disc(ball, BALL.2, shades.ball, window);
    seams(at(ball.0, ball.1), (ground * 2.2 - 24.).to_radians(), shades.seam, window);
    mascot::paint_stride(window, at(wide - DOG_LEFT, DOG_FEET.0 - DOG_FEET.1 * DOG), DOG, ink, stride);
}

const TUFT: f32 = 14.;

fn far_hill(turn: f32) -> f32 {
    94. - 8. * (turn + 0.1 * std::f32::consts::TAU).sin() - 5. * (2. * turn + 0.4 * std::f32::consts::TAU).sin()
}

fn near_hill(turn: f32) -> f32 {
    107. - 5. * (turn + 0.55 * std::f32::consts::TAU).sin() - 3. * (3. * turn + 0.2 * std::f32::consts::TAU).sin()
}

// A skyline `gone` pixels along, filled down to the ground.
fn hills(bounds: Bounds<Pixels>, gone: f32, line: fn(f32) -> f32, color: Hsla, window: &mut Window) {
    const STEP: f32 = 4.;
    let wide = f32::from(bounds.size.width);
    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
    let mut path = PathBuilder::fill();
    path.move_to(at(0., FLOOR + 1.));
    for i in 0..=(wide / STEP).ceil() as usize {
        let x = (i as f32 * STEP).min(wide);
        path.line_to(at(x, line((x + gone) / STRETCH * std::f32::consts::TAU)));
    }
    path.line_to(at(wide, FLOOR + 1.));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

// Grass, its foot in the middle at `origin`; the pictures' own (design/rebrand/art.js).
fn tuft(origin: Point<Pixels>, scale: f32, color: Hsla, window: &mut Window) {
    let at = |(x, y): (f32, f32)| origin + point(px(x * scale), px(y * scale));
    let mut path = PathBuilder::fill();
    path.move_to(at((-9., 0.)));
    for (a, b, to) in [
        ((-9., -7.), (-11., -11.), (-14., -14.)),
        ((-8., -13.), (-5., -10.), (-4., -6.)),
        ((-4., -13.), (-3., -19.), (1., -24.)),
        ((3., -18.), (3., -12.), (2., -6.)),
        ((4., -10.), (7., -13.), (13., -13.)),
        ((9., -9.), (8., -5.), (8., 0.)),
    ] {
        path.cubic_bezier_to(at(to), at(a), at(b));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn seams(centre: Point<Pixels>, turn: f32, color: Hsla, window: &mut Window) {
    let (sin, cos) = turn.sin_cos();
    let at = |x: f32, y: f32| centre + point(px(x * cos - y * sin), px(x * sin + y * cos));
    let mut path = PathBuilder::stroke(px(SEAM));
    for side in [-1., 1.] {
        path.move_to(at(4.5 * side, -7.5));
        path.curve_to(at(4.5 * side, 7.5), at(-1.5 * side, 0.));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1. / 120.;

    #[test]
    fn it_runs_while_asked_and_stops_where_it_started() {
        let mut scene = Scene::new(false);
        scene.hovered = true;
        (0..240).for_each(|_| scene.step(FRAME));
        assert!((scene.pace - 1.).abs() < 0.01 && scene.ground > 3. * GROUND_PER_STRIDE);
        scene.hovered = false;
        let frames = (0..600).take_while(|_| {
            scene.step(FRAME);
            scene.pace > 0.
        });
        assert!(frames.count() < 300, "it settles within a stride or two");
        assert_eq!(scene.stride, REST);
    }

    #[test]
    fn installing_outruns_a_hover() {
        assert!(Scene::new(true).wanted() > 1.);
        assert_eq!(Scene::new(false).wanted(), 0.);
    }

    // The hills repeat without a step where one stretch meets the next.
    #[test]
    fn the_hills_join_up() {
        for line in [far_hill, near_hill] {
            assert!((line(0.) - line(std::f32::consts::TAU)).abs() < 0.01);
        }
    }
}
