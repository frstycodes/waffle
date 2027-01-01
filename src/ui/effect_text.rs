// Text drawn in an effect gpui's text has no style for: gradient fills, outlines, a glow, and letters that move.
// The numbers are Discord's display name effects, whose type sizes are in `em`.
use std::{f32::consts::TAU, rc::Rc, time::Duration};

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, ElementId, Hsla, IntoElement, ParentElement, Pixels, Point, RenderOnce, ShapedLine, SharedString, Size, StyleRefinement, Styled, StyledText, TextLayout, TransformationMatrix, UnderlineStyle, Window,
    base::animation::cubic_bezier, canvas, div, point, px, size, white,
};

use super::{Looping, mix, rich_line};

// What `EffectText` draws its letters in. `lighter` and `lightest` are steps up from `main`, `outline` runs round them.
// Keywords: text effect, gradient text, neon, toon, pop, gummy, prism, display name effect
#[derive(Clone, PartialEq)]
pub enum TextEffect {
    Solid(Hsla),
    // Runs from the top left to the bottom right, its ends held for a tenth of the way.
    Gradient(Rc<[Hsla]>),
    // Repeats sideways through every colour and back to the first; playing, it scrolls.
    Prism(Rc<[Hsla]>),
    // One colour a letter; playing, each letter squashes in turn.
    Gummy(Rc<[Hsla]>),
    // White letters, outlined, throwing light; playing, they flicker.
    Neon { main: Hsla, flicker: Hsla, outline: Hsla },
    // A shine down the letters over a thick outline; playing, it sweeps past.
    Toon { main: Hsla, lighter: Hsla, lightest: Hsla, outline: Hsla },
    // White letters standing on a coloured copy of themselves; playing, they press down and spring back.
    Pop { main: Hsla, lighter: Hsla, outline: Hsla },
}

impl TextEffect {
    // How long it takes to play through once. Solid and gradient text holds still.
    fn period(&self) -> Option<Duration> {
        match self {
            TextEffect::Solid(_) | TextEffect::Gradient(_) => None,
            TextEffect::Prism(_) => Some(Duration::from_secs(2)),
            TextEffect::Gummy(_) | TextEffect::Neon { .. } | TextEffect::Toon { .. } | TextEffect::Pop { .. } => Some(Duration::from_secs(4)),
        }
    }

    fn main(&self) -> Hsla {
        match self {
            TextEffect::Solid(ink) => *ink,
            TextEffect::Gradient(inks) | TextEffect::Prism(inks) | TextEffect::Gummy(inks) => inks.first().copied().unwrap_or_default(),
            TextEffect::Neon { main, .. } | TextEffect::Toon { main, .. } | TextEffect::Pop { main, .. } => *main,
        }
    }
}

/// One line of text in a `TextEffect`, cut with an ellipsis. An outline or glow spills past the line's own box, so a
/// parent that clips (`.truncate()`, `overflow_hidden`) needs room around it.
// Keywords: gradient text, neon text, glowing text, text shadow, text stroke, outlined text, display name effect, animated text
#[derive(IntoElement)]
pub struct EffectText {
    text: SharedString,
    effect: TextEffect,
    plays: Option<ElementId>,
}

impl EffectText {
    pub fn new(text: impl Into<SharedString>, effect: TextEffect) -> Self {
        Self { text: text.into(), effect, plays: None }
    }

    // Plays the effect's motion over and over while it's drawn, unless motion is reduced.
    pub fn playing(mut self, id: impl Into<ElementId>) -> Self {
        self.plays = Some(id.into());
        self
    }
}

// What a frame draws: the letters as the line under it laid them out.
#[derive(Clone)]
struct Drawn(TextLayout, TextEffect);

// Every render lays the line out anew.
impl PartialEq for Drawn {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl RenderOnce for EffectText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = StyledText::new(self.text);
        let drawn = Drawn(text.layout().clone(), self.effect);
        let cover = StyleRefinement::default().absolute().inset_0();
        let moves = self.plays.zip(drawn.1.period()).filter(|_| !cx.reduce_motion());
        let letters = match moves {
            Some((id, period)) => Looping::new(id, cover, period, drawn.clone(), frame).into_any_element(),
            None => div().absolute().inset_0().child(frame(&drawn, 0.)).into_any_element(),
        };
        // The line under it only lays out (and draws any emoji): its letters are painted over it.
        div().flex().relative().min_w_0().child(letters).child(rich_line(text).text_color(gpui_kit::transparent_black()))
    }
}

// The letters `t` (0..1) of the way through their motion; 0 is how they rest.
fn frame(drawn: &Drawn, t: f32) -> AnyElement {
    let drawn = drawn.clone();
    canvas(|_, _, _| {}, move |_, _, window, _| paint(&drawn.0, &drawn.1, t, window)).size_full().into_any_element()
}

// The glow as rings of faint copies, a blur's falloff: how far out (of the blur's radius), how many, how strong.
const GLOW_RINGS: [(f32, usize, f32); 4] = [(0.25, 8, 0.075), (0.5, 10, 0.05), (0.75, 12, 0.026), (1., 14, 0.011)];
const OUTLINE_COPIES: usize = 8;
// A gradient fill is drawn in patches of one colour each, this big.
const PATCH: f32 = 3.;
// A prism's shortest cycle.
const PRISM_MIN: f32 = 38.;
// How long after the letter before it each gummy letter squashes, of the four seconds.
const GUMMY_STEP: f32 = 0.05 / 4.;

// Half a stroke that is `base` wide plus 0.04em: what shows outside the letters.
fn stroke(base: f32, em: f32) -> f32 {
    (base + 0.04 * em) / 2.
}

// A CSS animation's value at `t`: `frames` are (when, what), and each stretch between two runs on `ease`.
fn keyed(t: f32, frames: &[(f32, f32)], ease: impl Fn(f32) -> f32) -> f32 {
    let after = frames.iter().position(|(at, _)| *at > t).unwrap_or(frames.len());
    match (after.checked_sub(1).map(|i| frames[i]), frames.get(after)) {
        (Some((from, a)), Some((to, b))) => a + (b - a) * ease((t - from) / (to - from)),
        (Some((_, a)), None) => a,
        (None, Some((_, b))) => *b,
        (None, None) => 0.,
    }
}

// The colour at `t` along stops given as (where, colour).
fn at_stop(stops: &[(f32, Hsla)], t: f32) -> Hsla {
    let after = stops.iter().position(|(at, _)| *at > t).unwrap_or(stops.len());
    match (after.checked_sub(1).map(|i| stops[i]), stops.get(after)) {
        (Some((from, a)), Some((to, b))) => mix(a, *b, (t - from) / (to - from)),
        (Some((_, ink)), None) => ink,
        (None, Some((_, ink))) => *ink,
        (None, None) => Hsla::default(),
    }
}

// The line's letters, shaped as they were laid out, ready to paint again and again.
struct Letters {
    line: ShapedLine,
    size: Pixels,
    // The start of the baseline.
    base: Point<Pixels>,
    bounds: Bounds<Pixels>,
}

impl Letters {
    fn paint(&self, by: Point<Pixels>, window: &mut Window, ink: impl Fn(usize) -> Hsla) {
        for run in &self.line.runs {
            for glyph in run.glyphs.iter().filter(|g| !g.is_emoji) {
                _ = window.paint_glyph(self.base + by + glyph.position, run.font_id, glyph.id, self.size, ink(glyph.index));
            }
        }
    }

    // Copies in a circle: an outline when it's tight, one ring of a glow when it's wide.
    fn ring(&self, by: Point<Pixels>, radius: f32, copies: usize, ink: Hsla, window: &mut Window) {
        for copy in 0..copies {
            let (y, x) = (TAU * copy as f32 / copies as f32).sin_cos();
            self.paint(by + point(px(radius * x), px(radius * y)), window, |_| ink);
        }
    }

    // `draw` once per patch of a grid over the line, clipped to it, with the colour `ink` gives at its middle (0..1
    // across and down). The patches at the edges reach past them, for letters that do.
    fn patches(&self, grid: Size<f32>, window: &mut Window, ink: impl Fn(f32, f32) -> Hsla, draw: impl Fn(&Self, Hsla, &mut Window)) {
        let (wide, tall) = (f32::from(self.bounds.size.width).max(1.), f32::from(self.bounds.size.height).max(1.));
        let (columns, rows) = ((wide / grid.width).ceil().max(1.) as usize, (tall / grid.height).ceil().max(1.) as usize);
        let spill = f32::from(self.size);
        let edge = |n: usize, of: usize, step: f32, last: f32| match n {
            0 => -spill,
            n if n == of => last + spill,
            n => n as f32 * step,
        };
        for row in 0..rows {
            for column in 0..columns {
                let (left, right) = (edge(column, columns, grid.width, wide), edge(column + 1, columns, grid.width, wide));
                let (top, bottom) = (edge(row, rows, grid.height, tall), edge(row + 1, rows, grid.height, tall));
                let patch = Bounds::new(self.bounds.origin + point(px(left), px(top)), size(px(right - left), px(bottom - top)));
                let across = ((column as f32 + 0.5) * grid.width / wide).min(1.);
                let down = ((row as f32 + 0.5) * grid.height / tall).min(1.);
                window.with_content_mask(Some(ContentMask { bounds: patch }), |window| draw(self, ink(across, down), window));
            }
        }
    }

    // Each letter squashed about its own middle, `squash` of the letter's number being how wide and tall it stands.
    fn squashed(&self, inks: &[Hsla], window: &mut Window, squash: impl Fn(usize) -> Size<f32>) {
        let text = self.line.text.clone();
        let scale = window.scale_factor();
        let middle = self.bounds.origin.y + self.bounds.size.height / 2.;
        for run in &self.line.runs {
            for (i, glyph) in run.glyphs.iter().enumerate().filter(|(_, g)| !g.is_emoji) {
                let letter = letter_number(&text, glyph.index);
                let Some(ink) = inks.get(letter % inks.len().max(1)) else { return };
                let at = self.base + glyph.position;
                let end = run.glyphs.get(i + 1).map_or(self.line.width, |next| next.position.x);
                let about = point(at.x + (end - glyph.position.x) / 2., middle).scale(scale);
                let by = squash(letter);
                let turned = (by != size(1., 1.)).then(|| TransformationMatrix::unit().translate(about).scale(by).translate(point(-about.x, -about.y)));
                window.with_element_transformation(turned, |window| _ = window.paint_glyph(at, run.font_id, glyph.id, self.size, *ink));
            }
        }
    }
}

// Which letter the byte at `index` is, spaces and emoji not counted, as Discord hands out gummy's colours.
fn letter_number(text: &str, index: usize) -> usize {
    text.get(..index).unwrap_or_default().chars().filter(|c| !c.is_whitespace() && (*c as u32) < 0x1F000).count()
}

fn paint(laid: &TextLayout, effect: &TextEffect, t: f32, window: &mut Window) {
    let (text, bounds) = (SharedString::from(laid.text()), laid.bounds());
    let style = window.text_style();
    let em = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(text.len());
    let line = window.text_system().shape_line(text, em, std::slice::from_ref(&run), None);
    let base = bounds.origin + point(px(0.), (window.line_height() - line.ascent - line.descent) / 2. + line.ascent);
    let letters = Letters { line, size: em, base, bounds };
    let em = f32::from(em);
    let here = Point::default();
    let ease = cubic_bezier(0.44, 0.29, 0.48, 1.);
    // Copies that overlap share one layer, or each would take a draw order of its own.
    let lit = bounds.dilate(px(em));
    match effect {
        TextEffect::Solid(ink) => letters.paint(here, window, |_| *ink),
        TextEffect::Gradient(inks) => {
            let last = (inks.len().max(2) - 1) as f32;
            let stops: Vec<_> = inks.iter().enumerate().map(|(i, ink)| (0.1 + 0.8 * i as f32 / last, *ink)).collect();
            window.paint_layer(lit, |window| letters.patches(size(PATCH, PATCH), window, |x, y| at_stop(&stops, (x + y) / 2.), |letters, ink, window| letters.paint(here, window, |_| ink)));
        }
        TextEffect::Prism(inks) => {
            let count = inks.len().max(1);
            let stops: Vec<_> = inks.iter().chain(inks.first()).enumerate().map(|(i, ink)| (i as f32 / count as f32, *ink)).collect();
            let digit = f32::from(window.text_system().shape_line("0".into(), px(em), &[gpui_kit::TextRun { len: 1, ..run }], None).width);
            let cycle = (digit * letters.line.text.chars().count() as f32).max(PRISM_MIN);
            let wide = f32::from(bounds.size.width);
            let tall = f32::from(bounds.size.height);
            window.paint_layer(lit, |window| letters.patches(size(PATCH, tall), window, |x, _| at_stop(&stops, (x * wide / cycle + t).fract()), |letters, ink, window| letters.paint(here, window, |_| ink)));
        }
        TextEffect::Gummy(inks) => {
            const WIDE: [(f32, f32); 7] = [(0., 1.), (0.07, 1.28), (0.14, 0.82), (0.21, 1.1), (0.28, 0.96), (0.35, 1.), (1., 1.)];
            const TALL: [(f32, f32); 7] = [(0., 1.), (0.07, 0.72), (0.14, 1.18), (0.21, 0.9), (0.28, 1.04), (0.35, 1.), (1., 1.)];
            letters.squashed(inks, window, |letter| {
                let t = (t - letter as f32 * GUMMY_STEP).rem_euclid(1.);
                size(keyed(t, &WIDE, &ease), keyed(t, &TALL, &ease))
            });
        }
        TextEffect::Neon { main, flicker, outline } => {
            const FLICKER: [(f32, f32); 10] = [(0., 0.), (0.15, 0.), (0.16, 1.), (0.18, 0.), (0.2, 0.), (0.22, 1.), (0.23, 0.), (0.25, 0.), (0.28, 1.), (0.5, 0.)];
            let reach = 4. + 0.12 * em;
            window.paint_layer(lit, |window| GLOW_RINGS.into_iter().for_each(|(out, copies, alpha)| letters.ring(here, out * reach, copies, main.opacity(alpha), window)));
            window.paint_layer(lit, |window| letters.ring(here, stroke(1., em), OUTLINE_COPIES, *outline, window));
            let ink = mix(white(), *flicker, keyed(t, &FLICKER, cubic_bezier(0.24, 0.31, 0.36, 0.93)));
            window.paint_layer(lit, |window| letters.paint(here, window, |_| ink));
        }
        TextEffect::Toon { main, lighter, lightest, outline } => {
            let shine = [(0., white()), (0.08, *lightest), (0.15, *lighter), (0.25, *main), (0.45, *lightest), (0.55, *main), (0.75, white()), (0.83, *lightest), (0.9, *lighter), (1., *main)];
            // The shine is four lines tall, and slides down a window one line tall.
            let slid = keyed(t, &[(0., 0.), (0.05, 0.), (0.55, 1.), (1., 1.)], &ease);
            window.paint_layer(lit, |window| letters.ring(here, stroke(1.6, em), OUTLINE_COPIES, *outline, window));
            let wide = f32::from(bounds.size.width);
            window.paint_layer(lit, |window| letters.patches(size(wide, 1.), window, |_, y| at_stop(&shine, (3. * slid + y) / 4.), |letters, ink, window| letters.paint(here, window, |_| ink)));
        }
        TextEffect::Pop { main, lighter, outline } => {
            let up = em * keyed(t, &[(0., 0.), (0.18, -0.05), (0.35, 0.08), (0.5, 0.), (1., 0.)], &ease);
            let below = up + em * keyed(t, &[(0., 0.08), (0.18, 0.13), (0.35, 0.), (0.5, 0.08), (1., 0.08)], &ease);
            let swept = keyed(t, &[(0., 0.), (0.5, 1.), (1., 1.)], &ease);
            let sheen = [(0.06, *lighter), (0.2, *main), (0.5, *main), (0.56, *lighter), (0.7, *main)];
            let (top, under) = (point(px(0.), px(up)), point(px(0.), px(below)));
            let edge = stroke(1.2, em);
            let tall = f32::from(bounds.size.height);
            // The sheen is twice the line each way, and crosses it corner to corner.
            let sheen_at = |x: f32, y: f32| at_stop(&sheen, (1. - (x + 1. - swept) / 2. + (y + swept) / 2.) / 2.);
            window.paint_layer(lit, |window| letters.patches(size(PATCH, tall), window, sheen_at, |letters, ink, window| letters.ring(under, edge, OUTLINE_COPIES, ink, window)));
            window.paint_layer(lit, |window| letters.ring(top, edge, OUTLINE_COPIES, *outline, window));
            window.paint_layer(lit, |window| letters.paint(top, window, |_| white()));
        }
    }
    if let Some(line) = style.underline {
        let at = point(bounds.origin.x, base.y + letters.line.descent * 0.618);
        window.paint_underline(at, letters.line.width, &UnderlineStyle { color: Some(effect.main()), ..line });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_passes_through_its_keyframes_and_holds_its_ends() {
        let frames = [(0., 1.), (0.5, 3.), (1., 1.)];
        let at = |t| keyed(t, &frames, |t| t);
        assert_eq!([at(0.), at(0.25), at(0.5), at(0.75), at(1.)], [1., 2., 3., 2., 1.]);
        assert_eq!(keyed(0.9, &frames[..2], |t| t), 3., "past the last it stays there");
    }

    #[test]
    fn colours_hold_outside_their_stops() {
        let (black, pale) = (gpui_kit::black(), white());
        let stops = [(0.1, black), (0.9, pale)];
        assert_eq!([at_stop(&stops, 0.), at_stop(&stops, 1.)], [black, pale]);
        assert!((at_stop(&stops, 0.5).l - 0.5).abs() < 0.02);
    }

    #[test]
    fn gummy_counts_letters_only() {
        let text = "a 🐕 bé";
        let numbers: Vec<_> = text.char_indices().map(|(at, _)| letter_number(text, at)).collect();
        assert_eq!(numbers, [0, 1, 1, 1, 1, 2]);
    }
}
