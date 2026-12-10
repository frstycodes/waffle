// shadcn/ui's ScrollArea: a list that scrolls, with the kit's scrollbar over it.
#![allow(unused_imports)]
use gpui_kit::*;

use super::*;
use crate::{icons::Glyph, illustration::Illustration, palette};

/// A vertical scroll area moving `list` on `scroll`, with the kit's scrollbar over it. Not `overflow_y_scrollbar`: that
/// tracks a handle of its own, which nothing outside can read.
// Keywords: scrollarea, shadcn
pub struct ScrollArea;

impl ScrollArea {
    /// A vertical scroll area moving `list` on `scroll`, with the kit's scrollbar over it. Not `overflow_y_scrollbar`: that
    /// tracks a handle of its own, which nothing outside can read.
    pub fn new(list: Stateful<Div>, scroll: &gpui_kit::ScrollHandle) -> Div {
        super::scroll_area(list, scroll)
    }

    /// A list that scrolls inside a fixed box, its top and bottom edges fading into `surface` wherever there is
    /// more to scroll to: a short box of rows doesn't look scrollable on its own, and the fade says it is.
    pub fn faded(list: Stateful<Div>, scroll: &gpui_kit::ScrollHandle, fill: Hsla) -> Div {
        super::scroll_fade(list, scroll, fill)
    }

    /// `new` for a virtualized `list` on `state`: the kit's scrollbar over it, no fade at its edges.
    pub fn list(list: impl IntoElement, state: &gpui_kit::ListState) -> Div {
        div().relative().child(list).child(gpui_kit::component::scroll::Scrollbar::vertical(state))
    }

    /// Waffle's scrollbar on top of the kit's theme: a hairline thumb that widens only under the pointer, and a
    /// short hold after the last scroll. The pointer on the bar's strip keeps it shown however long it stays.
    /// The kit rebuilds this on every theme change, so it runs after each (`palette::apply`).
    pub fn install_look(cx: &mut App) {
        use gpui_kit::base::{ScrollbarMotion, ScrollbarTheme};
        let base = gpui_kit::base::Theme::global_mut(cx);
        let kit = base.scrollbar.clone();
        let motion = ScrollbarMotion::default()
            .with_idle(SCROLLBAR_HOLD)
            .with_enter(DUR_PRESS)
            .with_exit(DUR_POP)
            .with_expand(DUR_HOVER)
            .with_entrance(gpui_kit::base::ScrollbarEntrance::Fade)
            .with_thumb_hover_entrance(gpui_kit::base::ScrollbarEntrance::Fade);
        let styles = kit
            .styles()
            .clone()
            .thumb(|t| t.width(SCROLLBAR_THIN).inset(SCROLLBAR_INSET).radius(SCROLLBAR_THIN))
            .thumb_hover(|t| t.width(SCROLLBAR_HOVER).inset(SCROLLBAR_INSET).radius(SCROLLBAR_HOVER))
            .thumb_active(|t| t.width(SCROLLBAR_ACTIVE).inset(SCROLLBAR_INSET).radius(SCROLLBAR_ACTIVE));
        base.scrollbar = ScrollbarTheme::new().with_mode(kit.mode()).with_motion(motion).with_styles(styles);
    }
}

