// Discord's wire text (`<@id>`, `<#id>`, `<t:…>`, `</name:id>`, `<id:customize>`, emoji) read into the markdown the
// transcript draws: each token becomes a `waffle://` link that `pills.rs` draws and routes.
use std::collections::HashMap;

use crate::{icons::Glyph, link_preview::{self, DiscordLink}};

use super::{file_chip, masked_links, format::emoji_image, markdown::{STEAM, next_link}, times};

// How many digits a phone number has.
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 5..=15;

// A server's own pages, as `<id:…>` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Guide,
    Browse,
    Customize,
    LinkedRoles,
}

impl Page {
    pub(super) fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "guide" | "home" => Page::Guide,
            "browse" => Page::Browse,
            "customize" => Page::Customize,
            "linked-roles" => Page::LinkedRoles,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            Page::Guide => "guide",
            Page::Browse => "browse",
            Page::Customize => "customize",
            Page::LinkedRoles => "linked-roles",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Page::Guide => "Server Guide",
            Page::Browse => "Browse Channels",
            Page::Customize => "Channels & Roles",
            Page::LinkedRoles => "Linked Roles",
        }
    }

    // The glyphs the same pages wear in the channel list.
    pub(super) fn glyph(self) -> Glyph {
        match self {
            Page::Guide => Glyph::Signature,
            Page::Browse | Page::Customize => Glyph::Search,
            Page::LinkedRoles => Glyph::Link,
        }
    }
}

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Role(&'a str),
    User(&'a str),
    Channel(&'a str),
    Time(i64, char),
    // Animated, its name, its id.
    Emoji(bool, &'a str, &'a str),
    Command(&'a str, &'a str),
    Page(Page),
    // The page, for one linked role.
    LinkedRole(&'a str),
    // Its server (0 for Discord's own) and its id.
    Sound(&'a str, &'a str),
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

// The token `text` opens with and its length, `<` and `>` included. Anything else that starts with `<` is just text.
fn token(text: &str) -> Option<(Token<'_>, usize)> {
    let end = text.find('>')?;
    let inner = text.get(1..end)?;
    let found = if let Some(id) = inner.strip_prefix("@&") {
        is_id(id).then_some(Token::Role(id))
    } else if let Some(id) = inner.strip_prefix("@!").or_else(|| inner.strip_prefix('@')) {
        is_id(id).then_some(Token::User(id))
    } else if let Some(id) = inner.strip_prefix('#') {
        is_id(id).then_some(Token::Channel(id))
    } else if let Some(stamp) = inner.strip_prefix("t:") {
        times::parse(stamp).map(|(secs, style)| Token::Time(secs, style))
    } else if let Some(page) = inner.strip_prefix("id:") {
        page.strip_prefix("linked-roles:").filter(|id| is_id(id)).map(Token::LinkedRole).or_else(|| Page::parse(page).map(Token::Page))
    } else if let Some(sound) = inner.strip_prefix("sound:") {
        sound.split_once(':').filter(|(guild, id)| is_id(guild) && is_id(id)).map(|(guild, id)| Token::Sound(guild, id))
    } else if let Some(command) = inner.strip_prefix('/') {
        command.rsplit_once(':').filter(|(name, id)| is_id(id) && !name.is_empty() && !name.contains(['\n', '<'])).map(|(name, id)| Token::Command(name, id))
    } else {
        let (animated, rest) = inner.strip_prefix("a:").map_or((false, inner.strip_prefix(':')), |rest| (true, Some(rest)));
        let word = |name: &&str| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        rest.and_then(|rest| rest.split_once(':')).filter(|(name, id)| word(name) && is_id(id)).map(|(name, id)| Token::Emoji(animated, name, id))
    };
    found.map(|token| (token, end + 1))
}

// How a channel's mention draws: its glyph, and whether we may open it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChannelMark {
    pub(crate) glyph: Glyph,
    pub(crate) open: bool,
}

// What a mention's id stands for here.
pub(super) struct Lookup<'a> {
    pub(super) names: &'a HashMap<String, String>,
    pub(super) roles: &'a HashMap<String, String>,
    pub(super) channels: &'a HashMap<String, String>,
    pub(super) marks: &'a HashMap<String, ChannelMark>,
    pub(super) emoji: Faces,
}

// Custom emoji in the output: as pictures (moving or not), or as `:name:` for a line of plain text.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Faces {
    Pictures { animate: bool },
    Names,
}

// Discord cuts a channel's name here in a mention.
const CHANNEL_NAME: usize = 32;
// Past this many the emoji of one text stay plain text: each picture is an element of its own to lay out.
const MOST_EMOJI: usize = 60;
const SHRUG: &str = r"¯\_(ツ)_/¯";

// `text` (outside code) with its tokens, links to Discord, @everyone and emoji made into links, and everything
// markdown would read but Discord doesn't (HTML, entities, images, footnotes) kept as typed.
pub(super) fn prose(text: &str, look: &Lookup) -> String {
    let links = links_in(text);
    let mut links = links.iter().peekable();
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let (mut at, mut emoji) = (0, 0);
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        while links.next_if(|(range, _)| range.end <= at).is_some() {}
        if let Some(link) = (c == '[').then(|| masked_links::read(rest)).flatten() {
            let typed = &rest[..link.len];
            out.push_str(&if link.links() { masked(typed, look) } else { masked_links::as_typed(typed) });
            at += link.len;
            continue;
        }
        if let Some((range, bare)) = links.peek().filter(|(range, _)| range.start == at) {
            let link = &text[range.clone()];
            match bare {
                true if link.starts_with(STEAM) => out.push_str(&format!("<{link}>")),
                true => out.push_str(&chip(link, look).unwrap_or_else(|| link.to_owned())),
                false => out.push_str(&masked(link, look)),
            }
            at = range.end;
            continue;
        }
        if rest.starts_with(SHRUG) {
            out.push_str(r"¯\\\_(ツ)\_/¯");
            at += SHRUG.len();
            continue;
        }
        let word_before = out.ends_with(char::is_alphanumeric);
        at += match c {
            '\\' => escape_run(rest, &mut out),
            '<' => match token(rest) {
                Some((token, len)) => {
                    out.push_str(&drawn(&token, look));
                    len
                }
                None => match phone(rest) {
                    Some(number) => {
                        out.push_str(&format!("[{number}](tel:{number})"));
                        number.len() + 2
                    }
                    None => {
                        out.push_str("\\<");
                        1
                    }
                },
            },
            '@' => match ["everyone", "here"].into_iter().find(|w| rest[1..].starts_with(w)).filter(|_| !word_before) {
                Some(word) => {
                    out.push_str(&format!("[@{word}](waffle://{word})"));
                    word.len() + 1
                }
                // An address is text to Discord, not a link.
                None => {
                    out.push_str(if word_before { "\\@" } else { "@" });
                    1
                }
            },
            '&' if entity(rest) => {
                out.push_str("\\&");
                1
            }
            '!' if rest[1..].starts_with('[') => {
                out.push_str("\\!");
                1
            }
            '[' if rest[1..].starts_with('^') => {
                out.push_str("\\[");
                1
            }
            'w' if !word_before && rest.starts_with("www.") => {
                out.push_str("www\\.");
                4
            }
            _ if maybe_emoji(c) && look.emoji != Faces::Names && emoji < MOST_EMOJI => match emoji_at(rest) {
                Some(len) => {
                    emoji += 1;
                    out.push_str(&format!("[{0}](waffle://emoji/u/{0})", &rest[..len]));
                    len
                }
                None => {
                    out.push(c);
                    c.len_utf8()
                }
            },
            _ => {
                out.push(c);
                c.len_utf8()
            }
        };
    }
    out
}

// Every link in `text`: its bytes, and whether it's a bare address.
pub(super) fn links_in(text: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some((start, end, bare)) = next_link(&text[at..]) {
        out.push((at + start..at + end, bare));
        at += end.max(1);
    }
    out
}

// A phone number in angle brackets (`<+15550100>`), which Discord links.
fn phone(rest: &str) -> Option<&str> {
    let number = rest.strip_prefix('<')?.split_once('>')?.0;
    let digits = number.strip_prefix('+')?;
    (PHONE_DIGITS.contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())).then_some(number)
}

// A backslash and what it escapes, both kept. Before a line's end it is only a backslash: markdown would break there.
fn escape_run(rest: &str, out: &mut String) -> usize {
    match rest[1..].chars().next() {
        Some(next) if next.is_ascii_punctuation() => {
            out.push('\\');
            out.push(next);
            2
        }
        Some('\n') | None => {
            out.push_str("\\\\");
            1
        }
        Some(_) => {
            out.push('\\');
            1
        }
    }
}

fn entity(rest: &str) -> bool {
    let body = &rest[1..];
    body.find(';').is_some_and(|end| end > 0 && body[..end].trim_start_matches('#').bytes().all(|b| b.is_ascii_alphanumeric()))
}

// A masked link keeps its words; a token among them draws flat, since a link can't hold another.
fn masked(link: &str, look: &Lookup) -> String {
    let split = link.rfind("](").unwrap_or(0);
    let (label, target) = link.split_at(split);
    let (mut out, mut at) = (String::with_capacity(link.len()), 0);
    while let Some(open) = label[at..].find('<').map(|i| at + i) {
        out.push_str(&label[at..open]);
        at = match token(&label[open..]) {
            Some((token, len)) => {
                out.push_str(&flat(&token, look));
                open + len
            }
            None => {
                out.push('<');
                open + 1
            }
        };
    }
    out.push_str(&label[at..]);
    out.push_str(target);
    out
}

fn flat(token: &Token, look: &Lookup) -> String {
    match (token, look.emoji) {
        (Token::Emoji(animated, name, id), Faces::Pictures { animate }) => {
            let lead = if *animated { "a" } else { "" };
            emoji_image(&format!("{lead}:{name}:{id}"), animate, super::format::EMOJI_SIZE).unwrap_or_else(|| format!(":{}:", escape(name)))
        }
        _ => {
            let drawn = drawn(token, look);
            // `[label](waffle://…)` down to its label.
            drawn.strip_prefix('[').and_then(|d| d.rsplit_once("](")).map_or(drawn.clone(), |(label, _)| label.to_owned())
        }
    }
}

fn drawn(token: &Token, look: &Lookup) -> String {
    match token {
        Token::Role(id) => look.roles.get(*id).map_or_else(|| "@unknown-role".to_owned(), |n| format!("[@{}](waffle://role/{id})", escape(n))),
        Token::User(id) => format!("[@{}](waffle://user/{id})", look.names.get(*id).map_or_else(|| "unknown-user".to_owned(), |n| escape(n))),
        Token::Channel(id) => match (look.marks.get(*id), look.channels.get(*id)) {
            (Some(ChannelMark { open: false, .. }), _) => "[No Access](waffle://closed)".to_owned(),
            (_, Some(name)) => format!("[#{}](waffle://channel/{id})", channel_name(name)),
            _ => "*unknown*".to_owned(),
        },
        Token::Time(secs, style) => match times::label(*secs, *style) {
            Some(label) => format!("[{label}](waffle://time/{secs}/{style})"),
            None => "Invalid Date".to_owned(),
        },
        Token::Emoji(animated, name, id) => match look.emoji {
            Faces::Names => format!(":{}:", escape(name)),
            Faces::Pictures { .. } => format!("[:{}:](waffle://emoji/{}/{id})", escape(name), if *animated { 'a' } else { 's' }),
        },
        Token::Command(name, id) => format!("[/{}](waffle://command/{id}/{})", escape(name), name.replace(' ', "+")),
        Token::Page(page) => format!("[{}](waffle://page/{})", escape(page.label()), page.word()),
        Token::LinkedRole(id) => match look.roles.get(*id) {
            Some(name) => format!("[Linked Roles › {}](waffle://page/linked-roles)", escape(name)),
            None => "[Linked Roles](waffle://page/linked-roles)".to_owned(),
        },
        Token::Sound(guild, id) => format!("[Soundmoji](waffle://sound/{guild}/{id})"),
    }
}

// A bare link to a message we can place, as "#channel › message". A link to a channel is `channel_chips`' to draw.
fn chip(url: &str, look: &Lookup) -> Option<String> {
    if let Some(name) = file_chip::file_name(url) {
        return Some(format!("[{}]({}{url})", escape(&name), file_chip::FILE));
    }
    let readable = |channel: &str| look.marks.get(channel).is_none_or(|m| m.open);
    let link = link_preview::parse(url)?;
    if matches!(&link, DiscordLink::Message { channel, .. } | DiscordLink::Channel { channel, .. } if !readable(channel)) {
        return Some("[No Access](waffle://closed)".to_owned());
    }
    let (guild, channel, message) = match link {
        DiscordLink::Message { guild, channel, message } => (guild, channel, message),
        DiscordLink::Channel { .. } => return Some(link_preview::channel_chips(url, look.channels)).filter(|chip| chip != url),
        _ => return None,
    };
    let name = look.channels.get(&channel)?;
    Some(format!("[#{} › message](waffle://message/{guild}/{channel}/{message})", channel_name(name)))
}

// Each part of "forum › post" has the whole length to itself.
fn channel_name(name: &str) -> String {
    let cut = |name: &str| match name.char_indices().nth(CHANNEL_NAME) {
        Some((cut, _)) => format!("{}…", escape(&name[..cut])),
        None => escape(name),
    };
    name.split(" › ").map(cut).collect::<Vec<_>>().join(" › ")
}

// Names and other text we put into markdown: their own punctuation stays punctuation.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if r"\`*_[]~<>|&!#".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn maybe_emoji(c: char) -> bool {
    matches!(c as u32, 0x203C..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF)
}

// The bytes of the emoji `text` opens with: the longest one, so families and flags stay whole.
pub(crate) fn emoji_at(text: &str) -> Option<usize> {
    (1..=text.len().min(48)).rev().filter(|&n| text.is_char_boundary(n)).find(|&n| emojis::get(&text[..n]).is_some())
}

// The ids of channels `text` names, as a mention or a link: what the lookup tables must know beyond this server.
pub(super) fn named_channels(text: &str, mut found: impl FnMut(&str)) {
    for (at, _) in text.match_indices("<#") {
        if let Some((Token::Channel(id), _)) = token(&text[at..]) {
            found(id);
        }
    }
    for (at, lead) in text.match_indices("/channels/") {
        let mut ids = text[at + lead.len()..].split('/');
        let channel = ids.nth(1).unwrap_or_default();
        let end = channel.find(|c: char| !c.is_ascii_digit()).unwrap_or(channel.len());
        if end > 0 {
            found(&channel[..end]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        let map = |list: &[(&str, &str)]| list.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect::<HashMap<_, _>>();
        let names = map(&[("1", "Wren"), ("2", "bob]*_")]);
        let roles = map(&[("5", "Cooks")]);
        let channels = map(&[("7", "general"), ("8", "vault")]);
        let marks = [("7", true), ("8", false)].into_iter().map(|(id, open)| (id.to_owned(), ChannelMark { glyph: Glyph::Hashtag, open })).collect();
        prose(text, &Lookup { names: &names, roles: &roles, channels: &channels, marks: &marks, emoji: Faces::Pictures { animate: true } })
    }

    #[test]
    fn a_stray_angle_bracket_leaves_the_next_token_alone() {
        assert_eq!(read("I <3 <@1>"), r"I \<3 [@Wren](waffle://user/1)");
        assert_eq!(read("a < b <:cat:1>"), r"a \< b [:cat:](waffle://emoji/s/1)");
        assert_eq!(read("<sound:0:12> <sound:x:1>"), r"[Soundmoji](waffle://sound/0/12) \<sound:x:1>");
        assert_eq!(read("<:cat_nap:12"), r"\<:cat_nap:12");
    }

    #[test]
    fn mentions_name_what_they_point_at() {
        assert_eq!(read("<@&5> <@!1> <@9>"), "[@Cooks](waffle://role/5) [@Wren](waffle://user/1) [@unknown-user](waffle://user/9)");
        assert_eq!(read("<@2>"), r"[@bob\]\*\_](waffle://user/2)");
        assert_eq!(read("<#7> <#8> <#9>"), "[#general](waffle://channel/7) [No Access](waffle://closed) *unknown*");
        assert_eq!(read("https://discord.com/channels/1/8"), "[No Access](waffle://closed)");
        assert_eq!(read("https://discord.com/channels/1/8/20"), "[No Access](waffle://closed)");
        assert_eq!(read("https://discord.com/channels/1/9/20"), "https://discord.com/channels/1/9/20");
        assert_eq!(read("<id:customize> <id:guide> <id:nope>"), r"[Channels \& Roles](waffle://page/customize) [Server Guide](waffle://page/guide) \<id:nope>");
        assert_eq!(read("<id:linked-roles:5> <id:linked-roles:6>"), "[Linked Roles › Cooks](waffle://page/linked-roles) [Linked Roles](waffle://page/linked-roles)");
        assert_eq!(read("</ban add:42>"), "[/ban add](waffle://command/42/ban+add)");
        assert_eq!(read("@everyone, me@here.com"), r"[@everyone](waffle://everyone), me\@here.com");
    }

    #[test]
    fn a_long_post_keeps_its_forum() {
        let (forum, post) = ("f".repeat(40), "p".repeat(3));
        assert_eq!(channel_name(&format!("{forum} › {post}")), format!("{}… › ppp", "f".repeat(32)));
    }

    #[test]
    fn a_link_that_poses_as_another_reads_as_typed() {
        assert_eq!(read("[https://bank.example](https://a.io)"), r"\[https\://bank.example\](https\://a.io)");
        assert_eq!(read("[me](waffle://user/1) [a](https://a.io \"The menu\")"), "\\[me\\](waffle\\://user/1) [a](https://a.io \"The menu\")");
    }

    #[test]
    fn numbers_and_steam_addresses_are_links() {
        assert_eq!(read("call <+15550100>, <+12> or <+1x5550100>"), r"call [+15550100](tel:+15550100), \<+12> or \<+1x5550100>");
        assert_eq!(read("steam://run/440. <steam://run/440>"), "<steam://run/440>. <steam://run/440>");
    }

    #[test]
    fn links_to_discord_read_as_places() {
        assert_eq!(read("https://discord.com/channels/3/7."), "[#general](waffle://channel/7).");
        assert_eq!(read("https://canary.discord.com/channels/3/7/11"), "[#general › message](waffle://message/3/7/11)");
        let kept = "https://discord.com/channels/3/9/11 <https://discord.com/channels/3/7> https://x.y/@everyone";
        assert_eq!(read(kept), kept, "unknown, wrapped and other links stay as written");
    }

    #[test]
    fn what_discord_shows_as_typed_stays_typed() {
        assert_eq!(read("<b>hi</b> &amp; &c"), r"\<b>hi\</b> \&amp; &c");
        assert_eq!(read(r"\<@1> \*no\*"), r"\<@1> \*no\*");
        assert_eq!(read(SHRUG), r"¯\\\_(ツ)\_/¯");
        assert_eq!(read("www.a.io [^1]"), r"www\.a.io \[^1]");
        assert_eq!(read("mocha 🧇"), "mocha [🧇](waffle://emoji/u/🧇)");
    }

    #[test]
    fn a_masked_link_keeps_its_words() {
        let out = read("[<:cat:1> docs 🧇](https://a.io)");
        assert!(out.starts_with("[<img ") && out.ends_with(" docs 🧇](https://a.io)"), "{out}");
        assert_eq!(read("[<@1>](https://a.io)"), "[@Wren](https://a.io)");
    }

    #[test]
    fn finds_the_channels_a_text_names() {
        let mut ids = Vec::new();
        named_channels("<#12> https://discord.com/channels/3/45/6 and /channels/9", |id| ids.push(id.to_owned()));
        assert_eq!(ids, ["12", "45"]);
    }
}
