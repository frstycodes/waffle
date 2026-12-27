// shadcn/ui's ScrollArea: a list that scrolls, with the kit's scrollbar over it.
#![allow(unused_imports)]
use gpui_kit::*;

use super::{control::part, *};
use crate::{icons::Glyph, illustration::Illustration, palette};

/// A vertical scroll area with the kit's scrollbar over it, its content fading out at the top and bottom edges
/// wherever there is more to scroll to. The fade is a mask, so it holds over any ground, glass included.
// Keywords: scrollarea, shadcn, scroll fade, edge fade, mask
pub struct ScrollArea;

impl ScrollArea {
    /// A vertical scroll area moving `list` on `scroll`, with the kit's scrollbar over it. Not `overflow_y_scrollbar`: that
    /// tracks a handle of its own, which nothing outside can read.
    pub fn new(list: Stateful<Div>, scroll: &gpui_kit::ScrollHandle) -> Div {
        super::scroll_area(list, scroll)
    }

    /// A list that scrolls inside a box as tall as its rows, until a parent or a `max_h` stops it.
    pub fn faded(list: Stateful<Div>, scroll: &gpui_kit::ScrollHandle) -> Div {
        super::scroll_box(list, scroll)
    }

    /// `faded` for a caller with no state to keep a handle in: the handle lives in the window, keyed by `id`.
    /// The default for any box of rows (a popover's list, a dialog's group, a panel) that may hold more than fits.
    /// Size it like a div: `.flex_1()` or a `max_h` on the result or on `list`.
    pub fn fading(id: impl Into<ElementId>, list: Div) -> FadingScroll {
        FadingScroll { id: id.into(), list, style: StyleRefinement::default() }
    }

    /// `new` for a virtualized `list` on `state`, with the kit's scrollbar over it.
    pub fn list(list: impl IntoElement + Styled, state: &gpui_kit::ListState) -> Div {
        div().relative().child(list.scroll_fade(SCROLL_FADE)).child(gpui_kit::component::scroll::Scrollbar::vertical(state))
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


/// `ScrollArea::fading`'s element: it resolves its scroll handle when it renders, so callers need no window.
#[derive(IntoElement)]
pub struct FadingScroll {
    id: ElementId,
    list: Div,
    style: StyleRefinement,
}

impl Styled for FadingScroll {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FadingScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window.use_keyed_state(part(&self.id, "scroll"), cx, |_, _| gpui_kit::ScrollHandle::new()).read(cx).clone();
        let mut area = super::scroll_box(self.list.id(self.id), &scroll);
        area.style().refine(&self.style);
        area
    }
}
