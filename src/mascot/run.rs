// The run and the jump out of it, played from the frames tools/gallop.mjs works out ahead of time (its header has the
// file's layout). A frame is one or more outlines, each a chain of curves through the middles between its points.
use std::{sync::LazyLock, time::Duration};

use gpui_kit::{Hsla, PathBuilder, Pixels, Point, Window, point, px};

use super::dog;

// One stride, a real dachshund's.
pub const STRIDE: Duration = Duration::from_millis(450);
pub const JUMP: Duration = Duration::from_millis(490);
// Where in a stride the hind feet land, which is when it can jump.
pub const TAKEOFF: f32 = 0.34;
// How far left of the resting dog it runs, in the logo's units.
pub const SIDE: f32 = -2.;
const EYE: f32 = 2.5;
// The file's numbers are this many to a unit.
const SCALE: f32 = 200.;

type Spot = (f32, f32);

struct Frame {
    // How far up the jump has carried it.
    lift: f32,
    eye: Spot,
    outlines: Vec<Vec<Spot>>,
}

struct Reel {
    stride: Vec<Frame>,
    jump: Vec<Frame>,
}

static REEL: LazyLock<Reel> = LazyLock::new(|| read(include_bytes!("../../assets/brand/gallop.bin")));

fn read(bytes: &[u8]) -> Reel {
    let mut at = 0;
    let mut byte = || {
        at += 1;
        bytes[at - 1]
    };
    let (strides, jumps) = (byte(), byte());
    let number = |byte: &mut dyn FnMut() -> u8| i16::from_le_bytes([byte(), byte()]);
    let mut frame = || {
        let mut unit = || f32::from(number(&mut byte)) / SCALE;
        let (lift, eye) = (unit(), (unit(), unit()));
        let outlines = (0..byte())
            .map(|_| {
                let points = number(&mut byte);
                (0..points).map(|_| (f32::from(number(&mut byte)) / SCALE, f32::from(number(&mut byte)) / SCALE)).collect()
            })
            .collect();
        Frame { lift, eye, outlines }
    };
    Reel { stride: (0..strides).map(|_| frame()).collect(), jump: (0..jumps).map(|_| frame()).collect() }
}

// `t` is how far through a stride it is.
pub fn paint_stride(window: &mut Window, origin: Point<Pixels>, unit: f32, ink: Hsla, t: f32) {
    let frames = &REEL.stride;
    paint(window, origin + point(px(SIDE * unit), Pixels::ZERO), unit, ink, &frames[((t.rem_euclid(1.) * frames.len() as f32) as usize).min(frames.len() - 1)]);
}

// `t` is how far through the jump it is.
pub fn paint_jump(window: &mut Window, origin: Point<Pixels>, unit: f32, ink: Hsla, t: f32) {
    let frames = &REEL.jump;
    paint(window, origin, unit, ink, &frames[((t.clamp(0., 1.) * (frames.len() - 1) as f32).round()) as usize]);
}

fn paint(window: &mut Window, origin: Point<Pixels>, unit: f32, ink: Hsla, frame: &Frame) {
    let place = |(x, y): Spot| origin + point(px(x * unit), px((y + frame.lift) * unit));
    let between = |a: Spot, b: Spot| place(((a.0 + b.0) / 2., (a.1 + b.1) / 2.));
    let mut path = PathBuilder::fill();
    for outline in &frame.outlines {
        let (Some(&first), Some(&last)) = (outline.first(), outline.last()) else { continue };
        path.move_to(between(last, first));
        for (i, &handle) in outline.iter().enumerate() {
            path.curve_to(between(handle, outline[(i + 1) % outline.len()]), place(handle));
        }
        path.close();
    }
    dog::cut_eye(&mut path, place(frame.eye), px(EYE * unit), px(EYE * unit));
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reel_reads_to_its_end() {
        let reel = read(include_bytes!("../../assets/brand/gallop.bin"));
        assert_eq!((reel.stride.len(), reel.jump.len()), (48, 40));
        for frame in reel.stride.iter().chain(&reel.jump) {
            assert!(!frame.outlines.is_empty() && frame.outlines.iter().all(|o| o.len() > 8));
            assert!(frame.outlines.iter().flatten().all(|p| (-60. ..160.).contains(&p.0) && (-20. ..115.).contains(&p.1)));
        }
    }

    // The last frame of the jump is the logo itself, held above its place, so handing over to it doesn't show.
    #[test]
    fn the_jump_ends_as_the_logo() {
        let last = REEL.jump.last().expect("a frame");
        let logo = dog::outline(dog::Pose::REST);
        assert!((last.eye.0 - logo.eye.0 as f32).abs() < 0.1 && (last.eye.1 - logo.eye.1 as f32).abs() < 0.1);
        let edge = |pick: fn(f32, f32) -> f32, of: fn(&Spot) -> f32, start| last.outlines.iter().flatten().map(of).fold(start, pick);
        // The nose, 6.4 round (85, 17.4), and the foot, 4.6 round (22.2, 88.4), leaning.
        assert!((edge(f32::max, |p| p.0, f32::MIN) - 93.6).abs() < 1.2, "{}", edge(f32::max, |p| p.0, f32::MIN));
        assert!((edge(f32::max, |p| p.1, f32::MIN) - 93.).abs() < 1.2, "{}", edge(f32::max, |p| p.1, f32::MIN));
    }
}
