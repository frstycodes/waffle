//! The composer: typing, drafts and replies. What it suggests is in suggest.rs, editing a sent message in
//! edit_box.rs.

use crate::*;

pub(crate) mod desk;
pub(crate) mod edit_box;
pub(crate) mod lines;
mod reply_ping;
pub(crate) mod shorthand;
pub(crate) mod suggest;
mod times;
mod typed_emoji;
mod sticker_words;
pub(crate) mod wire;

impl Waffle {
    pub(crate) fn on_composer(&mut self, _: &Entity<ComposerState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => self.on_composer_change(window, cx),
            InputEvent::PressEnter { shift: false, .. } if self.on_command_enter(window, cx) => {}
            InputEvent::PressEnter { shift: false, .. } if self.autocomplete.as_ref().is_some_and(|a| !a.optional) => self.accept_completion(window, cx),
            InputEvent::PressEnter { shift: false, secondary } if self.composing_post() => match secondary {
                true => self.submit(self.hold_up.is_some(), window, cx),
                false => self.composer.update(cx, |state, cx| state.insert("\n", window, cx)),
            },
            InputEvent::PressEnter { shift: true, .. } => lines::after_break(&self.composer.clone(), window, cx),
            InputEvent::PressEnter { shift: false, secondary: false } if lines::leaves_quote(&self.composer, cx) => lines::break_line(&self.composer.clone(), window, cx),
            InputEvent::PressEnter { shift: false, .. } if shorthand::wants_line(&self.composer, cx) => self.composer.update(cx, |state, cx| state.insert("\n", window, cx)),
            InputEvent::PressEnter { shift: false, .. } if self.run_shorthand(window, cx) => {}
            InputEvent::PressEnter { shift: false, .. } => self.submit(self.hold_up.is_some(), window, cx),
            _ => {}
        }
    }
    // A slash command typed out gets the hint bar instead of mention suggestions, and sends no typing.
    pub(crate) fn on_composer_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.command_typed(cx) && self.picture_typed_emoji(&self.composer.clone(), window, cx) {
            // The box says it changed again, now with the picture.
            return;
        }
        let text = self.composer.read(cx).value();
        self.has_draft = !text.trim().is_empty() || !self.pending_files.is_empty();
        self.stash_draft(cx);
        // A post is only words: no commands run in it, and nobody sees it typed.
        let post = self.composing_post();
        if !post {
            self.update_command_picker(&text, cx);
        }
        let command = !post && self.on_command_text(window, cx);
        self.autocomplete = None;
        if !command && !self.command_picker.is_open() {
            self.autocomplete = self.suggest_in(&self.composer, cx).or_else(|| self.suggest_bot_commands(cx)).or_else(|| self.suggest_stickers_for(&text));
            self.ask_members(cx);
        }
        self.hold_up = None;
        self.extras.format_bar = false;
        self.chip_silent(window, cx);
        if !command && !post {
            self.send_typing();
        }
        self.redraw(part::Column::Nav, cx); self.redraw_main(cx);
    }
    pub(crate) fn send_typing(&mut self) {
        let (Some(client), Some(channel)) = (self.client.clone(), self.compose_channel().filter(|c| !crate::discord::is_unmade(&c.id)).cloned()) else { return };
        if !self.has_draft || self.last_typing_sent.is_some_and(|t| t.elapsed() < TYPING_SEND_EVERY) {
            return;
        }
        self.last_typing_sent = Some(Instant::now());
        let id = channel.id.clone();
        discord::runtime().spawn(async move { client.typing(&id).await });
    }
    // A reply to yourself pings nobody, so its mention starts off.
    pub(crate) fn start_reply(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        self.compose_for(&message.channel_id, cx);
        self.reply_ping = self.ping_by_default(&message);
        self.replying = Some(message);
        self.composer.update(cx, |state, cx| state.focus(window, cx));
        self.redraw_main(cx);
    }
    pub(crate) fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        self.autocomplete = None;
        self.replying = None;
        self.redraw_main(cx);
    }
    // Keeps the open channel's composer as its draft.
    pub(crate) fn stash_draft(&mut self, cx: &mut Context<Self>) {
        let Some(channel_id) = self.compose_channel().map(|c| c.id.clone()) else { return };
        let (command, picks) = self.command_draft(cx);
        let draft = drafts::Draft::new(&self.composer.read(cx).content(), self.replying.clone()).with_command(command, picks);
        self.drafts.set(&channel_id, draft);
        self.save_drafts_soon(cx);
    }
    // Puts the open channel's draft back in the composer (or empties it), caret at the end.
    pub(crate) fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.compose_channel().and_then(|c| self.drafts.get(&c.id)).cloned().unwrap_or_default();
        let content = draft.content();
        let end = content.text().len();
        self.has_draft = !content.text().trim().is_empty() || !self.pending_files.is_empty();
        self.composer.update(cx, |state, cx| {
            state.set_value(content, window, cx);
            state.set_selected_range(end..end, cx);
        });
        self.restore_command(draft.command, draft.picks, cx);
        self.replying = draft.reply;
        self.release_queued(cx);
    }
    // Typing rewrites the drafts file at most once per pause.
    pub(crate) fn save_drafts_soon(&mut self, cx: &mut Context<Self>) {
        self.drafts_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAFTS_SAVE_AFTER).await;
            this.update(cx, |this, _| this.drafts.save()).ok();
        }));
    }
    pub(crate) fn accept_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(auto) = self.autocomplete.take() else { return };
        let input = self.composer.clone();
        self.take_completion(&input, &auto, auto.selected, window, cx);
        self.redraw_main(cx);
    }
    // "@silent " typed at the start becomes a chip, as Discord styles the prefix; its wire form is the text itself.
    pub(crate) fn chip_silent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.composer.read(cx).content();
        if content.text().as_ref() != "@silent " || !content.tokens().is_empty() {
            return;
        }
        self.composer.update(cx, |state, cx| complete_mention(state, 0..8, InlineToken::new("@silent", "@silent"), window, cx));
    }
    pub(crate) fn move_suggestion(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(auto) = &mut self.autocomplete else { return };
        auto.step(delta);
        self.autocomplete_scroll.scroll_to_item(auto.scroll_row());
        self.redraw_main(cx);
    }
    /// A picked emoji goes in at the caret, a space after it. The picker keeps the keyboard while it stays open.
    pub(crate) fn compose_emoji(&mut self, emoji: &Emoji, window: &mut Window, cx: &mut Context<Self>) {
        let picking = self.emoji_picker.is_some();
        self.composer.update(cx, |state, cx| {
            let at = state.selected_range();
            suggest::insert_emoji(state, at, emoji, window, cx);
            if !picking {
                state.focus(window, cx);
            }
        });
        self.has_draft = true;
        self.redraw_main(cx);
    }
    // What a field shows, as Discord takes it: names picked elsewhere back to their marks (longest first, so
    // "@Ann Marie" wins over "@Ann"), then `:name:` typed out in full.
    pub(crate) fn to_wire(&self, text: &str) -> String {
        let mut pairs: Vec<_> = self.mention_wire.iter().collect();
        pairs.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
        let text = wire::expand_codes(text, |name| pairs.iter().find(|(shown, _)| shown.strip_prefix(':').and_then(|s| s.strip_suffix(':')) == Some(name)).map(|(_, wire)| (*wire).clone()).or_else(|| self.emoji_named(name)));
        pairs.iter().filter(|(shown, _)| !shown.starts_with(':')).fold(text, |text, (shown, wire)| text.replace(shown.as_str(), wire))
    }
}

/// Wraps the selection in `mark`, or lifts it off; with no selection it opens a pair around the caret. Like
/// Discord, it does nothing in an empty box.
pub(crate) fn toggle_format(input: &Entity<ComposerState>, mark: &'static str, window: &mut Window, cx: &mut gpui_kit::App) {
    input.update(cx, |state, cx| {
        let text = state.value();
        if text.is_empty() {
            return;
        }
        let MarkEdits { edits, selection } = toggle_mark(&text, state.selected_range(), mark);
        for (range, with) in edits {
            state.set_selected_range(range, cx);
            state.replace(with, window, cx);
        }
        state.set_selected_range(selection, cx);
    });
}

// Discord's ⌘/Ctrl+B, I and U toggle these marks around the selection; with Shift, S strikes it.
pub(crate) fn format_mark(key: &str, shift: bool) -> Option<&'static str> {
    match (key, shift) {
        ("b", false) => Some("**"),
        ("i", false) => Some("*"),
        ("u", false) => Some("__"),
        ("s", true) => Some("~~"),
        _ => None,
    }
}

// The edits that toggle `mark` around `selection`, last first so each leaves the ones before it in place,
// and where the selection lands. A mark touching the same character (the `*` inside `**`) isn't this mark.
struct MarkEdits {
    edits: Vec<(std::ops::Range<usize>, &'static str)>,
    selection: std::ops::Range<usize>,
}

fn toggle_mark(text: &str, selection: std::ops::Range<usize>, mark: &'static str) -> MarkEdits {
    let (start, end) = (selection.start, selection.end);
    let lead = mark.chars().next();
    let width = mark.len();
    let marked_before = |at: usize| text[..at].strip_suffix(mark).is_some_and(|rest| rest.chars().next_back() != lead);
    let marked_after = |at: usize| text[at..].strip_prefix(mark).is_some_and(|rest| rest.chars().next() != lead);
    if marked_before(start) && marked_after(end) {
        return MarkEdits { edits: vec![(end..end + width, ""), (start - width..start, "")], selection: start - width..end - width };
    }
    if end - start >= 2 * width && marked_after(start) && marked_before(end) {
        return MarkEdits { edits: vec![(end - width..end, ""), (start..start + width, "")], selection: start..end - 2 * width };
    }
    MarkEdits { edits: vec![(end..end, mark), (start..start, mark)], selection: start + width..end + width }
}

/// Whether `selection` already wears `mark`, so toggling takes it off.
pub(crate) fn mark_on(text: &str, selection: std::ops::Range<usize>, mark: &'static str) -> bool {
    toggle_mark(text, selection, mark).edits.iter().all(|(_, with)| with.is_empty())
}

// The start of every line `selection` touches.
fn line_starts(text: &str, selection: &std::ops::Range<usize>) -> Vec<usize> {
    let first = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
    let last = text[..selection.end].strip_suffix('\n').filter(|_| !selection.is_empty()).map_or(selection.end, str::len);
    std::iter::once(first).chain(text[first..last.max(first)].match_indices('\n').map(|(at, _)| first + at + 1)).collect()
}

pub(crate) fn quoted(text: &str, selection: &std::ops::Range<usize>) -> bool {
    line_starts(text, selection).iter().all(|at| text[*at..].starts_with("> "))
}

/// Quotes every line the selection touches, or takes the quote marks off when they all have one.
pub(crate) fn toggle_quote(input: &Entity<ComposerState>, window: &mut Window, cx: &mut gpui_kit::App) {
    input.update(cx, |state, cx| {
        let (text, selection) = (state.value(), state.selected_range());
        let off = quoted(&text, &selection);
        let starts = line_starts(&text, &selection);
        for at in starts.iter().rev() {
            let range = if off { *at..at + 2 } else { *at..*at };
            state.set_selected_range(range, cx);
            state.replace(if off { "" } else { "> " }, window, cx);
        }
        let grown = starts.len() * 2;
        let after = match off {
            true => selection.start.saturating_sub(2).max(starts[0])..selection.end.saturating_sub(grown),
            false => selection.start + 2..selection.end + grown,
        };
        state.set_selected_range(after, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_takes_every_line_touched() {
        let text = "one\ntwo\nthree";
        assert_eq!(line_starts(text, &(5..6)), [4]);
        assert_eq!(line_starts(text, &(1..9)), [0, 4, 8]);
        assert_eq!(line_starts(text, &(0..4)), [0], "ending at a line's start doesn't touch it");
        assert!(quoted("> one\n> two", &(3..9)));
        assert!(!quoted("> one\ntwo", &(3..8)));
    }

    #[test]
    fn a_worn_mark_shows_as_on() {
        assert!(mark_on("say **hi** now", 6..8, "**"));
        assert!(!mark_on("say **hi** now", 6..8, "*"));
        assert!(!mark_on("say hi now", 4..6, "**"));
    }

    fn apply(text: &str, selection: std::ops::Range<usize>, mark: &'static str) -> (String, String) {
        let MarkEdits { edits, selection } = toggle_mark(text, selection, mark);
        let mut out = text.to_owned();
        for (range, with) in edits {
            out.replace_range(range, with);
        }
        let picked = out[selection].to_owned();
        (out, picked)
    }

    #[test]
    fn marks_wrap_the_selection_and_lift_off_again() {
        assert_eq!(apply("say hi now", 4..6, "**"), ("say **hi** now".into(), "hi".into()));
        assert_eq!(apply("say **hi** now", 6..8, "**"), ("say hi now".into(), "hi".into()));
        assert_eq!(apply("say **hi** now", 4..10, "**"), ("say hi now".into(), "hi".into()));
        assert_eq!(apply("hi", 1..1, "__"), ("h____i".into(), "".into()));
        assert_eq!(apply("h____i", 3..3, "__"), ("hi".into(), "".into()));
    }

    #[test]
    fn italics_inside_bold_is_not_the_bold_mark() {
        assert_eq!(apply("**hi**", 2..4, "*"), ("***hi***".into(), "hi".into()));
        assert_eq!(apply("*hi*", 1..3, "*"), ("hi".into(), "hi".into()));
    }
}
