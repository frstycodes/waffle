// shadcn/ui's Spinner: the mini wave, for speaking, typing, loading and live.
#![allow(unused_imports)]
use gpui_kit::*;

use super::*;
use crate::{icons::Glyph, illustration::Illustration, palette};

// The mini wave: three bars, the mark for speaking, typing, loading and live.
// Keywords: spinner, shadcn
pub struct Spinner;

impl Spinner {
    // The mini wave: three bars, the mark for speaking, typing, loading and live.
    pub fn new(id: impl Into<ElementId>, color: Hsla, height: f32) -> AnyElement {
        super::bars(id, color, height)
    }
}

