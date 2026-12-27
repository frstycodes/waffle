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
    #[cfg_attr(not(feature = "p2p"), allow(dead_code))]
    pub fn with_dialog<E: StatefulInteractiveElement>(el: E, title: impl Into<SharedString>, entries: Vec<Entry>, show_all: impl Fn(&mut Window, &mut App) + 'static) -> E {
        super::overflow_list_with_dialog(el, title, entries, show_all)
    }

    // Any card on hover: `card` builds the view (usually a `PopoverContent` that occludes), kept up while the
    // pointer is on it. For details richer than a list: a transfer's speeds and peers.
    // Keywords: hovercard content, rich hover card, details on hover, hover details, custom hover card
    #[cfg_attr(not(feature = "p2p"), allow(dead_code))]
    pub fn content<E: StatefulInteractiveElement>(el: E, card: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> E {
        el.hoverable_tooltip(card)
    }
}

