// Where the feed meets the composer: the feed stops at the composer's top edge, so nothing scrolls under it, and its
// last px fade out so the cut isn't a hard line. The typing line sits on that fade.
use gpui_kit::{AnyElement, Context, Div, IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled, div, px};

use crate::{Waffle, illustration::Illustration, ui};

// What the feed's foot keeps clear, so its last message rests above the typing line (28px up) and the fade. The line
// sits on the fade, so the two share one band rather than stacking.
pub(crate) const FEED_FOOT: Pixels = ui::SCROLL_FADE;

impl Waffle {
    // The open channel's failure state: what happened, and the way to ask again.
    pub(crate) fn feed_failed(&self, channel_id: &str, error: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let id = channel_id.to_owned();
        let retry = ui::Button::retry(SharedString::from(format!("feed-retry-{id}"))).on_click(cx.listener(move |this, _, _, cx| this.retry_feed(&id, cx)));
        ui::Empty::new("failed", Illustration::LoadFailed, "Couldn't load messages", error, cx).child(div().pt_2().child(retry)).into_any_element()
    }

    // `feed` in a box that ends at the composer's top, with the fade along its foot. The composer itself is laid
    // absolutely at the foot of the same box's parent, as before.
    pub(crate) fn feed_above_composer(&self, feed: impl IntoElement) -> Div {
        // In winter the composer's cast stands above it, so the feed ends above them.
        feed_above(feed, self.composer_height.get() + crate::winter::shelf())
    }
}

// The same edge for any feed over a composer `composer` px tall: the thread pane's too.
pub(crate) fn feed_above(feed: impl IntoElement, composer: f32) -> Div {
    // lint-allow(raw-px): the composer's measured height
    div().relative().flex_1().min_h_0().child(div().absolute().top_0().left_0().right_0().bottom(px(composer)).child(feed))
}
