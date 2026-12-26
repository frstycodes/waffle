//! New lines and indents as you write: a quote goes on to the next line, and code moves in and out by two spaces.
use std::ops::Range;

use gpui_kit::{App, Context, Entity, Window};

use super::line_starts;
use crate::{ComposerState, Waffle};

const INDENT: &str = "  ";
const QUOTE: &str = "> ";

/// What a new line asked for at the caret does.
#[derive(Debug, PartialEq)]
enum Break {
    Plain,
    // The quote's mark leads the next line too.
    Quote,
    // An empty quote line: its mark goes, and the quote ends.
    Leave(Range<usize>),
}

fn at_caret(text: &str, caret: usize) -> Break {
    let start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
    let end = text[caret..].find('\n').map_or(text.len(), |at| caret + at);
    let line = &text[start..end];
    match () {
        _ if text[..start].matches("```").count() % 2 == 1 || !text[start..caret].starts_with(QUOTE) => Break::Plain,
        _ if line.trim_end() == QUOTE.trim_end() => Break::Leave(start..end),
        _ => Break::Quote,
    }
}

/// Whether plain Enter ends a quote here instead of sending: an empty quote line under other words.
pub(crate) fn leaves_quote(input: &Entity<ComposerState>, cx: &App) -> bool {
    let state = input.read(cx);
    let text = state.value();
    matches!(at_caret(&text, state.cursor()), Break::Leave(line) if !text[..line.start].trim().is_empty())
}

/// Adds a line at the caret, or ends the quote it's in.
pub(crate) fn break_line(input: &Entity<ComposerState>, window: &mut Window, cx: &mut App) {
    input.update(cx, |state, cx| match at_caret(&state.value(), state.selected_range().start) {
        Break::Plain => state.replace("\n", window, cx),
        Break::Quote => state.replace(format!("\n{QUOTE}"), window, cx),
        Break::Leave(line) => {
            state.set_selected_range(line, cx);
            state.replace("", window, cx);
        }
    });
}

/// After Shift+Enter put its own line in: carries the quote over to it, or ends it.
pub(crate) fn after_break(input: &Entity<ComposerState>, window: &mut Window, cx: &mut App) {
    input.update(cx, |state, cx| {
        let (text, caret) = (state.value(), state.cursor());
        let Some(before) = text.get(..caret).and_then(|before| before.strip_suffix('\n')) else { return };
        match at_caret(before, before.len()) {
            Break::Plain => {}
            Break::Quote => state.replace(QUOTE, window, cx),
            Break::Leave(line) => {
                state.set_selected_range(line.start..caret, cx);
                state.replace("", window, cx);
            }
        }
    });
}

// How much of `line`'s start Shift+Tab takes.
fn lead(line: &str) -> usize {
    line.bytes().take(INDENT.len()).take_while(|b| *b == b' ').count()
}

/// Tab in a code block: in by two spaces at the caret, or each line of a selection; `back` out by two. False outside
/// one.
pub(crate) fn indent(input: &Entity<ComposerState>, back: bool, window: &mut Window, cx: &mut App) -> bool {
    let state = input.read(cx);
    let (text, selection) = (state.value(), state.selected_range());
    if text[..selection.start].matches("```").count() % 2 == 0 {
        return false;
    }
    input.update(cx, |state, cx| {
        if !back && selection.is_empty() {
            return state.replace(INDENT, window, cx);
        }
        let (mut first, mut whole) = (0isize, 0isize);
        let lines = line_starts(&text, &selection);
        let top = lines.first().copied().unwrap_or_default();
        for at in lines.into_iter().rev() {
            let (range, with, moved) = match back {
                true => (at..at + lead(&text[at..]), "", -(lead(&text[at..]) as isize)),
                false => (at..at, INDENT, INDENT.len() as isize),
            };
            state.set_selected_range(range, cx);
            state.replace(with, window, cx);
            (first, whole) = (moved, whole + moved);
        }
        let start = selection.start.saturating_add_signed(first).max(top);
        state.set_selected_range(start..selection.end.saturating_add_signed(whole).max(start), cx);
    });
    true
}

impl Waffle {
    /// Tab and Shift+Tab in the composer, once nothing open wants them.
    pub(crate) fn indent_composer(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        indent(&self.composer.clone(), back, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_goes_on_until_a_line_of_it_is_empty() {
        assert_eq!(at_caret("> hello", 7), Break::Quote);
        assert_eq!(at_caret("> hello\n> ", 10), Break::Leave(8..10));
        assert_eq!(at_caret("hello", 5), Break::Plain);
        assert_eq!(at_caret("> hello", 0), Break::Plain, "a line put before the mark isn't in the quote");
        assert_eq!(at_caret("```\n> hello", 11), Break::Plain, "code");
    }

    #[test]
    fn shift_tab_takes_at_most_one_step() {
        assert_eq!(["    a", "  a", " a", "a", ""].map(lead), [2, 2, 1, 0, 0]);
    }
}
