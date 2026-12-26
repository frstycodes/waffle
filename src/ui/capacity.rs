// How full a room is: who's in it over how many fit.
use gpui_kit::{App, Div, FontWeight, ParentElement, SharedString, Styled, div, prelude::FluentBuilder as _};

use super::{ICON_XS, Icon, RADIUS_XS, Squircle, TEXT_XS};
use crate::{icons::Glyph, palette};

// Two joined cells, how many are in and how many fit ("03" "05"), as on a voice channel with a user limit; `video`
// leads the count with a camera, where cameras set the limit.
// Keywords: capacity, user limit, occupancy, count of max, seats, full, x of y, voice channel limit
pub fn capacity(count: u32, limit: u32, video: bool, cx: &App) -> Div {
    let cell = |text: String| div().px_1().child(SharedString::from(text));
    let count = cell(two_digits(count)).bg(palette::hover(cx)).flex().items_center().gap_0p5().when(video, |c| c.child(Icon::new(Glyph::Video).size(ICON_XS)));
    super::row()
        .flex_none()
        .overflow_hidden()
        .squircle(RADIUS_XS)
        .text_size(TEXT_XS)
        .font_weight(FontWeight::MEDIUM)
        .font_features(super::tabular())
        .text_color(palette::muted(cx))
        .child(count)
        .child(cell(two_digits(limit)).bg(palette::selected(cx)))
}

// Both cells keep one width up to 99.
fn two_digits(n: u32) -> String {
    format!("{n:02}")
}
