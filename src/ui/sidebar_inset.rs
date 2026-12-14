// shadcn/ui's SidebarInset: the main view as a card set on the app's chrome.
use super::*;
use crate::palette;

// The main view as a card on the app's chrome (the sidebar's fill, or the window's glass): squircled on top, running to the window's foot, set off by a soft shadow.
// Keywords: main frame, inset, page card, content frame, main view, rounded page, chrome, spotify, shadcn
pub struct SidebarInset;

// The chrome between the frame and the window's right edge while no side rail is open.
const EDGE_MARGIN: f32 = 8.;

impl SidebarInset {
    // A column that fills the room it's given; the page's content goes inside, its header stays above on the chrome.
    pub fn new(cx: &App) -> Div {
        let drop = palette::shade(cx).opacity(if dark(cx) { 0.32 } else { 0.07 });
        edge(super::col().relative().flex_1().min_w_0().min_h_0(), top(RADIUS_LG))
            // The feed clips to its own rectangle; this clips what scrolls past the squircled corners.
            .overflow_hidden()
            .bg(palette::surface(palette::Level::Page, cx))
            .shadow(vec![shadow(drop, 0., 0., 18., 0., false)])
            // A dragged column edge beside it lights its side, round the top corner.
            .children(EdgeLight::frame(RADIUS_LG, cx))
    }

    // The inset with the side rail beside it when one is open; with none, the chrome keeps a margin at the
    // window's right edge as well, so the frame sits inside the window rather than running off it.
    pub fn beside(inset: impl IntoElement, rail: Option<AnyElement>) -> Div {
        let shown = if rail.is_some() { 1. } else { 0. };
        Self::beside_sliding(inset, rail, shown)
    }

    // `beside` for a rail that slides in and out: `shown` runs 0 (closed) to 1 (open), and the edge margin gives way
    // as the rail arrives, so it never waits on the slide reaching exactly closed.
    pub fn beside_sliding(inset: impl IntoElement, rail: Option<AnyElement>, shown: f32) -> Div {
        let margin = EDGE_MARGIN * (1. - shown.clamp(0., 1.));
        super::row().items_stretch().flex_1().min_h_0().pr(px(margin)).child(inset).children(rail)
    }
}
