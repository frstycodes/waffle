// A card with a colour bar down its left edge, as Discord draws a rich embed or an app's container.
use super::*;
use crate::palette;

// The bar's width; a caller pads its content this much further from the left edge.
pub const CARD_BAR: f32 = 4.;
// The bar side's corners: tight, so the bar reads as a straight stripe rather than a crescent.
const BAR_RADIUS: f32 = RADIUS_XS;
// Wide enough to hold both left corners, so the bar takes the card's corner shape.
const STRIP: f32 = 2. * BAR_RADIUS;

// A held card (a rich embed, an app's container) with `bar` as its own left CARD_BAR px, following the card's corners
// like a CSS inset shadow; its left corners are tight and its right ones large. Content goes in a column; the caller
// pads it. `bar` fully transparent draws no bar.
// Keywords: embed, rich message, accent bar, colour stripe, colour bar, left border, container, callout, quote card
pub fn bar_card(bar: Hsla, cx: &App) -> Div {
    let cut = CARD_BAR / STRIP;
    let strip = edge(div(), left(BAR_RADIUS - 1.))
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(STRIP))
        .bg(gpui_kit::linear_gradient(90., gpui_kit::linear_color_stop(bar, cut), gpui_kit::linear_color_stop(bar.opacity(0.), cut + 0.02)));
    let corners = Corners { top_left: px(BAR_RADIUS), bottom_left: px(BAR_RADIUS), top_right: px(RADIUS_LG), bottom_right: px(RADIUS_LG) };
    edge(super::col().relative(), corners)
        .bg(palette::surface(palette::Level::Sidebar, cx))
        .border_1()
        .border_color(palette::line(cx))
        .child(strip)
}
