// How often you've put each emoji in a message. Reactions are counted apart, in `Prefs`, as Discord keeps two lists.
use serde::{Deserialize, Serialize};

use super::prefs::{FRECENCY_SAMPLES, frecency};
use crate::discord::Emoji;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tally {
    pub emoji: Emoji,
    pub total: u32,
    // Unix seconds, newest last, at most FRECENCY_SAMPLES.
    pub recent: Vec<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EmojiUses {
    // lint-allow(unbounded-growth): one entry per distinct emoji you have sent, a few hundred in practice
    tallies: Vec<Tally>,
}

impl EmojiUses {
    pub fn all(&self) -> impl Iterator<Item = &Tally> {
        self.tallies.iter()
    }

    pub fn clear(&mut self) {
        self.tallies.clear();
    }

    pub fn total(&self, emoji: &Emoji) -> u32 {
        self.tallies.iter().find(|t| t.emoji == *emoji).map_or(0, |t| t.total)
    }

    pub fn record(&mut self, emoji: &Emoji, now: i64) {
        let tally = self.tally(emoji);
        tally.total += 1;
        tally.recent.push(now);
        trim(&mut tally.recent);
    }

    /// Discord's list for this account: the higher count, and both sets of times.
    pub fn merge(&mut self, remote: Vec<(Emoji, u32, Vec<i64>)>) {
        for (emoji, total, recent) in remote {
            let tally = self.tally(&emoji);
            tally.total = tally.total.max(total);
            tally.recent.extend(recent);
            tally.recent.sort_unstable();
            tally.recent.dedup();
            trim(&mut tally.recent);
        }
    }

    /// The most used of those `usable` allows, topped up from `pad` without repeats.
    pub fn frequent(&self, n: usize, pad: &[&str], usable: impl Fn(&Emoji) -> bool, now: i64) -> Vec<Emoji> {
        let mut used: Vec<&Tally> = self.tallies.iter().filter(|t| usable(&t.emoji)).collect();
        used.sort_by_key(|t| std::cmp::Reverse(frecency(t.total, &t.recent, now)));
        let mut out: Vec<Emoji> = used.into_iter().take(n).map(|t| t.emoji.clone()).collect();
        for emoji in pad.iter().map(|name| Emoji::unicode(name)) {
            if out.len() < n && !out.contains(&emoji) {
                out.push(emoji);
            }
        }
        out
    }

    fn tally(&mut self, emoji: &Emoji) -> &mut Tally {
        let at = self.tallies.iter().position(|t| t.emoji == *emoji).unwrap_or_else(|| {
            self.tallies.push(Tally { emoji: emoji.clone(), total: 0, recent: Vec::new() });
            self.tallies.len() - 1
        });
        &mut self.tallies[at]
    }
}

fn trim(recent: &mut Vec<i64>) {
    let excess = recent.len().saturating_sub(FRECENCY_SAMPLES);
    recent.drain(..excess);
}

/// The emoji in a message as it's sent, each once: `<:name:id>` marks and Unicode ones, families and flags whole.
pub fn emojis_in(content: &str) -> Vec<Emoji> {
    let mut found: Vec<Emoji> = Vec::new();
    let mut rest = content;
    while let Some(first) = rest.chars().next() {
        let (emoji, len) = match custom_at(rest).or_else(|| unicode_at(rest)) {
            Some((emoji, len)) => (Some(emoji), len),
            None => (None, first.len_utf8()),
        };
        found.extend(emoji.filter(|e| !found.contains(e)));
        rest = &rest[len..];
    }
    found
}

fn custom_at(text: &str) -> Option<(Emoji, usize)> {
    let animated = text.starts_with("<a:");
    let inner = text.strip_prefix(if animated { "<a:" } else { "<:" })?;
    let (name, after) = inner.split_once(':')?;
    let (id, _) = after.split_once('>')?;
    let whole = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    let lead = text.len() - inner.len();
    whole.then(|| (Emoji { id: Some(id.to_owned()), name: name.to_owned(), animated }, lead + name.len() + 1 + id.len() + 1))
}

fn unicode_at(text: &str) -> Option<(Emoji, usize)> {
    const LONGEST: usize = 48;
    let digit = |c: char| c.is_ascii_digit() || matches!(c, '#' | '*');
    text.chars().next().filter(|c| !c.is_ascii() || digit(*c))?;
    let len = (1..=text.len().min(LONGEST)).rev().filter(|&n| text.is_char_boundary(n)).find(|&n| emojis::get(&text[..n]).is_some())?;
    Some((Emoji::unicode(&text[..len]), len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(found: &[Emoji]) -> Vec<&str> {
        found.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn a_messages_emoji_are_found_once_each() {
        let found = emojis_in("hi 👍 <:blob:42> 5 👍<a:spin:7> 👨‍👩‍👧 <:not an emoji:1> 1️⃣");
        assert_eq!(names(&found), ["👍", "blob", "spin", "👨‍👩‍👧", "1️⃣"]);
        assert_eq!((found[1].id.as_deref(), found[2].animated), (Some("42"), true));
        assert!(emojis_in("plain words, 100%").is_empty());
    }

    #[test]
    fn the_most_used_lead_and_locked_ones_are_left_out() {
        let (fire, wave, locked) = (Emoji::unicode("🔥"), Emoji::unicode("👋"), Emoji { id: Some("1".into()), name: "elsewhere".into(), animated: false });
        let mut uses = EmojiUses::default();
        uses.record(&fire, 100);
        (0..3).for_each(|at| uses.record(&wave, at));
        (0..9).for_each(|at| uses.record(&locked, at));
        assert_eq!(names(&uses.frequent(3, &["👋", "💯"], |e| *e != locked, 200)), ["👋", "🔥", "💯"]);
        assert_eq!(uses.total(&wave), 3);
    }

    #[test]
    fn discords_list_merges_without_counting_twice() {
        let fire = Emoji::unicode("🔥");
        let mut uses = EmojiUses::default();
        uses.record(&fire, 100);
        uses.merge(vec![(fire.clone(), 5, (90..101).collect())]);
        let tally = uses.all().next().unwrap();
        assert_eq!((tally.total, tally.recent.len(), tally.recent.last()), (5, FRECENCY_SAMPLES, Some(&100)));
    }
}
