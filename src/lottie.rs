// Lottie stickers: most of Discord's own packs, and what verified and partnered servers upload. A pure Rust
// renderer over tiny-skia, which gpui's SVG renderer already brings; `tile` plays one where the app draws it.
//
// Covered: shape, solid, picture, null and nested layers, parenting, masks, mattes, blend modes, time
// remapping, fills, strokes, dashes, gradients, trims, rounded corners and repeaters. Left out, as in the
// player Discord uses for stickers: expressions, layer effects, text layers and 3D.
//
// Anyone's file gets drawn, so everything about one is bounded: its bytes, canvas, layers, nesting and
// pictures when it's read (model.rs), and the work each frame may take (render.rs).
mod contour;
mod model;
mod render;
mod shapes;
mod tile;
mod value;

#[cfg(test)]
mod tests;

pub(crate) use tile::Lottie;

use model::Animation;

// Sixty redraws a second look no smoother at sticker size, and each costs an upload.
const MOST_FPS: f32 = 30.;

// The pictures an animation is shown as: every one of its own frames, or thirty a second of them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pace {
    count: u32,
    fps: f32,
}

impl Pace {
    fn of(animation: &Animation) -> Self {
        let fps = animation.rate.min(MOST_FPS);
        let count = ((animation.end - animation.start) / animation.rate * fps).floor().max(1.);
        Self { count: count as u32, fps }
    }

    // The picture showing `secs` into the loop, and how long until the next one.
    fn at(self, secs: f32) -> (u32, f32) {
        let frames = secs * self.fps;
        ((frames as u64 % u64::from(self.count)) as u32, (1. - frames.fract()) / self.fps)
    }
}

// Picture `index` as gpui takes it, blue first with straight alpha, its longer side `side` pixels.
fn picture(animation: &Animation, index: u32, side: u32) -> Option<image::RgbaImage> {
    let t = animation.start + index as f32 * animation.rate / Pace::of(animation).fps;
    let drawn = render::draw(animation, t, side).ok()?;
    let (width, height) = (drawn.width(), drawn.height());
    let mut pixels = drawn.take();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let straight = |c: u8| if a == 0 { 0 } else { ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8 };
        *pixel = [straight(b), straight(g), straight(r), a];
    }
    image::RgbaImage::from_raw(width, height, pixels)
}
