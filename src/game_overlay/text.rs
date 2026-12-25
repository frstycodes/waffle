//! A message over the game as plain words: no markdown marks, names in place of ids, and spoilers kept shut.

use gpui_kit::App;

use crate::Waffle;

const SPOILER: &str = "[spoiler]";

impl Waffle {
    pub(crate) fn overlay_text(&self, content: &str, cx: &App) -> String {
        plain_message(content, |tag| match tag {
            Tag::User(id) => format!("@{}", self.user_name(id, cx)),
            Tag::Role(id) => self.guilds.iter().flat_map(|g| &g.roles).find(|r| r.id == id).map_or_else(|| "@role".into(), |r| format!("@{}", r.name)),
            Tag::Channel(id) => self.guilds.iter().find_map(|g| g.channel(id)).map_or_else(|| "#channel".into(), |c| format!("#{}", c.name)),
        })
    }
}

enum Tag<'a> {
    User(&'a str),
    Role(&'a str),
    Channel(&'a str),
}

fn plain_message(content: &str, name: impl Fn(Tag) -> String) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = hide_spoilers(content);
    // Discord's angle-bracket tags first: they hold ids no mark can sit in.
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let tail = rest.split_off(open);
        let shown = tail.find('>').and_then(|close| Some((close, tag(&tail[1..close], &name)?)));
        match shown {
            Some((close, text)) => {
                out.push_str(&text);
                rest = tail[close + 1..].to_owned();
            }
            None => {
                out.push('<');
                rest = tail[1..].to_owned();
            }
        }
    }
    out.push_str(&rest);
    for mark in ["```", "**", "__", "~~", "`"] {
        out = out.replace(mark, "");
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// What `||hides||` stays hidden; a pair left open is text.
fn hide_spoilers(content: &str) -> String {
    let parts: Vec<&str> = content.split("||").collect();
    let mut out = String::with_capacity(content.len());
    for (n, part) in parts.iter().enumerate() {
        match n % 2 {
            1 if n + 1 < parts.len() => out.push_str(SPOILER),
            1 => out.push_str(&format!("||{part}")),
            _ => out.push_str(part),
        }
    }
    out
}

// What's inside the angle brackets, as words; None when it isn't one of Discord's tags.
fn tag(inner: &str, name: &impl Fn(Tag) -> String) -> Option<String> {
    let id = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(role) = inner.strip_prefix("@&").filter(|s| id(s)) {
        return Some(name(Tag::Role(role)));
    }
    if let Some(user) = inner.strip_prefix("@!").or_else(|| inner.strip_prefix('@')).filter(|s| id(s)) {
        return Some(name(Tag::User(user)));
    }
    if let Some(channel) = inner.strip_prefix('#').filter(|s| id(s)) {
        return Some(name(Tag::Channel(channel)));
    }
    if let Some(emoji) = inner.strip_prefix("a:").or_else(|| inner.strip_prefix(':')) {
        return emoji.split_once(':').filter(|(_, e)| id(e)).map(|(name, _)| format!(":{name}:"));
    }
    if let Some(time) = inner.strip_prefix("t:") {
        let at = chrono::DateTime::from_timestamp(time.split(':').next()?.parse().ok()?, 0)?;
        return Some(at.with_timezone(&chrono::Local).format(&format!("%b %-d, {}", crate::chat::time_format(false))).to_string());
    }
    (inner.starts_with("https://") || inner.starts_with("http://")).then(|| inner.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(s: &str) -> String {
        plain_message(s, |tag| match tag {
            Tag::User(id) => format!("@user{id}"),
            Tag::Role(id) => format!("@role{id}"),
            Tag::Channel(id) => format!("#chan{id}"),
        })
    }

    #[test]
    fn tags_and_marks_become_words() {
        assert_eq!(plain("**hey** <@12> see <#3> <:wave:55> `now`"), "hey @user12 see #chan3 :wave: now");
        assert_eq!(plain("<@&9> up <a:dance:7>"), "@role9 up :dance:");
        assert_eq!(plain("a < b and c > d"), "a < b and c > d");
    }

    #[test]
    fn a_spoiler_never_shows() {
        assert_eq!(plain("the end: ||he dies|| wow"), "the end: [spoiler] wow");
        assert_eq!(plain("a || b"), "a || b");
    }
}
