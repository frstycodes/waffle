//! Message text as Discord sends it, back into text you can edit: each mention, channel, emoji becomes the chip
//! the composer would have put there, so saving it writes the same mark again.
use crate::{InlineToken, InputContent, Waffle};

/// `text` with every `<…>` mark `name` knows shown by its name; the rest stays as written.
pub(crate) fn content_of(text: &str, name: impl Fn(&str) -> Option<String>) -> InputContent {
    let mut shown = String::new();
    let mut chips = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        shown.push_str(&rest[..open]);
        rest = &rest[open..];
        let mark = rest.find('>').map(|end| &rest[..=end]);
        match mark.and_then(|m| Some((m, name(m).filter(|n| !n.is_empty())?))) {
            Some((mark, label)) => {
                chips.push((shown.len()..shown.len() + label.len(), InlineToken::new(mark.to_owned(), label.clone())));
                shown.push_str(&label);
                rest = &rest[mark.len()..];
            }
            None => {
                shown.push('<');
                rest = &rest[1..];
            }
        }
    }
    shown.push_str(rest);
    chips.into_iter().try_fold(InputContent::new(shown), |content, (range, chip)| content.with_token(range, chip)).unwrap_or_else(|_| InputContent::new(text.to_owned()))
}

/// `<:name:id>` or `<a:name:id>` as `:name:`.
pub(crate) fn emoji_name(mark: &str) -> Option<String> {
    let inner = mark.strip_prefix("<a:").or_else(|| mark.strip_prefix("<:"))?.strip_suffix('>')?;
    let (name, id) = inner.split_once(':')?;
    let plain = !name.is_empty() && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| format!(":{name}:"))
}

/// `text` with each `:name:` that `find` knows swapped for what it gives, outside code and outside marks already
/// written (`<:name:id>`).
pub(crate) fn expand_codes(text: &str, find: impl Fn(&str) -> Option<String>) -> String {
    let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+');
    crate::chat::outside_code(text, |plain| {
        let mut out = String::with_capacity(plain.len());
        let mut rest = plain;
        while let Some(at) = rest.find(':') {
            let (before, from) = rest.split_at(at);
            out.push_str(before);
            let name = from[1..].split(':').next().unwrap_or_default();
            let whole = from.len() > name.len() + 1 && !name.is_empty() && name.chars().all(named);
            let in_mark = out.ends_with('<') || out.ends_with("<a");
            match find(name).filter(|_| whole && !in_mark) {
                Some(found) => {
                    out.push_str(&found);
                    rest = &from[name.len() + 2..];
                }
                // A mark goes out whole, so its second colon opens nothing.
                None if in_mark && whole => {
                    out.push_str(&from[..name.len() + 2]);
                    rest = &from[name.len() + 2..];
                }
                None => {
                    out.push(':');
                    rest = &from[1..];
                }
            }
        }
        out.push_str(rest);
        out
    })
}

impl Waffle {
    /// The emoji a typed `:name:` means here, as it goes out: this server's, then Unicode's.
    pub(crate) fn emoji_named(&self, name: &str) -> Option<String> {
        let own = self.guilds.iter().filter(|g| Some(&g.id) == self.guild_id.as_ref() || self.my_account.premium).flat_map(|g| &g.emojis).find(|e| e.name == name);
        own.map(super::suggest::emoji_wire).or_else(|| emojis::get_by_shortcode(name).map(|e| e.as_str().to_owned()))
    }

    /// A sent message's text, ready to edit.
    pub(crate) fn editable(&self, text: &str, cx: &gpui_kit::App) -> InputContent {
        let users = self.known_users(cx);
        let guild = self.guild();
        content_of(text, |mark| {
            if let Some(emoji) = emoji_name(mark) {
                return Some(emoji);
            }
            let inner = mark.strip_prefix('<')?.strip_suffix('>')?;
            if let Some(id) = inner.strip_prefix("@&") {
                return guild?.roles.iter().find(|r| r.id == id).map(|r| format!("@{}", r.name));
            }
            if let Some(id) = inner.strip_prefix('@') {
                let id = id.strip_prefix('!').unwrap_or(id);
                return users.iter().find(|u| u.id == id).map(|u| format!("@{}", u.name));
            }
            let id = inner.strip_prefix('#')?;
            guild?.channels.iter().chain(&guild?.threads).find(|c| c.id == id).map(|c| format!("#{}", c.name))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_come_back_as_chips_that_write_the_same_text() {
        let text = "hi <@1>, see <#2> <:wave:33> and a<b <@9>";
        let content = content_of(text, |mark| match mark {
            "<@1>" => Some("@Ferris".into()),
            "<#2>" => Some("#general".into()),
            mark => emoji_name(mark),
        });
        assert_eq!(content.text().as_ref(), "hi @Ferris, see #general :wave: and a<b <@9>");
        assert_eq!(content.tokens().len(), 3);
        assert_eq!(crate::completion::wire_text(&content), text);
    }

    #[test]
    fn a_typed_code_becomes_its_emoji_outside_code_and_marks() {
        let find = |name: &str| (name == "wave").then(|| "W".to_owned());
        assert_eq!(expand_codes("hi :wave:, 12:30:45 :nope: `:wave:`", find), "hi W, 12:30:45 :nope: `:wave:`");
        assert_eq!(expand_codes("<:wave:12> <a:wave:3>:wave:", find), "<:wave:12> <a:wave:3>W");
        assert_eq!(expand_codes(":wave", find), ":wave");
    }

    #[test]
    fn only_a_real_emoji_mark_is_one() {
        assert_eq!(emoji_name("<a:dance:12>").as_deref(), Some(":dance:"));
        assert_eq!(emoji_name("<:dance:x>"), None);
        assert_eq!(emoji_name("<https://a:b>"), None);
    }
}
