// The emoji grid as the lines a virtualized list draws: with every server you're in there can be thousands of
// pictures, and only the ones on screen are built and fetched.
use gpui_kit::{ListAlignment, ListState};

use super::{keys::COLUMNS, *};

const OVERDRAW: f32 = 120.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Line {
    Head(usize),
    // Up to a row of cells of a section, from this one.
    Cells(usize, usize),
}

// `sizes`: how many emoji each section holds.
pub(super) fn lines(sizes: &[usize]) -> Vec<Line> {
    sizes.iter().enumerate().flat_map(|(section, &n)| std::iter::once(Line::Head(section)).chain((0..n).step_by(COLUMNS).map(move |from| Line::Cells(section, from)))).collect()
}

// The line a section starts at.
pub(super) fn head_line(sizes: &[usize], section: usize) -> usize {
    sizes[..section.min(sizes.len())].iter().map(|n| 1 + n.div_ceil(COLUMNS)).sum()
}

// The section whose lines hold `line`.
pub(super) fn section_at(sizes: &[usize], line: usize) -> usize {
    (0..sizes.len()).rev().find(|&s| head_line(sizes, s) <= line).unwrap_or(0)
}

// The grid's scroll, starting over when what it lists changes.
pub(super) struct EmojiScroll {
    pub(super) list: ListState,
    query: SharedString,
    sizes: Vec<usize>,
}

impl Default for EmojiScroll {
    fn default() -> Self {
        Self { list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)), query: SharedString::default(), sizes: Vec::new() }
    }
}

impl EmojiScroll {
    pub(super) fn settle(&mut self, query: &str, sizes: &[usize]) -> ListState {
        if self.query != query || self.sizes != sizes {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines(sizes).len());
            // A favorite added above keeps your place; a search starts at the top.
            if self.query == query {
                self.list.scroll_to(top);
            }
            (self.query, self.sizes) = (query.to_owned().into(), sizes.to_vec());
        }
        self.list.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_break_into_rows_under_their_heads() {
        let sizes = [COLUMNS + 1, 0, 3];
        assert_eq!(lines(&sizes), [Line::Head(0), Line::Cells(0, 0), Line::Cells(0, COLUMNS), Line::Head(1), Line::Head(2), Line::Cells(2, 0)]);
        assert_eq!((head_line(&sizes, 0), head_line(&sizes, 1), head_line(&sizes, 2)), (0, 3, 4));
        assert_eq!([0, 2, 3, 5].map(|line| section_at(&sizes, line)), [0, 0, 1, 2]);
    }
}
