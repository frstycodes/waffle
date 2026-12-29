// Where the feed meets the composer. A glass composer has the feed run under it to the window's foot, padded so its last
// message still rests above. A solid one ends the feed at its top edge, the last px fading out so the cut isn't a hard
// line, and the typing line sits on that fade.
use gpui_kit::{AnyElement, Context, Div, IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement as _, Styled, div, px};

use crate::{Waffle, illustration::Illustration, ui};

// What the feed's foot keeps clear, so its last message rests above the typing line (28px up) and the fade. The line
// sits on the fade, so the two share one band rather than stacking.
pub(crate) const FEED_FOOT: Pixels = ui::SCROLL_FADE;

// What a list running under a glass composer `composer` px tall keeps clear at its foot; just the fade when the composer
// is solid, since the list then ends above it.
pub(crate) fn feed_foot(composer: f32) -> Pixels {
    FEED_FOOT + covered(composer)
}

// How much of the feed's own height the composer lies over.
fn covered(composer: f32) -> Pixels {
    // lint-allow(raw-px): the composer's measured height
    if ui::glass_on() { px(composer) } else { Pixels::ZERO }
}

// A list's scrollbar, ending at the composer's top edge whether or not the list does.
pub(crate) fn scrollbar(state: &gpui_kit::ListState, composer: f32) -> Div {
    div().absolute().top_0().left_0().right_0().bottom(covered(composer)).child(gpui_kit::component::scroll::Scrollbar::vertical(state))
}

// `feed` over the composer's box, its list padded by `feed_foot`.
pub(crate) fn feed_under(feed: impl IntoElement, composer: f32) -> Div {
    match ui::glass_on() {
        true => div().relative().flex_1().min_h_0().child(div().absolute().inset_0().child(feed)),
        false => feed_above(feed, composer),
    }
}

impl Waffle {
    // The main composer's height with what stands on it: in winter its cast, so the feed ends above them.
    pub(crate) fn composer_space(&self) -> f32 {
        self.composer_height.get() + crate::winter::shelf()
    }

    // How much of the open feed's view the composer covers.
    pub(crate) fn feed_covered(&self) -> Pixels {
        covered(self.composer_space())
    }

    // The open feed, under the composer when that is glass.
    pub(crate) fn feed_under_composer(&self, feed: impl IntoElement) -> Div {
        feed_under(feed, self.composer_space())
    }

    // The open channel's failure state: what happened, and the way to ask again.
    pub(crate) fn feed_failed(&self, channel_id: &str, error: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let id = channel_id.to_owned();
        let retry = ui::Button::retry(SharedString::from(format!("feed-retry-{id}"))).on_click(cx.listener(move |this, _, _, cx| this.retry_feed(&id, cx)));
        ui::Empty::new("failed", Illustration::LoadFailed, "Couldn't load messages", error, cx).child(div().pt_2().child(retry)).into_any_element()
    }

    // `feed` in a box that ends at the composer's top, with the fade along its foot. The composer itself is laid
    // absolutely at the foot of the same box's parent, as before.
    pub(crate) fn feed_above_composer(&self, feed: impl IntoElement) -> Div {
        feed_above(feed, self.composer_space())
    }
}

// The same edge for any feed over a composer `composer` px tall: the thread pane's too.
pub(crate) fn feed_above(feed: impl IntoElement, composer: f32) -> Div {
    // lint-allow(raw-px): the composer's measured height
    div().relative().flex_1().min_h_0().child(div().absolute().top_0().left_0().right_0().bottom(px(composer)).child(feed))
}
