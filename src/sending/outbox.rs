// Text messages leave a channel one at a time, in the order they were written. One that Discord refuses takes those
// still waiting behind it with it, so a conversation never arrives with a hole in it.
use std::collections::{HashMap, VecDeque};

use futures::channel::oneshot;
use gpui_kit::Context;

use crate::{Waffle, discord::SendState};

// A channel's line: each message's nonce and what tells it to go.
type Line = VecDeque<(String, Option<oneshot::Sender<()>>)>;

#[derive(Default)]
pub(crate) struct Outbox(
    // By channel, the front message already on its way.
    HashMap<String, Line>, // lint-allow(unbounded-growth): a line is dropped once its last message settles
);

impl Outbox {
    // Joins the channel's line. Resolves when it's this message's turn, to false if it never comes.
    pub(crate) fn join(&mut self, channel_id: &str, nonce: &str) -> impl Future<Output = bool> + use<> {
        let (go, turn) = oneshot::channel();
        let line = self.0.entry(channel_id.to_owned()).or_default();
        line.push_back((nonce.to_owned(), Some(go)));
        if line.len() == 1 {
            start(line);
        }
        async move { turn.await.is_ok() }
    }

    // A message was sent or refused: the next one goes, or those waiting won't, and their nonces come back.
    fn settled(&mut self, channel_id: &str, nonce: &str, sent: bool) -> Vec<String> {
        let Some(line) = self.0.get_mut(channel_id) else { return Vec::new() };
        let leads = line.front().is_some_and(|(n, _)| n == nonce);
        if leads {
            line.pop_front();
        }
        let dropped = match sent {
            true => Vec::new(),
            // An upload has no place in the line, so the text message at its front is still on its way.
            false => line.split_off(usize::from(!leads).min(line.len())).into_iter().map(|(n, _)| n).collect(),
        };
        if leads {
            start(line);
        }
        if line.is_empty() {
            self.0.remove(channel_id);
        }
        dropped
    }

    // A message deleted before its turn. The one already on its way settles as any other.
    pub(super) fn leave(&mut self, channel_id: &str, nonce: &str) {
        if let Some(line) = self.0.get_mut(channel_id) {
            line.retain(|(n, go)| n != nonce || go.is_none());
        }
    }
}

fn start(line: &mut VecDeque<(String, Option<oneshot::Sender<()>>)>) {
    if let Some(go) = line.front_mut().and_then(|(_, go)| go.take()) {
        let _ = go.send(());
    }
}

impl Waffle {
    pub(super) fn next_in_line(&mut self, channel_id: &str, nonce: &str, sent: bool, cx: &mut Context<Self>) {
        let dropped = self.desk.outbox.settled(channel_id, nonce, sent);
        if dropped.is_empty() {
            return;
        }
        if let Some(feed) = self.feeds.get_mut(channel_id) {
            let waiting = |m: &&mut crate::discord::Message| m.state == SendState::Sending && m.nonce.as_ref().is_some_and(|n| dropped.contains(n));
            std::sync::Arc::make_mut(&mut feed.messages).iter_mut().filter(waiting).for_each(|m| m.state = SendState::Failed);
        }
        self.redraw_main(cx);
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;

    use super::*;

    #[test]
    fn a_channel_sends_in_order() {
        let mut outbox = Outbox::default();
        let first = outbox.join("1", "a");
        let mut second = Box::pin(outbox.join("1", "b"));
        let other = outbox.join("2", "c");
        assert_eq!((first.now_or_never(), other.now_or_never()), (Some(true), Some(true)));
        assert_eq!(second.as_mut().now_or_never(), None, "waits for the one before it");
        assert!(outbox.settled("1", "a", true).is_empty());
        assert_eq!(second.now_or_never(), Some(true));
        outbox.settled("1", "b", true);
        assert!(!outbox.0.contains_key("1"));
    }

    #[test]
    fn a_refusal_takes_those_waiting_with_it() {
        let mut outbox = Outbox::default();
        let (_first, second, third) = (outbox.join("1", "a"), outbox.join("1", "b"), outbox.join("1", "c"));
        assert_eq!(outbox.settled("1", "a", false), ["b", "c"]);
        assert_eq!((second.now_or_never(), third.now_or_never()), (Some(false), Some(false)));
        assert_eq!(outbox.join("1", "d").now_or_never(), Some(true), "the next one starts over");
    }

    #[test]
    fn a_refused_upload_spares_the_message_on_its_way() {
        let mut outbox = Outbox::default();
        let (first, second) = (outbox.join("1", "a"), outbox.join("1", "b"));
        assert_eq!(outbox.settled("1", "upload", false), ["b"]);
        assert_eq!((first.now_or_never(), second.now_or_never()), (Some(true), Some(false)));
    }

    #[test]
    fn a_deleted_message_leaves_the_line() {
        let mut outbox = Outbox::default();
        let (_first, second, third) = (outbox.join("1", "a"), outbox.join("1", "b"), outbox.join("1", "c"));
        outbox.leave("1", "b");
        outbox.leave("1", "a");
        outbox.settled("1", "a", true);
        assert_eq!((second.now_or_never(), third.now_or_never()), (Some(false), Some(true)));
    }
}
