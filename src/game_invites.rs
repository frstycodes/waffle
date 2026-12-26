//! Joining what someone plays, and asking them into what you play: "Ask to Join", "Invite to Join" and "Invite to
//! Listen Along", each sent as a message in your DM with them, and the card such a message shows.
// GAP: "Join" straight into a game needs the game's own local connection, so a joinable party is always asked.
use gpui_kit::{AnyElement, App, Context, FontWeight, IntoElement, SharedString, WeakEntity, Window, div, prelude::*, px};
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{ActivityKind, GameInvite, InviteKind, Message, Method, RichPresence, User},
    icons::Glyph,
    menu::{Entry, item},
    palette,
    profile::activity_text::is_spotify,
    ui::{self, Squircle},
};

mod stream;
pub(crate) use stream::Answer;

const CARD_WIDTH: f32 = 432.;
const ICON: f32 = 48.;

// What a message's `activity` carries for `rich`: whose session, and which party.
pub(crate) fn invite_body(kind: InviteKind, rich: &RichPresence, my_session: &str, nonce: &str) -> Option<Value> {
    let session = match kind {
        InviteKind::Request => rich.session_id.as_deref()?,
        InviteKind::Join | InviteKind::Listen | InviteKind::Watch | InviteKind::Stream => rich.session_id.as_deref().unwrap_or(my_session),
    };
    let mut body = json!({ "content": "", "nonce": nonce, "tts": false, "activity": { "type": kind.number(), "session_id": session, "party_id": rich.party_id } });
    if let Some(app) = &rich.app_id {
        body["application_id"] = json!(app);
    }
    Some(body)
}

// A game whose party takes one more.
pub(crate) fn open_party(rich: &RichPresence) -> bool {
    rich.kind == ActivityKind::Playing && rich.joinable && rich.party.is_none_or(|(now, max)| max == 0 || now < max)
}

fn same_party(a: &RichPresence, b: &RichPresence) -> bool {
    a.party_id.is_some() && a.party_id == b.party_id && a.app_id == b.app_id
}

// Where you stand with a game of theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joining {
    Joined,
    Ask,
}

pub(crate) fn joining(theirs: &RichPresence, mine: &[RichPresence]) -> Option<Joining> {
    if mine.iter().any(|m| same_party(m, theirs)) {
        return Some(Joining::Joined);
    }
    let on_desktop = theirs.platform.as_deref().is_none_or(|p| p == "desktop");
    (open_party(theirs) && on_desktop && theirs.app_id.is_some() && theirs.session_id.is_some()).then_some(Joining::Ask)
}

impl Waffle {
    pub(crate) fn activities_of(&self, user_id: &str, cx: &App) -> Vec<RichPresence> {
        self.presences.read(cx).get(user_id).map(|p| p.activities.clone()).unwrap_or_default()
    }

    /// The menu rows for what this person plays and what you do: Join, Ask to Join, Invite to Join, Invite to Listen
    /// Along, each naming the game under it.
    pub(crate) fn play_entries(&self, user: &User, cx: &App) -> Vec<Entry> {
        if user.bot || user.id == self.my_id() {
            return Vec::new();
        }
        let mine = self.activities_of(self.my_id(), cx);
        let invites = mine.iter().filter_map(|rich| {
            let (kind, label, glyph) = match () {
                _ if open_party(rich) => (InviteKind::Join, "Invite to Join", Glyph::GroupPlus),
                _ if is_spotify(rich) && rich.sync_id.is_some() && rich.party_id.is_some() => (InviteKind::Listen, "Invite to Listen Along", Glyph::Headphones),
                _ => return None,
            };
            let (id, rich) = (user.id.clone(), rich.clone());
            Some(item(label, move |this, window, cx| this.send_game_invite(kind, id.clone(), &rich, window, cx)).hint(rich_name(&mine, kind)).icon(glyph).entry())
        });
        let mut out: Vec<Entry> = invites.collect();
        for rich in self.activities_of(&user.id, cx) {
            let name = rich.name.clone();
            if let Some((channel, app)) = rich.app_id.clone().and_then(|app| Some((self.activity_place(&user.id, &app)?, app))) {
                out.push(item("Join", move |this, window, cx| this.join_activity_in(channel.clone(), app.clone(), window, cx)).hint(name).icon(Glyph::Activities).entry());
                continue;
            }
            out.extend(joining(&rich, &mine).map(|state| match state {
                Joining::Joined => item("Joined", |_, _, _| {}).hint(name).icon(Glyph::Game).disabled().entry(),
                Joining::Ask => {
                    let id = user.id.clone();
                    item("Ask to Join", move |this, window, cx| this.ask_to_join(id.clone(), &rich, window, cx)).hint(name).icon(Glyph::Game).entry()
                }
            }));
        }
        out.extend(self.ask_to_stream_entry(user, cx));
        out
    }

    /// Asks to join `rich`, a game of theirs, then shows the DM the request went to.
    pub(crate) fn ask_to_join(&mut self, user_id: String, rich: &RichPresence, window: &mut Window, cx: &mut Context<Self>) {
        self.send_game_invite(InviteKind::Request, user_id, rich, window, cx);
    }

    pub(crate) fn send_game_invite(&mut self, kind: InviteKind, user_id: String, rich: &RichPresence, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(body) = invite_body(kind, rich, &self.gateway_session, &crate::nonce()) else { return };
        let known = self.dms.iter().find(|d| d.raw_type == 1 && d.recipient.as_ref().is_some_and(|r| r.id == user_id)).cloned();
        cx.spawn_in(window, async move |this, cx| {
            let sent = async {
                let dm = match known {
                    Some(dm) => dm,
                    None => client.open_dm(&user_id).await?,
                };
                client.call(Method::POST, format!("/channels/{}/messages", dm.id), Some(body)).await?;
                Ok::<_, String>(dm)
            }
            .await;
            this.update_in(cx, |this, window, cx| match sent {
                Ok(dm) if kind == InviteKind::Request => {
                    this.upsert_dm(dm, cx);
                    this.message_user(user_id, window, cx);
                }
                Ok(dm) => {
                    this.upsert_dm(dm, cx);
                    this.show_toast("Invite Sent", cx);
                }
                Err(error) => this.show_failure(error, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends once the message is sent, and holds only a WeakEntity
        .detach();
    }

    // Answers a request to join: an invite to the party you're in now, when it still takes people.
    fn answer_join_request(&mut self, message: &Message, app_id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let mine = self.activities_of(self.my_id(), cx);
        match mine.iter().find(|rich| open_party(rich) && rich.app_id.as_deref() == app_id) {
            Some(rich) => self.send_game_invite(InviteKind::Join, message.author.id.clone(), rich, window, cx),
            None => self.show_toast("Game has ended.", cx),
        }
    }
}

fn rich_name(mine: &[RichPresence], kind: InviteKind) -> String {
    let wanted = |rich: &&RichPresence| if kind == InviteKind::Listen { is_spotify(rich) } else { open_party(rich) };
    mine.iter().find(wanted).map(|rich| rich.name.clone()).unwrap_or_default()
}

// What an invite says, by its kind and by whose it is.
pub(crate) fn invite_line(kind: InviteKind, mine: bool, author: &str, game: &str) -> String {
    match (kind, mine) {
        (InviteKind::Join, true) => format!("You sent an invite to play {game}."),
        (InviteKind::Join, false) => format!("{author} invited you to play {game}"),
        (InviteKind::Listen, _) => format!("Invite to Listen Along on {game}"),
        (InviteKind::Watch, _) => format!("Invite to Watch {game}"),
        (InviteKind::Stream, mine) => stream::line(mine, author, Some(game)),
        (InviteKind::Request, true) => format!("You asked to join a {game} party"),
        (InviteKind::Request, false) => format!("{author} asked to join your {game} party"),
    }
}

/// A sent or received invite in a chat: the game, what was asked, and the answer where Waffle can give one.
pub(crate) fn game_invite_card(message: &Message, invite: &GameInvite, mine: bool, cards: &crate::activities::ChatCards, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let game = invite.app_name.clone().unwrap_or_else(|| if invite.kind == InviteKind::Listen { "Spotify".into() } else { "a game".into() });
    let button = |label: &'static str| ui::Button::new(SharedString::from(format!("game-invite-{}", message.id))).variant(ui::ButtonVariant::Secondary).child(label);
    let action = match invite.kind {
        InviteKind::Stream => {
            let answer = cards.stream_answers.get(&message.id).copied().unwrap_or(Answer::Closed("Request expired"));
            Some(match answer {
                Answer::Start => button("Start a Stream").on_click(move |_, _, cx| _ = this.update(cx, |this, cx| this.open_game_share_picker(cx))),
                Answer::Closed(why) => button(why).disabled(true),
            })
        }
        _ if mine => None,
        InviteKind::Join | InviteKind::Watch => None,
        InviteKind::Listen => {
            let author = message.author.id.clone();
            Some(button("Listen Along").on_click(move |_, _, cx| _ = this.update(cx, |this, cx| this.toggle_listen_along(author.clone(), cx))))
        }
        InviteKind::Request => {
            let (message, app_id) = (message.clone(), invite.app_id.clone());
            Some(button("Invite to Join").on_click(move |_, window, cx| _ = this.update(cx, |this, cx| this.answer_join_request(&message, app_id.as_deref(), window, cx))))
        }
    };
    let words = ui::col()
        .flex_1()
        .gap_0p5()
        .child(ui::line(game.clone()).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
        .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(invite_line(invite.kind, mine, &message.author.name, &game)));
    ui::row()
        .mt_1() // lint-allow(raw-margin): the card hangs a step under a message's text, which the message's own column doesn't gap
        .w_full()
        .max_w(px(CARD_WIDTH))
        .p_3()
        .gap_3()
        .squircle(ui::RADIUS_LG)
        .bg(palette::surface(palette::Level::Raised, cx))
        .child(ui::server_tile(invite.app_icon.as_deref(), &game, ICON, cx))
        .child(words)
        .children(action)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::parse_message;

    fn game(party: &str, size: Option<(u64, u64)>) -> RichPresence {
        RichPresence { kind: ActivityKind::Playing, name: "Celeste".into(), app_id: Some("7".into()), party_id: Some(party.into()), party: size, session_id: Some("s".into()), joinable: true, ..Default::default() }
    }

    #[test]
    fn asks_only_for_an_open_party_you_are_not_in() {
        let theirs = game("p", Some((1, 4)));
        assert_eq!(joining(&theirs, &[]), Some(Joining::Ask));
        assert_eq!(joining(&theirs, &[game("p", None)]), Some(Joining::Joined));
        assert_eq!(joining(&theirs, &[game("q", None)]), Some(Joining::Ask));
        assert_eq!(joining(&game("p", Some((4, 4))), &[]), None);
        assert_eq!(joining(&RichPresence { joinable: false, ..theirs.clone() }, &[]), None);
        assert_eq!(joining(&RichPresence { platform: Some("xbox".into()), ..theirs.clone() }, &[]), None);
        assert_eq!(joining(&RichPresence { session_id: None, ..theirs }, &[]), None);
    }

    #[test]
    fn a_request_names_their_session_and_an_invite_falls_back_to_yours() {
        let theirs = game("p", None);
        let body = invite_body(InviteKind::Request, &theirs, "mine", "1").unwrap();
        assert_eq!(body["activity"], json!({ "type": 5, "session_id": "s", "party_id": "p" }));
        assert_eq!(body["application_id"], "7");
        let bare = RichPresence { session_id: None, app_id: None, ..theirs };
        assert!(invite_body(InviteKind::Request, &bare, "mine", "1").is_none());
        let invite = invite_body(InviteKind::Join, &bare, "mine", "1").unwrap();
        assert_eq!(invite["activity"]["session_id"], "mine");
        assert!(invite.get("application_id").is_none());
    }

    #[test]
    fn invites_are_read_off_a_message() {
        let raw = json!({ "id": "1", "channel_id": "2", "author": { "id": "3", "username": "wren" }, "content": "", "timestamp": "2026-01-01T00:00:00Z",
            "activity": { "type": 1, "party_id": "p" }, "application": { "id": "7", "name": "Celeste", "icon": "abc" } });
        let invite = parse_message(&raw).and_then(|m| m.game_invite).expect("an invite");
        assert_eq!((invite.kind, invite.app_name.as_deref(), invite.app_id.as_deref()), (InviteKind::Join, Some("Celeste"), Some("7")));
    }
}
