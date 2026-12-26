//! What stands between a click and a voice channel, asked in Discord's order: people you blocked or ignored,
//! leaving the channel you're in, a full channel. And what the channel then says about your mic: push to talk
//! required, moved to the inactive channel, not allowed to speak.

use std::collections::HashSet;

use gpui_kit::{Context, SharedString};

use crate::{
    STAGE_CHANNEL, Waffle,
    discord::{Channel, Guild, VoiceState, perm},
    hidden::Hidden,
};

const PTT_REQUIRED: &str = "Push to Talk Required";
const LEAVE_VOICE: &str = "Leave voice?";
const NO_LIMIT: usize = 10_000;
const NO_ASK: &str = "Don't ask again";

#[derive(Default)]
pub(crate) struct VoiceGate {
    // The blocked or ignored people already warned about, so the same company asks once.
    // lint-allow(unbounded-growth): people you blocked or ignored met in voice this session, a few at most
    warned: HashSet<String>,
    // The channel needs push to talk and you're on voice activity: nothing is sent.
    held: bool,
    was_muted: bool,
}

// Whether `channel` has no room for `me`: at its limit, me not in it, and no Move Members to go past it.
pub(crate) fn channel_full(guild: &Guild, me: &str, channel: &Channel) -> bool {
    // Discord's stages carry 10,000 for no limit.
    let limit = Some(channel.props.user_limit as usize).filter(|&n| n < NO_LIMIT).unwrap_or(0);
    let mut inside = guild.voice_states.iter().filter(|v| v.channel_id.as_deref() == Some(channel.id.as_str()));
    let count = inside.clone().count();
    limit > 0 && count >= limit && !inside.any(|v| v.user_id == me) && guild.channel_permissions(me, channel) & perm::MOVE_MEMBERS == 0
}

// Discord's words for company you blocked or ignored: "People you blocked are here. If you join, …".
fn company_line(blocked: usize, ignored: usize) -> String {
    let (who, kept) = match (blocked, ignored) {
        (1, 0) => ("1 person you've blocked is here".to_owned(), "blocked"),
        (n, 0) => (format!("{n} people you've blocked are here"), "blocked"),
        (0, 1) => ("1 person you've ignored is here".to_owned(), "ignored"),
        (0, n) => (format!("{n} people you've ignored are here"), "ignored"),
        _ => ("People you blocked or ignored are here".to_owned(), "blocked or ignored"),
    };
    format!("{who}. If you join, they will still be {kept}.")
}

impl Waffle {
    // "Transfer Voice to This Device", while another of your devices is in that channel: joins it here, with that
    // device's mute and deafen, which takes the call from it.
    pub(crate) fn transfer_voice_entry(&self, channel: &Channel) -> Option<crate::menu::Entry> {
        if self.call.as_ref().is_some_and(|c| c.channel.id == channel.id) {
            return None;
        }
        let me = self.my_id();
        let state = self.guilds.iter().flat_map(|g| &g.voice_states).find(|v| v.user_id == me && v.channel_id.as_deref() == Some(&channel.id))?;
        let (muted, deafened, channel) = (state.muted, state.deafened, channel.clone());
        let entry = crate::menu::item("Transfer Voice to This Device", move |this, _, cx| {
            (this.muted, this.deafened) = (muted, deafened);
            this.join_voice(channel.clone(), cx);
        });
        Some(entry.icon(crate::icons::Glyph::Phone).entry())
    }

    // Why the server holds your mic, and your ears, as their buttons' tooltips say it.
    pub(crate) fn mic_held(&self) -> Option<&'static str> {
        let state = self.my_voice_state()?;
        match (state.suppress, state.server_muted) {
            (true, _) => Some("Suppressed"),
            (false, true) => Some("Server Muted"),
            (false, false) => None,
        }
    }

    pub(crate) fn ears_held(&self) -> Option<&'static str> {
        self.my_voice_state()?.server_deafened.then_some("Server Deafened")
    }

    // The mic button wherever it is: what holds the mic answers before your own mute does.
    pub(crate) fn press_mic(&mut self, cx: &mut Context<Self>) {
        match self.mic_held() {
            Some(_) => self.press_denied(false, cx),
            None => self.toggle_mute(cx),
        }
    }

    pub(crate) fn press_ears(&mut self, cx: &mut Context<Self>) {
        match self.ears_held() {
            Some(_) => self.press_denied(true, cx),
            None => self.toggle_deafen(cx),
        }
    }

    // Your mic (or headphones, with `ears`) pressed while the server holds it: lifted if you may, else who can.
    pub(crate) fn press_denied(&mut self, ears: bool, cx: &mut Context<Self>) {
        let Some(state) = self.my_voice_state().cloned() else { return };
        if state.suppress && !ears {
            return self.notice("Suppressed", "You do not have permission to speak in this channel.", "Okay", cx);
        }
        let (channel, guild) = self.call.as_ref().map(|c| (c.channel.id.clone(), c.guild_id.clone())).unwrap_or_default();
        let bit = if ears { perm::DEAFEN_MEMBERS } else { perm::MUTE_MEMBERS };
        if let Some(guild) = guild.filter(|_| self.can_in(&channel, bit)) {
            return match ears {
                true => self.server_voice_optimistic(&guild, &state.user_id, serde_json::json!({ "deaf": false }), |v| v.server_deafened = false, cx),
                false => self.server_voice_optimistic(&guild, &state.user_id, serde_json::json!({ "mute": false }), |v| v.server_muted = false, cx),
            };
        }
        let (title, body) = match ears {
            true => ("Server Deafened", "This channel has special permissions. To listen in it, you'll need someone, like a server moderator or admin, to undeafen you."),
            false => ("Server Muted", "This channel has special permissions. To speak in it, you'll need someone, like a server moderator or admin, to unmute you."),
        };
        self.notice(title, body, "Okay", cx);
    }

    // Runs `go` once nothing about joining `to` needs a yes, or the yes came.
    pub(crate) fn join_asking(&mut self, guild_id: Option<String>, to: Channel, cx: &mut Context<Self>, go: impl Fn(&mut Waffle, &mut Context<Waffle>) + 'static) {
        if self.call.as_ref().is_some_and(|c| c.channel.id == to.id) {
            return go(self, cx);
        }
        let company = self.hidden_company(guild_id.as_deref(), &to.id);
        if company.iter().all(|(v, _)| self.stage_ui.gate.warned.contains(&v.user_id)) {
            return self.switch_asking(guild_id, to, cx, go);
        }
        let blocked = company.iter().filter(|(_, why)| *why == Hidden::Blocked).count();
        let body = company_line(blocked, company.len() - blocked);
        let ids: Vec<String> = company.iter().map(|(v, _)| v.user_id.clone()).collect();
        let people = company.iter().map(|(v, _)| (self.voice_avatar(v, cx), self.voice_name(v, cx))).collect();
        let go = std::rc::Rc::new(go);
        let join = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            this.stage_ui.gate.warned.extend(ids.iter().cloned());
            let go = go.clone();
            this.switch_asking(guild_id.clone(), to.clone(), cx, move |this, cx| go(this, cx));
        };
        self.confirm("Join voice?", body, "Join", move |this, _, cx| join(this, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_people(people);
        self.set_dialog_note("You will be able to hear each other");
        self.set_dialog_cancel("Don't join");
    }

    // Leaving the channel we're in for another: a game with others in it asks in its own words, else
    // Discord's "You sure?" unless it was turned off or the channel left is the inactive one.
    fn switch_asking(&mut self, guild_id: Option<String>, to: Channel, cx: &mut Context<Self>, go: impl Fn(&mut Waffle, &mut Context<Waffle>) + 'static) {
        let name = to.name.clone();
        let game = self.game_left_by_moving(&name, cx);
        let asks = self.call.is_some() && self.prefs.switch_warning && !self.in_afk_channel();
        let enter = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            if !this.refuse_voice(guild_id.as_deref(), &to, cx) {
                go(this, cx);
            }
        };
        if let Some(body) = game {
            return self.confirm(format!("Move to {name}?"), body, "Move", move |this, _, cx| enter(this, cx), cx);
        }
        if !asks {
            return enter(self, cx);
        }
        self.confirm("You sure?", format!("Looks like you're in another voice channel. Are you sure you want to switch to {name}?"), "Confirm", move |this, _, cx| enter(this, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_check(NO_ASK, |this, cx| this.update_prefs(cx, |p| p.switch_warning = false));
    }

    // Says why a channel can't be joined; whether it said so.
    pub(crate) fn refuse_voice(&mut self, guild_id: Option<&str>, to: &Channel, cx: &mut Context<Self>) -> bool {
        let Some(guild) = guild_id.and_then(|id| self.guilds.iter().find(|g| g.id == id)) else { return false };
        let me = self.my_id();
        if guild.channel_permissions(me, to) & perm::CONNECT == 0 {
            self.show_failure("You don't have permission to join this voice channel.", cx);
            return true;
        }
        let full = channel_full(guild, me, to);
        if self.refuse_unverified(&guild.id.clone(), cx) {
            return true;
        }
        if !full {
            return false;
        }
        match to.raw_type {
            STAGE_CHANNEL => self.open_stage_full(cx),
            _ => self.notice("Channel is full", "Sorry, this channel has the max number of people!", "Okay", cx),
        }
        true
    }

    fn in_afk_channel(&self) -> bool {
        let Some(call) = &self.call else { return false };
        self.guilds.iter().find(|g| Some(&g.id) == call.guild_id.as_ref()).is_some_and(|g| g.afk_channel_id.as_ref() == Some(&call.channel.id))
    }

    // The blocked or ignored people in a voice channel, and which each is.
    fn hidden_company(&self, guild_id: Option<&str>, channel_id: &str) -> Vec<(VoiceState, Hidden)> {
        let states = match guild_id {
            Some(id) => self.guilds.iter().find(|g| g.id == id).map(|g| g.voice_states.as_slice()).unwrap_or_default(),
            None => self.dm_voice.as_slice(),
        };
        states.iter().filter(|v| v.channel_id.as_deref() == Some(channel_id)).filter_map(|v| Some((v.clone(), self.hidden_author(&v.user_id)?))).collect()
    }

    pub(crate) fn voice_name(&self, state: &VoiceState, cx: &gpui_kit::App) -> SharedString {
        state.user.as_ref().map_or_else(|| self.user_name(&state.user_id, cx), |u| crate::streamer_mode::display_name(&u.name, &u.username).into_owned()).into()
    }

    pub(crate) fn voice_avatar(&self, state: &VoiceState, cx: &gpui_kit::App) -> String {
        state.user.as_ref().map_or_else(|| self.user_avatar(&state.user_id, cx), |u| u.avatar.clone())
    }

    // A voice state changed, ours or someone's: `before` is where they were.
    pub(crate) fn on_voice_state_changed(&mut self, before: Option<&VoiceState>, now: &VoiceState, cx: &mut Context<Self>) {
        let Some(here) = self.call.as_ref().map(|c| c.channel.id.clone()) else { return };
        if now.channel_id.as_ref() != Some(&here) {
            return;
        }
        let was_here = before.is_some_and(|b| b.channel_id.as_ref() == Some(&here));
        if now.user_id == self.my_id() {
            return self.on_my_voice_state(before.filter(|_| was_here), now, cx);
        }
        if !was_here {
            self.on_company_joined(now, cx);
        }
        self.on_stage_voice_state(before.filter(|_| was_here), now, cx);
    }

    // Losing the floor turns off what we send: Discord stops the camera and the stream with it, and so must we.
    fn on_my_voice_state(&mut self, before: Option<&VoiceState>, now: &VoiceState, cx: &mut Context<Self>) {
        let silenced = now.suppress && before.is_none_or(|b| !b.suppress);
        if silenced {
            self.set_camera_on(false, cx);
            if self.call.as_ref().is_some_and(|c| c.sharing.is_some()) {
                self.end_share(cx);
            }
            self.close_share_picker(cx);
        }
        if self.call.as_ref().is_some_and(|c| c.channel.raw_type == STAGE_CHANNEL) {
            return self.on_my_stage_state(before, now, cx);
        }
        if silenced && self.prefs.suppressed_notice {
            let (title, body) = match self.in_afk_channel() {
                true => ("Hello, anyone there?", "It seems you've gone inactive on us. We've gone ahead and moved you to the inactive channel."),
                false => ("Suppressed", "You do not have permission to speak in this channel."),
            };
            self.notice(title, body, "Okay", cx);
            self.set_dialog_check("Don't show again", |this, cx| this.update_prefs(cx, |p| p.suppressed_notice = false));
        }
    }

    // Someone you blocked or ignored came into your call: stay, or go.
    fn on_company_joined(&mut self, state: &VoiceState, cx: &mut Context<Self>) {
        let Some(why) = self.hidden_author(&state.user_id) else { return };
        if !self.stage_ui.gate.warned.insert(state.user_id.clone()) {
            return;
        }
        let word = if why == Hidden::Blocked { "blocked" } else { "ignored" };
        // Never over a question already open.
        if self.dialog.is_some() {
            return self.show_toast(format!("Someone you {word} has joined."), cx);
        }
        let people = vec![(self.voice_avatar(state, cx), self.voice_name(state, cx))];
        self.confirm(LEAVE_VOICE, format!("Someone you {word} has joined. If you leave, they will still be {word}."), "Leave", |this, _, cx| this.leave_voice(cx), cx);
        self.set_dialog_people(people);
        self.set_dialog_note("You can both hear each other");
        self.set_dialog_cancel("Stay here");
    }

    // Whether the channel needs push to talk while we're on voice activity.
    fn needs_push_to_talk(&self) -> bool {
        let Some(call) = self.call.as_ref().filter(|c| c.connected && c.channel.raw_type != STAGE_CHANNEL) else { return false };
        let Some(guild) = self.guilds.iter().find(|g| Some(&g.id) == call.guild_id.as_ref()) else { return false };
        let me = self.my_id();
        let suppressed = guild.voice_states.iter().any(|v| v.user_id == me && v.suppress);
        let voice_activity = !matches!(self.prefs.voice_settings().input_mode, crate::voice::InputMode::PushToTalk { .. });
        voice_activity && !suppressed && guild.channel_permissions(me, guild.channel(&call.channel.id).unwrap_or(&call.channel)) & perm::USE_VAD == 0
    }

    // Once a second in a call: holds the mic shut where the channel requires push to talk, and says so when
    // that starts and each time you unmute into it.
    pub(crate) fn tend_talk_permission(&mut self, cx: &mut Context<Self>) {
        let held = self.needs_push_to_talk();
        let muted = self.muted || self.deafened;
        let (was_held, was_muted) = (std::mem::replace(&mut self.stage_ui.gate.held, held), std::mem::replace(&mut self.stage_ui.gate.was_muted, muted));
        let Some(call) = &self.call else { return };
        if held {
            // With no key held nothing is sent, which is what Discord does here.
            call.session.set_input_mode(crate::voice::InputMode::PushToTalk { release_delay_ms: 0 });
            if (!was_held || was_muted) && !muted && self.dialog.is_none() {
                self.confirm(
                    PTT_REQUIRED,
                    "This channel requires Push to Talk to voice chat. You will only be able to listen until you switch modes to Push to Talk from Voice Activity Detection.",
                    "Switch to Push to Talk",
                    |this, _, cx| {
                        this.update_prefs(cx, |p| {
                            // Studio forces voice activity, so it can't hold here.
                            if p.input_profile == crate::settings::InputProfile::Studio {
                                p.input_profile = crate::settings::InputProfile::Custom;
                            }
                            p.push_to_talk = true;
                        });
                    },
                    cx,
                );
                self.set_dialog_plain();
                self.set_dialog_cancel("Don't switch");
            }
        } else if was_held {
            call.session.set_input_mode(self.prefs.voice_settings().input_mode);
            if self.dialog_title().is_some_and(|t| t == PTT_REQUIRED) {
                self.dialog = None;
                cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
            }
        }
    }

    // The call a question was about ended: the question goes with it.
    pub(crate) fn close_voice_question(&mut self, cx: &mut Context<Self>) {
        self.stage_ui.gate.held = false;
        if self.dialog_title().is_some_and(|t| t == PTT_REQUIRED || t == LEAVE_VOICE) {
            self.dialog = None;
            cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::discord::{Role, parse_channel};

    fn guild(limit: u32, people: &[&str], allow: u64) -> Guild {
        Guild {
            id: "g".into(),
            owner_id: Some("owner".into()),
            channels: vec![parse_channel(&json!({ "id": "v", "type": 2, "user_limit": limit }), "g").unwrap()],
            roles: vec![Role { id: "g".into(), permissions: perm::CONNECT | allow, ..Default::default() }],
            voice_states: people.iter().map(|p| VoiceState { user_id: (*p).into(), channel_id: Some("v".into()), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_full_channel_turns_away_only_those_who_cant_pass_it() {
        let full = |g: Guild| channel_full(&g, "me", &g.channels[0]);
        assert!(full(guild(2, &["a", "b"], 0)));
        assert!(!full(guild(3, &["a", "b"], 0)), "there's room");
        assert!(!full(guild(0, &["a", "b"], 0)), "no limit");
        assert!(!full(guild(2, &["a", "me"], 0)), "already in it");
        assert!(!full(guild(2, &["a", "b"], perm::MOVE_MEMBERS)), "Move Members goes past the limit");
    }

    #[test]
    fn the_company_line_counts_who_you_hid() {
        assert_eq!(company_line(1, 0), "1 person you've blocked is here. If you join, they will still be blocked.");
        assert_eq!(company_line(0, 2), "2 people you've ignored are here. If you join, they will still be ignored.");
        assert_eq!(company_line(1, 1), "People you blocked or ignored are here. If you join, they will still be blocked or ignored.");
    }
}
