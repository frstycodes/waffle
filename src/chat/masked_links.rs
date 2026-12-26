// `[words](address "title")`: which ones Discord links, and which it shows as typed because the words name another
// address than the link opens.
use std::sync::LazyLock;

use super::{markdown::code_spans, wire::escape};

// Past these Discord doesn't read a masked link at all.
const MOST_BRACKETS: usize = 200;
const DEEPEST: usize = 10;
const SCHEMES: [&str; 6] = ["http", "https", "discord", "tel", "sms", "mailto"];

#[derive(Debug, PartialEq)]
pub(super) struct Masked<'a> {
    pub(super) label: &'a str,
    pub(super) url: &'a str,
    title: &'a str,
    // The bytes the whole link takes.
    pub(super) len: usize,
}

// The masked link `text` opens with.
pub(super) fn read(text: &str) -> Option<Masked<'_>> {
    let close = closing_bracket(text)?;
    let label = &text[1..close];
    let target = text[close + 1..].strip_prefix('(')?;
    let inner = target.trim_start();
    let (url, after) = match inner.strip_prefix('<') {
        Some(rest) => rest.split_once('>').filter(|(url, _)| !url.contains('\n'))?,
        None => inner.split_at(address_end(inner)),
    };
    let after_space = after.trim_start();
    let (title, end) = match after_space.chars().next()? {
        ')' => ("", after_space),
        quote @ ('"' | '\'') if after_space.len() < after.len() => {
            let (title, rest) = after_space[1..].rsplit_once(quote).filter(|(_, rest)| rest.trim_start().starts_with(')')).or_else(|| after_space[1..].split_once(quote))?;
            (title, rest.trim_start())
        }
        _ => return None,
    };
    let end = end.strip_prefix(')')?;
    (!url.is_empty()).then_some(Masked { label, url, title, len: text.len() - end.len() })
}

// Where the `[` that `text` opens with ends.
fn closing_bracket(text: &str) -> Option<usize> {
    let (mut depth, mut seen, mut escaped) = (0, 0, false);
    for (at, c) in text.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match c {
            '\\' => escaped = true,
            '[' => (depth, seen) = (depth + 1, seen + 1),
            ']' => (depth, seen) = (depth - 1, seen + 1),
            _ => {}
        }
        if depth == 0 {
            return Some(at).filter(|&at| at > 0);
        }
        if depth > DEEPEST || seen > MOST_BRACKETS {
            return None;
        }
    }
    None
}

// An address runs to a space or the bracket that closes the link; the brackets it opens are its own.
fn address_end(text: &str) -> usize {
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return at,
            ')' => depth -= 1,
            c if c.is_whitespace() => return at,
            _ => {}
        }
    }
    text.len()
}

impl Masked<'_> {
    // Whether Discord links it. Otherwise it reads as it was typed.
    pub(super) fn links(&self) -> bool {
        let label = seen(self.label);
        let nested = self.label.match_indices('[').any(|(at, _)| read(&self.label[at..]).is_some());
        !label.trim().is_empty() && !nested && !names_address(&label) && !names_address(&seen(self.title)) && opens(self.url)
    }
}

// Every titled link's address and title, for what its tooltip says.
pub(super) fn title_of(text: &str, url: &str) -> Option<String> {
    text.match_indices("[").filter_map(|(at, _)| read(&text[at..])).find(|link| link.url == url && !link.title.trim().is_empty()).map(|link| link.title.to_owned())
}

// A refused link as text: nothing in it is markdown, nor an address the parser would link by itself.
pub(super) fn as_typed(text: &str) -> String {
    escape(text).replace("://", "\\://").replace('@', "\\@").replace("www.", "www\\.")
}

// Refused links with code among their words, which are otherwise read in pieces around the code.
pub(super) fn defused(text: &str) -> String {
    if !text.contains('`') || !text.contains("](") {
        return text.to_owned();
    }
    let code = code_spans(text);
    let (mut out, mut from) = (String::with_capacity(text.len() + 2), 0);
    for (at, _) in text.match_indices('[') {
        if at < from || code.iter().any(|span| span.contains(&at)) {
            continue;
        }
        let Some(link) = read(&text[at..]).filter(|link| link.label.contains('`') && !link.links()) else { continue };
        let words = at + 1 + link.label.len();
        out.push_str(&format!("{}\\[{}\\]", &text[from..at], link.label));
        from = words + 1;
    }
    out.push_str(&text[from..]);
    out
}

// Whether an address is one a masked link may open: a scheme Discord allows, and a host that is what it looks like.
fn opens(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else { return false };
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || unseen(c)) || !SCHEMES.iter().any(|s| s.eq_ignore_ascii_case(scheme)) {
        return false;
    }
    if !scheme.to_ascii_lowercase().starts_with("http") {
        return !rest.is_empty();
    }
    let host = rest.strip_prefix("//").and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default();
    !host.is_empty() && !host.contains('%')
}

// `text` as it reads: characters that draw nothing dropped, full-width letters and signs as the plain ones.
fn seen(text: &str) -> String {
    text.chars()
        .filter(|&c| !unseen(c))
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            '\u{2024}' | '\u{fe52}' => '.',
            _ => c,
        })
        .collect()
}

fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180b}'..='\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fe00}'..='\u{fe0f}')
}

// Whether `text` has an address in it: one with `//` or `www.` before a host.
fn names_address(text: &str) -> bool {
    static ADDRESS: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r"(?i)(?:(?:https?:)?//|www\.)(?:[^\s:@]+(?::[^\s@]*)?@)?(?:localhost|(?:[a-z\u{a1}-\u{ffff}0-9_-]+\.)+[a-z\u{a1}-\u{ffff}]{2,})").ok());
    ADDRESS.as_ref().is_some_and(|address| address.is_match(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(text: &str) -> bool {
        read(text).is_some_and(|link| link.links())
    }

    #[test]
    fn reads_words_address_and_title() {
        let link = read("[the [new] menu](<https://a.io/x_(y)> \"Tuesday\") after").expect("a masked link");
        assert_eq!((link.label, link.url, link.title), ("the [new] menu", "https://a.io/x_(y)", "Tuesday"));
        assert_eq!(read("[a](https://a.io/x_(y))!").map(|l| (l.url, l.len)), Some(("https://a.io/x_(y)", 23)));
        assert_eq!(read("[a] (https://a.io)"), None);
        assert_eq!(read("[a](https://a.io"), None);
        assert_eq!(read("[a]()"), None);
    }

    #[test]
    fn words_that_name_another_address_are_no_link() {
        assert!(!links("[https://bank.example](https://a.io)"));
        assert!(!links("[www.bank.example](https://a.io)"));
        assert!(!links("[//bank.example/login](https://a.io)"));
        assert!(!links("[ｈｔｔｐｓ://bank.example](https://a.io)"));
        assert!(!links("[http\u{200b}s://bank.example](https://a.io)"));
        assert!(!links("[the bank](https://a.io \"https://bank.example\")"));
        assert!(links("[the bank](https://a.io \"Opening hours\")"));
        assert!(links("[bank.example](https://a.io)"), "Discord links a name without its scheme");
    }

    #[test]
    fn only_allowed_addresses_open() {
        assert!(links("[call](tel:+15550100)") && links("[write](mailto:a@a.io)") && links("[open](discord://-/settings)"));
        assert!(!links("[me](waffle://user/1)") && !links("[run](javascript:alert)") && !links("[note](see)"));
        assert!(!links("[a](https://b%61nk.example)") && !links("[\u{200b}](https://a.io)"));
        assert!(!links("[a [b](https://b.io)](https://a.io)"));
    }

    #[test]
    fn a_refused_link_reads_as_typed() {
        assert_eq!(as_typed("[https://b.io](https://a.io)"), r"\[https\://b.io\](https\://a.io)");
        assert_eq!(defused("[`https://b.io`](https://a.io)"), r"\[`https://b.io`\](https://a.io)");
        assert_eq!(defused("[`docs`](https://a.io)"), "[`docs`](https://a.io)");
    }

    #[test]
    fn a_title_is_found_by_its_address() {
        let text = "see [a](https://a.io) and [b](https://b.io \"The menu\")";
        assert_eq!(title_of(text, "https://b.io").as_deref(), Some("The menu"));
        assert_eq!(title_of(text, "https://a.io"), None);
    }
}
