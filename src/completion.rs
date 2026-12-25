// Finishing what the composer's typed query started: a mention chip or a text completion swapped in for the
// query that ends the draft, and the draft rewritten the way Discord takes it.
use std::ops::Range;

use gpui_kit::{Context, Window};

use crate::{ComposerState, InlineToken, InputContent, command_picker};

// Swaps the text in `range` for a mention chip, then a space, leaving the caret after both.
pub(crate) fn complete_mention(state: &mut ComposerState, range: Range<usize>, chip: InlineToken, window: &mut Window, cx: &mut Context<ComposerState>) {
    if state.value().get(range.clone()).is_none() {
        return;
    }
    let spaced = state.value()[range.end..].starts_with(' ');
    state.set_selected_range(range, cx);
    if state.replace_with_token(chip, window, cx).is_ok() {
        after_space(state, spaced, window, cx);
    }
}

// Replaces the text in `range` with `text` and a space.
pub(crate) fn complete_text(state: &mut ComposerState, range: Range<usize>, text: &str, window: &mut Window, cx: &mut Context<ComposerState>) {
    if state.value().get(range.clone()).is_none() {
        return;
    }
    let spaced = state.value()[range.end..].starts_with(' ');
    state.set_selected_range(range, cx);
    // `replace` swaps out the selection; `insert` would add at the caret and leave the typed code behind.
    state.replace(text.to_owned(), window, cx);
    after_space(state, spaced, window, cx);
}

// The caret goes past a space already there; else one is typed.
fn after_space(state: &mut ComposerState, spaced: bool, window: &mut Window, cx: &mut Context<ComposerState>) {
    if !spaced {
        return state.insert(" ", window, cx);
    }
    let at = state.cursor() + 1;
    state.set_selected_range(at..at, cx);
}

// The draft as Discord takes it: each mention chip becomes its `<@id>` / `<#id>`, kept as the token's id.
// A slash command's end chip is the space it shows.
pub(crate) fn wire_text(content: &InputContent) -> String {
    let mut text = content.text().to_string();
    for span in content.tokens().iter().rev() {
        let token = span.token();
        let wire = if command_picker::is_end_token(token) { token.text() } else { token.id() };
        text.replace_range(span.range(), wire);
    }
    text
}
