// Discord's blocks in CommonMark's terms. Discord knows three headings, two list marks, quotes, subtext and fenced
// code; markdown knows more, joins lines and folds spaces. These passes write what Discord means so the markdown view
// draws only that.

use super::code_spans;

// Every ``` block on lines of its own: Discord takes one written inside a line ("```ls```", "done:```\ncode```"),
// markdown only one that opens and closes on its own lines. A block inside a quote keeps its lines.
pub(super) fn fences(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(open) = rest.find("```") {
        let inner = &rest[open + 3..];
        let line = &rest[..open][rest[..open].rfind('\n').map_or(0, |i| i + 1)..];
        let quoted = line.trim_start().starts_with('>');
        let block = inner.find("```").map(|close| &inner[..close]).filter(|body| !quoted && !body.trim_matches('\n').is_empty() && !rest[..open].ends_with('\\'));
        let Some(body) = block else {
            // A lone run, or one that isn't a block: kept, and the rest of the text read on from after it.
            let end = open + 3 + inner.len() - inner.trim_start_matches('`').len();
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        };
        let after = &inner[body.len() + 3..];
        let (lang, code) = body.split_once('\n').filter(|(lang, _)| !lang.is_empty() && is_lang(lang)).unwrap_or(("", body));
        out.push_str(&rest[..open]);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("```{lang}\n{}\n```", code.trim_start_matches('\n').trim_end_matches('\n')));
        rest = after.trim_start_matches('`');
        if !rest.is_empty() && !rest.starts_with('\n') {
            out.push('\n');
        }
    }
    out.push_str(rest);
    out
}

fn is_lang(word: &str) -> bool {
    word.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-.#".contains(&b))
}

// Lines markdown would read as a block Discord hasn't got (a rule, a table, a fourth heading, `+` lists, tasks) with
// the character that opens it escaped, so it shows as typed. Code is left alone.
pub(super) fn as_typed(text: &str) -> String {
    let code = code_spans(text);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match code.iter().any(|span| span.start < at + line.len().max(1) && at < span.end && (span.start < at || is_fence(line))) {
            true => out.push_str(line),
            false => typed_line(line, false, &mut out),
        }
        at += line.len() + 1;
    }
    out
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

fn typed_line(line: &str, inside: bool, out: &mut String) {
    let body = line.trim_start();
    out.push_str(&line[..line.len() - body.len()]);
    let bare = body.trim_end();
    let marks: Vec<char> = bare.chars().filter(|c| *c != ' ').collect();
    if let Some(&first) = marks.first()
        && marks.iter().all(|c| *c == first)
        && (matches!(first, '-' | '=') || (matches!(first, '*' | '_') && marks.len() > 2))
    {
        for c in body.chars() {
            if c == first {
                out.push('\\');
            }
            out.push(c);
        }
        return;
    }
    if bare.contains('|') && !bare.contains("||") && bare.contains('-') && bare.chars().all(|c| "|:- ".contains(c)) {
        out.push_str(&body.replace('|', "\\|").replacen('-', "\\-", 1));
        return;
    }
    let mut escape = |body: &str| {
        out.push('\\');
        out.push_str(body);
    };
    match body.chars().next() {
        Some('>') if inside || !(body.starts_with("> ") || body.starts_with(">>> ")) => escape(body),
        Some('>') => {
            let mark = if body.starts_with(">>> ") { 4 } else { 2 };
            out.push_str(&body[..mark]);
            typed_line(&body[mark..], true, out);
        }
        Some('#') => {
            let level = body.len() - body.trim_start_matches('#').len();
            let heading = level <= 3 && body[level..].starts_with(' ') && !body[level..].trim().is_empty() && !inside;
            if heading { out.push_str(body) } else { escape(body) }
        }
        Some('+') if body.starts_with("+ ") => escape(body),
        Some('[') if body.split_once("]:").is_some_and(|(label, _)| !label.contains("](")) => escape(body),
        _ => match list_mark(body) {
            Some(_) if inside && body.starts_with(['-', '*']) => escape(body),
            Some(mark) => {
                out.push_str(&body[..mark]);
                let item = &body[mark..];
                let task = ["[ ] ", "[x] ", "[X] "].iter().any(|t| item.starts_with(t));
                if task {
                    out.push('\\');
                    return out.push_str(item);
                }
                typed_line(item, true, out);
            }
            None => {
                // "1)" lists in markdown, not in Discord.
                let digits = body.len() - body.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                match digits > 0 && body[digits..].starts_with(") ") {
                    true => out.push_str(&format!("{}\\{}", &body[..digits], &body[digits..])),
                    false => out.push_str(body),
                }
            }
        },
    }
}

// The length of the list mark `line` opens with: "- ", "* " or "12. ".
fn list_mark(line: &str) -> Option<usize> {
    if line.starts_with("- ") || line.starts_with("* ") {
        return Some(2);
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    ((1..=9).contains(&digits) && line[digits..].starts_with(". ")).then_some(digits + 2)
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Blank,
    Text,
    Quote,
    Item,
}

fn kind(line: &str) -> Line {
    let body = line.trim_start();
    match () {
        _ if body.is_empty() => Line::Blank,
        _ if line.starts_with("> ") => Line::Quote,
        _ if list_mark(body).is_some() => Line::Item,
        _ => Line::Text,
    }
}

// Each list level's indent in markdown: enough for "10. " to hold the list under it.
const LEVEL: usize = 4;
// Discord nests a list this deep.
const MAX_DEPTH: usize = 11;

// Discord keeps every line break and a line's leading spaces; markdown joins single breaks into a
// space and drops indentation. Each break becomes a hard break and leading spaces non-breaking ones,
// outside fenced code, which already keeps both. A list keeps its levels, and a quote or a list ends with its last
// line, where markdown would draw the next plain line into it.
pub(crate) fn discord_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut in_fence = false;
    // The indent each open list level was typed at.
    let mut levels: Vec<usize> = Vec::new();
    let mut last = Line::Blank;
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let fence = is_fence(line);
        // An indented line under a list item belongs to the item.
        let continued = last == Line::Item && kind(line) == Line::Text && line.starts_with([' ', '\t']);
        let this = if continued { Line::Item } else { kind(line) };
        if in_fence || fence {
            out.push_str(line);
        } else {
            let body = line.trim_start_matches([' ', '\t']);
            let indent = line[..line.len() - body.len()].chars().map(|c| if c == '\t' { LEVEL } else { 1 }).sum();
            if continued {
                // Markdown carries the item on by itself.
            } else if this == Line::Item {
                while levels.last().is_some_and(|open| *open > indent) {
                    levels.pop();
                }
                if levels.last() != Some(&indent) && levels.len() < MAX_DEPTH {
                    levels.push(indent);
                }
                out.extend(std::iter::repeat_n(' ', LEVEL * (levels.len() - 1)));
            } else {
                levels.clear();
                out.extend(std::iter::repeat_n('\u{a0}', indent));
            }
            out.push_str(body);
        }
        if fence {
            in_fence = !in_fence;
        }
        last = this;
        let Some(next) = lines.peek() else { break };
        let follows = kind(next);
        let plain = !in_fence && !fence && this != Line::Blank && follows != Line::Blank && !is_fence(next);
        out.push_str(match () {
            _ if !plain => "\n",
            _ if this == Line::Item && follows == Line::Item => "\n",
            _ if this == Line::Item && next.starts_with([' ', '\t']) => "  \n",
            _ if this != follows => "\n\n",
            _ => "  \n",
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_blocks_get_lines_of_their_own() {
        assert_eq!(fences("```ls```\nb"), "```\nls\n```\nb");
        assert_eq!(fences("done:```rs\nfn a() {}```ok"), "done:\n```rs\nfn a() {}\n```\nok");
        assert_eq!(fences("```rs\nx\n```"), "```rs\nx\n```");
        assert_eq!(fences("``` and no more"), "``` and no more");
        assert_eq!(fences("> ```\n> x\n> ```"), "> ```\n> x\n> ```");
    }

    #[test]
    fn a_closed_block_does_not_swallow_the_lines_after_it() {
        assert_eq!(discord_breaks(&fences("```a```\nb\nc")), "```\na\n```\nb  \nc");
    }

    #[test]
    fn markdown_discord_has_not_shows_as_typed() {
        assert_eq!(as_typed("title\n---\n***"), "title\n\\-\\-\\-\n\\*\\*\\*");
        assert_eq!(as_typed("# a\n#### b\n#tag\n#"), "# a\n\\#### b\n\\#tag\n\\#");
        assert_eq!(as_typed("a | b\n--|--\n1 | 2"), "a | b\n\\--\\|--\n1 | 2");
        assert_eq!(as_typed("+ a\n1) b\n- [ ] c\n1. d"), "\\+ a\n1\\) b\n- \\[ ] c\n1. d");
        assert_eq!(as_typed(">a\n> b\n> > c"), "\\>a\n> b\n> \\> c");
        assert_eq!(as_typed("[a]: https://b.c\n[a](https://b.c)"), "\\[a]: https://b.c\n[a](https://b.c)");
        assert_eq!(as_typed("```\n---\n```\n`x` y"), "```\n---\n```\n`x` y");
        assert_eq!(as_typed("**bold** _it_ ||-||"), "**bold** _it_ ||-||");
    }

    #[test]
    fn lists_nest_and_quotes_end() {
        assert_eq!(discord_breaks("- a\n  - b\n    - c\n- d"), "- a\n    - b\n        - c\n- d");
        assert_eq!(discord_breaks("- a\n  more\nout"), "- a  \nmore\n\nout");
        assert_eq!(discord_breaks("> a\nb"), "> a\n\nb");
        assert_eq!(discord_breaks("> a\n> b"), "> a  \n> b");
        assert_eq!(discord_breaks("so:\n2. a\nthen"), "so:\n\n2. a\n\nthen");
    }
}
