// Spellcheck in the composer, as Discord's desktop app has it: a red squiggle under a misspelled word, and
// suggestions with Add to Dictionary at the top of the right-click menu. The words come from the OS speller
// (macOS's NSSpellChecker); where there is none, nothing is flagged.
use std::{cell::RefCell, ops::Range};

use super::*;

mod speller;

// A squiggle's weight and how far under the word's line it sits.
const SQUIGGLE_THICKNESS: f32 = 1.;
const SQUIGGLE_DROP: f32 = 2.;
// Suggestions the menu offers, as the OS's own menu does.
const SUGGESTIONS: usize = 5;

thread_local! {
    // The last draft checked and what was flagged in it: a redraw that finds the same text asks the speller nothing.
    static CHECKED: RefCell<(String, Vec<Range<usize>>)> = RefCell::default();
}

// The misspelled words of `text` as byte ranges, leaving out what isn't prose: mentions, emoji codes, links,
// commands and code.
fn misspelled(text: &str, tokens: &[Range<usize>]) -> Vec<Range<usize>> {
    CHECKED.with(|checked| {
        let mut checked = checked.borrow_mut();
        if checked.0 != text {
            *checked = (text.to_owned(), speller::misspelled(text));
        }
        checked.1.iter().filter(|word| is_prose(text, word, tokens)).cloned().collect()
    })
}

fn is_prose(text: &str, word: &Range<usize>, tokens: &[Range<usize>]) -> bool {
    let lead = text[..word.start].rsplit(char::is_whitespace).next().unwrap_or_default();
    let chunk = &text[word.start - lead.len()..];
    let chunk = chunk.split(char::is_whitespace).next().unwrap_or_default();
    let in_code = text[..word.start].matches('`').count() % 2 == 1;
    let marked = chunk.starts_with(['@', '#', ':', '/', '<']) || chunk.contains("://") || chunk.contains(['_', '`']);
    let in_token = tokens.iter().any(|t| t.start < word.end && word.start < t.end);
    !(in_code || marked || in_token || text.starts_with('/'))
}

impl Waffle {
    // The squiggles, painted over the composer's text after it lays out: the field can't underline a range
    // itself, so this reads where each word landed. The word under the caret is left alone while you type it.
    pub(super) fn spelling_squiggles(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let composer = self.composer.clone();
        let ink = palette::danger_ink(cx);
        let paint = move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, _: (), window: &mut Window, cx: &mut App| {
            let state = composer.read(cx);
            let caret = state.selected_range();
            let tokens: Vec<_> = state.tokens().iter().map(|t| t.range()).collect();
            let words = misspelled(&state.value(), &tokens);
            let placed: Vec<_> = words
                .into_iter()
                .filter(|word| !(word.start <= caret.end && caret.start <= word.end))
                .filter_map(|word| Some((state.range_to_bounds(&(word.start..word.start))?, state.range_to_bounds(&(word.end..word.end))?)))
                .collect();
            let style = gpui_kit::UnderlineStyle { thickness: px(SQUIGGLE_THICKNESS), color: Some(ink), wavy: true };
            window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                for (start, end) in placed.into_iter().filter(|(start, end)| start.top() == end.top()) {
                    window.paint_underline(point(start.left(), start.bottom() - px(SQUIGGLE_DROP)), end.left() - start.left(), &style);
                }
            });
        };
        Some(gpui_kit::canvas(|_, _, _| {}, paint).absolute().inset_0())
    }

    // The right-click menu's spelling rows when the pointer is on a flagged word: suggestions, Add to Dictionary,
    // then a separator. Empty anywhere else.
    pub(super) fn spelling_entries(&self, at: gpui_kit::Point<Pixels>, cx: &App) -> Vec<crate::menu::Entry> {
        use crate::menu::{Entry, item};
        let state = self.composer.read(cx);
        let text = state.value();
        let tokens: Vec<_> = state.tokens().iter().map(|t| t.range()).collect();
        let under = misspelled(&text, &tokens).into_iter().find(|word| {
            let (Some(start), Some(end)) = (state.range_to_bounds(&(word.start..word.start)), state.range_to_bounds(&(word.end..word.end))) else { return false };
            start.top() == end.top() && (start.top()..=start.bottom()).contains(&at.y) && (start.left()..=end.left()).contains(&at.x)
        });
        let Some(word) = under else { return Vec::new() };
        let mut entries: Vec<Entry> = speller::suggestions(&text, &word, SUGGESTIONS)
            .into_iter()
            .map(|guess| {
                let range = word.clone();
                item(guess.clone(), move |this, window, cx| this.replace_composer_range(range.clone(), &guess, window, cx)).entry()
            })
            .collect();
        let known = text[word.clone()].to_owned();
        entries.push(item("Add to Dictionary", move |this, _, cx| {
            speller::learn(&known);
            CHECKED.with(|checked| checked.borrow_mut().0.clear());
            this.redraw(crate::part::Column::Main, cx);
        }).entry());
        entries.push(Entry::Separator);
        entries
    }

    fn replace_composer_range(&mut self, range: Range<usize>, with: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
            state.replace(with.to_owned(), window, cx);
            state.focus(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flagged(text: &str, word: &str, tokens: &[Range<usize>]) -> bool {
        let at = text.find(word).unwrap();
        is_prose(text, &(at..at + word.len()), tokens)
    }

    #[test]
    fn only_prose_is_checked() {
        assert!(flagged("that was recieved", "recieved", &[]));
        assert!(!flagged("see https://exmaple.com/x", "exmaple", &[]));
        assert!(!flagged("a :partyy: b", "partyy", &[]));
        assert!(!flagged("hi @Ferrus", "Ferrus", &[]));
        assert!(!flagged("hi @Ferrus", "Ferrus", std::slice::from_ref(&(3..10))));
        assert!(!flagged("run `fooo bar` now", "fooo", &[]));
        assert!(flagged("run `x` thenn", "thenn", &[]));
        assert!(!flagged("/shrugg now", "shrugg", &[]));
        assert!(flagged("a plain wrod", "wrod", std::slice::from_ref(&(0..1))));
    }
}
