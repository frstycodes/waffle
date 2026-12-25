// Which channels have pins you haven't looked at: the red dot on the header's pin, gone once the pins are opened.
use std::collections::HashMap;

use gpui_kit::Context;

use crate::{
    Waffle,
    discord::{Method, PinMarks},
    part::Column,
};

// By channel, in ms: when its newest pin was made, and the newest one you've seen.
#[derive(Default)]
pub(crate) struct PinReads(HashMap<String, PinMarks>); // lint-allow(unbounded-growth): one small entry per channel that has a pin

impl PinReads {
    pub(crate) fn seed(&mut self, marks: impl IntoIterator<Item = (String, PinMarks)>) {
        self.0 = marks.into_iter().collect();
    }

    pub(super) fn unread(&self, channel_id: &str) -> bool {
        self.0.get(channel_id).is_some_and(|m| m.newest > m.seen)
    }
}

impl Waffle {
    pub(crate) fn on_pins_update(&mut self, channel_id: String, newest: i64, cx: &mut Context<Self>) {
        self.pin_reads.0.entry(channel_id.clone()).or_default().newest = newest;
        if self.channel.as_ref().is_some_and(|c| c.id == channel_id) && self.panel_showing(|p| matches!(p, crate::RightPanel::Pins)) {
            self.see_pins(&channel_id, cx);
            self.refresh_pins(&channel_id, cx);
        }
        self.redraw(Column::Main, cx);
    }

    pub(crate) fn on_pins_ack(&mut self, channel_id: String, seen: i64, cx: &mut Context<Self>) {
        self.pin_reads.0.entry(channel_id).or_default().seen = seen;
        self.redraw(Column::Main, cx);
    }

    // The open channel's pins are on screen: its dot goes, here and on your other devices.
    pub(crate) fn see_pins(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let Some(marks) = self.pin_reads.0.get_mut(channel_id).filter(|m| m.newest > m.seen) else { return };
        marks.seen = marks.newest;
        let Some(client) = self.client.clone() else { return };
        let path = format!("/channels/{channel_id}/pins/ack");
        // A lost ack only brings the dot back on the next start.
        cx.background_executor().spawn(async move { client.call_raw(Method::POST, path, None).await }).detach(); // lint-allow(detached-task): one request, then it ends
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_newer_than_the_last_look_is_unread() {
        let mut reads = PinReads::default();
        reads.seed([("a".to_owned(), PinMarks { newest: 5, seen: 3 }), ("b".to_owned(), PinMarks { newest: 5, seen: 5 })]);
        assert!(reads.unread("a") && !reads.unread("b") && !reads.unread("c"));
    }
}
