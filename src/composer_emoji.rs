// `:` emoji suggestions in the composer: `:` plus two characters lists up to ten matches, your most used
// first. Separators don't count, so `:thisis` finds `:this_is_the_way:` (Discord's substring match doesn't).
use crate::{
    Waffle,
    discord::{Emoji, Guild, perm},
};

const MAX: usize = 10;
// Characters after the `:` before suggestions start, as Discord.
const MIN_QUERY: usize = 2;

/// One emoji offered for a query: its name as typed (`:name:` without colons) and, for a server's own,
/// that server.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EmojiMatch {
    pub emoji: Emoji,
    pub name: String,
    pub server: Option<String>,
}

/// The query in `token` (`:smi` → `smi`) when it should list emoji: long enough, and not already a
/// finished `:name:`.
pub(crate) fn emoji_query(token: &str) -> Option<&str> {
    let query = token.strip_prefix(':')?;
    (query.chars().count() >= MIN_QUERY && !query.contains(':') && !query.contains(char::is_whitespace)).then_some(query)
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '_' | '-' | ' ')).flat_map(char::to_lowercase).collect()
}

/// The best `MAX` of `candidates` for `query`: those whose name holds it, separators ignored, ranked by how
/// often you've used them, then names that start with it, then shorter names.
pub(crate) fn emoji_matches(query: &str, candidates: impl IntoIterator<Item = EmojiMatch>, uses: impl Fn(&Emoji) -> u32) -> Vec<EmojiMatch> {
    let query = squash(query);
    let mut found: Vec<(u32, bool, usize, EmojiMatch)> = candidates
        .into_iter()
        .filter_map(|m| {
            let name = squash(&m.name);
            let at = name.find(&query)?;
            Some((uses(&m.emoji), at == 0, name.len(), m))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    let mut seen = std::collections::HashSet::new();
    found.into_iter().map(|(.., m)| m).filter(|m| seen.insert((m.emoji.id.clone(), m.emoji.name.clone()))).take(MAX).collect()
}

impl Waffle {
    // This server's emoji (every server's with Nitro, as Discord allows), then Unicode by each shortcode.
    pub(crate) fn emoji_suggestions(&self, query: &str) -> Vec<EmojiMatch> {
        let here = self.guild_id.as_deref();
        let away = self.my_account.premium && self.external_allowed(perm::USE_EXTERNAL_EMOJIS);
        let servers = self.guilds.iter().filter(|g| Some(g.id.as_str()) == here || away).flat_map(|g| {
            g.emojis.iter().map(move |e| EmojiMatch { emoji: e.clone(), name: e.name.clone(), server: Some(g.name.clone()) })
        });
        let unicode = emojis::iter().flat_map(|e| e.shortcodes().map(move |code| EmojiMatch { emoji: Emoji::unicode(e.as_str()), name: code.to_owned(), server: None }));
        let (reacted, sent) = (&self.prefs.emoji_uses, &self.prefs.extras.message_emojis);
        let uses = |e: &Emoji| reacted.iter().find(|(u, _)| u == e).map_or(0, |(_, n)| *n).saturating_add(sent.total(e));
        // Favorites lead, most used first among them.
        let favorites = self.favorite_emojis();
        let lead = |e: &Emoji| if favorites.contains(e) { u32::MAX / 2 } else { 0 };
        emoji_matches(query, servers.chain(unicode), |e| lead(e).saturating_add(uses(e)))
    }

    // Matching emoji from your other servers, which only Nitro sends: Discord counts them in one row.
    pub(crate) fn locked_emoji(&self, query: &str) -> Vec<Emoji> {
        let here = self.guild_id.as_deref();
        let others = self.guilds.iter().filter(|g| Some(g.id.as_str()) != here).flat_map(|g| g.emojis.iter().cloned());
        locked_matches(query, others.filter(|_| !self.my_account.premium))
    }

    // Whether you can react or send with an emoji in the open server (or DM), the server looked up once.
    pub(crate) fn emoji_usable_here(&self) -> impl Fn(&Emoji) -> bool + '_ {
        let here = self.guild();
        // A status or a server's own picker isn't held to the open channel.
        let elsewhere = self.emoji_picker.as_ref().is_some_and(|t| !matches!(t, crate::EmojiTarget::Composer | crate::EmojiTarget::Edit | crate::EmojiTarget::Reaction(_)));
        let away = self.my_account.premium && (elsewhere || self.external_allowed(perm::USE_EXTERNAL_EMOJIS));
        move |emoji| emoji_usable(emoji, here, away)
    }

    /// Whether the open chat takes other servers' emoji or stickers, by the permission `bit`. A DM always does.
    pub(crate) fn external_allowed(&self, bit: u64) -> bool {
        let Some(channel) = self.compose_channel().filter(|_| self.guild_id.is_some()) else { return true };
        let id = channel.parent_id.as_deref().filter(|_| crate::discord::is_unmade(&channel.id)).unwrap_or(&channel.id);
        self.can_in(id, bit)
    }

    /// Why an emoji from elsewhere can't be used here.
    pub(crate) fn locked_emoji_reason(&self) -> &'static str {
        match self.my_account.premium {
            true => "This emoji is not available because this server doesn't allow external emojis.",
            false => "This emoji is from one of your servers. Get Nitro to use it everywhere.",
        }
    }
}

/// The emoji of `candidates` whose names hold `query` (separators ignored), each once, for the Nitro row.
pub(crate) fn locked_matches(query: &str, candidates: impl IntoIterator<Item = Emoji>) -> Vec<Emoji> {
    let query = squash(query);
    let mut seen = std::collections::HashSet::new();
    candidates.into_iter().filter(|e| squash(&e.name).contains(&query) && seen.insert(e.id.clone())).collect()
}

/// Discord's rule for using an emoji in a place: Unicode always; a custom one only while available, and from
/// `here` unless you have Nitro.
// GAP: with Nitro, Discord also requires a server you're still in to hold the emoji; not checked.
pub(crate) fn emoji_usable(emoji: &Emoji, here: Option<&Guild>, premium: bool) -> bool {
    let Some(id) = &emoji.id else { return true };
    if here.is_some_and(|g| g.unavailable_emojis.contains(id)) {
        return false;
    }
    premium || here.is_some_and(|g| g.emojis.iter().any(|e| e.id.as_ref() == Some(id)))
}

impl crate::Autocomplete {
    /// The rows Up and Down reach: the Nitro row at the end can't be chosen.
    pub(crate) fn chooseable(&self) -> usize {
        match self.items.last() {
            Some(last) if matches!(last.lead, crate::SuggestLead::Upsell(_)) => self.items.len() - 1,
            _ => self.items.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, glyph: &str) -> EmojiMatch {
        EmojiMatch { emoji: Emoji::unicode(glyph), name: name.into(), server: None }
    }

    #[test]
    fn custom_emoji_need_this_server_or_nitro_and_must_be_available() {
        let custom = |id: &str| Emoji { id: Some(id.into()), name: id.into(), animated: false };
        let here = Guild { emojis: vec![custom("mine"), custom("gone")], unavailable_emojis: vec!["gone".into()], ..Default::default() };
        assert!(emoji_usable(&Emoji::unicode("💯"), None, false));
        assert!(emoji_usable(&custom("mine"), Some(&here), false));
        assert!(!emoji_usable(&custom("elsewhere"), Some(&here), false));
        assert!(!emoji_usable(&custom("mine"), None, false));
        assert!(emoji_usable(&custom("elsewhere"), Some(&here), true));
        assert!(!emoji_usable(&custom("gone"), Some(&here), false));
        assert!(!emoji_usable(&custom("gone"), Some(&here), true));
    }

    #[test]
    fn the_nitro_row_counts_each_matching_emoji_once() {
        let custom = |id: &str, name: &str| Emoji { id: Some(id.into()), name: name.into(), animated: false };
        let all = [custom("1", "pandadance"), custom("2", "pat_pat"), custom("1", "pandadance"), custom("3", "party")];
        let names = |q: &str| locked_matches(q, all.clone()).into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!(names("pa"), ["pandadance", "pat_pat", "party"]);
        assert_eq!(names("patp"), ["pat_pat"]);
        assert!(names("zz").is_empty());
    }

    #[test]
    fn query_needs_two_characters_and_an_open_code() {
        assert_eq!(emoji_query(":sm"), Some("sm"));
        assert_eq!(emoji_query(":s"), None);
        assert_eq!(emoji_query(":smile:"), None);
        assert_eq!(emoji_query("smile"), None);
    }

    #[test]
    fn matches_ignore_separators_and_rank_use_then_prefix_then_length() {
        let all = [named("this_is_the_way", "a"), named("smile", "b"), named("smiley_cat", "c"), named("grinning_smile", "d"), named("smirk", "e")];
        let names = |q: &str, used: &str| emoji_matches(q, all.clone(), |e| u32::from(e.name == used)).into_iter().map(|m| m.name).collect::<Vec<_>>();
        assert_eq!(names("thisis", ""), ["this_is_the_way"]);
        assert_eq!(names("smil", ""), ["smile", "smiley_cat", "grinning_smile"]);
        assert_eq!(names("smil", "d"), ["grinning_smile", "smile", "smiley_cat"]);
    }

    #[test]
    fn one_row_per_emoji_however_many_shortcodes_match() {
        let all = [named("grin", "x"), named("grinning", "x")];
        assert_eq!(emoji_matches("grin", all, |_| 0).len(), 1);
    }
}
