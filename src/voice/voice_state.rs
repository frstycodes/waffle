// Our voice state on the main gateway (op 4): the flags it carries, and when it may still go out. The account
// has one voice state, so an update sent after this session has ended would undo the leave, or pull us out of
// the channel the next session (or another client) joined.

use super::*;

// What a session starts with, so its first voice state is already right and a held talk key goes on talking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartFlags {
    pub muted: bool,
    pub deafened: bool,
    pub talk_key_held: bool,
}

// Spamming mute or deafen sent an update per press, and Discord rate-limits the gateway (about 120
// messages a minute): updates were dropped, the shown state went stale, and rejoining could fail. Presses
// now coalesce into one update with the latest flags, at most one per `FLAGS_GAP`.
const FLAGS_GAP: Duration = Duration::from_millis(500);

pub(super) fn send_flags_soon(shared: &Arc<Shared>) {
    if shared.flags_pending.swap(true, Ordering::AcqRel) {
        return;
    }
    let shared = shared.clone();
    crate::discord::runtime().spawn(async move {
        let since = shared.flags_sent.lock().ok().and_then(|sent| *sent).map(|at| at.elapsed());
        let wait = since.map_or(Duration::ZERO, |since| FLAGS_GAP.saturating_sub(since));
        tokio::time::sleep(wait.max(Duration::from_millis(60))).await;
        shared.flags_pending.store(false, Ordering::Release);
        if let Ok(mut sent) = shared.flags_sent.lock() {
            *sent = Some(Instant::now());
        }
        shared.send_voice_state();
    });
}

impl Shared {
    // The next session carries the call on: nothing about this channel goes out from here any more.
    pub(super) fn supersede(&self) {
        let _sending = self.state_gate.lock();
        self.superseded.store(true, Ordering::Release);
    }

    // Whether the account's voice state is no longer ours to set.
    fn gone(&self) -> bool {
        [&self.ended, &self.superseded, &self.taken_elsewhere].iter().any(|flag| flag.load(Ordering::Acquire))
    }

    // Us in our channel with the latest flags, unless the session is over.
    pub(super) fn send_voice_state(&self) {
        let Ok(_sending) = self.state_gate.lock() else { return };
        if !self.gone() {
            self.send_state(Some(&self.channel_id), self.camera_wanted().is_some());
        }
    }

    // The session is over: the camera and the shared screen go off with it, and `leave` tells Discord we left.
    pub(super) fn end(self: &Arc<Self>, leave: bool) {
        self.turn_camera_off();
        if let Ok(mut share) = self.share.lock() {
            *share = None;
        }
        let Ok(_sending) = self.state_gate.lock() else { return };
        self.ended.store(true, Ordering::Release);
        if leave {
            self.send_state(None, false);
        }
    }

    fn send_state(&self, channel_id: Option<&str>, camera: bool) {
        self.gateway.send_voice_state(self.guild_id.as_deref(), channel_id, self.muted.load(Ordering::Relaxed), self.deafened.load(Ordering::Relaxed), camera);
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::shared_and_gateway, *};

    fn channels(out: &mut mpsc::UnboundedReceiver<String>) -> Vec<Value> {
        std::iter::from_fn(|| out.try_recv().ok()).map(|sent| serde_json::from_str::<Value>(&sent).unwrap()["d"]["channel_id"].clone()).collect()
    }

    #[test]
    fn a_late_update_never_rejoins_a_call_that_ended() {
        let (shared, _rx, mut out) = shared_and_gateway();
        let shared = Arc::new(shared);
        send_flags_soon(&shared);
        shared.end(true);
        thread::sleep(FLAGS_GAP + Duration::from_millis(100));
        shared.send_voice_state();
        assert_eq!(channels(&mut out), [Value::Null], "only the leave goes out");
    }

    #[test]
    fn a_session_that_was_replaced_or_taken_says_nothing_more() {
        let (shared, _rx, mut out) = shared_and_gateway();
        shared.send_voice_state();
        assert_eq!(channels(&mut out), ["c"]);
        shared.taken_elsewhere.store(true, Ordering::Release);
        shared.send_voice_state();
        shared.taken_elsewhere.store(false, Ordering::Release);
        shared.supersede();
        shared.send_voice_state();
        assert!(channels(&mut out).is_empty());
    }

    #[test]
    fn a_session_joined_muted_says_so_in_its_first_voice_state() {
        let (gateway, mut out) = GatewayHandle::new();
        let (events, _rx) = mpsc::unbounded();
        let start = StartFlags { muted: true, deafened: false, talk_key_held: false };
        Shared::new("me".into(), None, "c".into(), gateway, &VoiceSettings::default(), start, events).send_voice_state();
        let sent: Value = serde_json::from_str(&out.try_recv().unwrap()).unwrap();
        assert_eq!((&sent["d"]["self_mute"], &sent["d"]["self_deaf"]), (&json!(true), &json!(false)));
    }

    #[test]
    fn a_talk_key_held_through_a_move_goes_on_talking_only_in_push_to_talk() {
        let held = |input_mode| {
            let (gateway, _out) = GatewayHandle::new();
            let settings = VoiceSettings { input_mode, ..Default::default() };
            let start = StartFlags { talk_key_held: true, ..Default::default() };
            Shared::new("me".into(), None, "c".into(), gateway, &settings, start, mpsc::unbounded().0).talk_key_held.load(Ordering::Relaxed)
        };
        assert!(held(InputMode::PushToTalk { release_delay_ms: 20 }));
        assert!(!held(DEFAULT_INPUT_MODE));
    }

    #[test]
    fn leaving_push_to_talk_lets_go_of_the_key() {
        let (shared, _rx, _out) = shared_and_gateway();
        let ptt = InputMode::PushToTalk { release_delay_ms: 20 };
        shared.set_input_mode(ptt);
        shared.set_talk_key(true);
        assert!(shared.talk_key_held.load(Ordering::Relaxed));
        shared.set_input_mode(DEFAULT_INPUT_MODE);
        shared.set_talk_key(true);
        shared.set_input_mode(ptt);
        assert!(!shared.talk_key_held.load(Ordering::Relaxed), "the mic waits for a new press");
    }
}
