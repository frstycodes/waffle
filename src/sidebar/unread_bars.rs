// The bars over the channel list and the rail that say something unread sits past an edge, and take you to it.
use gpui_kit::{AnyElement, Context, ScrollHandle, prelude::*, px};

use crate::{
    Waffle,
    icons::Glyph,
    part::Column,
    quiet_mentions::Tally,
    ui::{self, Icon},
};

// The room left past a row it scrolls to.
const PADDING: f32 = 32.;

// An unread or mentioned row, where it sits down its list.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    pub(super) top: f32,
    pub(super) height: f32,
    pub(super) mentions: Tally,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bar {
    // The mentions past that edge; 0 when the nearest row holds none.
    mentions: Tally,
    // How far down the list a click scrolls.
    to: f32,
}

// The bars for the top and bottom edges of a list showing `view`; none while any marked row can be seen.
pub(super) fn bars(marks: &[Mark], (from, to): (f32, f32)) -> [Option<Bar>; 2] {
    if to <= from || marks.iter().any(|m| m.top + m.height > from && m.top < to) {
        return [None, None];
    }
    let (above, below): (Vec<&Mark>, Vec<&Mark>) = marks.iter().partition(|m| m.top < from);
    let mentions = |nearest: &Mark, side: &[&Mark]| if nearest.mentions.total() > 0 { side.iter().map(|m| m.mentions).sum() } else { Tally::default() };
    let up = above.iter().max_by(|a, b| a.top.total_cmp(&b.top)).map(|m| Bar { mentions: mentions(m, &above), to: (m.top - PADDING).max(0.) });
    let down = below.iter().min_by(|a, b| a.top.total_cmp(&b.top)).map(|m| Bar { mentions: mentions(m, &below), to: m.top + m.height + PADDING - (to - from) });
    [up, down]
}

// The bar at the top (`up`) or foot of the list on `scroll`. The rail's has only room for one word.
pub(super) fn bar(bar: Bar, up: bool, rail: bool, scroll: &ScrollHandle, cx: &mut Context<Waffle>) -> AnyElement {
    let label = match (rail, bar.mentions.total() > 0) {
        (true, _) => "NEW",
        (false, true) => "New Mentions",
        (false, false) => "New Unreads",
    };
    let id = match (rail, up) {
        (false, true) => "unreads-above",
        (false, false) => "unreads-below",
        (true, true) => "rail-unreads-above",
        (true, false) => "rail-unreads-below",
    };
    let scroll = scroll.clone();
    let button = ui::Button::new(id)
        .variant(ui::ButtonVariant::Ghost)
        .size(ui::ButtonSize::Sm)
        .when(!rail, |b| b.child(Icon::new(if up { Glyph::ArrowUp } else { Glyph::ArrowDown }).size(ui::ICON_SM)))
        .child(label)
        .children(bar.mentions.badge().filter(|_| !rail))
        .on_click(cx.listener(move |this, _, _, cx| {
            let at = scroll.offset();
            // lint-allow(raw-px): the offset is where the row sits in the list
            scroll.set_offset(gpui_kit::point(at.x, px(-bar.to.max(0.))));
            this.redraw(Column::Nav, cx);
        }));
    ui::row()
        .absolute()
        .left_0()
        .right_0()
        .justify_center()
        .map(|r| if up { r.top_2() } else { r.bottom_2() })
        .child(ui::toolbar(gpui_kit::SharedString::from(format!("{id}-bar")), cx).child(button))
        .into_any_element()
}

// Both bars over `list`, which scrolls on `scroll`.
pub(super) fn over(list: impl IntoElement, marks: &[Mark], rail: bool, scroll: &ScrollHandle, cx: &mut Context<Waffle>) -> AnyElement {
    let from = -f32::from(scroll.offset().y);
    let [up, down] = bars(marks, (from, from + f32::from(scroll.bounds().size.height)));
    ui::col()
        .relative()
        .min_h_0()
        .flex_1()
        .w_full()
        .child(list)
        .children(up.map(|b| bar(b, true, rail, scroll, cx)))
        .children(down.map(|b| bar(b, false, rail, scroll, cx)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(top: f32, mentions: u32) -> Mark {
        Mark { top, height: 32., mentions: Tally::loud(mentions) }
    }

    #[test]
    fn a_bar_shows_only_while_nothing_unread_is_in_view() {
        let view = (500., 900.);
        assert_eq!(bars(&[mark(100., 0), mark(600., 0), mark(2000., 3)], view), [None, None]);
        assert_eq!(bars(&[], view), [None, None]);
        assert_eq!(bars(&[mark(100., 0)], (0., 0.)), [None, None], "not laid out yet");
    }

    #[test]
    fn it_goes_to_the_nearest_row_and_counts_its_side_s_mentions() {
        let [up, down] = bars(&[mark(40., 2), mark(300., 1), mark(1000., 0), mark(1500., 4)], (500., 900.));
        assert_eq!(up, Some(Bar { mentions: Tally::loud(3), to: 268. }));
        assert_eq!(down, Some(Bar { mentions: Tally::default(), to: 1000. + 32. + 32. - 400. }), "the nearest is a plain unread");
        assert_eq!(bars(&[mark(10., 1)], (500., 900.))[0], Some(Bar { mentions: Tally::loud(1), to: 0. }));
    }
}
