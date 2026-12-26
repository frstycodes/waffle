//! What Enter does besides sending: a new line inside an open code block, `s/this/that` on your last message,
//! `+:emoji:` on the newest one.
use gpui_kit::{App, Context, Entity, Window};

use crate::{
    ComposerState, Waffle,
    completion::wire_text,
    discord::{Emoji, Message, perm},
    message_menu::{Facts, MessageAction},
};

/// A `s/find/with` typed as a whole message; `/g` at the end changes every match.
#[derive(Debug, PartialEq)]
struct Swap {
    find: String,
    with: String,
    all: bool,
}

// `\/` is a slash in either part. The text is taken as written, not as a pattern.
fn swap(text: &str) -> Option<Swap> {
    let rest = text.strip_prefix("s/")?;
    let mut parts = vec![String::new()];
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'/') => {
                chars.next();
                parts.last_mut()?.push('/');
            }
            '/' => parts.push(String::new()),
            c => parts.last_mut()?.push(c),
        }
    }
    let all = match parts.get(2..).unwrap_or_default() {
        [] => false,
        [end] if end.is_empty() => false,
        [end] if end == "g" => true,
        _ => return None,
    };
    let with = parts.get(1)?.clone();
    let find = parts.swap_remove(0);
    (!find.is_empty()).then_some(Swap { find, with, all })
}

impl Swap {
    fn on(&self, text: &str) -> Option<String> {
        text.contains(&self.find).then(|| match self.all {
            true => text.replace(&self.find, &self.with),
            false => text.replacen(&self.find, &self.with, 1),
        })
    }
}

// The name in a message that is only `+:name:`.
fn reaction(text: &str) -> Option<&str> {
    let name = text.trim_end().strip_prefix("+:")?.strip_suffix(':')?;
    (!name.is_empty() && !name.contains([':', ' ', '\n'])).then_some(name)
}

/// Whether the caret sits in a ``` block with no end yet.
pub(crate) fn in_open_block(text: &str, caret: usize) -> bool {
    text.get(..caret).is_some_and(|before| before.matches("```").count() % 2 == 1) && !text[caret..].contains("```")
}

/// Whether Enter adds a line rather than sending.
pub(crate) fn wants_line(input: &Entity<ComposerState>, cx: &App) -> bool {
    let state = input.read(cx);
    in_open_block(&state.value(), state.cursor())
}

impl Waffle {
    /// Runs the composer's text when it's a shorthand; false when it's a message to send.
    pub(crate) fn run_shorthand(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.pending_files.is_empty() || self.composer_guard().is_some() {
            return false;
        }
        let text = wire_text(&self.composer.read(cx).content());
        if let Some(swap) = swap(text.trim()) {
            let Some(message) = self.last_editable() else { return false };
            self.clear_composer(window, cx);
            // Nothing found: nothing is sent, as Discord does.
            match swap.on(&message.content) {
                Some(content) if content.trim().is_empty() && message.files.is_empty() && message.media_files.is_empty() => self.run_message_action(MessageAction::Delete, &message, false, window, cx),
                Some(content) => self.save_edit(message, content.trim().to_owned(), cx),
                None => {}
            }
            return true;
        }
        let shown = self.composer.read(cx).value();
        let Some(emoji) = reaction(&shown).and_then(|name| self.emoji_suggestions(name).into_iter().find(|m| m.name == name)) else { return false };
        if !self.react_to_newest(emoji.emoji, cx) {
            return false;
        }
        self.clear_composer(window, cx);
        true
    }

    fn last_editable(&self) -> Option<Message> {
        let mine = Facts { mine: true, ..Default::default() };
        let feed = self.feeds.get(&self.compose_channel()?.id)?;
        feed.messages.iter().rev().find(|m| m.author.id == self.my_id() && MessageAction::Edit.allowed(m, &mine)).cloned()
    }

    /// Empties the box and its draft; what's attached and replied to stays.
    pub(crate) fn clear_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        self.has_draft = !self.pending_files.is_empty();
        self.stash_draft(cx);
        self.redraw_main(cx);
    }

    /// Reacts to the newest message here; false where you can't.
    pub(crate) fn react_to_newest(&mut self, emoji: Emoji, cx: &mut Context<Self>) -> bool {
        let Some(channel) = self.compose_channel() else { return false };
        if self.guild_id.is_some() && !self.can_in(&channel.id, perm::ADD_REACTIONS) {
            return false;
        }
        let newest = self.feeds.get(&channel.id).and_then(|f| f.messages.iter().rev().find(|m| m.state == crate::discord::SendState::Sent)).cloned();
        let Some(newest) = newest else { return false };
        let had = newest.reactions.iter().any(|r| r.me && r.emoji == emoji);
        if !had {
            self.toggle_reaction(&newest, emoji, cx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swap_changes_the_first_match_or_all() {
        assert_eq!(swap("s/teh/the").unwrap().on("teh teh").as_deref(), Some("the teh"));
        assert_eq!(swap("s/teh/the/g").unwrap().on("teh teh").as_deref(), Some("the the"));
        assert_eq!(swap(r"s/a\/b/c").unwrap().on("a/b").as_deref(), Some("c"));
        assert_eq!(swap("s/x/").unwrap().on("xy").as_deref(), Some("y"));
        assert_eq!(swap("s/zz/a").unwrap().on("hi"), None);
        for text in ["s/x", "s//a", "s/a/b/c/d", "s/a/b/x", "so/what/now"] {
            assert_eq!(swap(text), None, "{text}");
        }
    }

    #[test]
    fn only_a_lone_code_reacts() {
        assert_eq!(reaction("+:wave: "), Some("wave"));
        assert_eq!(reaction("+:wave"), None);
        assert_eq!(reaction("hey +:wave:"), None);
        assert_eq!(reaction("+:a b:"), None);
    }

    #[test]
    fn enter_stays_in_an_open_block() {
        assert!(in_open_block("```rust\nfn", 10));
        assert!(!in_open_block("```rust\nfn\n```", 14));
        assert!(!in_open_block("```rust\nfn\n```", 9), "it already has its end");
        assert!(!in_open_block("hello", 5));
    }
}
