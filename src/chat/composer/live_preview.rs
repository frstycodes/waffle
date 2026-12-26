//! Markdown taking its look in the text box as you type, its marks left in place but dimmed. Only the drawing
//! changes: the words, the caret and what's sent stay as typed. The box draws every run in one font and size, so
//! code keeps the interface font and a heading is only heavier.
use std::ops::Range;

use gpui_kit::{Entity, component::input::TextDecoration};

use super::*;
use crate::{ComposerState, settings::proto::picks::Pick};

// Longer drafts stay plain: they go out as a file, which has no markdown, and every key would read them again.
const MOST: usize = 8_000;
// What code, chips, addresses and escaped marks read as, so nothing pairs up inside them.
const HIDDEN: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Bold,
    Italic,
    Underline,
    Strike,
    Spoiler,
    Code,
    CodeBlock,
    Link,
    // A quote's words, or small text's.
    Quiet,
    // The marks themselves.
    Mark,
}

impl Look {
    fn style(self, cx: &App) -> HighlightStyle {
        let plain = HighlightStyle::default();
        match self {
            // The box wraps at the regular weight's width: Semibold runs under 2% wider, which its margin takes in.
            Look::Bold => HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..plain },
            Look::Italic => HighlightStyle { font_style: Some(gpui_kit::FontStyle::Italic), ..plain },
            Look::Underline => HighlightStyle { underline: Some(gpui_kit::UnderlineStyle { thickness: ui::HAIRLINE, ..Default::default() }), ..plain },
            Look::Strike => HighlightStyle { strikethrough: Some(gpui_kit::StrikethroughStyle { thickness: ui::HAIRLINE, ..Default::default() }), ..plain },
            Look::Spoiler | Look::Code => HighlightStyle { background_color: Some(palette::selected(cx)), ..plain },
            Look::CodeBlock | Look::Quiet => HighlightStyle { color: Some(palette::muted(cx)), ..plain },
            Look::Link => HighlightStyle { color: Some(palette::link(cx)), ..plain },
            Look::Mark => HighlightStyle { color: Some(palette::faint(cx)), ..plain },
        }
    }
}

// How each stretch of `text` looks, by byte range; a later one wins where two set the same thing. `chips` are the
// mentions and emoji standing in it.
fn looks(text: &str, chips: &[Range<usize>]) -> Vec<(Range<usize>, Look)> {
    if text.len() > MOST {
        return Vec::new();
    }
    let mut found = Found { bytes: text.as_bytes().to_vec(), look_runs: Vec::new(), mark_runs: Vec::new() };
    chips.iter().for_each(|chip| found.hide(chip));
    let code = found.code(text);
    found.links(text, &code);
    found.escapes();
    found.lines(text);
    found.pairs(0..text.len());
    let Found { look_runs, mark_runs, .. } = found;
    look_runs.into_iter().chain(mark_runs.into_iter().map(|mark| (mark, Look::Mark))).filter(|(range, _)| !range.is_empty()).collect()
}

struct Found {
    // The text with what can't hold marks hidden, byte for byte.
    bytes: Vec<u8>,
    // lint-allow(unbounded-growth): built afresh for each text and dropped with it, at most a run per mark in MOST bytes
    look_runs: Vec<(Range<usize>, Look)>,
    // lint-allow(unbounded-growth): built afresh for each text and dropped with it, at most a run per mark in MOST bytes
    mark_runs: Vec<Range<usize>>,
}

impl Found {
    fn hide(&mut self, range: &Range<usize>) {
        if let Some(bytes) = self.bytes.get_mut(range.clone()) {
            bytes.iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = HIDDEN);
        }
    }

    // `whole` between marks of `len` bytes at each end.
    fn wrapped(&mut self, whole: &Range<usize>, len: usize, look: Look) {
        self.mark_runs.extend([whole.start..whole.start + len, whole.end - len..whole.end]);
        self.look_runs.push((whole.start + len..whole.end - len, look));
    }

    fn escaped(&self, at: usize) -> bool {
        self.bytes[..at].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1
    }

    fn code(&mut self, text: &str) -> Vec<Range<usize>> {
        let (mut spans, mut at) = (Vec::new(), 0);
        while let Some(open) = self.bytes[at..].iter().position(|&b| b == b'`').map(|i| at + i) {
            if self.escaped(open) {
                at = open + 1;
                continue;
            }
            let len = backtick_run(&text[open..]);
            let Some(end) = closing_run(text, open + len, len) else {
                at = open + len;
                continue;
            };
            self.look_runs.push((open..end, if len < 3 { Look::Code } else { Look::CodeBlock }));
            self.mark_runs.extend([open..open + len, end - len..end]);
            self.hide(&(open..end));
            spans.push(open..end);
            at = end;
        }
        spans
    }

    fn links(&mut self, text: &str, code: &[Range<usize>]) {
        for (link, bare) in wire::links_in(text) {
            if code.iter().any(|span| span.start < link.end && link.start < span.end) {
                continue;
            }
            // `[words](address)`: only the words are read, and they may hold marks of their own.
            if let Some(address) = text[link.clone()].rfind("](").filter(|_| !bare && text[link.start..].starts_with('[')).map(|i| link.start + i) {
                self.look_runs.push((link.start + 1..address, Look::Link));
                self.mark_runs.extend([link.start..link.start + 1, address..link.end]);
                self.hide(&(address..link.end));
                continue;
            }
            match bare {
                true => self.look_runs.push((link.clone(), Look::Link)),
                false => self.wrapped(&link, 1, Look::Link),
            }
            self.hide(&link);
        }
    }

    // `\*` is a star, and its backslash goes.
    fn escapes(&mut self) {
        let mut at = 0;
        while at + 1 < self.bytes.len() {
            if self.bytes[at] == b'\\' && self.bytes[at + 1].is_ascii_punctuation() {
                self.mark_runs.push(at..at + 1);
                self.hide(&(at..at + 2));
                at += 1;
            }
            at += 1;
        }
    }

    // What a line's first characters make of it: quotes, headings and small text.
    fn lines(&mut self, text: &str) {
        let mut start = 0;
        while start < text.len() {
            let end = self.bytes[start..].iter().position(|&b| b == b'\n').map_or(text.len(), |i| start + i);
            let leads = |bytes: &[u8], at: usize, mark: &str| bytes[at..end].starts_with(mark.as_bytes());
            if leads(&self.bytes, start, ">>> ") {
                self.mark_runs.push(start..start + 4);
                self.look_runs.push((start + 4..text.len(), Look::Quiet));
                return;
            }
            let mut words = start;
            if leads(&self.bytes, start, "> ") {
                self.mark_runs.push(start..start + 2);
                self.look_runs.push((start + 2..end, Look::Quiet));
                words += 2;
            }
            let lead = [("# ", Look::Bold), ("## ", Look::Bold), ("### ", Look::Bold), ("-# ", Look::Quiet)].into_iter().find(|(mark, _)| leads(&self.bytes, words, mark));
            if let Some((mark, look)) = lead {
                self.mark_runs.push(words..words + mark.len());
                self.look_runs.push((words + mark.len()..end, look));
            }
            start = end + 1;
        }
    }

    fn run(&self, at: usize, end: usize) -> usize {
        self.bytes[at..end].iter().take_while(|&&b| b == self.bytes[at]).count()
    }

    // The marks that open and close around words, and those inside them.
    fn pairs(&mut self, part: Range<usize>) {
        let mut at = part.start;
        while at < part.end {
            let mark = self.bytes[at];
            if !matches!(mark, b'*' | b'_' | b'~' | b'|') {
                at += 1;
                continue;
            }
            let len = self.run(at, part.end);
            let made: &[Look] = match (mark, len) {
                (b'*' | b'_', 1) => &[Look::Italic],
                (b'*', 2) => &[Look::Bold],
                (b'_', 2) => &[Look::Underline],
                (b'*', 3) => &[Look::Bold, Look::Italic],
                (b'_', 3) => &[Look::Underline, Look::Italic],
                (b'~', 2) => &[Look::Strike],
                (b'|', 2) => &[Look::Spoiler],
                _ => &[],
            };
            let close = if made.is_empty() { None } else { self.close(at, len, part.clone()) };
            let Some(close) = close else {
                at += len;
                continue;
            };
            let inner = at + len..close;
            self.mark_runs.extend([at..at + len, close..close + len]);
            self.look_runs.extend(made.iter().map(|&look| (inner.clone(), look)));
            self.pairs(inner);
            at = close + len;
        }
    }

    // Where the marks opened at `open` close, if they do.
    fn close(&self, open: usize, len: usize, part: Range<usize>) -> Option<usize> {
        let (bytes, mark) = (&self.bytes, self.bytes[open]);
        let hugs = matches!(mark, b'*' | b'~') || (mark, len) == (b'_', 1);
        // One underscore inside a word is only an underscore: snake_case.
        let in_word = |at: Option<usize>| (mark, len) == (b'_', 1) && at.and_then(|at| bytes.get(at)).is_some_and(|b| b.is_ascii_alphanumeric() || !b.is_ascii());
        let from = open + len;
        if (hugs && bytes[from..part.end].first().is_none_or(u8::is_ascii_whitespace)) || in_word(open.checked_sub(1)) {
            return None;
        }
        let mut at = from;
        while at < part.end {
            // A blank line ends a paragraph, and what was open in it; a spoiler covers as many as it likes.
            if bytes[at] == b'\n' && (mark == b'_' && len == 2 || mark != b'|' && bytes[at + 1..part.end].first() == Some(&b'\n')) {
                return None;
            }
            if bytes[at] != mark {
                at += 1;
                continue;
            }
            let run = self.run(at, part.end);
            // Three close one or two as well: `**bold *both***`.
            let closes = run == len || (run == 3 && len < 3 && matches!(mark, b'*' | b'_'));
            let end = at + run;
            let blank = bytes[from..at].iter().all(u8::is_ascii_whitespace);
            if closes && !blank && !(hugs && bytes[at - 1].is_ascii_whitespace()) && !in_word(Some(end)) {
                return Some(end - len);
            }
            at = end;
        }
        None
    }
}

/// Keeps `composer`'s markdown drawn as it's written. The box says when anything about it changed, the caret
/// included; only new text, the switch or the theme styles it again.
pub(crate) fn follow(composer: &Entity<ComposerState>, cx: &mut Context<Waffle>) {
    let mut drawn = None;
    let mut kept: Vec<TextDecoration> = Vec::new();
    cx.observe(composer, move |this, composer, cx| {
        let on = this.account_settings.pick(Pick::LivePreview) != 0;
        let state = composer.read(cx);
        let now = Some((state.value(), state.tokens().len(), on, [palette::faint(cx), palette::muted(cx), palette::link(cx), palette::selected(cx)]));
        // The same words put back afresh lose what they wore.
        if drawn == now && state.decorations() == kept {
            return;
        }
        drawn = now;
        let tokens = state.tokens();
        // An app's command is a form, its options boxed: nothing in it is a message yet.
        let form = tokens.iter().any(|t| crate::command_picker::is_option_token(t.token()) || crate::command_picker::is_end_token(t.token()));
        let found = match on && !form {
            true => looks(&state.value(), &tokens.iter().map(|t| t.range()).collect::<Vec<_>>()),
            false => Vec::new(),
        };
        kept = found.into_iter().map(|(range, look)| TextDecoration::new(range, look.style(cx))).collect();
        composer.update(cx, |state, cx| state.set_decorations(kept.clone(), cx));
    })
    // lint-allow(detached-task): the observer ends with the text box it watches
    .detach();
    // lint-allow(waffle-notify): the text box alone, not Waffle, so the observer above draws what it already holds
    composer.update(cx, |_, cx| cx.notify());
}

impl Waffle {
    /// The switch or the theme changed: every text box looks at itself again.
    pub(crate) fn refresh_live_preview(&self, cx: &mut Context<Self>) {
        let boxes = [Some(&self.composer), self.compose_slot.as_ref().map(|slot| &slot.composer), self.editing.as_ref().map(|edit| &edit.input)];
        for input in boxes.into_iter().flatten().cloned().collect::<Vec<_>>() {
            // lint-allow(global-notify): the text box alone, not Waffle
            input.update(cx, |_, cx| cx.notify());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each styled stretch as its words and look, the marks left out.
    fn words(text: &str) -> Vec<(&str, Look)> {
        looks(text, &[]).into_iter().filter(|(_, look)| *look != Look::Mark).map(|(range, look)| (&text[range], look)).collect()
    }

    fn marks(text: &str) -> Vec<&str> {
        looks(text, &[]).into_iter().filter(|(_, look)| *look == Look::Mark).map(|(range, _)| &text[range]).collect()
    }

    #[test]
    fn marks_style_the_words_between_them() {
        assert_eq!(words("**a** *b* _c_ __d__ ~~e~~ ||f||"), [("a", Look::Bold), ("b", Look::Italic), ("c", Look::Italic), ("d", Look::Underline), ("e", Look::Strike), ("f", Look::Spoiler)]);
        assert_eq!(marks("say **hi**"), ["**", "**"]);
        assert_eq!(words("***both***"), [("both", Look::Bold), ("both", Look::Italic)]);
    }

    #[test]
    fn marks_nest() {
        assert_eq!(words("**bold *both***"), [("bold *both*", Look::Bold), ("both", Look::Italic)]);
        assert_eq!(words("*a **b** c*"), [("a **b** c", Look::Italic), ("b", Look::Bold)]);
        assert_eq!(words("||~~é~~||"), [("~~é~~", Look::Spoiler), ("é", Look::Strike)]);
    }

    #[test]
    fn unclosed_or_loose_marks_are_only_characters() {
        for text in ["**bold", "2 * 3 * 4", "snake_case_name", "****", "||||", "~~ ~~", "**a\n\nb**", "`code", "", "*", "a_"] {
            assert!(looks(text, &[]).is_empty(), "{text}");
        }
    }

    #[test]
    fn nothing_is_read_inside_code_chips_or_addresses() {
        assert_eq!(words("`**a**` b"), [("`**a**`", Look::Code)]);
        assert_eq!(words("```rs\nlet a = *b* * c;\n```"), [("```rs\nlet a = *b* * c;\n```", Look::CodeBlock)]);
        assert_eq!(words("https://example.com/a_b_c"), [("https://example.com/a_b_c", Look::Link)]);
        assert!(looks("@_a_", std::slice::from_ref(&(0..4))).is_empty());
        // A chip still stands inside bold words.
        assert_eq!(looks("**@a**", std::slice::from_ref(&(2..4)))[0], (2..4, Look::Bold));
    }

    #[test]
    fn a_worded_link_dims_its_address() {
        assert_eq!(words("[the **docs**](https://example.com)"), [("the **docs**", Look::Link), ("docs", Look::Bold)]);
        assert!(marks("[docs](https://example.com)").contains(&"](https://example.com)"));
    }

    #[test]
    fn an_escaped_mark_is_a_character() {
        assert!(words(r"\*a* and \`b`").is_empty());
        assert_eq!(marks(r"\*a"), [r"\"]);
        assert_eq!(words(r"\\*a*"), [("a", Look::Italic)]);
    }

    #[test]
    fn lines_take_their_look_from_how_they_start() {
        assert_eq!(words("# Big\n-# small\nplain"), [("Big", Look::Bold), ("small", Look::Quiet)]);
        assert_eq!(words("> said\nnot"), [("said", Look::Quiet)]);
        assert_eq!(words("> # Big"), [("# Big", Look::Quiet), ("Big", Look::Bold)]);
        assert_eq!(words(">>> all\nof it"), [("all\nof it", Look::Quiet)]);
        assert!(words("#tag").is_empty());
        assert_eq!(words("```\n# no\n```"), [("```\n# no\n```", Look::CodeBlock)]);
    }

    #[test]
    fn a_file_sized_draft_stays_plain() {
        assert!(looks(&"**a** ".repeat(MOST), &[]).is_empty());
    }
}
