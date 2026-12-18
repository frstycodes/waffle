// shadcn/ui's Sheet (side="right"): a side panel that slides in over a region's right edge rather than taking its width.
use super::*;
use crate::palette;

// A side panel as a card over the right edge of the region it sits in, sliding and fading in from that edge as it opens; the caller sets it in a `relative` box, or a zero-width slot at the region's right.
// Keywords: sheet, drawer, side panel, slide over, floating panel, overlay panel, narrow window, shadcn
pub struct Sheet;

impl Sheet {
    // The sheet's inset from the region's edges; a caller fitting its width to the region leaves twice this.
    pub const INSET: f32 = 8.;
    // How far it slides in from the right as `reveal` runs 0 (closed) to 1 (open).
    const SLIDE: f32 = 16.;

    pub fn new(id: impl Into<ElementId>, content: impl IntoElement, width: f32, reveal: f32, cx: &App) -> Stateful<Div> {
        div()
            .id(id.into())
            .occlude()
            .absolute()
            .top_2()
            .bottom_2()
            .right(px(Self::INSET - (1. - reveal) * Self::SLIDE))
            .w(px(width))
            .opacity(reveal)
            .squircle(RADIUS_LG)
            .overflow_hidden()
            // Opaque under the content's own fill, which might let what's beneath show through.
            .bg(palette::surface(palette::Level::Page, cx))
            .shadow(shadow_pop(cx))
            .child(content)
    }
}
