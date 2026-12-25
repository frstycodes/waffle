// Spellcheck in the composer, as Discord's desktop app has it: a red squiggle under a misspelled word, and
// suggestions with Add to Dictionary in the right-click menu. The words come from the OS speller (macOS's
// NSSpellChecker, Windows' ISpellChecker); where there is none, nothing is flagged.
use std::{cell::RefCell, ops::Range};

use super::*;

mod speller;
#[cfg(target_os = "windows")]
mod windows;

/// Whether this OS has a speller to ask.
pub(super) const HAS_SPELLER: bool = cfg!(any(target_os = "macos", target_os = "windows"));

// A squiggle's weight and how far under the word's line it sits.
const SQUIGGLE_THICKNESS: f32 = 1.;
const SQUIGGLE_DROP: f32 = 2.;
// Suggestions the menu offers, as the OS's own menu does.
const SUGGESTIONS: usize = 5;

thread_local! {
    // The last draft checked and what was flagged in it: a redraw that finds the same text asks the speller nothing.
    static CHECKED: RefCell<(String, Vec<Range<usize>>)> = RefCell::default();
    // The language the speller was last told; the outer None before it was told any.
    static LANGUAGE: RefCell<Option<Option<String>>> = RefCell::default();
}

fn forget_checked() {
    CHECKED.with(|checked| *checked.borrow_mut() = Default::default());
}

fn speak(language: Option<&str>) {
    LANGUAGE.with(|told| {
        let mut told = told.borrow_mut();
        if told.as_ref().is_none_or(|told| told.as_deref() != language) {
            speller::use_language(language);
            *told = Some(language.map(str::to_owned));
            forget_checked();
        }
    });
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

// The words of `text`, letters and the apostrophes inside them.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphabetic() || matches!(c, '\'' | '\u{2019}')) {
        match found.last_mut().filter(|word| word.end == at) {
            Some(word) => word.end = at + c.len_utf8(),
            None => found.push(at..at + c.len_utf8()),
        }
    }
    found
}

fn teach(label: &'static str, word: String, change: fn(&str)) -> crate::menu::Entry {
    crate::menu::item(label, move |this, _, cx| {
        change(&word);
        forget_checked();
        this.redraw(crate::part::Column::Main, cx);
    })
    .entry()
}

impl Waffle {
    // The squiggles, painted over the composer's text after it lays out: the field can't underline a range
    // itself, so this reads where each word landed. The word under the caret is left alone while you type it.
    pub(super) fn spelling_squiggles(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        if !self.prefs.extras.spellcheck {
            return None;
        }
        speak(self.prefs.extras.spell_language.as_deref());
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

    // The right-click menu's spelling rows: on a flagged word its suggestions and Add to Dictionary, on one you added
    // Remove from Dictionary. Empty anywhere else.
    pub(super) fn spelling_entries(&self, at: gpui_kit::Point<Pixels>, cx: &App) -> Vec<crate::menu::Entry> {
        use crate::menu::{Entry, item};
        if !self.prefs.extras.spellcheck {
            return Vec::new();
        }
        let state = self.composer.read(cx);
        let text = state.value();
        let tokens: Vec<_> = state.tokens().iter().map(|t| t.range()).collect();
        let holds = |word: &Range<usize>| {
            let (Some(start), Some(end)) = (state.range_to_bounds(&(word.start..word.start)), state.range_to_bounds(&(word.end..word.end))) else { return false };
            start.top() == end.top() && (start.top()..=start.bottom()).contains(&at.y) && (start.left()..=end.left()).contains(&at.x)
        };
        let Some(word) = misspelled(&text, &tokens).into_iter().find(holds) else {
            let added = words(&text).into_iter().find(holds).map(|word| text[word].to_owned()).filter(|word| speller::learned(word));
            return added.into_iter().map(|word| teach("Remove from Dictionary", word, speller::unlearn)).collect();
        };
        let mut entries: Vec<Entry> = speller::suggestions(&text, &word, SUGGESTIONS)
            .into_iter()
            .map(|guess| {
                let range = word.clone();
                item(guess.clone(), move |this, window, cx| this.replace_composer_range(range.clone(), &guess, window, cx)).entry()
            })
            .collect();
        entries.push(teach("Add to Dictionary", text[word].to_owned(), speller::learn));
        entries
    }

    /// Spellcheck's switch, and the languages it can check in.
    pub(super) fn spellcheck_entries(&self) -> Vec<crate::menu::Entry> {
        use crate::menu::{Entry, item, submenu};
        let on = self.prefs.extras.spellcheck;
        let mut out = vec![item("Spellcheck", move |this, _, cx| {
            this.update_prefs(cx, |p| p.extras.spellcheck = !on);
            this.redraw_main(cx);
        }).checked(on).entry()];
        let languages = speller::languages();
        if on && !languages.is_empty() {
            let chosen = self.prefs.extras.spell_language.clone();
            let row = |name: String, code: Option<String>| {
                let is_on = chosen == code;
                item(name, move |this, _, cx| {
                    let code = code.clone();
                    this.update_prefs(cx, |p| p.extras.spell_language = code);
                    this.redraw_main(cx);
                }).radio(is_on).entry()
            };
            let rows = [row("Automatic".into(), None), Entry::Separator].into_iter().chain(languages.into_iter().map(|(code, name)| row(name, Some(code)))).collect();
            out.push(submenu("Languages", rows).entry());
        }
        out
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
    fn a_word_keeps_its_apostrophe() {
        let text = "don't, caf\u{e9} 42x";
        assert_eq!(words(text).into_iter().map(|w| &text[w]).collect::<Vec<_>>(), ["don't", "caf\u{e9}", "x"]);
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
