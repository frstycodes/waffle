// The width the feed's rows build their media and embeds for, so pictures, videos and cards shrink with the column as
// Discord's do instead of running under the panel beside it.
use gpui_kit::{IntoElement, ListState, Styled, WeakEntity, canvas};

use super::{COLUMN, CONTENT_INSET, row::GUTTER};
use crate::{Waffle, part::Column};

// What a row's content column loses of the list's width: its 8px inset each side, its gutters and the avatar column.
// A mention's gutters are 8px wider; its media overhang into them rather than shrinking every row for it.
const ROW_CHROME: f32 = 2. * 8. + 2. * GUTTER + CONTENT_INSET;

// The content column for the list's width as last laid out; before its first layout, the design's column.
pub(super) fn content_width(list: &ListState) -> f32 {
    let width = f32::from(list.viewport_bounds().size.width);
    if width <= 0. {
        return COLUMN;
    }
    (width - ROW_CHROME).max(0.)
}

// The list learns its new width while laying out, after its rows were built for the old one. Drawn after the list,
// this sees the new width; when it differs from what the rows were built for (a panel opened, the window resized),
// the feed builds again. Call it where the rows are built.
pub(super) fn watch(list: &ListState, waffle: WeakEntity<Waffle>) -> impl IntoElement {
    let (list, built) = (list.clone(), content_width(list));
    canvas(
        move |_, _, cx| {
            if content_width(&list) == built {
                return;
            }
            // The feed may be drawn in the call's pop-out window rather than the main column.
            _ = waffle.update(cx, |this, cx| {
                this.redraw(Column::Main, cx);
                this.redraw_call_popout(cx);
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}
