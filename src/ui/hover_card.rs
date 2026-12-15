// shadcn/ui's HoverCard: a list that opens on hover and stays while the pointer is on it.
#![allow(unused_imports)]
use gpui_kit::*;

use super::*;
use crate::{icons::Glyph, illustration::Illustration, palette};

// Shows the full list when `el` is hovered; the card itself stays up while the pointer is on it.
// Keywords: hovercard, shadcn
pub struct HoverCard;

impl HoverCard {
    // Shows the full list when `el` is hovered; the card itself stays up while the pointer is on it.
    pub fn new<E: StatefulInteractiveElement>(el: E, title: impl Into<SharedString>, entries: Vec<Entry>) -> E {
        super::overflow_list(el, title, entries)
    }

    // As `new`, with "Show all" opening a dialog with more about everyone (the Reactions dialog's way).
    pub fn with_dialog<E: StatefulInteractiveElement>(el: E, title: impl Into<SharedString>, entries: Vec<Entry>, show_all: impl Fn(&mut Window, &mut App) + 'static) -> E {
        super::overflow_list_with_dialog(el, title, entries, show_all)
    }
}

