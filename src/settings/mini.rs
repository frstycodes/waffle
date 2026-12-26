// The theme and colour pickers' previews: a tiny Waffle window in a coat's own shades, as wide as the real one is to
// its height, and Sync with OS's, cut in two.
use gpui_kit::{AnyElement, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled, Window, canvas, point, px};

use crate::{
    coat::{Dyed, Shades},
    palette, ui,
};

// The window in its own units, so it draws the same at any width.
const WIDE: f32 = 160.;
const TALL: f32 = 100.;
const CORNER: f32 = 13.;
// Where Sync with OS is cut: how far along the top and the bottom.
const CUT: (f32, f32) = (98., 62.);
// Points round each corner.
const ROUND: usize = 6;

type Spot = (f32, f32);

// Left, top, width, height, corner, colour.
type Block = ([f32; 4], f32, Hsla);

fn blocks(m: &Shades) -> Vec<Block> {
    let color = palette::data_color;
    let (side, ink) = (color(m.side), color(m.ink));
    let (faint, quiet) = (ui::mix(color(m.page), ink, 0.24), ui::mix(side, ink, 0.18));
    vec![
        ([0., 0., WIDE, TALL], CORNER, side),
        ([8., 12., 15., 15.], 5., color(m.fill)),
        ([8., 32., 15., 15.], 5., quiet),
        ([8., 52., 15., 15.], 5., quiet),
        ([31., 14., 17., 4.], 2., quiet),
        ([28., 25., 28., 11.], 4., color(m.tint)),
        ([32., 28.5, 15., 4.], 2., color(m.accent_ink)),
        ([32., 43., 19., 4.], 2., quiet),
        ([32., 55., 12., 4.], 2., quiet),
        ([62., 6., WIDE - 68., TALL - 12.], 9., color(m.page)),
        ([71., 24., 11., 11.], 5.5, color(m.accent_ink)),
        ([87., 24.5, 20., 4.], 2., ink),
        ([87., 31.5, 46., 4.], 2., faint),
        ([71., 48., 11., 11.], 5.5, faint),
        ([87., 48.5, 15., 4.], 2., ink),
        ([87., 55.5, 34., 4.], 2., faint),
        ([71., 73., WIDE - 86., 12.], 5., color(m.raise)),
    ]
}

fn outline([x, y, w, h]: [f32; 4], corner: f32) -> Vec<Spot> {
    let corners = [(x + w - corner, y + corner, -90f32), (x + w - corner, y + h - corner, 0.), (x + corner, y + h - corner, 90.), (x + corner, y + corner, 180.)];
    corners
        .into_iter()
        .flat_map(|(cx, cy, from)| {
            (0..=ROUND).map(move |i| {
                let (s, c) = (from + 90. * i as f32 / ROUND as f32).to_radians().sin_cos();
                (cx + corner * c, cy + corner * s)
            })
        })
        .collect()
}

// `shape` inside `frame`, both clockwise and convex. gpui clips only to rectangles, and these need a cut on the slant.
fn cut(shape: Vec<Spot>, frame: &[Spot]) -> Vec<Spot> {
    frame.iter().zip(frame.iter().cycle().skip(1)).fold(shape, |shape, (&a, &b)| {
        let side = |p: Spot| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        let mut kept = Vec::with_capacity(shape.len() + 1);
        for (&p, &q) in shape.iter().zip(shape.iter().cycle().skip(1)) {
            let (from, to) = (side(p), side(q));
            if from >= 0. {
                kept.push(p);
            }
            if (from >= 0.) != (to >= 0.) {
                let t = from / (from - to);
                kept.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t));
            }
        }
        kept
    })
}

fn paint(blocks: Vec<Block>, frame: Option<&[Spot]>, bounds: Bounds<Pixels>, window: &mut Window) {
    let unit = f32::from(bounds.size.width) / WIDE;
    let place = |(x, y): Spot| -> Point<Pixels> { bounds.origin + point(px(x * unit), px(y * unit)) };
    for (at, corner, color) in blocks {
        let shape = outline(at, corner);
        let shape = match frame {
            Some(frame) => cut(shape, frame),
            None => shape,
        };
        let Some((&first, rest)) = shape.split_first() else { continue };
        let mut path = PathBuilder::fill();
        path.move_to(place(first));
        rest.iter().for_each(|&spot| path.line_to(place(spot)));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

pub(super) fn mini_window(m: &Shades) -> AnyElement {
    let drawn = blocks(m);
    canvas(|_, _, _| {}, move |bounds, _, window, _| paint(drawn, None, bounds, window)).w_full().aspect_ratio(WIDE / TALL).into_any_element()
}

pub(super) fn mini_sync(coat: &Dyed) -> AnyElement {
    let (day, night) = (blocks(&coat.light), blocks(&coat.dark));
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        paint(day, None, bounds, window);
        paint(night, Some(&[(CUT.0, 0.), (WIDE, 0.), (WIDE, TALL), (CUT.1, TALL)]), bounds, window);
    })
    .w_full()
    .aspect_ratio(WIDE / TALL)
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_keeps_what_is_inside() {
        let square = vec![(0., 0.), (10., 0.), (10., 10.), (0., 10.)];
        let right = [(5., -1.), (20., -1.), (20., 20.), (5., 20.)];
        let kept = cut(square.clone(), &right);
        assert_eq!(kept.len(), 4);
        assert!(kept.iter().all(|p| p.0 >= 5.));
        assert!(cut(square, &[(11., 0.), (20., 0.), (20., 20.), (11., 20.)]).is_empty());
    }
}
