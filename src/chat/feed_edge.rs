// Where the feed meets the composer: the feed stops at the composer's top edge, so nothing scrolls under it, and its
// last FEED_FADE px fade into the page so the cut isn't a hard line. The typing line sits on that fade. The header
// above ends on a hairline instead.
use gpui_kit::{AnyElement, App, Context, Div, Hsla, IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, div, linear_color_stop, linear_gradient, px};

use crate::{Waffle, illustration::Illustration, palette::{self, Level}, ui};

// How tall the fade is.
const FEED_FADE: f32 = 32.;
// How far above the composer the typing line reaches (its top sits 28px up).
const TYPING_LINE: f32 = 28.;
// What the feed's foot keeps clear, so its last message rests above the typing line and the fade. The line sits on
// the fade, so the two share one band rather than stacking.
pub(crate) const FEED_FOOT: f32 = if FEED_FADE > TYPING_LINE { FEED_FADE } else { TYPING_LINE };

impl Waffle {
    // The open channel's failure state: what happened, and the way to ask again.
    pub(crate) fn feed_failed(&self, channel_id: &str, error: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let id = channel_id.to_owned();
        let retry = ui::Button::retry(SharedString::from(format!("feed-retry-{id}"))).on_click(cx.listener(move |this, _, _, cx| this.retry_feed(&id, cx)));
        ui::Empty::new("failed", Illustration::LoadFailed, "Couldn't load messages", error, cx).child(div().pt_2().child(retry)).into_any_element()
    }

    // `feed` in a box that ends at the composer's top, with the fade along its foot. The composer itself is laid
    // absolutely at the foot of the same box's parent, as before.
    pub(crate) fn feed_above_composer(&self, feed: impl IntoElement, cx: &App) -> Div {
        // In winter the composer's cast stands above it, so the feed ends above them.
        feed_above(feed, self.composer_height.get() + crate::winter::shelf(), palette::surface(Level::Page, cx))
    }
}

// The same edge for any feed over a composer `composer` px tall, fading into `ground`: the thread pane's too.
pub(crate) fn feed_above(feed: impl IntoElement, composer: f32, ground: Hsla) -> Div {
    let fade = div().absolute().left_0().right_0().bottom_0().h(px(FEED_FADE)).bg(linear_gradient(180., linear_color_stop(ground.opacity(0.), 0.), linear_color_stop(ground, 1.)));
    let above = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        // lint-allow(raw-px): the composer's measured height
        .bottom(px(composer))
        .child(feed)
        .child(fade);
    div().relative().flex_1().min_h_0().child(above)
}
