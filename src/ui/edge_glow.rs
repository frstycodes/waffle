// A dragged edge lit like a filament: near-white where the pointer holds it, the accent along the line, fading out
// along its length and round a squircled corner, so it never stops short.
use std::f32::consts::FRAC_PI_2;

use gpui_kit::{
    AnimationExt, AnyElement, App, Bounds, BorderStyle, ContentMask, Corners, Edges, Global, IntoElement, PaintQuad, ParentElement, Pixels, Point, Styled, Window, canvas, deferred,
    div, point, prelude::FluentBuilder, px, size, transparent_black,
};

use super::{DUR_PANEL, SQUIRCLE, mix};
use crate::palette;

// The lit edge of a resizable column: an overlay for a surface whose side the light runs along, bending round its top corner.
// Keywords: resize, glow, lit edge, drag highlight, grip, splitter, column edge, divider light, filament
#[derive(Clone, Copy, PartialEq)]
pub struct EdgeLight {
    // Where the light peaks: the edge's x and the pointer's y, in window coordinates.
    pub at: Point<Pixels>,
    pub phase: Glow,
}

// How a lit edge shows: resting under the pointer, held, or fading after either.
// Keywords: glow phase, hover, drag, fade, edge light state
#[derive(Clone, Copy, PartialEq)]
pub enum Glow {
    // The pointer rests on the grip: the line alone, dimmed.
    Hover,
    // The edge is held: hot centre, line and halo.
    Drag,
    // Let go: fades out. The count keys the fade so each release plays its own.
    Fade { from: GlowFrom, count: u32 },
}

// Which glow a fade starts from, so it dims from the right brightness.
// Keywords: fade origin, glow phase
#[derive(Clone, Copy, PartialEq)]
pub enum GlowFrom {
    Hover,
    Drag,
}

// The app-wide light: one edge glows at a time.
#[derive(Default)]
struct Lit(Option<EdgeLight>);

impl Global for Lit {}

// How far the line glows either side of the peak, the near-white centre's reach, and the halo's.
const REACH: f32 = 260.;
const HOT: f32 = 56.;
const HALO_REACH: f32 = REACH * 0.7;
const HALO_WIDTH: f32 = 3.;
// A side counts as the lit edge when it sits this close to the light's x (the grip is 8px wide).
const NEAR: f32 = 6.;
// Slices the light is painted in; each takes one alpha, so this is the gradient's step.
const STEP: f32 = 2.;
const HOVER_ALPHA: f32 = 0.6;

impl EdgeLight {
    pub fn set(light: Option<EdgeLight>, cx: &mut App) {
        cx.set_global(Lit(light));
    }

    pub fn get(cx: &App) -> Option<EdgeLight> {
        cx.try_global::<Lit>().and_then(|lit| lit.0)
    }

    // Lets go of a lit edge: it fades from what it was.
    pub fn release(cx: &mut App) {
        let Some(light) = Self::get(cx) else { return };
        let from = match light.phase {
            Glow::Hover => GlowFrom::Hover,
            Glow::Drag => GlowFrom::Drag,
            Glow::Fade { .. } => return,
        };
        let count = cx.try_global::<Fades>().map_or(0, |f| f.0) + 1;
        cx.set_global(Fades(count));
        Self::set(Some(EdgeLight { phase: Glow::Fade { from, count }, ..light }), cx);
    }

    // The light over a surface with squircled top corners of `radius`, on whichever side sits at the lit edge.
    pub fn frame(radius: f32, cx: &App) -> Option<AnyElement> {
        let light = Self::get(cx)?;
        Some(overlay(light, radius, false))
    }

    // The light as a bare line running the height of its parent, for an edge with no surface to bend round; the
    // parent's left side is the edge.
    pub fn line(cx: &App) -> Option<AnyElement> {
        let light = Self::get(cx)?;
        Some(overlay(light, 0., true))
    }
}

#[derive(Default)]
struct Fades(u32);

impl Global for Fades {}

fn overlay(light: EdgeLight, radius: f32, any_side: bool) -> AnyElement {
    let accent = palette::accent_mark();
    let ink = Ink { line: accent, hot: mix(accent, gpui_kit::white(), 0.85) };
    let (from, fade) = match light.phase {
        Glow::Hover => (GlowFrom::Hover, None),
        Glow::Drag => (GlowFrom::Drag, None),
        Glow::Fade { from, count } => (from, Some(count)),
    };
    let paint = canvas(|_, _, _| {}, move |bounds, _, window, _| paint_light(bounds, light.at, radius, any_side, from, ink, window)).size_full();
    let layer = div().absolute().inset_0().child(deferred(paint));
    match fade {
        None => layer.into_any_element(),
        Some(count) => layer
            .with_animation(("edge-glow-fade", count as usize), gpui_kit::Animation::new(DUR_PANEL), |layer, t| layer.opacity(1. - t).when(t >= 1., |l| l.hidden()))
            .into_any_element(),
    }
}

#[derive(Clone, Copy)]
struct Ink {
    line: gpui_kit::Hsla,
    hot: gpui_kit::Hsla,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

fn paint_light(bounds: Bounds<Pixels>, at: Point<Pixels>, radius: f32, any_side: bool, from: GlowFrom, ink: Ink, window: &mut Window) {
    let (left, right) = (f32::from(bounds.left()), f32::from(bounds.right()));
    let x = f32::from(at.x);
    let side = match () {
        _ if any_side || (x - left).abs() <= NEAR => Side::Left,
        _ if (x - right).abs() <= NEAR => Side::Right,
        _ => return,
    };
    let layers: &[(f32, gpui_kit::Hsla, f32, f32)] = match from {
        GlowFrom::Hover => &[(1., ink.line, HOVER_ALPHA, REACH)],
        GlowFrom::Drag => &[(HALO_WIDTH, ink.line, 0.3, HALO_REACH), (1., ink.line, 1., REACH), (1., ink.hot, 1., HOT)],
    };
    let shape = Shape { bounds, side, radius: radius.min(f32::from(bounds.size.width) / 2.) };
    let peak = f32::from(at.y) - f32::from(bounds.top()) - shape.radius;
    for &(width, color, alpha, reach) in layers {
        for (mask, u) in shape.slices(reach, peak) {
            let a = alpha * (1. - (u - peak).abs() / reach);
            if a <= 0.004 {
                continue;
            }
            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                window.with_corner_shape(SQUIRCLE, |window| window.paint_quad(shape.border(width, color.opacity(color.a * a))));
            });
        }
    }
}

// The lit side of a surface, walked as one path: `u` runs down the side from where its top corner ends
// (negative up round the corner and along the top).
struct Shape {
    bounds: Bounds<Pixels>,
    side: Side,
    radius: f32,
}

impl Shape {
    // Mask rectangles along the path, each with its `u`, within `reach` of `peak`. The side is cut in rows; past the
    // corner's midpoint (`cut` in from the side) the top is cut in columns, so the two never overlap.
    fn slices(&self, reach: f32, peak: f32) -> Vec<(Bounds<Pixels>, f32)> {
        let (top, bottom, width) = (f32::from(self.bounds.top()), f32::from(self.bounds.bottom()), f32::from(self.bounds.size.width));
        let r = self.radius;
        let cut = (r * 0.3 + HALO_WIDTH).min(width / 2.);
        let mut out = Vec::new();
        let mut y = (top + r + peak - reach).max(top);
        while y < bottom.min(top + r + peak + reach) {
            let mid = y + STEP / 2. - top;
            let u = match mid >= r {
                true => mid - r,
                false => -((r - mid) / r).clamp(-1., 1.).asin() * r,
            };
            out.push((self.rect(-1., cut, y, y + STEP), u));
            y += STEP;
        }
        if r <= 0. {
            return out;
        }
        let mut x = cut;
        while x < width {
            let mid = x + STEP / 2.;
            let u = match mid >= r {
                true => -FRAC_PI_2 * r - (mid - r),
                false => -((r - mid) / r).clamp(-1., 1.).acos() * r,
            };
            if u < peak - reach {
                break;
            }
            out.push((self.rect(x, x + STEP, top - 1., top + cut), u));
            x += STEP;
        }
        out
    }

    // A rectangle `from`..`to` in from the lit side, `y0`..`y1` down the window.
    fn rect(&self, from: f32, to: f32, y0: f32, y1: f32) -> Bounds<Pixels> {
        let x0 = match self.side {
            Side::Left => f32::from(self.bounds.left()) + from,
            Side::Right => f32::from(self.bounds.right()) - to,
        };
        Bounds::new(point(px(x0), px(y0)), size(px(to - from), px(y1 - y0)))
    }

    // The surface's outline on the lit side and along the top, `width` thick, in the surface's own corner.
    fn border(&self, width: f32, color: gpui_kit::Hsla) -> PaintQuad {
        let w = px(width);
        // A bare line (no corner) has no top to light.
        let top = if self.radius > 0. { w } else { px(0.) };
        let (corner, edges) = match self.side {
            Side::Left => (Corners { top_left: px(self.radius), ..Corners::default() }, Edges { left: w, top, ..Edges::default() }),
            Side::Right => (Corners { top_right: px(self.radius), ..Corners::default() }, Edges { right: w, top, ..Edges::default() }),
        };
        PaintQuad { bounds: self.bounds, corner_radii: corner, background: transparent_black().into(), border_widths: edges, border_color: color, border_style: BorderStyle::Solid }
    }
}
