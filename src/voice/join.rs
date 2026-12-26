// Starting a voice session: joining a call, or the pretend one in the setup's preview.
use super::*;

fn shared_state(
    user_id: String,
    guild_id: Option<String>,
    channel_id: String,
    gateway: GatewayHandle,
    settings: VoiceSettings,
    start: StartFlags,
) -> (Arc<Shared>, mpsc::UnboundedReceiver<VoiceEvent>) {
    let (events, rx) = mpsc::unbounded();
    let shared = Arc::new(Shared::new(user_id, guild_id, channel_id, gateway, &settings, start, events));
    (shared, rx)
}

// A session that never connects, opens a device or tells anyone: the call in the setup's preview.
pub fn pretend(user_id: String, guild_id: Option<String>, channel_id: String) -> VoiceSession {
    let (shared, _) = shared_state(user_id, guild_id, channel_id, GatewayHandle::new().0, VoiceSettings::default(), StartFlags::default());
    VoiceSession { shared, awake: Mutex::default(), _leave: oneshot::channel().0 }
}

// `guild_id` is None for DM / group calls. Safe to call from any thread; the work runs on
// `crate::discord::runtime()`.
pub fn join(
    user_id: String,
    guild_id: Option<String>,
    channel_id: String,
    gateway: GatewayHandle,
    settings: VoiceSettings,
) -> (VoiceSession, mpsc::UnboundedReceiver<VoiceEvent>) {
    join_as(user_id, guild_id, channel_id, gateway, settings, StartFlags::default())
}

// `join`, muted, deafened or with the talk key held from the start: the first voice state already says so.
pub fn join_as(
    user_id: String,
    guild_id: Option<String>,
    channel_id: String,
    gateway: GatewayHandle,
    settings: VoiceSettings,
    start: StartFlags,
) -> (VoiceSession, mpsc::UnboundedReceiver<VoiceEvent>) {
    let (shared, rx) = shared_state(user_id, guild_id, channel_id, gateway, settings, start);
    if ATTENUATION_SUPPORTED {
        let weak = Arc::downgrade(&shared);
        attenuation::DUCKERS.spawn(move || weak.upgrade().map(|shared| shared.attenuation_target()));
    }
    let (leave_tx, leave_rx) = oneshot::channel();
    crate::discord::runtime().spawn(run(shared.clone(), leave_rx));
    (VoiceSession { shared, awake: Mutex::default(), _leave: leave_tx }, rx)
}
