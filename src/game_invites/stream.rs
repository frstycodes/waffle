// "Ask to Stream": a message in the voice channel you share, asking someone there to stream the game they play, and
// what such a message shows. When they go live inside its time you start watching by yourself, as in Discord.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui_kit::{App, Context};
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{ActivityKind, GameInvite, InviteKind, Message, Method, RichPresence, User, perm},
    icons::Glyph,
    menu::{Entry, item},
};

// How long a request can be answered, and how soon the same person can be asked again.
pub(super) const ANSWER_WITHIN: Duration = Duration::from_secs(10 * 60);
const ASK_AGAIN: Duration = Duration::from_secs(30);

const STREAM_REQUEST: u8 = 6;

fn request_body(target: &str, rich: &RichPresence, my_session: &str, nonce: &str) -> Value {
    let session = rich.session_id.as_deref().unwrap_or(my_session);
    let mut activity = json!({ "type": STREAM_REQUEST, "session_id": session, "target_user_id": target });
    if let Some(party) = &rich.party_id {
        activity["party_id"] = json!(party);
    }
    json!({ "content": format!("<@{target}>"), "nonce": nonce, "tts": false, "application_id": rich.app_id, "activity": activity })
}

// A game on their computer: a console can't be streamed from Discord.
fn streamable(rich: &&RichPresence) -> bool {
    rich.kind == ActivityKind::Playing && rich.app_id.is_some() && !matches!(rich.platform.as_deref(), Some("xbox" | "ps4" | "ps5"))
}

// What the button on a request says, and whether it can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Start,
    Closed(&'static str),
}

pub(super) struct Asked {
    pub mine: bool,
    pub live: bool,
    pub expired: bool,
    pub in_channel: bool,
    pub may_stream: bool,
    pub playing: bool,
}

pub(super) fn answer(asked: &Asked) -> Answer {
    match asked {
        Asked { mine: true, .. } => Answer::Closed("Request sent"),
        Asked { live: true, .. } => Answer::Closed("Already streaming"),
        Asked { expired: true, .. } => Answer::Closed("Request expired"),
        Asked { in_channel: false, .. } => Answer::Closed("Not in voice channel"),
        Asked { may_stream: false, .. } => Answer::Closed("No permission"),
        Asked { playing: false, .. } => Answer::Closed("Not running game"),
        _ => Answer::Start,
    }
}

pub(super) fn line(mine: bool, author: &str, game: Option<&str>) -> String {
    match (mine, game) {
        (true, _) => "You asked someone to stream".to_owned(),
        (false, Some(game)) => format!("{author} asked you to stream {game}"),
        (false, None) => format!("{author} asked you to stream"),
    }
}

impl Waffle {
    pub(super) fn ask_to_stream_entry(&self, user: &User, cx: &App) -> Option<Entry> {
        let (guild, state) = self.guilds.iter().find_map(|g| Some((g, g.voice_states.iter().find(|v| v.user_id == user.id && v.channel_id.is_some())?)))?;
        let channel = guild.channel(state.channel_id.as_deref()?)?;
        let theirs = self.activities_of(&user.id, cx);
        let rich = theirs.iter().find(streamable)?;
        if state.streaming || channel.raw_type == crate::discord::STAGE_TYPE || !self.can_in(&channel.id, perm::SEND_MESSAGES) {
            return None;
        }
        let here = self.call.as_ref().is_some_and(|c| c.channel.id == channel.id);
        let asked = self.games.stream_asks.get(&user.id).is_some_and(|at| at.elapsed() < ASK_AGAIN);
        let (channel, id, rich) = (channel.id.clone(), user.id.clone(), rich.clone());
        let row = item(format!("Ask to Stream {}", rich.name), move |this, _, cx| this.ask_to_stream(channel.clone(), id.clone(), &rich, cx)).icon(Glyph::Stream);
        Some(match (here, asked) {
            (false, _) => row.hint("Not in voice channel").disabled().entry(),
            (true, true) => row.hint("Request sent too recently").disabled().entry(),
            (true, false) => row.entry(),
        })
    }

    fn ask_to_stream(&mut self, channel: String, user_id: String, rich: &RichPresence, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let body = request_body(&user_id, rich, &self.gateway_session, &crate::nonce());
        self.games.stream_asks.retain(|_, at| at.elapsed() < ANSWER_WITHIN);
        self.games.stream_asks.insert(user_id.clone(), Instant::now());
        cx.spawn(async move |this, cx| {
            let sent = client.call(Method::POST, format!("/channels/{channel}/messages"), Some(body)).await;
            this.update(cx, |this, cx| match sent {
                Ok(_) => this.show_toast("Request sent", cx),
                Err(error) => {
                    this.games.stream_asks.remove(&user_id);
                    this.show_failure(error, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
    }

    /// Someone in our channel went live: watched at once when we asked them to.
    pub(crate) fn watch_if_asked(&mut self, streamer: &str, cx: &mut Context<Self>) {
        if self.games.stream_asks.remove(streamer).is_some_and(|at| at.elapsed() < ANSWER_WITHIN) {
            self.watch_stream(streamer.to_owned(), cx);
        }
    }

    pub(crate) fn stream_answers(&self, messages: &[Message], cx: &App) -> HashMap<String, Answer> {
        let asks = messages.iter().filter_map(|m| Some((m, m.game_invite.as_ref().filter(|i| i.kind == InviteKind::Stream)?)));
        asks.map(|(m, invite)| (m.id.clone(), self.answer_to_request(m, invite, cx))).collect()
    }

    fn answer_to_request(&self, message: &Message, invite: &GameInvite, cx: &App) -> Answer {
        let age = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0).saturating_sub(crate::system_message::snowflake_ms(&message.id));
        let game = self.games.mine.as_ref();
        answer(&Asked {
            mine: message.author.id == self.my_id(),
            live: self.call.as_ref().is_some_and(|c| c.sharing.is_some()),
            expired: age > ANSWER_WITHIN.as_millis() as u64,
            in_channel: self.call.as_ref().is_some_and(|c| c.channel.id == message.channel_id),
            may_stream: self.can_in(&message.channel_id, perm::STREAM),
            playing: match invite.app_id.as_deref() {
                Some(app) => game.is_some_and(|g| g.app_id == app) || self.activities_of(self.my_id(), cx).iter().any(|r| r.app_id.as_deref() == Some(app)),
                None => true,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_names_who_and_which_game() {
        let rich = RichPresence { kind: ActivityKind::Playing, app_id: Some("7".into()), session_id: Some("s".into()), ..Default::default() };
        let body = request_body("3", &rich, "mine", "1");
        assert_eq!(body["activity"], json!({ "type": 6, "session_id": "s", "target_user_id": "3" }));
        assert_eq!((body["content"].as_str(), body["application_id"].as_str()), (Some("<@3>"), Some("7")));
        assert!(streamable(&&rich));
        assert!(!streamable(&&RichPresence { platform: Some("ps5".into()), ..rich }));
    }

    #[test]
    fn a_request_can_be_answered_only_where_it_holds() {
        let open = || Asked { mine: false, live: false, expired: false, in_channel: true, may_stream: true, playing: true };
        assert_eq!(answer(&open()), Answer::Start);
        assert_eq!(answer(&Asked { mine: true, ..open() }), Answer::Closed("Request sent"));
        assert_eq!(answer(&Asked { expired: true, in_channel: false, ..open() }), Answer::Closed("Request expired"));
        assert_eq!(answer(&Asked { in_channel: false, ..open() }), Answer::Closed("Not in voice channel"));
        assert_eq!(answer(&Asked { playing: false, ..open() }), Answer::Closed("Not running game"));
    }
}
