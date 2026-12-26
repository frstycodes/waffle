// The arrow keys over a picker's grid: rows of `columns` cells in one or more sections, one cell picked at a time while
// the search field keeps the keyboard.
use std::rc::Rc;

use gpui_kit::{Context, Div, InteractiveElement, KeyDownEvent, Pixels, ScrollHandle, SharedString, Window, component::input as text, px};

use crate::Waffle;

// The gap kept between a revealed cell and the edge it was past.
const REVEAL_ROOM: f32 = 8.;

// The picked cell, for the search it was picked in: another search starts over.
#[derive(Default)]
pub(crate) struct GridCursor {
    query: SharedString,
    at: Option<(usize, usize)>,
}

impl GridCursor {
    // The picked cell of `sections` (how many cells each holds). A search opens on its first result; the full grid on none.
    pub(crate) fn settle(&mut self, query: &str, sections: &[usize]) -> Option<(usize, usize)> {
        if self.query != query {
            self.query = query.to_owned().into();
            self.at = None;
        }
        self.at = self.at.filter(|&(section, cell)| sections.get(section).is_some_and(|&n| cell < n));
        if self.at.is_none() && !query.is_empty() {
            self.at = first(sections);
        }
        self.at
    }

    pub(crate) fn at(&self) -> Option<(usize, usize)> {
        self.at
    }

    // Picks `cell`; true when that's a change.
    pub(crate) fn pick(&mut self, cell: (usize, usize)) -> bool {
        self.at.replace(cell) != Some(cell)
    }
}

fn first(sections: &[usize]) -> Option<(usize, usize)> {
    sections.iter().position(|&n| n > 0).map(|section| (section, 0))
}

// Where an arrow goes from `at`, across section breaks, keeping the column where the next row has it. The first press
// lands on the first cell; at either end it stays.
pub(crate) fn step(sections: &[usize], columns: usize, at: Option<(usize, usize)>, key: &str) -> Option<(usize, usize)> {
    let Some((section, cell)) = at else { return first(sections) };
    let here = *sections.get(section)?;
    let next = || (section + 1..sections.len()).find(|&s| sections[s] > 0);
    let before = || (0..section).rev().find(|&s| sections[s] > 0);
    let (row, column) = (cell / columns, cell % columns);
    let last_row = here.saturating_sub(1) / columns;
    let to = match key {
        "right" if cell + 1 < here => Some((section, cell + 1)),
        "right" => next().map(|s| (s, 0)),
        "left" if cell > 0 => Some((section, cell - 1)),
        "left" => before().map(|s| (s, sections[s] - 1)),
        "down" if row < last_row => Some((section, (cell + columns).min(here - 1))),
        "down" => next().map(|s| (s, column.min(sections[s] - 1))),
        "up" if row > 0 => Some((section, cell - columns)),
        "up" => before().map(|s| (s, ((sections[s] - 1) / columns * columns + column).min(sections[s] - 1))),
        _ => return None,
    };
    to.or(at)
}

// The same over uneven columns, as GIFs lie: each cell's column (of two) and top. Sideways goes to the cell beside it.
pub(crate) fn step_columns(places: &[(usize, f32)], at: Option<usize>, key: &str) -> Option<usize> {
    if places.is_empty() {
        return None;
    }
    let Some(at) = at else { return Some(0) };
    let &(column, top) = places.get(at)?;
    let of = |wanted: usize| places.iter().enumerate().filter(move |(_, (c, _))| *c == wanted);
    let nearest = |wanted: usize| of(wanted).min_by(|(_, a), (_, b)| (a.1 - top).abs().total_cmp(&(b.1 - top).abs()));
    let below = |wanted: usize| of(wanted).find(|(_, p)| p.1 > top);
    let above = |wanted: usize| of(wanted).rfind(|(_, p)| p.1 < top);
    let to = match (key, column) {
        ("down", _) => below(column),
        ("up", _) => above(column),
        ("right", 0) => nearest(1),
        ("right", _) => below(0),
        ("left", 0) => above(1),
        ("left", _) => nearest(0),
        _ => return None,
    };
    Some(to.map_or(at, |(i, _)| i))
}

// Hears the arrows, which the search field would take for its caret, and Enter, over all of a picker's `content`.
// `on_key` gets "up", "down", "left", "right" or "enter" and whether Shift is down, and says whether it was its key.
pub(crate) fn grid_keys(content: Div, on_key: impl Fn(&mut Waffle, &str, bool, &mut Window, &mut Context<Waffle>) -> bool + 'static, cx: &mut Context<Waffle>) -> Div {
    let on_key = Rc::new(on_key);
    let arrow = |key: &'static str| {
        let on_key = on_key.clone();
        move |this: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>| {
            if on_key(this, key, false, window, cx) {
                cx.stop_propagation();
            }
        }
    };
    let (left, right, up, down) = (arrow("left"), arrow("right"), arrow("up"), arrow("down"));
    content
        .capture_action(cx.listener(move |this, _: &text::MoveLeft, window, cx| left(this, window, cx)))
        .capture_action(cx.listener(move |this, _: &text::MoveRight, window, cx| right(this, window, cx)))
        .capture_action(cx.listener(move |this, _: &text::MoveUp, window, cx| up(this, window, cx)))
        .capture_action(cx.listener(move |this, _: &text::MoveDown, window, cx| down(this, window, cx)))
        .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
            let key = e.keystroke.key.as_str();
            if matches!(key, "enter" | "up" | "down") && on_key(this, key, e.keystroke.modifiers.shift, window, cx) {
                cx.stop_propagation();
            }
        }))
}

// Scrolls just enough to show what lies from `top` to `bottom`, both as laid out before any scrolling.
pub(crate) fn reveal(scroll: &ScrollHandle, top: Pixels, bottom: Pixels) {
    let (view, mut offset, room) = (scroll.bounds(), scroll.offset(), px(REVEAL_ROOM));
    let y = if top + offset.y < view.top() + room {
        view.top() + room - top
    } else if bottom + offset.y > view.bottom() - room {
        view.bottom() - room - bottom
    } else {
        return;
    };
    offset.y = y.max(-scroll.max_offset().y).min(Pixels::ZERO);
    scroll.set_offset(offset);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_cross_sections_and_keep_their_column() {
        let sections = [5, 0, 12, 3];
        let go = |at, key| step(&sections, 9, at, key);
        assert_eq!(go(None, "down"), Some((0, 0)));
        assert_eq!(go(Some((0, 4)), "right"), Some((2, 0)), "over the empty section");
        assert_eq!(go(Some((2, 0)), "left"), Some((0, 4)));
        assert_eq!(go(Some((0, 3)), "down"), Some((2, 3)));
        assert_eq!(go(Some((2, 7)), "down"), Some((2, 11)), "a short last row takes its end");
        assert_eq!(go(Some((2, 11)), "down"), Some((3, 2)));
        assert_eq!(go(Some((3, 1)), "up"), Some((2, 10)));
        assert_eq!(go(Some((3, 2)), "down"), Some((3, 2)), "nothing further");
        assert_eq!(go(Some((0, 0)), "up"), Some((0, 0)));
        assert_eq!(go(Some((0, 0)), "a"), None);
        assert_eq!(step(&[0, 0], 9, None, "down"), None);
    }

    #[test]
    fn a_search_opens_on_its_first_result_and_the_full_grid_on_none() {
        let mut cursor = GridCursor::default();
        assert_eq!(cursor.settle("", &[4, 9]), None);
        assert!(cursor.pick((1, 2)) && !cursor.pick((1, 2)));
        assert_eq!(cursor.settle("", &[4, 9]), Some((1, 2)));
        assert_eq!(cursor.settle("wa", &[0, 3]), Some((1, 0)));
        assert_eq!(cursor.settle("waf", &[0, 0]), None);
    }

    #[test]
    fn arrows_cross_uneven_columns_to_the_cell_beside() {
        // Left: 0 (tall), 2. Right: 1, 3, 4.
        let places = [(0, 0.), (1, 0.), (0, 200.), (1, 90.), (1, 180.)];
        let go = |at, key| step_columns(&places, at, key);
        assert_eq!(go(None, "down"), Some(0));
        assert_eq!(go(Some(0), "down"), Some(2));
        assert_eq!(go(Some(2), "down"), Some(2), "nothing further");
        assert_eq!(go(Some(2), "right"), Some(4), "the nearest, not the next");
        assert_eq!(go(Some(4), "left"), Some(2));
        assert_eq!(go(Some(1), "right"), Some(2), "on to the next row");
        assert_eq!(go(Some(2), "left"), Some(4), "back to the one before");
        assert_eq!(go(Some(4), "up"), Some(3));
        assert_eq!(go(Some(0), "a"), None);
        assert_eq!(step_columns(&[], None, "down"), None);
    }
}
