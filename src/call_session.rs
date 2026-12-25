//! The call's life: entering a voice channel, following a move, and the one way every call ends.

use crate::{part::Column, *};

// How long an unanswered call rings before it gives up.
const RING_FOR: Duration = Duration::from_secs(60);

impl Waffle {
    // Joining by hand, asked about first where Discord asks (voice_gate.rs).
    pub(crate) fn join_voice(&mut self, channel: Channel, cx: &mut Context<Self>) {
        self.join_voice_in(self.voice_guild(&channel), channel, cx);
    }
    pub(crate) fn join_voice_in(&mut self, guild_id: Option<String>, channel: Channel, cx: &mut Context<Self>) {
        let to = channel.clone();
        self.join_asking(guild_id.clone(), to, cx, move |this, cx| this.enter_voice(guild_id.clone(), channel.clone(), cx));
    }
    // The server a voice channel belongs to, wherever it was clicked; None for a DM's call.
    pub(crate) fn voice_guild(&self, channel: &Channel) -> Option<String> {
        let found = self.guilds.iter().find(|g| g.channels.iter().any(|c| c.id == channel.id)).map(|g| g.id.clone());
        found.or_else(|| self.guild_id.clone().filter(|_| !self.dms.iter().any(|d| d.id == channel.id)))
    }
    // Something about voice went wrong: the voice panel says so when there's no call, a toast when there is.
    pub(crate) fn voice_failure(&mut self, error: impl Into<gpui_kit::SharedString>, cx: &mut Context<Self>) {
        match self.call.is_some() {
            true => self.show_failure(error, cx),
            false => {
                self.voice_error = Some(error.into());
                self.redraw(Column::Nav, cx);
            }
        }
    }
    // The call's server, not the one on screen: a move can come while another server is open.
    pub(crate) fn follow_voice_move(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let guild_id = self.call.as_ref().and_then(|c| c.guild_id.clone());
        let channel = self.guilds.iter().find(|g| Some(&g.id) == guild_id.as_ref()).and_then(|g| g.channels.iter().find(|c| c.id == channel_id)).cloned();
        match channel {
            Some(channel) => self.enter_voice(guild_id, channel, cx),
            // We can't show that channel, so we don't stay in it: Discord still has us there.
            None => {
                if let Some(client) = &self.client {
                    client.voice.leave_voice(guild_id.as_deref(), self.muted, self.deafened);
                }
                self.leave_voice(cx);
                self.voice_error = Some("Moved to a voice channel Waffle can't show".into());
            }
        }
    }
    pub(crate) fn enter_voice(&mut self, guild_id: Option<String>, channel: Channel, cx: &mut Context<Self>) {
        self.stage_ui.join = None;
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        if self.call.as_ref().is_some_and(|c| c.channel.id == channel.id) {
            return;
        }
        let switched = guild_id.is_some() && self.call.as_ref().is_some_and(|c| c.guild_id == guild_id);
        if let Some(call) = &self.call {
            call.session.supersede();
        }
        // What was asked for once this call is up is for this call, not the one it ends.
        let (watch, ring, play) = (self.watch_on_connect.take(), self.ring_on_connect.take(), self.activities.join_on_connect.take());
        match switched {
            true => _ = self.end_call(cx),
            false => self.leave_voice(cx),
        }
        (self.watch_on_connect, self.ring_on_connect, self.activities.join_on_connect) = (watch, ring, play);
        self.call_switched = switched;
        self.voice_error = None;
        self.voice_notice = None;
        // Its playback is outside the call's echo cancellation (see `close_settings`). Before the
        // join, so the call starts with the deafen state the test held.
        self.stop_mic_test();
        let start = voice::StartFlags { muted: self.muted || self.deafened, deafened: self.deafened, talk_key_held: self.talk_key_down };
        let (session, mut events) = voice::join_as(me.id, guild_id.clone(), channel.id.clone(), client.voice.clone(), self.prefs.voice_settings(), start);
        session.set_voice_bitrate(channel.props.bitrate);
        for (user_id, volume) in &self.prefs.user_volumes {
            session.set_user_volume(user_id, *volume);
        }
        for user_id in &self.prefs.local_mutes {
            session.set_user_muted(user_id, true);
        }
        for (user_id, heard) in &self.prefs.extras.streams {
            session.set_stream_volume(user_id, heard.loudness());
        }
        session.set_stream_attenuation(self.prefs.stream_attenuation());
        if self.muted || self.deafened {
            session.set_flags(true, self.deafened);
        }
        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this.update(cx, |this, cx| this.on_voice(event, cx)).is_err() {
                    break;
                }
            }
        });
        let clock = self.call_clock(cx);
        // Loaded now, so the chat button can count what arrives before the chat is first opened.
        if guild_id.is_some() {
            self.prefetch(&channel.id, cx);
            self.count_call_unread(&channel.id, cx);
        }
        // Kept until the call is left: closed (or crashed) in it, Waffle offers it back next time.
        self.prefs.rejoin_voice = guild_id.clone().map(|guild| (guild, channel.id.clone()));
        if guild_id.is_some() {
            self.note_recent_voice(&channel.id);
        }
        self.prefs.save();
        self.call = Some(Call { session, guild_id, channel, connected: false, stage: voice::Stage::AwaitingEndpoint, stats: None, level: (SILENCE_DB, false), speaking: HashSet::new(), last_spoke: HashMap::new(), cameras: HashMap::new(), camera_on: false, watching: Vec::new(), focus: None, ended: Vec::new(), sharing: None, share_face: None, share_source: None, live_since: None, self_view: None, issues: HashSet::new(), joined: Instant::now(), _events: task, _clock: clock });
        // lint-allow(global-notify): joining changes the dock, the rail and the participant list as well as the main column
        cx.notify();
    }
    // Another client of ours joined voice in `guild_id` (None for a DM call). The voice server can drop
    // this one (4006) before that client's voice state reaches us, so a call in the same server that
    // ended moments ago is explained after the fact. One in another server is a call of its own.
    pub(crate) fn taken_elsewhere(&mut self, guild_id: Option<&str>) {
        if self.call.is_some() {
            return;
        }
        let Some(last) = self.last_call.take_if(|c| c.at.elapsed() < TAKEN_ELSEWHERE_WINDOW && c.guild_id.as_deref() == guild_id) else { return };
        self.voice_error = None;
        self.voice_notice = Some(last);
    }
    pub(crate) fn reconnect_voice(&mut self, cx: &mut Context<Self>) {
        let Some(notice) = self.voice_notice.take() else { return };
        self.enter_voice(notice.guild_id, notice.channel, cx);
    }
    pub(crate) fn ring_out(&mut self, channel: String, cx: &mut Context<Self>) {
        sounds::ring(sounds::Cue::CallCalling);
        self.ringing_out = Some(channel);
        // Held, so ringing again starts the minute over.
        self.stage_ui.ring_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RING_FOR).await;
            this.update(cx, |this, _| this.stop_ringing_out()).ok();
        }));
    }
    pub(crate) fn stop_ringing_out(&mut self) {
        if self.ringing_out.take().is_some() && self.ringing_in.is_none() {
            sounds::stop_ring();
        }
    }
    pub(crate) fn leave_voice(&mut self, cx: &mut Context<Self>) {
        let stage = self.call.as_ref().is_some_and(|c| c.channel.raw_type == 13);
        if self.end_call(cx) && !stage {
            sounds::play(sounds::Cue::Disconnect);
        }
    }
    // Ends the call without a sound; whether there was one.
    pub(crate) fn end_call(&mut self, cx: &mut Context<Self>) -> bool {
        self.call_fullscreen = false;
        self.close_call_popout(cx);
        self.close_feed_popouts(cx);
        self.close_share_picker(cx);
        (self.camera_on_connect, self.stage_ui.share_on_connect) = (false, false);
        self.watch_on_connect = None;
        self.ring_on_connect = None;
        self.activities.join_on_connect = None;
        self.stop_ringing_out();
        self.close_voice_question(cx);
        let Some(call) = self.call.take() else { return false };
        // Left while looking at it: the channel shows its join screen, as Discord's.
        if self.call_view && call.guild_id.is_some() && call.channel.raw_type != STAGE_CHANNEL {
            self.stage_ui.join = Some(call.channel.clone());
        }
        // A game over a text channel's chat isn't the call's to end.
        if self.activities.place.as_ref().is_none_or(|place| place.voice) {
            self.end_activities(cx);
        }
        self.soundboard.leave_call();
        self.call_focus = None;
        self.call_chat = false;
        self.stage_ui.chat_pins = false;
        self.stage_ui.verified.clear();
        self.stage_ui.unread_counted.clear();
        self.stage_ui.devices = Default::default();
        if self.prefs.rejoin_voice.take().is_some() {
            self.prefs.save();
        }
        self.stage_ui.alone_since = None;
        self.stage_ui.audience = None;
        self.stage_ui.hands.clear();
        sounds::set_music(false);
        self.call_previews = Default::default();
        self.call_unread_at = None;
        if call.guild_id.is_none() {
            let name = self.dms.iter().find(|d| d.id == call.channel.id).map_or_else(|| call.channel.name.clone(), |d| d.name.clone());
            self.show_call_ended(name, call.joined.elapsed().as_secs(), cx);
        }
        release_frames(call, cx);
        // lint-allow(global-notify): ending the call changes the dock, the rail and the participant list as well as the main column
        cx.notify();
        true
    }
    // The call ended without us asking: the same teardown as leaving, with what to say about it kept.
    pub(crate) fn on_call_dropped(&mut self, reason: String, cx: &mut Context<Self>) {
        let Some(call) = &self.call else { return };
        let stage = call.channel.raw_type == STAGE_CHANNEL;
        self.last_call = Some(VoiceNotice { guild_id: call.guild_id.clone(), channel: call.channel.clone(), at: Instant::now(), why: NoticeWhy::Elsewhere });
        self.end_call(cx);
        if !stage {
            sounds::play(sounds::Cue::Disconnect);
        }
        match reason.as_str() {
            "Left" => {}
            voice::ANOTHER_LOCATION => {
                let guild_id = self.last_call.as_ref().and_then(|c| c.guild_id.clone());
                self.taken_elsewhere(guild_id.as_deref());
            }
            _ => self.voice_error = Some(reason.into()),
        }
    }
    // Ticks the "Voice Connected" timer once a second; dropped with the call.
    fn call_clock(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            // The clock shows whole seconds, so a tick that lands in the same second draws nothing.
            let mut shown = None;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ticked = this.update(cx, |this, cx| {
                    let secs = this.call.as_ref().map(|call| call.joined.elapsed().as_secs());
                    this.tend_call(cx);
                    if secs.is_some() && shown.replace(secs) != Some(secs) {
                        this.redraw_main(cx);
                    }
                });
                if ticked.is_err() {
                    return;
                }
            }
        })
    }
}
