use gpui_kit::{App, Div, InteractiveElement, IntoElement, ParentElement, Styled, div, prelude::*, px};

use super::prelude::*;

// The pill a list's selected item shows on the list's left edge, as a server does on the rail: full beside the
// selected one, a short one under the pointer. `item` is the row or tile; the edge is 8px left of it.
// Keywords: selection pill, rail pill, active indicator, left edge bar, selected marker, server pill
pub fn edge_pill(item: impl IntoElement, selected: bool, cx: &App) -> Div {
    let pill = div().w_1().rounded_r_sm().bg(palette::strong(cx)).h(px(if selected { PILL_SELECTED } else { 0. })).when(!selected, |p| p.group_hover(GROUP, |p| p.h(px(PILL_HOVER))));
    div().relative().group(GROUP).child(item).child(super::row().absolute().top_0().bottom_0().left_neg_2().child(pill))
}

// The rail's lengths: selected, and under the pointer.
const PILL_SELECTED: f32 = 36.;
const PILL_HOVER: f32 = 20.;
const GROUP: &str = "edge-pill";
