// The words a search was for, lit in its results: each becomes a `waffle://found` link, which `pills.rs` draws.
use super::{markdown::{ProseCache, outside_code}, wire::links_in, *};

pub(super) const FOUND: &str = "waffle://found";

// A shorter word only lights where it stands alone: "a" is not every word that starts with one.
const PREFIX_FROM: usize = 3;

// The words in what was typed, quotes and signs aside.
fn words(typed: &str) -> Vec<String> {
    typed.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

impl RowContext {
    // The same context for a search's results. Its texts are read again, with the words lit.
    pub(crate) fn finding(self: Rc<Self>, typed: &str) -> Rc<Self> {
        let words = words(typed);
        let mut ctx = self;
        if let Some(own) = Rc::get_mut(&mut ctx).filter(|_| !words.is_empty()) {
            own.prose = Rc::new(ProseCache::finding(words));
        }
        ctx
    }
}

// Where `word` (a run of letters and digits) lights: all of it when it is or starts with one looked for. Scripts
// without spaces run whole sentences together, so there it's only the part that matched.
fn lit(word: &str, wanted: &[String]) -> Option<std::ops::Range<usize>> {
    let lower = word.to_lowercase();
    wanted.iter().find_map(|w| {
        if lower == *w || (w.chars().count() >= PREFIX_FROM && lower.starts_with(w.as_str())) {
            return Some(0..word.len());
        }
        (!w.is_ascii()).then(|| word.find(w.as_str())).flatten().map(|at| at..at + w.len())
    })
}

// What a link covers, its label included: words in one stay as they are.
fn covered(text: &str) -> Vec<std::ops::Range<usize>> {
    let ours = text.match_indices("](waffle://").filter_map(|(at, _)| Some(text[..at].rfind('[')?..at + text[at..].find(')')? + 1));
    links_in(text).into_iter().map(|(link, _)| link).chain(ours).collect()
}

pub(super) fn mark(text: &str, wanted: &[String]) -> String {
    if wanted.is_empty() {
        return text.to_owned();
    }
    outside_code(text, |part| {
        let covered = covered(part);
        let (mut out, mut at) = (String::with_capacity(part.len() + 32), 0);
        while let Some(start) = part[at..].find(char::is_alphanumeric).map(|i| at + i) {
            out.push_str(&part[at..start]);
            if let Some(link) = covered.iter().find(|link| link.contains(&start)) {
                out.push_str(&part[start..link.end]);
                at = link.end;
                continue;
            }
            let end = part[start..].find(|c: char| !c.is_alphanumeric()).map_or(part.len(), |i| start + i);
            let word = &part[start..end];
            match lit(word, wanted) {
                Some(hit) => out.push_str(&format!("{}[{}]({FOUND}){}", &word[..hit.start], &word[hit.clone()], &word[hit.end..])),
                None => out.push_str(word),
            }
            at = end;
        }
        out.push_str(&part[at..]);
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_searched_for_light_up_in_text_alone() {
        let find = |text: &str, typed: &str| mark(text, &words(typed));
        assert_eq!(find("Fix the audio bug, AUDIOPHILES", "audio \"fix\""), "[Fix](waffle://found) the [audio](waffle://found) bug, [AUDIOPHILES](waffle://found)");
        assert_eq!(find("a cat ate", "a"), "[a](waffle://found) cat ate");
        assert_eq!(find("`audio` https://audio.io/audio [@audio](waffle://user/1) audio", "audio"), "`audio` https://audio.io/audio [@audio](waffle://user/1) [audio](waffle://found)");
        assert_eq!(find("今日は天気です", "天気"), "今日は[天気](waffle://found)です");
        assert_eq!(find("nothing", ""), "nothing");
    }
}
