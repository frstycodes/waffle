//! Stickers offered when all you've written is one word that names one, as Discord offers them.
use super::suggest::{Autocomplete, SuggestLead, Suggestion};
use crate::{Waffle, discord::Sticker};

const MAX: usize = 4;

/// Whether `word` is the sticker's name or one of its tags.
fn named(sticker: &Sticker, word: &str) -> bool {
    let same = |other: &str| other.trim().eq_ignore_ascii_case(word);
    same(&sticker.name) || sticker.tags.split(',').any(same)
}

impl Waffle {
    /// Enter still sends the word: Tab or an arrow picks a sticker in its place.
    pub(crate) fn suggest_stickers_for(&self, text: &str) -> Option<Autocomplete> {
        let word = text.trim();
        if word.chars().count() < 2 || word.contains(char::is_whitespace) || self.composing_unmade() || self.composing_post() {
            return None;
        }
        let ready = self.sticker_usable_here();
        let packs = self.sticker_packs.iter().flatten().flatten().flat_map(|p| &p.stickers);
        let found = self.guilds.iter().flat_map(|g| &g.stickers).chain(packs).filter(|s| named(s, word) && ready(s)).take(MAX);
        let rows = found.map(|s| Suggestion { label: s.name.clone(), insert: String::new(), wire: String::new(), lead: SuggestLead::Sticker(s.clone()), detail: None, color: None }).collect();
        let mut offer = Autocomplete::new(0..text.len(), text);
        offer.optional = true;
        offer.group(format!("Stickers matching {word}"), rows);
        offer.any()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_finds_a_sticker_by_its_name_or_a_whole_tag() {
        let sticker = Sticker { name: "Waffle Wave".into(), tags: "wave, hello".into(), ..Default::default() };
        assert!(named(&sticker, "Hello"));
        assert!(named(&sticker, "wave"));
        assert!(!named(&sticker, "wav"));
    }
}
