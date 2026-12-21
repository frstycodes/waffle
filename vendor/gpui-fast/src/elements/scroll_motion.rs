//! Scroll motion timed to the display rather than to input events, on every platform.
//!
//! macOS delivers momentum ("coasting") scroll events out of phase with the display: every so often a
//! tick is skipped and the next event carries twice the distance, so applying events as they arrive
//! moves the content 0 px one frame and double the next. WebKit's `MomentumEventDispatcher` swallows
//! the system's momentum and generates its own from the finger's last speed, sampled at each display
//! refresh; this does the same. Windows' Direct Manipulation inertia is treated as the system's
//! momentum too, so both platforms coast alike. Notched mouse wheels, which jump a few lines per
//! click, ease to their target instead, as Chromium's do.
//!
//! A scroll container feeds each wheel event to [`ScrollMotion::input`], applies what it returns at
//! once (the finger's own movement), and once per frame applies what [`ScrollMotion::step`] returns.

use crate::{Pixels, Point, TouchPhase, point, px};
use std::{collections::VecDeque, time::Instant};

/// Motion ends once less than this is left to travel.
const REST_DISTANCE: f32 = 0.5;
/// Waffle patch: Chromium's fudge factor for a retargeted glide's longest stretch at its present speed.
const VELOCITY_BOUND: f32 = 2.5;
/// Waffle patch: a glide aims again only when its target moved by more than this (a row measured or grown).
const RETARGET_DISTANCE: f32 = 2.;
const SAMPLE_LIMIT: usize = 9;
/// How far one wheel line scrolls, from the scroll feel.
pub(crate) fn wheel_line() -> crate::Pixels {
    crate::Pixels(crate::scroll_feel().wheel_line)
}

#[derive(Clone, Copy, Debug)]
struct Momentum {
    velocity: Point<f32>,
    start: Instant,
    travelled: Point<f32>,
}

/// Waffle patch: a programmatic glide's easing, as a CSS cubic-bezier's two control points (x1, y1, x2, y2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlideCurve(pub [f32; 4]);

impl GlideCurve {
    /// The share of the way travelled at progress `p` (0–1), with the first control point's y scaled by `slope`
    /// so a retargeted glide leaves at the speed the last one had (Chromium's `EaseInOutWithInitialSlope`).
    fn sample(self, p: f32, slope: f32) -> f32 {
        let [x1, y1, x2, y2] = self.0;
        let y1 = if slope.is_finite() { x1 * slope } else { y1 };
        bezier(y1, y2, solve_t(x1, x2, p.clamp(0., 1.)))
    }
}

// One coordinate of a cubic bezier from (0, 0) to (1, 1) at parameter `t`.
fn bezier(a: f32, b: f32, t: f32) -> f32 {
    let u = 1. - t;
    3. * u * u * t * a + 3. * u * t * t * b + t * t * t
}

// The parameter `t` whose x is `x`, by Newton's method with bisection as the fallback.
fn solve_t(x1: f32, x2: f32, x: f32) -> f32 {
    let mut t = x;
    for _ in 0..8 {
        let err = bezier(x1, x2, t) - x;
        if err.abs() < 1e-5 {
            return t;
        }
        let u = 1. - t;
        let slope = 3. * u * u * x1 + 6. * u * t * (x2 - x1) + 3. * t * t * (1. - x2);
        if slope.abs() < 1e-6 {
            break;
        }
        t = (t - err / slope).clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..30 {
        t = (lo + hi) / 2.;
        if bezier(x1, x2, t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    t
}

/// Waffle patch: a programmatic glide, as Chromium's smooth scroll runs one: `delta` from `from` over `duration`
/// along `curve`, leaving at `slope` times the curve's own start when it took over from a glide still moving.
#[derive(Clone, Debug)]
struct Glide {
    start: Instant,
    duration: f32,
    from: f32,
    delta: f32,
    travelled: f32,
    curve: GlideCurve,
    slope: f32,
}

impl Glide {
    fn progress(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.start).as_secs_f32() / self.duration.max(f32::EPSILON)).min(1.)
    }

    fn at(&self, now: Instant) -> f32 {
        self.from + self.delta * self.curve.sample(self.progress(now), self.slope)
    }

    // Speed in px/s at `now`.
    fn velocity(&self, now: Instant) -> f32 {
        let p = self.progress(now);
        if p >= 1. {
            return 0.;
        }
        let step = 1e-3;
        let ahead = self.curve.sample((p + step).min(1.), self.slope);
        self.delta * (ahead - self.curve.sample(p, self.slope)) / (step * self.duration.max(f32::EPSILON))
    }
}

impl Momentum {
    /// Distance travelled `t` seconds in: `v·τ·(1 − e^(−t/τ))`.
    fn travelled_at(&self, now: Instant) -> Point<f32> {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let covered = crate::scroll_feel().momentum_time_constant * (1. - (-t / crate::scroll_feel().momentum_time_constant).exp());
        point(self.velocity.x * covered, self.velocity.y * covered)
    }

    fn remaining(&self) -> f32 {
        let total = point(self.velocity.x * crate::scroll_feel().momentum_time_constant, self.velocity.y * crate::scroll_feel().momentum_time_constant);
        (total.x - self.travelled.x).abs().max((total.y - self.travelled.y).abs())
    }
}

/// One scroll container's momentum and wheel easing.
#[derive(Debug, Default)]
pub struct ScrollMotion {
    touching: bool,
    samples: VecDeque<(Instant, Point<f32>)>,
    momentum: Option<Momentum>,
    /// When the system's momentum events, ignored in favour of [`Momentum`], were last seen.
    system_momentum: Option<Instant>,
    wheel_remaining: Point<f32>,
    last_step: Option<Instant>,
    /// Waffle patch: a programmatic glide (a jump to a message, to the end), stepped with the display's frames
    /// like a wheel notch, and whether input cut one short since the app last started one.
    glide: Option<Glide>,
    glide_interrupted: bool,
}

/// What a wheel event is, as far as motion goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollInput {
    /// A trackpad's pixel deltas (or any device reporting them).
    Precise,
    /// A notched wheel's lines, already turned into pixels.
    Notched,
}

impl ScrollMotion {
    /// Feeds one wheel event's `delta` (pixels), returning the part to apply now. Finger movement
    /// applies at once; momentum and notches come out of [`Self::step`] instead.
    pub fn input(&mut self, delta: Point<Pixels>, input: ScrollInput, phase: TouchPhase, eased: bool, now: Instant) -> Point<Pixels> {
        let delta = point(delta.x.0, delta.y.0);
        // Waffle patch: any wheel or finger input takes over from a glide.
        if self.glide.take().is_some() {
            self.glide_interrupted = true;
        }
        if input == ScrollInput::Notched {
            self.momentum = None;
            if !eased {
                return point(px(delta.x), px(delta.y));
            }
            // Waffle patch: a notch arriving at rest eases from now. `last_step` was the last frame of the previous
            // motion, so the first step took the whole notch at once.
            if !self.is_moving() {
                self.last_step = Some(now);
            }
            self.wheel_remaining = point(self.wheel_remaining.x + delta.x, self.wheel_remaining.y + delta.y);
            return Point::default();
        }
        match phase {
            TouchPhase::Started => {
                self.touching = true;
                self.momentum = None;
                self.system_momentum = None;
                self.wheel_remaining = Point::default();
                self.samples.clear();
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.touching = false;
                self.system_momentum = Some(now);
                let velocity = self.release_velocity(now);
                self.samples.clear();
                if velocity.x.abs().max(velocity.y.abs()) >= crate::scroll_feel().min_fling_speed && phase == TouchPhase::Ended {
                    self.momentum = Some(Momentum { velocity, start: now, travelled: Point::default() });
                    self.last_step = None;
                }
                return point(px(delta.x), px(delta.y));
            }
            TouchPhase::Moved if !self.touching => {
                // The system's momentum, swallowed while it keeps coming after a lift.
                if self.system_momentum.is_some_and(|seen| now.saturating_duration_since(seen).as_secs_f32() < crate::scroll_feel().system_momentum_gap) {
                    self.system_momentum = Some(now);
                    return Point::default();
                }
                self.system_momentum = None;
                return point(px(delta.x), px(delta.y));
            }
            TouchPhase::Moved => {}
        }
        if self.touching {
            self.samples.push_back((now, delta));
            while self.samples.len() > SAMPLE_LIMIT {
                self.samples.pop_front();
            }
        }
        point(px(delta.x), px(delta.y))
    }

    /// The finger's speed (px/s) over its last moves, zero if it rested before lifting.
    fn release_velocity(&self, now: Instant) -> Point<f32> {
        let recent: Vec<_> = self.samples.iter().filter(|(at, _)| now.saturating_duration_since(*at).as_secs_f32() <= crate::scroll_feel().velocity_window).collect();
        let (Some(first), Some(last)) = (recent.first(), recent.last()) else { return Point::default() };
        if now.saturating_duration_since(last.0).as_secs_f32() > crate::scroll_feel().rest_before_lift || recent.len() < 2 {
            return Point::default();
        }
        // The distance after the first sample over the time it took: the first only marks the start.
        let span = last.0.saturating_duration_since(first.0).as_secs_f32().max(1. / 240.);
        let moved = recent[1..].iter().fold(Point::default(), |sum: Point<f32>, (_, d)| point(sum.x + d.x, sum.y + d.y));
        point(moved.x / span, moved.y / span)
    }

    /// Advances to the frame being drawn at `now`, returning the distance to move this frame and
    /// whether another frame is needed.
    pub fn step(&mut self, now: Instant) -> (Point<Pixels>, bool) {
        let dt = self.last_step.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        self.last_step = Some(now);
        let mut delta = Point::<f32>::default();
        if let Some(momentum) = &mut self.momentum {
            let travelled = momentum.travelled_at(now);
            delta = point(travelled.x - momentum.travelled.x, travelled.y - momentum.travelled.y);
            momentum.travelled = travelled;
            if momentum.remaining() < REST_DISTANCE {
                self.momentum = None;
            }
        }
        if self.wheel_remaining != Point::default() {
            let taken = 1. - (-dt / crate::scroll_feel().wheel_time_constant).exp();
            let mut part = point(self.wheel_remaining.x * taken, self.wheel_remaining.y * taken);
            let left = point(self.wheel_remaining.x - part.x, self.wheel_remaining.y - part.y);
            if left.x.abs().max(left.y.abs()) < REST_DISTANCE {
                part = self.wheel_remaining;
            }
            self.wheel_remaining = point(self.wheel_remaining.x - part.x, self.wheel_remaining.y - part.y);
            delta = point(delta.x + part.x, delta.y + part.y);
        }
        if let Some(glide) = &mut self.glide {
            let at = glide.at(now);
            delta.y += at - glide.travelled;
            glide.travelled = at;
            if glide.progress(now) >= 1. {
                self.glide = None;
            }
        }
        (point(px(delta.x), px(delta.y)), self.is_moving())
    }

    /// Waffle patch: glide `distance` as a wheel delta (positive moves the content toward the start) over
    /// `duration` seconds along `curve`. Called again mid-glide with a different `distance` (what's left from
    /// here), it starts a new stretch from where the content is, leaving at the speed it had, as Chromium's
    /// `ScrollOffsetAnimationCurve::UpdateTarget` does; the same `distance` again changes nothing.
    pub fn glide(&mut self, distance: f32, duration: f32, curve: GlideCurve, now: Instant) {
        self.momentum = None;
        self.wheel_remaining = Point::default();
        self.glide_interrupted = false;
        let (travelled, velocity) = match &self.glide {
            Some(glide) => {
                // Against what has been applied, not where the curve is by now: the app measures what's on screen,
                // which trails the curve by up to a frame, and a retarget for that alone would keep restarting it.
                let left = glide.from + glide.delta - glide.travelled;
                if (left - distance).abs() < RETARGET_DISTANCE {
                    return;
                }
                (glide.travelled, glide.velocity(now))
            }
            None => {
                self.last_step = Some(now);
                (0., 0.)
            }
        };
        // Chromium's `VelocityBasedDurationBound`: moving fast with little left, the new stretch is no longer than
        // 2.5 times what that speed needs, so keeping the speed never overshoots and comes back (a bounce).
        let bound = distance / velocity * VELOCITY_BOUND;
        let duration = if velocity != 0. && bound > 0. { duration.min(bound) } else { duration };
        let slope = if distance.abs() < REST_DISTANCE { 0. } else { velocity * duration / distance };
        let slope = if velocity == 0. { f32::NAN } else { slope.clamp(-1000., 1000.) };
        self.glide = Some(Glide { start: now, duration, from: travelled, delta: distance, travelled, curve, slope });
    }

    /// Waffle patch: whether wheel or finger input cut a glide short since the last `glide`.
    pub fn glide_interrupted(&self) -> bool {
        self.glide_interrupted
    }

    /// Waffle patch: stop a glide where it is.
    pub fn stop_glide(&mut self) {
        self.glide = None;
    }

    /// Whether momentum or a notch's ease is still under way.
    pub fn is_moving(&self) -> bool {
        self.momentum.is_some() || self.wheel_remaining != Point::default() || self.glide.is_some()
    }

    /// Whether momentum (as opposed to a finger or a notch) is moving the content.
    pub fn is_coasting(&self) -> bool {
        self.momentum.is_some()
    }

    /// Stops any motion: the content hit an edge, or something moved it on purpose.
    pub fn stop(&mut self) {
        self.momentum = None;
        self.wheel_remaining = Point::default();
        self.glide = None;
    }
}
