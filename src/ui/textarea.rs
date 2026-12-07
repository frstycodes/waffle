// shadcn/ui's Textarea: several lines of text in the same frame.
#![allow(unused_imports)]
use gpui_kit::component::{Sizable, input};
use gpui_kit::*;

use super::*;
use super::field::TextField;
use crate::{icons::Glyph, illustration::Illustration, palette};

// The same frame for a multi-line input: at least 88px, the editor padding 12px sides and 10px top and bottom.
// Keywords: textarea, shadcn
pub struct Textarea;

impl Textarea {
    // The editor pads a multi-line input itself and `appearance(false)` doesn't turn that off, so the frame
    // adds none and the editor's Large size gives the frame's 12px / 10px.
    pub fn new(id: impl Into<ElementId>, input: input::Textarea, focus: &FocusHandle) -> TextField {
        super::text_area(id, input.large(), focus)
    }
}

