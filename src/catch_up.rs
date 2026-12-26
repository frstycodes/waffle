// Catch up (design/explore-catch-up.html, direction E): a server channel with many unread messages opens
// skimmed. Chatter since your read position folds into counted rows, what mattered stays in place with its
// reason above it, and the bar over the feed indexes it: each chip steps through its messages where they sit.
// Everything is picked by counting what the messages already carry; nothing is generated.
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

use gpui_kit::Context;

use crate::{
    Waffle,
    discord::{ChannelKind, Message},
    icons::Glyph,
    system_message::{Shape, shape},
};

// Below this many unread messages from others, the NEW line is enough.
pub(crate) const THRESHOLD: usize = 50;
// How far back it reads to reach your read position: twenty pages of fifty.
// Not verified: how Discord's rate limit on message history takes twenty pages in a row.
pub(crate) const MAX_READ_BACK: usize = 1000;
// Runs of chatter shorter than this stay open: folding one or two messages saves nothing.
const MIN_FOLD: usize = 3;
// "Took off": the most reacted-to and replied-to messages, at most this many, each with at least
// `TOOK_OFF_FLOOR` and at least `TOOK_OFF_OVER_MEAN` times the unread messages' mean, so a quiet channel's
// single 👍 never qualifies.
const TOOK_OFF: usize = 3;
const TOOK_OFF_FLOOR: u32 = 5;
const TOOK_OFF_OVER_MEAN: u32 = 3;

// Why a message stays open in the skim. The order is the label's priority and the chips' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Reason {
    ForYou,
    TookOff,
    Happened,
    Shared,
}

impl Reason {
    pub(crate) const ALL: [Reason; 4] = [Reason::ForYou, Reason::TookOff, Reason::Happened, Reason::Shared];

    pub(crate) fn glyph(self) -> Glyph {
        match self {
            Reason::ForYou => Glyph::At,
            Reason::TookOff => Glyph::Fire,
            Reason::Happened => Glyph::Rows,
            Reason::Shared => Glyph::Gallery,
        }
    }

    // The chip's words after its count.
    pub(crate) fn chip(self) -> &'static str {
        match self {
            Reason::ForYou => "for you",
            Reason::TookOff => "took off",
            Reason::Happened => "happened",
            Reason::Shared => "shared",
        }
    }

    // The line above a kept message.
    pub(crate) fn label(self, message: &Message, me: &str) -> &'static str {
        match self {
            Reason::ForYou if message.reply.as_ref().is_some_and(|r| r.author.id == me) => "Replied to you",
            Reason::ForYou => "Mentioned you",
            Reason::TookOff => "Took off",
            Reason::Happened => "Happened",
            Reason::Shared => "Shared",
        }
    }
}

// One channel's skim: indexes into its messages.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Skim {
    // Unread messages from others.
    pub unread: usize,
    // Kept messages and why, by index, ascending.
    pub kept: Vec<(usize, Reason)>,
    // Folded chatter, ascending, never overlapping a kept or hidden message.
    pub chatter: Vec<Range<usize>>,
    // Who wrote the unread messages: author id and count, most first.
    pub people: Vec<(String, usize)>,
}

impl Skim {
    pub(crate) fn steps(&self, reason: Reason) -> Vec<usize> {
        self.kept.iter().filter(|(_, r)| *r == reason).map(|(ix, _)| *ix).collect()
    }

    // Nothing stood out: the bar shrinks to one line.
    pub(crate) fn quiet(&self) -> bool {
        self.kept.is_empty()
    }
}

/// `read`: the last read message's order. `mentions_me`: whether a message pings you (you, a role of yours,
/// @everyone). `hidden`: whether message `ix` is already folded (blocked or ignored), so chatter stops there.
pub(crate) fn skim(messages: &[Message], read: u64, me: &str, mentions_me: impl Fn(&Message) -> bool, hidden: impl Fn(usize) -> bool) -> Skim {
    let start = messages.partition_point(|m| crate::order(&m.id) <= read);
    let fresh = start..messages.len();
    let others: Vec<usize> = fresh.clone().filter(|&ix| messages[ix].author.id != me && shape(&messages[ix]) != Shape::Hidden).collect();
    let mut replies: HashMap<&str, u32> = HashMap::new();
    for &ix in &others {
        if let Some(to) = &messages[ix].reply_to {
            *replies.entry(to.as_str()).or_default() += 1;
        }
    }
    let score = |m: &Message| m.reactions.iter().map(|r| r.count).sum::<u32>() + replies.get(m.id.as_str()).copied().unwrap_or(0);
    let mean = match others.len() {
        0 => 0,
        n => others.iter().map(|&ix| score(&messages[ix])).sum::<u32>() / n as u32,
    };
    let bar = TOOK_OFF_FLOOR.max(mean * TOOK_OFF_OVER_MEAN);
    let mut ranked: Vec<usize> = others.iter().copied().filter(|&ix| score(&messages[ix]) >= bar).collect();
    ranked.sort_by_key(|&ix| std::cmp::Reverse(score(&messages[ix])));
    ranked.truncate(TOOK_OFF);

    let mut kept = Vec::new();
    for &ix in &others {
        let m = &messages[ix];
        let reason = if mentions_me(m) || m.reply.as_ref().is_some_and(|r| r.author.id == me) {
            Some(Reason::ForYou)
        } else if ranked.contains(&ix) {
            Some(Reason::TookOff)
        } else if happened(m) {
            Some(Reason::Happened)
        } else if shared(m) {
            Some(Reason::Shared)
        } else {
            None
        };
        if let Some(reason) = reason.filter(|_| !hidden(ix)) {
            kept.push((ix, reason));
        }
    }

    let mut chatter = Vec::new();
    let mut run: Option<usize> = None;
    let close = |run: &mut Option<usize>, end: usize, chatter: &mut Vec<Range<usize>>| {
        if let Some(from) = run.take()
            && end - from >= MIN_FOLD
        {
            chatter.push(from..end);
        }
    };
    for ix in fresh.clone() {
        let breaks = hidden(ix) || kept.binary_search_by_key(&ix, |(at, _)| *at).is_ok();
        match (breaks, run) {
            (true, _) => close(&mut run, ix, &mut chatter),
            (false, None) => run = Some(ix),
            (false, Some(_)) => {}
        }
    }
    close(&mut run, fresh.end, &mut chatter);

    let mut people: Vec<(String, usize)> = Vec::new();
    for &ix in &others {
        let id = &messages[ix].author.id;
        match people.iter_mut().find(|(p, _)| p == id) {
            Some((_, n)) => *n += 1,
            None => people.push((id.clone(), 1)),
        }
    }
    // Stable: people with as many messages stay in the order they first spoke.
    people.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    Skim { unread: others.len(), kept, chatter, people }
}

// Threads started, polls opened, events and notices (a pin, a join, a boost).
fn happened(m: &Message) -> bool {
    m.thread.is_some() || m.poll.is_some() || matches!(shape(m), Shape::Line | Shape::ThreadStarter)
}

// Pictures, videos and links people posted; a bot's cards are its own business.
fn shared(m: &Message) -> bool {
    !m.author.bot && m.application_id.is_none() && (!m.media.is_empty() || m.embeds.iter().any(|e| e.url.is_some()))
}

// What the open channel's catch-up is doing.
#[derive(Default)]
pub(crate) struct CatchUp {
    // Show all: every fold open, reasons kept.
    pub all: bool,
    // The chip being stepped through and where it is.
    pub step: Option<(Reason, usize)>,
    // The chip under the pointer and its hop's number, so each new hover hops its faces once.
    pub hover: Option<(Reason, u32)>,
    pub hops: u32,
    // The skim as last derived, and what it was derived from.
    cache: RefCell<Option<(Key, Rc<Skim>)>>,
}

#[derive(Clone, PartialEq)]
struct Key {
    channel_id: String,
    read: u64,
    count: usize,
    newest: Option<String>,
    hidden: usize,
}

impl Waffle {
    /// The open channel's skim, while it applies: a server channel with at least `THRESHOLD` unread messages from
    /// others. Derived again only when its messages, read position or folds change.
    pub(crate) fn skim(&self, cx: &gpui_kit::App) -> Option<Rc<Skim>> {
        let channel = self.channel.as_ref()?;
        if channel.kind == ChannelKind::Dm {
            return None;
        }
        let read = self.unread_marker?;
        let feed = self.feeds.get(&channel.id)?;
        let messages = &feed.messages;
        let hidden = crate::hidden::runs(messages, |id| self.hidden_author(id));
        let key = Key { channel_id: channel.id.clone(), read, count: messages.len(), newest: messages.last().map(|m| m.id.clone()), hidden: hidden.len() };
        let cached = self.catch_up.cache.borrow().as_ref().filter(|(k, _)| *k == key).map(|(_, s)| s.clone());
        let skim = match cached {
            Some(skim) => skim,
            None => {
                let me = self.my_id();
                let skim = Rc::new(skim(messages, read, me, |m| self.mentions_me(m, cx), |ix| crate::hidden::run_at(&hidden, ix).is_some()));
                *self.catch_up.cache.borrow_mut() = Some((key, skim.clone()));
                skim
            }
        };
        (skim.unread >= THRESHOLD).then_some(skim)
    }

    // Opening a channel starts its skim folded, on no chip.
    pub(crate) fn reset_catch_up(&mut self) {
        self.catch_up.all = false;
        self.catch_up.step = None;
    }

    /// Loads older pages until the read position is loaded, up to `MAX_READ_BACK` messages, so the skim covers
    /// everything you missed. Called after each page lands; `load_older` keeps it to one request at a time.
    pub(crate) fn read_back(&mut self, cx: &mut Context<Self>) {
        let (Some(read), Some(channel)) = (self.unread_marker, self.channel.as_ref()) else { return };
        if channel.kind == ChannelKind::Dm {
            return;
        }
        let Some(feed) = self.feeds.get(&channel.id) else { return };
        let short = feed.messages.first().is_some_and(|m| crate::order(&m.id) > read);
        if short && feed.has_more && feed.messages.len() >= THRESHOLD && feed.messages.len() < MAX_READ_BACK {
            self.load_older(cx);
        }
    }

    // The next message for `reason`'s chip, from where it last stood.
    pub(crate) fn step_catch_up(&mut self, reason: Reason, cx: &mut Context<Self>) {
        let Some(skim) = self.skim(cx) else { return };
        let steps = skim.steps(reason);
        if steps.is_empty() {
            return;
        }
        let at = match self.catch_up.step {
            Some((r, at)) if r == reason => (at + 1) % steps.len(),
            _ => 0,
        };
        self.catch_up.step = Some((reason, at));
        let Some(id) = self.channel.as_ref().and_then(|c| self.feeds.get(&c.id)).and_then(|f| f.messages.get(steps[at])).map(|m| m.id.clone()) else { return };
        self.jump_to(id, cx);
        self.redraw(crate::part::Column::Main, cx);
    }

    pub(crate) fn toggle_show_all(&mut self, cx: &mut Context<Self>) {
        self.catch_up.all = !self.catch_up.all;
        self.redraw(crate::part::Column::Main, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Reaction, User};

    const ME: &str = "me";

    fn msg(id: u64, author: &str) -> Message {
        Message { id: id.to_string(), author: User { id: author.into(), ..Default::default() }, ..Default::default() }
    }

    fn reacted(mut m: Message, count: u32) -> Message {
        m.reactions = vec![Reaction { emoji: crate::discord::Emoji { id: None, name: "🧇".into(), animated: false }, count, me: false, burst_count: 0 }];
        m
    }

    // Ten read messages, then `n` unread ones from three people.
    fn channel(n: u64) -> Vec<Message> {
        (1..=10 + n).map(|id| msg(id, ["ana", "kai", "mira"][id as usize % 3])).collect()
    }

    fn run(messages: &[Message], mentions: &[u64]) -> Skim {
        skim(messages, 10, ME, |m| mentions.contains(&crate::order(&m.id)), |_| false)
    }

    #[test]
    fn plain_chatter_folds_into_one_run_after_the_read_position() {
        let s = run(&channel(60), &[]);
        assert_eq!(s.unread, 60);
        assert!(s.quiet());
        assert_eq!(s.chatter, vec![10..70]);
        assert_eq!(s.people.iter().map(|(_, n)| n).sum::<usize>(), 60);
    }

    #[test]
    fn kept_messages_split_the_chatter_and_carry_their_reason() {
        let mut m = channel(60);
        m[20] = reacted(m[20].clone(), 12);
        m[40].reply = Some(Box::new(msg(5, ME)));
        let s = run(&m, &[31]);
        assert_eq!(s.kept, vec![(20, Reason::TookOff), (30, Reason::ForYou), (40, Reason::ForYou)]);
        assert_eq!(s.chatter, vec![10..20, 21..30, 31..40, 41..70]);
        assert_eq!(s.steps(Reason::ForYou), vec![30, 40]);
    }

    #[test]
    fn took_off_needs_the_floor_and_keeps_the_top_three() {
        let mut m = channel(60);
        for (ix, count) in [(12, 4), (14, 9), (16, 30), (18, 7), (22, 20)] {
            m[ix] = reacted(m[ix].clone(), count);
        }
        let s = run(&m, &[]);
        let took: Vec<usize> = s.steps(Reason::TookOff);
        assert_eq!(took, vec![14, 16, 22]);
    }

    #[test]
    fn short_runs_stay_open_and_hidden_messages_break_runs() {
        let mut m = channel(6);
        m[12] = reacted(m[12].clone(), 9);
        // 10..12 is two messages: open. 13..16 is three: folded.
        let s = run(&m, &[]);
        assert_eq!(s.chatter, vec![13..16]);
        let s = skim(&m, 10, ME, |_| false, |ix| ix == 14);
        assert_eq!(s.chatter, Vec::<Range<usize>>::new());
    }

    #[test]
    fn own_messages_and_bots_never_count_or_get_kept() {
        let mut m = channel(4);
        m.push(msg(15, ME));
        let mut card = msg(16, "bot");
        card.author.bot = true;
        card.media = vec![Default::default()];
        m.push(card);
        let s = run(&m, &[]);
        assert_eq!(s.unread, 5);
        assert!(s.kept.is_empty());
        assert_eq!(s.chatter, vec![10..16]);
    }

    #[test]
    fn nothing_unread() {
        let s = run(&channel(0), &[]);
        assert_eq!(s, Skim::default());
    }
}
