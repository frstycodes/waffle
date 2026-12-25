// Mentions that aren't: with "count every message as a mention" on, a channel you get every message from counts
// them all, and Discord draws such a count grey until someone really mentions you.
use std::collections::HashSet;

use crate::{
    Waffle,
    discord::{Guild, Message, ReadState},
    ui,
};

// The account's notification flag that counts every message from an All Messages channel.
pub(crate) const MENTION_ON_ALL: u64 = 1 << 5;
// A read state's flag: its count holds no real mention.
pub(crate) const LOW_IMPORTANCE: u64 = 1 << 2;

#[derive(Default)]
pub(crate) struct Quiet {
    pub(crate) counts_all: bool,
    // lint-allow(unbounded-growth): channels you're in, each dropped once it's read or mentions you
    channels: HashSet<String>,
}

impl Quiet {
    pub(crate) fn seed(&mut self, flags: u64, channels: Vec<String>) {
        self.counts_all = flags & MENTION_ON_ALL != 0;
        self.channels = channels.into_iter().collect();
    }

    // Counts one message in `channel`. A quiet one never hides a mention already waiting there.
    pub(crate) fn count(&mut self, channel: &str, read: &mut ReadState, weight: Weight) {
        match weight {
            Weight::Mention => _ = self.channels.remove(channel),
            Weight::Message if read.mentions == 0 => _ = self.channels.insert(channel.to_owned()),
            Weight::Message => {}
        }
        read.mentions += 1;
    }

    pub(crate) fn forget(&mut self, channel: &str) {
        self.channels.remove(channel);
    }

    fn tally(&self, channel: &str, count: u32) -> Tally {
        match self.channels.contains(channel) {
            true => Tally { loud: 0, quiet: count },
            false => Tally { loud: count, quiet: 0 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Weight {
    Mention,
    Message,
}

// How a message that isn't a mention counts: only where every message notifies, never in a voice channel's chat.
pub(crate) fn plain_weight(counts_all: bool, every_message: bool, muted: bool, voice: bool) -> Option<Weight> {
    (counts_all && every_message && !muted && !voice).then_some(Weight::Message)
}

// The mentions waiting somewhere, real ones apart from messages that merely count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tally {
    loud: u32,
    quiet: u32,
}

impl Tally {
    pub(crate) fn loud(count: u32) -> Self {
        Self { loud: count, quiet: 0 }
    }

    pub(crate) fn total(self) -> u32 {
        self.loud + self.quiet
    }

    // One real mention turns the whole count red.
    pub(crate) fn variant(self) -> ui::BadgeVariant {
        match self.loud {
            0 => ui::BadgeVariant::Secondary,
            _ => ui::BadgeVariant::Destructive,
        }
    }

    // Its count, or nothing at zero.
    pub(crate) fn badge(self) -> Option<ui::Badge> {
        (self.total() > 0).then(|| ui::Badge::count(self.total()).variant(self.variant()))
    }
}

impl std::ops::Add for Tally {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self { loud: self.loud + other.loud, quiet: self.quiet + other.quiet }
    }
}

impl std::iter::Sum for Tally {
    fn sum<I: Iterator<Item = Self>>(tallies: I) -> Self {
        tallies.fold(Self::default(), |sum, tally| sum + tally)
    }
}

impl Waffle {
    pub(crate) fn mentions(&self, channel_id: &str) -> Tally {
        self.quiet_mentions.tally(channel_id, self.mention_count(channel_id))
    }

    // Whether a server has something unread, and the mentions waiting in it.
    pub(crate) fn guild_badge(&self, guild: &Guild) -> (bool, u32) {
        let (unread, mentions) = self.guild_tally(guild);
        (unread, mentions.total())
    }

    // Adds a message to its channel's count, if it counts there.
    pub(crate) fn count_message(&mut self, message: &Message, cx: &gpui_kit::App) {
        let Some(weight) = self.mention_weight(message, cx) else { return };
        let read = self.read_states.entry(message.channel_id.clone()).or_default();
        self.quiet_mentions.count(&message.channel_id, read, weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_grey_until_someone_mentions_you() {
        let (mut quiet, mut read) = (Quiet::default(), ReadState { last_read: 0, mentions: 0 });
        quiet.count("a", &mut read, Weight::Message);
        quiet.count("a", &mut read, Weight::Message);
        assert_eq!((quiet.tally("a", read.mentions), quiet.tally("a", read.mentions).variant()), (Tally { loud: 0, quiet: 2 }, ui::BadgeVariant::Secondary));
        quiet.count("a", &mut read, Weight::Mention);
        assert_eq!(quiet.tally("a", read.mentions), Tally::loud(3));
        quiet.count("a", &mut read, Weight::Message);
        assert_eq!(quiet.tally("a", read.mentions), Tally::loud(4), "a later message doesn't grey a real mention");
    }

    #[test]
    fn a_server_or_folder_is_grey_only_when_every_count_in_it_is() {
        let quiet = Tally { loud: 0, quiet: 5 };
        assert_eq!([quiet, quiet].into_iter().sum::<Tally>().variant(), ui::BadgeVariant::Secondary);
        assert_eq!((quiet + Tally::loud(1)).variant(), ui::BadgeVariant::Destructive);
        assert_eq!((quiet + Tally::loud(1)).total(), 6);
        assert!(Tally::default().badge().is_none());
    }

    #[test]
    fn plain_messages_count_only_with_the_account_flag_where_all_of_them_notify() {
        assert_eq!(plain_weight(true, true, false, false), Some(Weight::Message));
        for (counts_all, every, muted, voice) in [(false, true, false, false), (true, false, false, false), (true, true, true, false), (true, true, false, true)] {
            assert_eq!(plain_weight(counts_all, every, muted, voice), None);
        }
    }

    #[test]
    fn ready_says_which_counts_are_quiet() {
        let mut quiet = Quiet::default();
        quiet.seed(MENTION_ON_ALL | 16, vec!["a".into()]);
        assert!(quiet.counts_all && quiet.tally("a", 1).variant() == ui::BadgeVariant::Secondary);
        quiet.forget("a");
        assert_eq!(quiet.tally("a", 1), Tally::loud(1));
        quiet.seed(16, Vec::new());
        assert!(!quiet.counts_all);
    }
}
