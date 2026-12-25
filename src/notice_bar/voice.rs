//! The bars about your call: a stage asking you up, push to talk with no key, and music paused while you talk.
use std::time::{Duration, Instant};

use gpui_kit::{Context, SharedString};

use super::{Said, accent, act, danger};
use crate::{
    Waffle,
    discord::{Method, OnStage},
    part::Column,
    settings::Page,
};

pub(crate) const NO_TALK_KEY: &str = "Push-to-talk is enabled, but no keybind is set.";
const PAUSED_HELP: &str = "https://support.discord.com/hc/en-us/articles/115002872212";
// Your sound going out this long without a break pauses your Spotify, as Discord does. A gap shorter than `BREATH`
// isn't a break.
const TALKED: Duration = Duration::from_secs(30);
const BREATH: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct SpotifyPause {
    pub(crate) paused: bool,
    since: Option<Instant>,
    quiet: Option<Instant>,
}

impl SpotifyPause {
    // One report of whether your sound is going out; true each time it has for `TALKED`.
    fn heard(&mut self, sending: bool, now: Instant) -> bool {
        if !sending {
            if now.duration_since(*self.quiet.get_or_insert(now)) >= BREATH {
                self.since = None;
            }
            return false;
        }
        self.quiet = None;
        let long = now.duration_since(*self.since.get_or_insert(now)) >= TALKED;
        if long {
            self.since = Some(now);
        }
        long
    }
}

pub(super) fn warning(warning: &'static str) -> Said {
    let (label, page) = if warning == NO_TALK_KEY { ("Set Keybind", Page::Keybinds) } else { ("Voice Settings", Page::VoiceVideo) };
    Said {
        ink: danger(),
        text: warning.into(),
        actions: vec![act(label, move |this, window, cx| this.open_settings(page, window, cx))],
        dismiss: Some(Box::new(move |this, _, cx| {
            this.close_voice_warning(warning);
            this.redraw(Column::Nav, cx);
        })),
    }
}

pub(super) fn spotify_paused() -> Said {
    Said {
        ink: danger(),
        text: "Spotify playback paused while transmitting audio.".into(),
        actions: vec![act("Voice Settings", |this, window, cx| this.open_settings(Page::VoiceVideo, window, cx)), act("What's this?", |_, _, cx| cx.open_url(PAUSED_HELP))],
        dismiss: Some(Box::new(|this, _, _| this.notices.spotify.paused = false)),
    }
}

// `hidden`: the reminder that someone you blocked or ignored would hear you.
pub(super) fn asked(guild: String, channel: String, hidden: Option<&'static str>) -> Said {
    let text: SharedString = match hidden {
        Some(reminder) => format!("You have been invited to speak. {reminder}").into(),
        None => "You have been invited to speak.".into(),
    };
    let answer = move |suppress| {
        let (guild, channel) = (guild.clone(), channel.clone());
        move |this: &mut Waffle, _: &mut gpui_kit::Window, cx: &mut Context<Waffle>| this.set_my_suppress(&guild, &channel, suppress, false, cx)
    };
    Said { ink: accent(), text, actions: vec![act("Accept", answer(false)), act("Decline", answer(true))], dismiss: None }
}

impl Waffle {
    pub(crate) fn no_talk_key(&self) -> bool {
        self.prefs.push_to_talk && !self.prefs.keybinds.iter().any(|k| k.action.talks() && k.keys.is_some())
    }

    // The stage's server and channel, while you're asked up and looking at something else: the stage has its own card.
    pub(super) fn asked_on_stage(&self) -> Option<(String, String)> {
        let call = self.call.as_ref().filter(|_| !self.call_view)?;
        let asked = self.call_is_stage() && self.my_voice_state()?.on_stage() == OnStage::Invited;
        asked.then(|| Some((call.guild_id.clone()?, call.channel.id.clone()))).flatten()
    }

    // With every report of the mic's gate (some 25 a second).
    pub(crate) fn tend_spotify_pause(&mut self, gate_open: bool, cx: &mut Context<Self>) {
        let Some(call) = self.call.as_ref().filter(|c| c.connected) else { return };
        let sending = (gate_open && !self.muted && !self.deafened) || call.sharing.as_ref().is_some_and(|_| self.prefs.stream_audio);
        if !self.notices.spotify.heard(sending, Instant::now()) || self.spotify.playing.is_none() {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Some(token)) = client.spotify_token().await else { return };
            // Refused without Spotify Premium: the music goes on, so there's nothing to say.
            if client.spotify(Method::PUT, "/me/player/pause", &token).await.is_err() {
                return;
            }
            this.update(cx, |this, cx| {
                this.notices.spotify.paused = true;
                this.redraw(Column::Main, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): two requests, then it ends, holding a WeakEntity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unbroken_sound_pauses_the_music() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut talk = SpotifyPause::default();
        assert!(!talk.heard(true, at(0)));
        assert!(!talk.heard(false, at(20_000)) && !talk.heard(true, at(20_050)), "a breath");
        assert!(talk.heard(true, at(30_000)));
        assert!(!talk.heard(true, at(30_040)), "once each time");
        assert!(!talk.heard(false, at(40_000)) && !talk.heard(false, at(40_200)));
        assert!(!talk.heard(true, at(60_000)), "a break starts it over");
    }
}
