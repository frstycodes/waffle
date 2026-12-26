//! What a stage tells you as it happens: a live stage starting, being invited to speak, someone raising a hand.
//! Copy is Discord's (docs/discord-stage-re.md).

use std::time::{Duration, Instant};

use gpui_kit::{AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled};

use crate::{
    Waffle,
    chat::RowContext,
    icons::Glyph,
    discord::{Guild, Message, OnStage, StageInstance, VIEW_CHANNEL, VoiceState, perm},
    notify::Notify,
    part::Column,
    sounds::{self, Cue},
    ui,
};

// The message type Discord gives "requested to speak".
const RAISED_HAND: u8 = 30;
// A request that just appeared can't be answered for this long, so a click meant for the row it pushed down
// doesn't invite someone else.
const FRESH: Duration = Duration::from_secs(1);

// What we may do on a stage, each from its own permission as Discord checks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Powers {
    // Start it, change its topic.
    pub moderate: bool,
    // Put people (and ourselves) on the stage or off it, and see who asks.
    pub seat: bool,
    // Turn @everyone's requests on or off.
    pub open_requests: bool,
    pub ask: bool,
    // End it for everyone: its moderators, and whoever manages the event running on it.
    pub end: bool,
}

impl Powers {
    pub fn of(guild: &Guild, me: &str, channel: &crate::discord::Channel) -> Self {
        let bits = guild.channel_permissions(me, channel);
        let has = |bit: u64| bits & bit != 0;
        let moderate = guild.is_stage_moderator(me, channel);
        // Status 2 is an event going on now.
        let event = guild.events.iter().any(|e| e.status == 2 && e.channel_id.as_deref() == Some(channel.id.as_str()));
        Self { moderate, seat: has(perm::MUTE_MEMBERS), open_requests: has(perm::MANAGE_CHANNELS) || has(perm::MANAGE_ROLES), ask: has(perm::REQUEST_TO_SPEAK), end: moderate || event && has(perm::MANAGE_EVENTS) }
    }
}

impl Waffle {
    // Before a stage starts, a quiet loop: only while we sit waiting on one, hear, and haven't turned it off.
    pub(crate) fn tend_stage_music(&self) {
        let waiting = self.stage_call().is_some_and(|(guild, channel)| guild.stage(&channel.id).is_none()) && self.call.as_ref().is_some_and(|c| c.connected);
        sounds::set_music(waiting && !self.deafened && self.prefs.stage_music);
    }

    pub(crate) fn music_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> { // lint-allow(custom-component): built on ui::Button through the stage's own icon button
        let on = self.prefs.stage_music;
        let (glyph, tip) = if on { (Glyph::VolumeHigh, "Mute Music") } else { (Glyph::VolumeOff, "Unmute Music") };
        crate::call::stage_icon_button("stage-music", glyph, tip, false, cx).occlude().on_click(cx.listener(move |this, _, _, cx| {
            this.update_prefs(cx, |p| p.stage_music = !on);
            this.tend_stage_music();
        }))
    }

    // A stage went live and its host asked for a notification: told once, to whoever @everyone would reach there.
    pub(crate) fn on_stage_started(&mut self, guild_id: &str, instance: Option<&StageInstance>, cx: &mut Context<Self>) {
        let Some(stage) = instance.filter(|s| s.announce && !self.stage_ui.announced.contains(&s.id)) else { return };
        self.stage_ui.announced.insert(stage.id.clone());
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let here = self.call.as_ref().is_some_and(|c| c.channel.id == stage.channel_id);
        let reachable = guild.channel(&stage.channel_id).is_some_and(|c| {
            let needed = VIEW_CHANNEL | perm::CONNECT;
            guild.channel_permissions(self.my_id(), c) & needed == needed
        });
        let host = stage.host_id.clone().unwrap_or_default();
        if here || !reachable || !self.prefs.desktop_notifications {
            return;
        }
        // The same rules as an @everyone there: mutes, levels, suppression, Do Not Disturb, blocked people.
        let call_out = Message { guild_id: Some(guild_id.to_owned()), channel_id: stage.channel_id.clone(), author: crate::discord::User { id: host.clone(), ..Default::default() }, mention_everyone: true, ..Default::default() };
        if self.notify_kind(&call_out, false, cx) == Notify::None {
            return;
        }
        let title = format!("{} is hosting a live Stage", guild.name);
        let body = format!("{}: @everyone \"{}\" is starting. Listen in!", self.user_name(&host, cx), stage.topic);
        crate::notify::post(&title, &body, crate::notify::join_link(guild_id, &stage.channel_id));
    }

    // Our own standing on the stage changed.
    pub(crate) fn on_my_stage_state(&mut self, before: Option<&VoiceState>, now: &VoiceState, cx: &mut Context<Self>) {
        let (was, is) = (before.map(VoiceState::on_stage), now.on_stage());
        if is != OnStage::Invited || was == Some(OnStage::Invited) {
            return;
        }
        self.stage_ui.invite_dismissed = false;
        sounds::play(Cue::StageInvite);
        let Some((guild_id, channel)) = self.call.as_ref().and_then(|c| Some((c.guild_id.clone()?, c.channel.clone()))) else { return };
        if !self.window_active && !self.is_quiet() && self.prefs.desktop_notifications {
            let topic = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.stage(&channel.id)).map(|s| s.topic.clone());
            let body = match topic {
                Some(topic) => format!("You have been invited to speak in {} about {topic}.", channel.name),
                None => format!("You have been invited to speak in {}.", channel.name),
            };
            crate::notify::post(&channel.name, &body, format!("https://discord.com/channels/{guild_id}/{}", channel.id));
        }
        // On the stage's own view its card asks; elsewhere, the bar over the page.
        self.redraw(Column::Main, cx);
    }

    // Discord's reminder on an invite when someone you hid would hear you.
    pub(crate) fn hidden_listeners(&self) -> Option<&'static str> {
        let hidden: Vec<_> = self.participants().iter().filter_map(|p| self.hidden_author(&p.user_id)).collect();
        let is = |kind| hidden.contains(&kind);
        match (is(crate::hidden::Hidden::Blocked), is(crate::hidden::Hidden::Ignored)) {
            (true, true) => Some("Reminder, blocked or ignored accounts will hear you"),
            (true, false) => Some("Reminder, blocked accounts will hear you"),
            (false, true) => Some("Reminder, ignored accounts will hear you"),
            (false, false) => None,
        }
    }

    // Someone else's standing changed: a hand going up is a line in the stage's chat for whoever can answer it.
    pub(crate) fn on_stage_voice_state(&mut self, before: Option<&VoiceState>, now: &VoiceState, cx: &mut Context<Self>) {
        if !self.call_is_stage() || now.on_stage() != OnStage::HandRaised {
            self.stage_ui.hands.remove(&now.user_id);
            return;
        }
        if before.is_none_or(|b| b.on_stage() == OnStage::HandRaised) {
            return;
        }
        self.stage_ui.hands.insert(now.user_id.clone(), Instant::now());
        self.tick_fresh_hand(cx);
        let Some((guild, channel)) = self.stage_call() else { return };
        if !Powers::of(guild, self.my_id(), channel).seat || self.hidden_author(&now.user_id).is_some() {
            return;
        }
        let Some(author) = now.user.clone() else { return };
        let (guild_id, channel_id) = (guild.id.clone(), channel.id.clone());
        // Local to this feed, and only where one is loaded: an unloaded one would open with this line alone.
        if !self.feeds.get(&channel_id).is_some_and(|f| f.loaded) {
            return;
        }
        let now = chrono::Utc::now();
        let line = Message { id: format!("{}", crate::system_message::snowflake_at(now.timestamp_millis())), kind: RAISED_HAND, guild_id: Some(guild_id), channel_id, author, timestamp: now.to_rfc3339(), ..Default::default() };
        self.push_local(line, cx);
    }

    // The request rows wake once their moment of rest is over.
    fn tick_fresh_hand(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FRESH).await;
            this.update(cx, |this, cx| this.redraw(crate::part::Column::Main, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): ends after its one timer fires, holding a WeakEntity
    }

    pub(crate) fn hand_is_fresh(&self, user_id: &str) -> bool {
        self.stage_ui.hands.get(user_id).is_some_and(|at| at.elapsed() < FRESH)
    }
}

// Under "requested to speak": Invite to Speak while that hand is still up, for whoever can answer it.
// lint-allow(custom-component): built on ui::Button, whose click needs the stage's own state
pub(crate) fn request_button(message: &Message, ctx: &RowContext, cx: &App) -> Option<AnyElement> {
    let waffle = ctx.this();
    let entity = waffle.upgrade()?;
    let this = entity.read(cx);
    let (guild, channel) = this.stage_call().filter(|(_, c)| c.id == message.channel_id)?;
    let waiting = guild.voice_states.iter().any(|v| v.user_id == message.author.id && v.channel_id.as_deref() == Some(channel.id.as_str()) && v.on_stage() == OnStage::HandRaised);
    if !waiting || !Powers::of(guild, this.my_id(), channel).seat {
        return None;
    }
    let (guild_id, channel_id, user_id, line) = (guild.id.clone(), channel.id.clone(), message.author.id.clone(), message.clone());
    let button = ui::Button::new(SharedString::from(format!("hand-invite-{}", message.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Invite to Speak").on_click(move |_, _, cx| {
        _ = waffle.update(cx, |this, cx| {
            this.answer_request(&guild_id, &channel_id, &user_id, true, cx);
            // Answered, its line goes; only a moderator of the chat may take it down.
            if this.can_in(&channel_id, perm::MANAGE_MESSAGES) {
                this.delete(line.clone(), cx);
            }
        });
    });
    Some(ui::row().pt_1().child(button).into_any_element())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::discord::{Role, ScheduledEvent, parse_channel};

    fn powers(permissions: u64, event: bool) -> Powers {
        let guild = Guild {
            id: "g".into(),
            owner_id: Some("owner".into()),
            channels: vec![parse_channel(&json!({ "id": "s", "type": 13 }), "g").unwrap()],
            roles: vec![Role { id: "g".into(), permissions, ..Default::default() }],
            events: event.then(|| ScheduledEvent { status: 2, channel_id: Some("s".into()), ..Default::default() }).into_iter().collect(),
            ..Default::default()
        };
        Powers::of(&guild, "me", &guild.channels[0])
    }

    #[test]
    fn each_stage_power_has_its_own_permission() {
        let listener = powers(perm::CONNECT, false);
        assert_eq!(listener, Powers { moderate: false, seat: false, open_requests: false, ask: false, end: false });
        assert!(powers(perm::REQUEST_TO_SPEAK, false).ask);
        let muter = powers(perm::MUTE_MEMBERS, false);
        assert!(muter.seat && !muter.moderate && !muter.open_requests && !muter.end);
        assert!(powers(perm::MANAGE_ROLES, false).open_requests);
        let moderator = powers(perm::STAGE_MODERATOR, false);
        assert!(moderator.moderate && moderator.end && moderator.seat);
    }

    #[test]
    fn an_event_manager_ends_only_a_stage_with_their_event_on() {
        assert!(powers(perm::MANAGE_EVENTS, true).end);
        assert!(!powers(perm::MANAGE_EVENTS, false).end);
        assert!(!powers(perm::CONNECT, true).end);
    }
}
