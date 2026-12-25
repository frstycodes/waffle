//! Whether a reply pings its author, remembered per channel.
use gpui_kit::Context;

use crate::{Waffle, discord::Message};

const REMEMBERED: usize = 200;

fn remembered(pings: &[(String, bool)], channel_id: &str) -> Option<bool> {
    pings.iter().rev().find(|(id, _)| id == channel_id).map(|(_, on)| *on)
}

fn remember(pings: &mut Vec<(String, bool)>, channel_id: &str, on: bool) {
    pings.retain(|(id, _)| id != channel_id);
    pings.push((channel_id.to_owned(), on));
    let over = pings.len().saturating_sub(REMEMBERED);
    pings.drain(..over);
}

impl Waffle {
    /// How a reply to `message` starts: as the last one in its channel was left, else as Settings › Notifications says. Yourself you never ping.
    pub(crate) fn ping_by_default(&self, message: &Message) -> bool {
        message.author.id != self.my_id() && remembered(&self.prefs.reply_pings, &message.channel_id).unwrap_or(self.prefs.extras.reply_pings)
    }

    /// The reply bar's switch. A reply to yourself says nothing about how you want the others.
    pub(crate) fn toggle_reply_ping(&mut self, cx: &mut Context<Self>) {
        self.reply_ping = !self.reply_ping;
        let on = self.reply_ping;
        if let Some(channel_id) = self.replying.as_ref().filter(|m| m.author.id != self.my_id()).map(|m| m.channel_id.clone()) {
            self.update_prefs(cx, |p| remember(&mut p.reply_pings, &channel_id, on));
        }
        self.redraw_main(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_channel_keeps_its_last_choice() {
        let mut pings = Vec::new();
        remember(&mut pings, "a", false);
        remember(&mut pings, "b", false);
        remember(&mut pings, "a", true);
        assert_eq!((remembered(&pings, "a"), remembered(&pings, "b"), remembered(&pings, "c")), (Some(true), Some(false), None));
        (0..REMEMBERED).for_each(|i| remember(&mut pings, &i.to_string(), false));
        assert_eq!((pings.len(), remembered(&pings, "a")), (REMEMBERED, None));
    }
}
