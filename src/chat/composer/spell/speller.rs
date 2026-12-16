// The OS speller. NSSpellChecker answers in UTF-16 units; the composer's text is UTF-8, so every range is
// converted at the edge.
use std::ops::Range;

#[cfg(target_os = "macos")]
mod mac {
    use std::ops::Range;

    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSNotFound, NSRange, NSString};

    // Which of its documents the speller keeps ignored words under: Waffle has the one.
    const DOCUMENT: isize = 0;

    pub(super) fn misspelled(text: &str) -> Vec<Range<usize>> {
        let checker = NSSpellChecker::sharedSpellChecker();
        let string = NSString::from_str(text);
        let found = super::walk(text.encode_utf16().count(), |from| {
            let word = checker.checkSpellingOfString_startingAt(&string, from as isize);
            (word.location != NSNotFound as usize).then(|| word.location..word.location + word.length)
        });
        super::to_bytes(text, &found)
    }

    pub(super) fn suggestions(text: &str, word: &Range<usize>, limit: usize) -> Vec<String> {
        let units = text[..word.start].encode_utf16().count()..text[..word.end].encode_utf16().count();
        let range = NSRange { location: units.start, length: units.len() };
        let guesses = NSSpellChecker::sharedSpellChecker().guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &NSString::from_str(text), None, DOCUMENT);
        guesses.into_iter().flat_map(|guesses| guesses.to_vec()).take(limit).map(|guess| guess.to_string()).collect()
    }

    pub(super) fn learn(word: &str) {
        NSSpellChecker::sharedSpellChecker().learnWord(&NSString::from_str(word));
    }
}

/// Where `text` is misspelled, as byte ranges.
pub(super) fn misspelled(text: &str) -> Vec<Range<usize>> {
    #[cfg(target_os = "macos")]
    return mac::misspelled(text);
    #[cfg(not(target_os = "macos"))]
    return {
        let _ = text;
        Vec::new()
    };
}

/// The speller's best replacements for the word at `word`, best first.
pub(super) fn suggestions(text: &str, word: &Range<usize>, limit: usize) -> Vec<String> {
    #[cfg(target_os = "macos")]
    return mac::suggestions(text, word, limit);
    #[cfg(not(target_os = "macos"))]
    return {
        let _ = (text, word, limit);
        Vec::new()
    };
}

/// Teaches the speller a word, so it stops flagging it everywhere.
pub(super) fn learn(word: &str) {
    #[cfg(target_os = "macos")]
    mac::learn(word);
    #[cfg(not(target_os = "macos"))]
    let _ = word;
}

// Every word `check` flags from each offset on. The OS speller wraps to the start after the last one, so a word
// found before `from` ends the walk instead of going round forever.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn walk(end: usize, mut check: impl FnMut(usize) -> Option<Range<usize>>) -> Vec<Range<usize>> {
    let (mut found, mut from) = (Vec::new(), 0);
    while from < end {
        let Some(word) = check(from).filter(|word| word.start >= from && !word.is_empty()) else { break };
        from = word.end;
        found.push(word);
    }
    found
}

// UTF-16 ranges into `text` as byte ranges. A range that doesn't land on characters is dropped.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn to_bytes(text: &str, units: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut offsets = Vec::new();
    let mut unit = 0;
    for (byte, c) in text.char_indices() {
        offsets.push((unit, byte));
        unit += c.len_utf16();
    }
    offsets.push((unit, text.len()));
    let byte_at = |unit: usize| offsets.binary_search_by_key(&unit, |(u, _)| *u).ok().map(|i| offsets[i].1);
    units.iter().filter_map(|r| Some(byte_at(r.start)?..byte_at(r.end)?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_ranges_land_on_bytes() {
        let text = "a \u{1F600} wrod é wrod";
        // "a ", the emoji (2 units, 4 bytes), " ", "wrod" at units 5..9, " é " , "wrod" at units 12..16.
        assert_eq!(to_bytes(text, &[5..9, 12..16]), [7..11, 15..19]);
        assert_eq!(to_bytes(text, std::slice::from_ref(&(3..4))), Vec::<Range<usize>>::new(), "inside the emoji");
    }

    #[test]
    fn a_speller_that_wraps_to_the_start_ends_the_walk() {
        let words = [2..5, 9..12];
        // As NSSpellChecker answers: the next word at or after `from`, else the first one again.
        let check = |from: usize| words.iter().find(|w| w.start >= from).or(words.first()).cloned();
        assert_eq!(walk(20, check), words);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "the OS spell service answers only inside an app's run loop: a test binary gets nothing on a worker thread and hangs on the main one"]
    fn the_os_speller_flags_a_misspelling_and_suggests_the_word() {
        let text = "that was recieved yesterday";
        let words = misspelled(text);
        assert_eq!(words.iter().map(|w| &text[w.clone()]).collect::<Vec<_>>(), ["recieved"]);
        assert!(suggestions(text, &words[0], 5).iter().any(|s| s == "received"));
    }
}
