// shadcn/ui's Separator: a hairline, horizontal or vertical, optionally naming what follows it. Callers keep
// composing it (`.w_5()`, `.bg(..)`, `.absolute()`); a fill, width or height they set wins over its own.
use std::f32::consts::TAU;

use gpui_kit::{App, Bounds, Div, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, RenderOnce, SharedString, StyleRefinement, Styled, Window, canvas, div, point, px};

use super::{HAIRLINE, TEXT_XS};
use crate::palette;

// Which way a separator runs.
// Keywords: orientation, horizontal vertical, divider direction, shadcn
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

// Which end a wavy separator's wave grows from: that end sits flat on the centre line, so it meets a label
// beside it cleanly, and the wave's phase holds there as the width changes.
// Keywords: wave anchor, squiggle start, wavy separator end
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaveFrom {
    Start,
    End,
}

// A hairline between groups: horizontal runs as long as its parent gives it (`.w_full()`, `.flex_1()`, `.w_5()`);
// vertical is 20px tall with 2px clear either side, for toolbar sections and a header's controls. A label names what
// follows (a day's date); `.color` and `.ink` take a scope's own line and label colours (the call stage, a state).
// `.inset(n)` lays it absolutely along the foot of a relative parent, held `n` in from its edges. `.wavy(from)` draws
// a fine squiggle instead, 20px tall, for a line with some whimsy (the unread line).
// Keywords: separator, divider, rule, hairline, line, seam, vertical rule, toolbar separator, day divider, labelled, inset rule, wavy, squiggle, wave, shadcn
#[derive(IntoElement)]
pub struct Separator {
    base: Div,
    orientation: Orientation,
    label: Option<SharedString>,
    color: Option<Hsla>,
    ink: Option<Hsla>,
    inset: Option<f32>,
    wave: Option<WaveFrom>,
}

impl Separator {
    pub fn new() -> Self {
        Self { base: div(), orientation: Orientation::Horizontal, label: None, color: None, ink: None, inset: None, wave: None }
    }

    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    // The line's colour, where the scope has its own.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    // The label's colour, where the scope has its own; it also sets the label's tighter, medium-weight type.
    pub fn ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = Some(inset);
        self
    }

    pub fn wavy(mut self, from: WaveFrom) -> Self {
        self.wave = Some(from);
        self
    }
}

impl Default for Separator {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Separator {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = self.color.unwrap_or_else(|| palette::line(cx));
        let caller = self.base.style().clone();
        let hairline = || div().flex_1().h(HAIRLINE).bg(line);
        if let Some(label) = self.label {
            return match self.ink {
                Some(ink) => self.base.flex().items_center().w_full().gap_2p5().whitespace_nowrap().text_size(TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(ink).child(hairline()).child(label).child(hairline()),
                None => self.base.flex().items_center().w_full().gap_3().child(hairline()).child(div().text_size(TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::faint(cx)).child(label)).child(hairline()),
            };
        }
        if let Some(from) = self.wave {
            return self.base.h_5().child(canvas(|_, _, _| (), move |bounds, _, window, _| paint_wave(window, bounds, from, line)).size_full());
        }
        if let Some(inset) = self.inset {
            return self.base.absolute().bottom_0().left(gpui_kit::px(inset)).right(gpui_kit::px(inset)).h(HAIRLINE).bg(line);
        }
        match self.orientation {
            Orientation::Horizontal => self.base.h(HAIRLINE).bg(line),
            Orientation::Vertical => {
                let base = self.base.flex_none().w(HAIRLINE).h_5().mx_0p5();
                if caller.background.is_some() { base } else { base.bg(line) }
            }
        }
    }
}

impl Styled for Separator {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

const WAVE_PERIOD: f32 = 9.;
const WAVE_SWING: f32 = 1.6;
// How far from its anchor the wave takes to reach full swing.
const WAVE_EASE: f32 = 6.;
const WAVE_STROKE: f32 = 1.25;
const WAVE_STEP: f32 = 0.5;

fn paint_wave(window: &mut Window, bounds: Bounds<Pixels>, from: WaveFrom, color: Hsla) {
    let (width, mid) = (f32::from(bounds.size.width), f32::from(bounds.size.height) / 2.);
    if width <= 0. {
        return;
    }
    let at = |d: f32| {
        let x = match from {
            WaveFrom::Start => d,
            WaveFrom::End => width - d,
        };
        bounds.origin + point(px(x), px(mid - wave_y(d)))
    };
    let mut path = PathBuilder::stroke(px(WAVE_STROKE));
    path.move_to(at(0.));
    let mut d = WAVE_STEP;
    while d <= width {
        path.line_to(at(d));
        d += WAVE_STEP;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

// The wave's height `d` px from its anchor: flat at the anchor, easing to full swing.
fn wave_y(d: f32) -> f32 {
    WAVE_SWING * (d / WAVE_EASE).min(1.) * (d / WAVE_PERIOD * TAU).sin()
}

#[cfg(test)]
mod tests {
    use super::{WAVE_PERIOD, WAVE_SWING, wave_y};

    #[test]
    fn wave_starts_flat_and_swings_fully_once_eased() {
        assert_eq!(wave_y(0.), 0.);
        assert!((wave_y(WAVE_PERIOD * 1.25) - WAVE_SWING).abs() < 1e-4);
        assert!((wave_y(WAVE_PERIOD * 1.75) + WAVE_SWING).abs() < 1e-4);
    }
}
