// What someone else's markdown really holds, read from its syntax tree before the text view gets it:
// how deep it nests, and whether a link shows where it goes.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

use markdown::{ParseOptions, mdast::Node};

// Levels of the tree, where a list takes two (the list and its item). The text view recurses per level, on
// Windows' 1 MB main stack too, and a crash there comes back on every launch.
const MAX_DEPTH: usize = 32;
const REMEMBERED: usize = 512;

thread_local! {
    static DEEP: RefCell<HashMap<u64, bool>> = RefCell::default();
}

// `text` as it is, or as a plain code block when it nests deeper than the view can draw.
pub(super) fn shallow(text: &str) -> Option<String> {
    // Every level takes at least one of these.
    let marks = text.bytes().filter(|b| b"<>-+*_~[.)".contains(b)).take(MAX_DEPTH + 1).count();
    if marks <= MAX_DEPTH || !remembered(text) {
        return None;
    }
    let fence = "`".repeat(text.split(|c| c != '`').map(str::len).max().unwrap_or(0).max(2) + 1);
    Some(format!("{fence}\n{text}\n{fence}"))
}

fn remembered(text: &str) -> bool {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    let key = hasher.finish();
    DEEP.with_borrow_mut(|deep| {
        if deep.len() >= REMEMBERED {
            deep.clear();
        }
        *deep.entry(key).or_insert_with(|| too_deep(text))
    })
}

fn too_deep(text: &str) -> bool {
    let mut deep = false;
    walk(text, |node, depth| deep |= depth + html_depth(node) > MAX_DEPTH);
    deep
}

// Whether every link to `url` in `text` is labelled with that same address.
pub(super) fn shows(text: &str, url: &str) -> bool {
    let (mut shown, mut hidden) = (false, false);
    walk(text, |node, _| match node {
        Node::Link(link) if link.url == url => match label(&link.children).is_some_and(|label| label == url) {
            true => shown = true,
            false => hidden = true,
        },
        Node::Definition(definition) => hidden |= definition.url == url,
        Node::Html(html) => hidden |= html.value.to_ascii_lowercase().contains("href"),
        _ => {}
    });
    shown && !hidden
}

fn label(children: &[Node]) -> Option<&str> {
    match children {
        [Node::Text(text)] => Some(text.value.trim()),
        // A label that is an address is a link of its own inside the link.
        [Node::Link(inner)] => match inner.children.as_slice() {
            [Node::Text(text)] => Some(text.value.trim()),
            _ => None,
        },
        _ => None,
    }
}

// Every node with its depth. The view reads what's between two dollar signs as ordinary markdown, so this does too.
fn walk(text: &str, mut see: impl FnMut(&Node, usize)) {
    let mut options = ParseOptions::gfm();
    (options.constructs.math_text, options.constructs.math_flow) = (true, true);
    let mut prose = ParseOptions::gfm();
    (prose.constructs.math_text, prose.constructs.math_flow) = (false, false);
    let Ok(root) = markdown::to_mdast(text, &options) else { return };
    // Taken apart as it goes: dropping a deep tree whole recurses as well.
    let mut waiting = vec![(root, 0)];
    while let Some((mut node, depth)) = waiting.pop() {
        see(&node, depth);
        if let Node::InlineMath(_) = &node
            && let Some(at) = node.position()
            && let Some(literal) = text.get(at.start.offset..at.end.offset)
            && let Ok(inner) = markdown::to_mdast(literal, &prose)
        {
            waiting.push((inner, depth));
        }
        if let Some(children) = node.children_mut() {
            waiting.extend(std::mem::take(children).into_iter().map(|child| (child, depth + 1)));
        }
    }
}

// The deepest the tags in one HTML block, or among one parent's children, can nest.
fn html_depth(node: &Node) -> usize {
    match node {
        Node::Html(html) => tag_depth(&html.value),
        node => node.children().map_or(0, |children| {
            let tags: String = children.iter().filter_map(|c| if let Node::Html(html) = c { Some(html.value.as_str()) } else { None }).collect();
            tag_depth(&tags)
        }),
    }
}

fn tag_depth(html: &str) -> usize {
    const VOID: [&str; 8] = ["br", "hr", "img", "input", "source", "wbr", "meta", "link"];
    // A closing tag inside a comment or a quoted attribute closes nothing, so with either around none counts.
    let mut trusted = !html.contains("<!");
    let (mut open, mut deepest): (Vec<String>, usize) = (Vec::new(), 0);
    for piece in html.split('<').skip(1) {
        let (closing, rest) = piece.strip_prefix('/').map_or((false, piece), |rest| (true, rest));
        let name: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        let tag = rest.split_once('>').map(|(tag, _)| tag);
        trusted &= tag.is_some_and(|tag| tag.matches('"').count() % 2 == 0 && tag.matches('\'').count() % 2 == 0);
        if name.is_empty() {
            continue;
        }
        if !closing && !VOID.contains(&name.as_str()) {
            open.push(name);
            deepest = deepest.max(open.len());
        } else if closing && trusted && open.last() == Some(&name) {
            open.pop();
        }
    }
    deepest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_nesting_is_shown_as_plain_text() {
        let deep = [
            "- ".repeat(1500) + "a",
            "> ".repeat(1500) + "a",
            "1. ".repeat(900) + "a",
            "*a _a ".repeat(500) + "a" + &" a_ a*".repeat(500),
            format!("${}a{}$", "*a _a ".repeat(500), " a_ a*".repeat(500)),
            "<b>".repeat(900) + "a" + &"</b>".repeat(900),
            "<b title=\"</b>\">".repeat(200) + "a",
            "<div><!--</div>-->".repeat(200),
            (0..60).map(|i| format!("{}- a\n", "  ".repeat(i))).collect(),
        ];
        // The size of Windows' main stack.
        let check = move || deep.iter().for_each(|text| assert!(shallow(text).is_some_and(|t| t.starts_with("```")), "{:.40}", text));
        std::thread::Builder::new().stack_size(1 << 20).spawn(check).unwrap().join().unwrap();
    }

    #[test]
    fn ordinary_text_is_left_alone() {
        let list: String = (0..8).map(|i| format!("{}- **item** _{i}_\n", "  ".repeat(i))).collect();
        for text in ["hello", &"*a* **b** ~~c~~ <u>d</u><br> ".repeat(80), &"- - - - - ".repeat(10), &"int *a; char *b; ".repeat(60), &list] {
            assert_eq!(shallow(text), None, "{text:.60}");
        }
    }

    #[test]
    fn a_plain_block_outlasts_the_backticks_in_it() {
        let shown = shallow(&("- ".repeat(100) + "`````")).unwrap();
        assert!(shown.starts_with("``````\n") && shown.ends_with("\n``````"));
    }
}
