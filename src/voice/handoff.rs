// A drag ends our session and the app starts the next one for the new channel. Discord's
// VOICE_SERVER_UPDATE for that channel can land in between, before the next session subscribes, which
// then waits on its own voice state until Discord answers. So the moved session hands the next one its
// dispatch receiver (holding that update) and session id, as Discord's client keeps one connection
// across a move and sends no voice state for it.
use super::*;

type Dispatches = broadcast::Receiver<(String, Value)>;

pub(super) struct Handoff {
    channel_id: String,
    session_id: String,
    dispatches: Option<Dispatches>,
}

impl GatewayHandle {
    // Our session was moved to `channel_id`: the next session there carries on from this one.
    pub(super) fn expect_move(&self, channel_id: &str, session_id: &str) {
        if let Ok(mut handoff) = self.handoff.lock() {
            *handoff = Some(Handoff { channel_id: channel_id.to_owned(), session_id: session_id.to_owned(), dispatches: None });
        }
    }

    // The moved session's receiver, unread past the move.
    pub(super) fn hand_over(&self, dispatches: Dispatches) {
        if let Ok(mut handoff) = self.handoff.lock()
            && let Some(handoff) = handoff.as_mut()
        {
            handoff.dispatches = Some(dispatches);
        }
    }

    // What a move into `channel_id` left; anything else left is dropped.
    pub(super) fn take_handoff(&self, channel_id: &str) -> Option<(String, Dispatches)> {
        let handoff = self.handoff.lock().ok()?.take()?;
        (handoff.channel_id == channel_id).then_some((handoff.session_id, handoff.dispatches?))
    }

    pub(super) fn drop_handoff(&self) {
        if let Ok(mut handoff) = self.handoff.lock() {
            *handoff = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_hands_its_unread_server_update_to_the_next_session() {
        let (gateway, _out) = GatewayHandle::new();
        let dispatches = gateway.dispatches.subscribe();
        gateway.expect_move("d", "s");
        gateway.dispatch("VOICE_SERVER_UPDATE", &json!({ "guild_id": "g", "token": "t", "endpoint": "b.discord.media" }));
        gateway.hand_over(dispatches);
        let (session, mut dispatches) = gateway.take_handoff("d").expect("handed to the session in the new channel");
        assert_eq!(session, "s");
        assert_eq!(dispatches.try_recv().map(|(kind, _)| kind).as_deref(), Ok("VOICE_SERVER_UPDATE"));
        assert!(gateway.take_handoff("d").is_none(), "taken once");
    }

    #[test]
    fn a_join_elsewhere_drops_the_handoff() {
        let (gateway, _out) = GatewayHandle::new();
        gateway.expect_move("d", "s");
        gateway.hand_over(gateway.dispatches.subscribe());
        assert!(gateway.take_handoff("other").is_none());
        assert!(gateway.take_handoff("d").is_none(), "a later join to the moved channel starts fresh");
    }
}
