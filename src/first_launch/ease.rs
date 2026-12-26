// The curves the intro and the way in are drawn on (design/rebrand/intro.js, launch.js).
use std::f32::consts::TAU;

pub type Spot = (f32, f32);

// How far `t` has got from `from` to `to`, 0 to 1.
pub fn part(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}

pub fn mix(from: f32, to: f32, k: f32) -> f32 {
    from + (to - from) * k
}

pub fn mix_all<const N: usize>(from: [f32; N], to: [f32; N], k: f32) -> [f32; N] {
    std::array::from_fn(|i| mix(from[i], to[i], k))
}

pub fn out(k: f32) -> f32 {
    1. - (1. - k).powi(3)
}

pub fn smooth(k: f32) -> f32 {
    k * k * (3. - 2. * k)
}

pub fn in_out(k: f32, power: i32) -> f32 {
    let scale = 2f32.powi(power - 1);
    if k < 0.5 { scale * k.powi(power) } else { 1. - (2. - 2. * k).powi(power) / 2. }
}

// From 0 to 1, let go at 0: `swings` a second, and `settles` how soon it's still.
pub fn spring(t: f32, swings: f32, settles: f32) -> f32 {
    if t <= 0. {
        return 0.;
    }
    let w = TAU * swings;
    let d = w * (1. - settles * settles).sqrt();
    1. - (-settles * w * t).exp() * ((d * t).cos() + settles * w / d * (d * t).sin())
}

// A knock that rings out: 0, a swing, and back to 0.
pub fn knock(t: f32, swings: f32, dies: f32) -> f32 {
    if t <= 0. { 0. } else { (TAU * swings * t).sin() * (-dies * t).exp() }
}

// 0 at both ends of `from..to` and 1 halfway.
pub fn swell(t: f32, from: f32, to: f32) -> f32 {
    (part(t, from, to) * TAU / 2.).sin()
}

// A throw, `k` of the way: straight across, up to `top` and over, faster down than up when it lands lower.
pub fn throw(from: Spot, to: Spot, top: f32, k: f32) -> Spot {
    let (up, down) = ((from.1 - top).max(0.).sqrt(), (to.1 - top).max(0.).sqrt());
    let peak = up / (up + down).max(f32::EPSILON);
    let y = if k < peak { top + (from.1 - top) * (1. - k / peak).powi(2) } else { top + (to.1 - top) * ((k - peak) / (1. - peak).max(f32::EPSILON)).powi(2) };
    (mix(from.0, to.0, k), y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_throw_leaves_and_lands_where_it_should() {
        let (from, to) = ((40., 300.), (700., 180.));
        assert_eq!(throw(from, to, 90., 0.), from);
        let end = throw(from, to, 90., 1.);
        assert!((end.0 - to.0).abs() < 1e-3 && (end.1 - to.1).abs() < 1e-3);
        let highest = (0..=100).map(|i| throw(from, to, 90., i as f32 / 100.).1).fold(f32::MAX, f32::min);
        assert!((highest - 90.).abs() < 1., "{highest}");
    }

    #[test]
    fn the_curves_start_and_end_in_place() {
        for power in [3, 4] {
            assert_eq!((in_out(0., power), in_out(1., power)), (0., 1.));
            assert!((in_out(0.5, power) - 0.5).abs() < 1e-6);
        }
        assert_eq!((out(0.), out(1.), smooth(0.), smooth(1.)), (0., 1., 0., 1.));
        assert!((spring(3., 2.7, 0.84) - 1.).abs() < 1e-4 && knock(3., 3., 7.).abs() < 1e-4);
    }
}
