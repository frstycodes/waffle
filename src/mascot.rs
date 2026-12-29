// Waffle the dog, moving. At rest it is always the logo (`dog`); while something loads it runs (`run`), and when the wait
// is over it jumps back into the logo.
use std::{f32::consts::TAU, time::{Duration, Instant}};

use gpui_kit::{AnimationExt, AnyElement, App, ElementId, Hsla, Pixels, Window, canvas, point, prelude::*, px};

use crate::{palette, ui};

pub mod dog;
pub mod marks;
pub(crate) mod run;

use dog::Pose;
pub use run::paint_stride;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    // Blinks, and wags now and then.
    Idle,
    // Nods along, one ear swinging: waiting on something outside the app.
    Waiting,
    // Hops, ear and tail flying.
    Happy,
    // Eyes shut: someone is typing a password.
    Shy,
}

impl Mood {
    pub fn period(self) -> Duration {
        Duration::from_secs_f32(match self {
            Mood::Idle | Mood::Shy => 5.,
            Mood::Waiting => 2.4,
            Mood::Happy => 1.2,
        })
    }
}

// The logo's own box, in its units.
pub const LOGO: f32 = 100.;
const SIZE: f32 = 88.;
// How far a happy dog hops, in the logo's units.
const HOP: f32 = 9.;
const HOP_SHARE: f32 = 0.55;

// The dog drawn at `scale` (1 is 88px wide), for tighter places such as an empty list.
pub fn mascot_at(id: impl Into<ElementId>, mood: Mood, scale: f32, cx: &App) -> AnyElement {
    let (size, ink) = (SIZE * scale, palette::logo_ink(cx));
    if cx.reduce_motion() {
        return posed(size, ink, Pose::REST, 0.).into_any_element();
    }
    ui::Looping::new(id, square(size), mood.period(), (size, ink, mood), |&(size, ink, mood), t| {
        let (pose, lift) = pose(mood, t);
        posed(size, ink, pose, lift).into_any_element()
    })
    .into_any_element()
}

// The dog in the middle of its parent, about half as tall, in a colour that suits what it stands on (the sign-in's panel).
pub fn portrait(id: impl Into<ElementId>, mood: Mood, ink: Hsla, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return centred(ink, Pose::REST, 0.);
    }
    let fill = gpui_kit::StyleRefinement::default().size_full();
    ui::Looping::new(id, fill, mood.period(), (ink, mood), |&(ink, mood), t| {
        let (pose, lift) = pose(mood, t);
        centred(ink, pose, lift)
    })
    .into_any_element()
}

fn centred(ink: Hsla, pose: Pose, lift: f32) -> AnyElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let unit = f32::from(bounds.size.width.min(bounds.size.height)) * PORTRAIT / LOGO;
        dog::paint(window, bounds.center() - point(px(unit * LOGO / 2.), px(unit * (LOGO / 2. + lift))), unit, ink, pose);
    })
    .size_full()
    .into_any_element()
}

// How much of its parent's shorter side a portrait takes.
pub const PORTRAIT: f32 = 0.52;

// The logo, `size` wide, whose ear flaps up and settles once each time `on` turns true.
pub fn greeting(id: &'static str, size: f32, ink: Hsla, on: bool, cx: &App) -> AnyElement {
    if !on || cx.reduce_motion() {
        return posed(size, ink, Pose::REST, 0.).into_any_element();
    }
    gpui_kit::div()
        .size(px(size))
        .flex_none()
        .with_animation(id, gpui_kit::Animation::new(FLAP), move |el, t| {
            // One flap up, a smaller one down, then still: it starts and ends at rest.
            let a = (t * TAU).sin() * (1. - t);
            el.child(posed(size, ink, Pose { ear: 20. * a, nod: -4. * a, ..Pose::REST }, 0.))
        })
        .into_any_element()
}

const FLAP: Duration = Duration::from_millis(620);

// The dog pulled long, with room along its back: where its box starts in its parent, pixels to a unit, and its pose.
#[derive(Clone, Copy, PartialEq)]
pub struct Stretched {
    pub at: (f32, f32),
    pub unit: f32,
    pub pose: Pose,
}

impl Stretched {
    // Blinking and wagging as `mood` has it. Fills its parent.
    pub fn lively(self, id: impl Into<ElementId>, mood: Mood, ink: Hsla, cx: &App) -> AnyElement {
        if cx.reduce_motion() {
            return self.still(ink);
        }
        ui::Looping::new(id, gpui_kit::StyleRefinement::default().size_full(), mood.period(), (self, ink, mood), |&(dog, ink, mood), t| {
            let (moving, _) = pose(mood, t);
            let pose = Pose { x: dog.pose.x, y: dog.pose.y, bend: dog.pose.bend, paw: 0., hind: 0., ..moving };
            Stretched { pose, ..dog }.still(ink)
        })
        .into_any_element()
    }

    pub fn still(self, ink: Hsla) -> AnyElement {
        canvas(|_, _, _| {}, move |bounds, _, window, _| dog::paint(window, bounds.origin + point(px(self.at.0), px(self.at.1)), self.unit, ink, self.pose)).size_full().into_any_element()
    }
}

// A dog standing still in a pose, `lift` units off its place.
fn posed(size: f32, ink: Hsla, pose: Pose, lift: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let unit = f32::from(bounds.size.width) / 100.;
        dog::paint(window, bounds.origin - point(Pixels::ZERO, px(lift * unit)), unit, ink, pose);
    })
    .size(px(size))
    .flex_none()
}

// Every mood starts and ends a beat at rest, so a loop never jumps.
pub fn pose(mood: Mood, t: f32) -> (Pose, f32) {
    // 0 outside `from..to`, swelling to 1 in between.
    let swell = |from: f32, to: f32| if (from..to).contains(&t) { ((t - from) / (to - from) * TAU / 2.).sin().powi(2) } else { 0. };
    match mood {
        Mood::Idle => {
            let wag = swell(0.3, 0.66);
            (Pose { tail: 12. * wag * (t * TAU * 10.).sin(), ear: 4. * wag, blink: swell(0.1, 0.14).max(swell(0.82, 0.86)), ..Pose::REST }, 0.)
        }
        Mood::Shy => (Pose { blink: 1., ear: 3. * swell(0.4, 0.6), ..Pose::REST }, 0.),
        Mood::Waiting => {
            let s = (t * TAU).sin();
            (Pose { nod: 5. * s, ear: 9. * s, tail: 8. * (t * TAU * 2.).sin(), blink: swell(0.7, 0.78), ..Pose::REST }, 0.)
        }
        Mood::Happy => {
            // The hop takes the first part of the beat, then it stands. The ear lags: down on the way up, up on the way down.
            let u = (t / HOP_SHARE).min(1.);
            let fly = (u * TAU).sin();
            (Pose { ear: -7. * fly, tail: 12. * fly, paw: 6. * fly, hind: 5. * fly, ..Pose::REST }, HOP * 4. * u * (1. - u))
        }
    }
}

// How much wider than tall the running dog's box is: legs, ear and tail reach past the logo's square.
const RUN_WIDTH: f32 = 1.5;
// The runner's box is a little taller than the logo, which leaves its feet room.
const RUN_UNITS: f32 = 108.;

// The dog running on the spot, `size` tall. `ink` suits the surface: `palette::logo_ink` on the theme's own,
// `palette::logo` on the always-dark stage.
pub fn loader(id: impl Into<ElementId>, size: f32, ink: Hsla, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return posed(size, ink, Pose::REST, 0.).into_any_element();
    }
    let place = gpui_kit::StyleRefinement::default().w(px(size * RUN_WIDTH)).h(px(size)).flex_none();
    ui::Looping::new(id, place, run::STRIDE, ink, |&ink, t| {
        canvas(|_, _, _| {}, move |bounds, _, window, _| {
            let unit = f32::from(bounds.size.height) / RUN_UNITS;
            run::paint_stride(window, bounds.origin + point((bounds.size.width - px(LOGO * unit)) / 2., Pixels::ZERO), unit, ink, t);
        })
        .size_full()
        .into_any_element()
    })
    .into_any_element()
}

fn square(size: f32) -> gpui_kit::StyleRefinement {
    gpui_kit::StyleRefinement::default().size(px(size)).flex_none()
}

// How far above its place the jump carries it, before it floats down.
const JUMP_UP: f32 = 24.;
// How long it takes to run in from where it started.
const RUN_IN: f32 = 0.7;
// Asked to stop, it hurries to the next time its hind feet land instead of making anyone wait for it.
const HURRY: f32 = 1.25;
// From `land` until it stands still, at the longest.
pub const LANDING: Duration = Duration::from_millis(860);

// A wait with an end: the dog runs until `land`, jumps, and comes to rest as the logo. The view that draws it keeps it,
// and redraws every frame until it stands still, so give it a view of its own.
pub struct Runner {
    started: Instant,
    last: Instant,
    // How far through a stride it is, and how far to the left it runs in from.
    stride: f32,
    away: f32,
    landing: bool,
    act: Act,
}

enum Act {
    Running,
    Jumping(Instant),
    Settling(Settling),
    Still,
}

impl Runner {
    // `away`: how far to the left it starts, in the logo's units.
    pub fn new(away: f32) -> Self {
        let now = Instant::now();
        Self { started: now, last: now, stride: 0.5, away, landing: false, act: Act::Running }
    }

    pub fn land(&mut self) {
        self.landing = true;
    }

    // The dog, its logo's square `size` wide in the middle of the parent, which it fills.
    pub fn draw(&mut self, size: f32, ink: Hsla, window: &mut Window, cx: &App) -> AnyElement {
        if cx.reduce_motion() {
            self.act = Act::Still;
        }
        self.step(Instant::now());
        if !matches!(self.act, Act::Still) {
            window.request_animation_frame();
        }
        let unit = size / 100.;
        let now = Instant::now();
        let from = self.away * (1. - (now - self.started).as_secs_f32() / RUN_IN).max(0.).powi(2);
        enum Shown {
            Stride(f32),
            Jump(f32),
            Dog(Pose, f32),
        }
        let shown = match &self.act {
            Act::Running => Shown::Stride(self.stride),
            Act::Jumping(since) => Shown::Jump((now - *since).as_secs_f32() / run::JUMP.as_secs_f32()),
            Act::Settling(s) => Shown::Dog(s.pose(), s.up()),
            Act::Still => Shown::Dog(Pose::REST, 0.),
        };
        canvas(|_, _, _| {}, move |bounds, _, window, _| {
            let origin = bounds.center() - point(px(LOGO / 2. * unit), px(LOGO / 2. * unit));
            match shown {
                Shown::Stride(t) => run::paint_stride(window, origin - point(px(from * unit), Pixels::ZERO), unit, ink, t),
                Shown::Jump(t) => run::paint_jump(window, origin, unit, ink, t),
                Shown::Dog(pose, lift) => dog::paint(window, origin - point(Pixels::ZERO, px(lift * unit)), unit, ink, pose),
            }
        })
        .size_full()
        .into_any_element()
    }

    fn step(&mut self, now: Instant) {
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        match &mut self.act {
            Act::Running => {
                let was = self.stride;
                self.stride += dt / run::STRIDE.as_secs_f32() * if self.landing { HURRY } else { 1. };
                if self.landing && was < run::TAKEOFF && self.stride >= run::TAKEOFF {
                    self.act = Act::Jumping(now);
                }
                self.stride = self.stride.rem_euclid(1.);
            }
            Act::Jumping(since) if now - *since >= run::JUMP => self.act = Act::Settling(Settling::new()),
            Act::Settling(settling) => {
                settling.step(dt);
                if settling.done() {
                    self.act = Act::Still;
                }
            }
            Act::Jumping(_) | Act::Still => {}
        }
    }
}

// At the top of the jump it's the logo itself, floating down into place with its ear and tail behind it.
struct Settling {
    // Each a spring to 0, as [position, speed].
    drop: [f32; 2],
    ear: [f32; 2],
    tail: [f32; 2],
    paw: [f32; 2],
}

impl Settling {
    fn new() -> Self {
        Self { drop: [JUMP_UP, 0.], ear: [0., 0.], tail: [0., -160.], paw: [0., 80.] }
    }

    fn step(&mut self, dt: f32) {
        const STEPS: usize = 4;
        let dt = dt / STEPS as f32;
        // Pulled to `goal` by a spring of this stiffness and damping.
        let pull = |[at, speed]: &mut [f32; 2], goal: f32, stiff: f32, damp: f32| {
            *speed += ((goal - *at) * stiff - *speed * damp) * dt;
            *at += *speed * dt;
        };
        for _ in 0..STEPS {
            pull(&mut self.drop, 0., 112., 16.5);
            // Falling air lifts the ear.
            let lift = (-self.drop[1] * 0.11).clamp(-20., 24.);
            pull(&mut self.ear, lift, 210., 11.);
            pull(&mut self.tail, 0., 320., 13.);
            pull(&mut self.paw, 0., 220., 15.);
        }
    }

    fn pose(&self) -> Pose {
        Pose { ear: self.ear[0].clamp(-8., 28.), tail: self.tail[0].clamp(-16., 16.), paw: self.paw[0], ..Pose::REST }
    }

    fn up(&self) -> f32 {
        self.drop[0]
    }

    fn done(&self) -> bool {
        [self.drop, self.ear, self.tail, self.paw].iter().all(|[at, speed]| at.abs() + speed.abs() < 0.05)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mood_rests_where_its_loop_joins() {
        for mood in [Mood::Idle, Mood::Waiting, Mood::Happy] {
            for (pose, lift) in [pose(mood, 0.), pose(mood, 0.9999)] {
                assert!([pose.ear, pose.tail, pose.nod, pose.paw, pose.hind, pose.blink, lift].iter().all(|v| v.abs() < 0.1), "{pose:?}");
            }
        }
    }

    // Plays a landing at 60 frames a second, from wherever in the stride it was asked.
    #[test]
    fn it_lands_as_the_logo_in_time() {
        for asked in 0..45 {
            let mut runner = Runner::new(0.);
            let start = runner.started;
            let mut jumped = false;
            for frame in 0..400 {
                let now = start + Duration::from_millis(frame * 1000 / 60);
                if frame == asked {
                    runner.land();
                }
                runner.step(now);
                jumped |= matches!(runner.act, Act::Jumping(_));
                if let Act::Settling(_) = runner.act {
                    let took = Duration::from_millis((frame - asked) * 1000 / 60);
                    assert!(took <= LANDING + Duration::from_millis(40), "asked at frame {asked}, it took {took:?}");
                }
                if let Act::Settling(_) = runner.act {
                    break;
                }
            }
            assert!(jumped && matches!(runner.act, Act::Settling(_)));
        }
    }

    #[test]
    fn it_settles_where_it_rests() {
        let mut settling = Settling::new();
        let mut frames = 0;
        while !settling.done() && frames < 600 {
            settling.step(1. / 60.);
            frames += 1;
        }
        assert!(frames < 150, "{frames} frames to stand still");
    }
}
