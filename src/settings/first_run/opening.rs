// The app opening under the last screen: one soft wave runs out from the place you picked and, as it reaches the
// window's edge, the edge glows for a moment in your colour. Its own view, so a frame of it redraws nothing else.
use std::time::Instant;

use gpui_kit::{Context, EdgeField, EdgeLight, EdgeStop, IntoElement, Pixels, Point, PostEffect, Render, Reveal, Ripple, Window, div};

use crate::{motion, palette};

pub(super) const LENGTH: f32 = 1.5;
// When the glow is brightest; from there it only fades.
const PEAK: f32 = 0.5;
const LEVEL: f32 = 0.6;
// The wave: points a second, points, radians a second, per second, and how much its crest brightens.
const SPEED: f32 = 1700.;
const AMPLITUDE: f32 = 6.;
const FREQUENCY: f32 = 15.;
const DECAY: f32 = 5.;
const LIGHT: f32 = 0.06;
// How soft the front is that the glow arrives on.
const FRONT: f32 = 160.;
// The glow's bands, in points, each with its blur: a rim on the edge and two wider ones reaching in.
const RIM: (f32, f32) = (4., 3.);
const BLOOM: (f32, f32) = (18., 10.);
const WASH: (f32, f32) = (34., 18.);
const BLOOM_OPACITY: f32 = 0.6;
const WASH_OPACITY: f32 = 0.3;
// Turns a second.
const SPIN: f32 = 0.12;
// The window's corner, which gpui can't read: macOS 26's, as the winter welcome has it.
const CORNER: f32 = 16.;

pub(super) struct Opening {
    from: Point<Pixels>,
    start: Option<Instant>,
}

impl Opening {
    pub fn new(from: Point<Pixels>) -> Self {
        Self { from, start: None }
    }
}

impl Render for Opening {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Opening");
        let t = self.start.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        let effect = (t < LENGTH).then(|| effect(t, self.from, window.scale_factor()));
        if effect.is_some() {
            window.request_animation_frame();
        }
        window.set_post_effect(effect);
        div()
    }
}

// How much of the glow shows.
fn level(t: f32) -> f32 {
    let (up, down) = ((t / PEAK).clamp(0., 1.), ((t - PEAK) / (LENGTH - PEAK)).clamp(0., 1.));
    LEVEL * motion::ease_out().sample(up) * (1. - down).powi(2)
}

fn effect(t: f32, from: Point<Pixels>, scale: f32) -> PostEffect {
    let origin = from.scale(scale);
    let speed = SPEED * scale;
    let ripple = Ripple { origin, time: t, amplitude: AMPLITUDE * scale, frequency: FREQUENCY, decay: DECAY, speed, light: LIGHT };
    let edge_light = EdgeLight {
        corner_radius: CORNER * scale,
        level: level(t),
        rim: EdgeField { stops: stops(), turn: t * SPIN },
        pools: EdgeField { stops: stops(), turn: 0.5 - t * SPIN },
        glow: RIM.0 * scale,
        glow_blur: RIM.1 * scale,
        bloom: BLOOM.0 * scale,
        bloom_blur: BLOOM.1 * scale,
        bloom_opacity: BLOOM_OPACITY,
        wash: WASH.0 * scale,
        wash_blur: WASH.1 * scale,
        wash_opacity: WASH_OPACITY,
        reveal: Some(Reveal { origin, radius: speed * t, softness: FRONT * scale }),
        ..EdgeLight::default()
    };
    PostEffect { ripple: Some(ripple), edge_light: Some(edge_light) }
}

// The coat's colour round the edge, brighter in two places and never quite out.
fn stops() -> Vec<EdgeStop> {
    let (fill, mark) = (palette::accent(), palette::accent_mark());
    let stop = |color, strength, at| EdgeStop { color, strength, at };
    vec![stop(fill, 1., 0.), stop(mark, 0.35, 0.22), stop(fill, 0.8, 0.46), stop(mark, 0.3, 0.7), stop(fill, 1., 1.)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_and_ends_dark() {
        assert_eq!(level(0.), 0.);
        assert_eq!(level(LENGTH), 0.);
        assert!((level(PEAK) - LEVEL).abs() < 1e-3);
    }

    #[test]
    fn the_wave_has_died_by_the_end() {
        // Across a big window's diagonal, half a device pixel at most.
        let left = AMPLITUDE * (-DECAY * (LENGTH - 1200. / SPEED)).exp();
        assert!(left < 0.25, "{left}");
    }
}
