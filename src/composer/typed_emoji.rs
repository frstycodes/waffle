//! A server emoji typed out in full, `:name:`: its picture takes the words' place as the last colon goes in.
use std::ops::Range;

use gpui_kit::{Context, Entity, Window};

use super::suggest::emoji_wire;
use crate::{
    ComposerState, InlineToken, Waffle,
    discord::{Emoji, perm},
    settings::proto::picks::Pick,
};

/// The `:name:` that ends at the caret, outside code.
fn finished(text: &str, caret: usize) -> Option<(Range<usize>, &str)> {
    let before = text.get(..caret)?.strip_suffix(':')?;
    let start = before.rfind(':')?;
    let name = &before[start + 1..];
    let named = name.len() >= 2 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let lead = &before[..start];
    let apart = !lead.ends_with(|c: char| c.is_alphanumeric() || c == '<');
    let line = &lead[lead.rfind('\n').map_or(0, |at| at + 1)..];
    let code = lead.matches("```").count() % 2 == 1 || line.matches('`').count() % 2 == 1;
    (named && apart && !code).then_some((start..caret, name))
}

impl Waffle {
    /// Swaps a typed-out emoji you can send here for its picture. False when the caret isn't after one.
    pub(crate) fn picture_typed_emoji(&self, input: &Entity<ComposerState>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.account_settings.pick(Pick::LivePreview) == 0 {
            return false;
        }
        let state = input.read(cx);
        let text = state.value();
        let Some((range, name)) = finished(&text, state.cursor()) else { return false };
        if state.tokens().iter().any(|t| t.range().start < range.end && range.start < t.range().end) {
            return false;
        }
        let Some(emoji) = self.sendable_emoji(name) else { return false };
        input.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
            state.replace_with_token(InlineToken::new(emoji_wire(&emoji), format!(":{}:", emoji.name)), window, cx).is_ok()
        })
    }

    // This server's first, then your others' where they may be used.
    fn sendable_emoji(&self, name: &str) -> Option<Emoji> {
        let here = self.guild();
        let away = self.my_account.premium && self.external_allowed(perm::USE_EXTERNAL_EMOJIS);
        let named = |g: &crate::discord::Guild| g.emojis.iter().find(|e| e.name == name && !g.unavailable_emojis.iter().any(|id| Some(id) == e.id.as_ref())).cloned();
        here.and_then(named).or_else(|| self.guilds.iter().filter(|_| away).find_map(named))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_end(text: &str) -> Option<&str> {
        finished(text, text.len()).map(|(_, name)| name)
    }

    #[test]
    fn the_last_colon_finishes_a_name() {
        assert_eq!(finished("hi :wave_hi: there", 12), Some((3..12, "wave_hi")));
        assert_eq!(at_end(":a:"), None, "one letter is a smiley's or a time's");
        assert_eq!(at_end("at 10:30:"), None);
        assert_eq!(at_end(":not a name:"), None);
        assert_eq!(at_end("<:wave:"), None, "an emoji pasted as its tag");
        assert_eq!(at_end(":wave"), None);
    }

    #[test]
    fn code_keeps_its_words() {
        assert_eq!(at_end("`:wave:"), None);
        assert_eq!(at_end("```\n:wave:"), None);
        assert_eq!(at_end("`a` :wave:"), Some("wave"));
    }
}
