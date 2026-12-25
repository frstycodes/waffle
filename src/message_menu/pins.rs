// Pinning and unpinning: both ask first, and a refusal says why in Discord's words.
use gpui_kit::Context;

use super::request::unarchived;
use crate::{
    Waffle,
    discord::{Message, Method},
};

const MAX_PINS: u32 = 250;
const UNPIN_TIP: &str = "You can hold down shift when clicking unpin message to bypass this confirmation entirely.";

impl Waffle {
    pub(super) fn confirm_pin(&mut self, message: &Message, cx: &mut Context<Self>) {
        let m = message.clone();
        if message.pinned {
            self.confirm("Unpin Message", "You sure you want to remove this pinned message?", "Remove it please!", move |this, _, cx| this.toggle_pin(&m, cx), cx);
            return self.set_dialog_preview(message.clone(), UNPIN_TIP);
        }
        let body = format!("Hey, just double checking that you want to pin this message to {} for posterity and greatness?", self.pin_place(&message.channel_id).map_or_else(|| "the current channel".into(), |name| format!("#{name}")));
        self.confirm("Pin It. Pin It Good.", body, "Oh yeah. Pin it", move |this, _, cx| this.toggle_pin(&m, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_preview(message.clone(), "You can hold down shift when clicking pin message to bypass this confirmation entirely.");
    }

    // The server channel's name; None in a DM, which the copy calls "this channel".
    fn pin_place(&self, channel_id: &str) -> Option<String> {
        self.place_of(None, channel_id).and_then(|(guild, channel)| guild.map(|_| channel.name))
    }

    // Shown at once and put back if refused. An archived thread is brought back first.
    pub(super) fn toggle_pin(&mut self, m: &Message, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let pinned = !m.pinned;
        let listed = self.show_pinned(m, pinned, cx);
        let method = if pinned { Method::PUT } else { Method::DELETE };
        let (path, unarchive) = (format!("/channels/{}/messages/pins/{}", m.channel_id, m.id), self.unarchive_request(&m.channel_id));
        let message = m.clone();
        cx.spawn(async move |this, cx| {
            let timer = cx.background_executor().clone();
            let Err(refused) = unarchived(&client, unarchive, method, path, None, &timer).await else { return };
            this.update(cx, |this, cx| {
                this.show_pinned(&message, !pinned, cx);
                if let (Some(ix), Some(Some(Ok(pins)))) = (listed, &mut this.pins) {
                    pins.insert(ix.min(pins.len()), Message { pinned: true, ..message.clone() });
                }
                this.pin_refused(message, refused.code, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one pin request and its thread's, then it ends
    }

    // Marks the message, and takes an unpinned one out of the open pins list: where it was, to put it back.
    fn show_pinned(&mut self, m: &Message, pinned: bool, cx: &mut Context<Self>) -> Option<usize> {
        if let Some(m) = self.message_mut(&m.channel_id, &m.id) {
            m.pinned = pinned;
        }
        let taken = match &mut self.pins {
            Some(Some(Ok(pins))) if !pinned => pins.iter().position(|p| p.id == m.id).inspect(|ix| _ = pins.remove(*ix)),
            _ => None,
        };
        self.redraw_main(cx);
        taken
    }

    fn pin_refused(&mut self, message: Message, code: Option<u64>, cx: &mut Context<Self>) {
        if message.pinned {
            self.confirm("The Pin Is Stuck!", "Discord failed to unpin that message for some reason. Sorry about that.", "Try Again", move |this, _, cx| this.toggle_pin(&message, cx), cx);
            return self.set_dialog_plain();
        }
        let (title, body) = refusal_copy(code, self.pin_place(&message.channel_id).as_deref());
        self.alert(title, body, cx);
    }
}

fn refusal_copy(code: Option<u64>, channel: Option<&str>) -> (&'static str, String) {
    let place = channel.map_or_else(|| "this channel".to_owned(), |name| format!("channel #{name}"));
    let (title, body) = match code {
        Some(30003) => return ("The Pin Broke", format!("Discord is unable to pin that message. You may have hit the limit of {MAX_PINS} pins in {place}.")),
        Some(50001 | 50013) => ("No Access", "You do not have permission to pin messages in this channel."),
        Some(50019 | 50024) => ("Invalid Channel Type", "This message cannot be pinned in this channel."),
        Some(50083) => ("Invalid Thread Archive State", "This message cannot be pinned in an archived thread."),
        Some(50021) => ("Invalid Message Type", "This message is a system message and cannot be pinned."),
        Some(10008) => ("Unknown Message", "The message you are trying to pin does not exist."),
        _ => ("The Pin Broke", "An error occurred, please try again."),
    };
    (title, body.to_owned())
}

#[cfg(test)]
mod tests {
    use super::refusal_copy;

    #[test]
    fn a_refused_pin_says_why() {
        assert_eq!(refusal_copy(Some(30003), Some("clips")).1, "Discord is unable to pin that message. You may have hit the limit of 250 pins in channel #clips.");
        assert!(refusal_copy(Some(30003), None).1.ends_with("250 pins in this channel."));
        assert_eq!(refusal_copy(Some(50083), None), ("Invalid Thread Archive State", "This message cannot be pinned in an archived thread.".into()));
        assert_eq!(refusal_copy(None, None).1, "An error occurred, please try again.");
    }
}
