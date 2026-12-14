// What you play on Spotify, published as your "Listening to Spotify" presence the way Discord's client does it
// (SpotifyStore, web client build 355a76): a token for your linked Spotify account from Discord, Spotify's push
// socket (dealer.spotify.com) for player changes, `/me/player` for the state on connect and every 30 s while
// playing, and a type-2 activity with the track's id, cover, album and a `spotify:{you}` party. Nothing playing
// or paused clears it.
// GAP: Discord also hides the track while you're idle, which Waffle doesn't track.
use std::time::Duration;

mod about;
mod api;
mod artist;
mod browse;
mod catalog;
mod client;
mod compose;
mod create;
mod rootlist;
mod write;
mod disc;
mod dock;
#[cfg(target_os = "macos")]
mod fairplay;
mod fill;
mod genres;
mod full;
mod glow;
mod internal;
mod link;
mod library;
mod listing;
mod lyrics;
mod mini;
mod menu;
mod item_menu;
mod cover;
mod details;
mod local;
mod model;
mod nav;
mod nowplaying;
mod player;
mod popups;
mod row;
mod saveto;
mod side;
mod sync;
mod top;

pub use player::SpotifyPlayer;

use futures::{SinkExt, StreamExt, channel::mpsc};
use tokio_tungstenite::tungstenite::Message;
use gpui_kit::{AppContext, Context, Entity, Task};
use serde_json::{Map, Value, json};

use crate::{
    Waffle,
    discord::{self, Method},
};

// Discord pings the socket, and asks the player again while something plays, this often.
const PING_EVERY: Duration = Duration::from_secs(30);
// No Spotify account linked: look again this often, for one linked meanwhile.
const LINK_CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
// The socket dropped: wait before reconnecting, doubling to this.
const RETRY_MAX: Duration = Duration::from_secs(60);
const DEALER: &str = "wss://dealer.spotify.com/?access_token=";
// The socket's first message names its connection in this URI; subscribing to player events needs it.
const CONNECTION_URI: &str = "hm://pusher/v1/connections/";
// A start time this close to the last one is the same play (the poll's own lag); further is a seek.
const SAME_START_MS: i64 = 1500;
const IMAGE_CDN: &str = "https://i.scdn.co/image/";
// ActivityFlags SYNC | PLAY: others can listen along and play the track.
const SYNC_AND_PLAY: u64 = 16 | 32;

#[derive(Default)]
pub struct Spotify {
    pub playing: Option<Listening>,
    // The disc, its queue and the full player; made when the account connects.
    pub view: Option<Entity<SpotifyPlayer>>,
    // Your own Spotify session, once you sign in; kept across Discord reconnects.
    pub linked: api::Linked,
    // Whether the rail's Spotify tile is open: the client takes the channel list's and the chat's place.
    pub open: bool,
    // The library's own width, apart from the channel list's; None until dragged.
    pub library_width: Option<f32>,
    // The list's width this frame, part way through folding the library; set by the layout before the list draws.
    list_shown: f32,
    // The rail's tile and the library in the channel list's place; views of their own (client.rs).
    tile: Option<Entity<client::SpotifyTile>>,
    library: Option<Entity<client::SpotifyLibrary>>,
    // The library header's Create key and its menu (create.rs).
    create: Option<Entity<create::SpotifyCreate>>,
    // The bar across the window's top while the client is open (top.rs).
    top: Option<Entity<top::SpotifyTopBar>>,
    // What plays, across the window's foot in the user area's place while the client is open.
    dock: Option<Entity<dock::SpotifyDock>>,
    events: Option<gpui_kit::Subscription>,
    // Signing in or resuming; dropping it abandons the attempt.
    linking: Option<Task<()>>,
    resumed: bool,
    // Dropping it ends the socket.
    watch: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Linking {
    SignIn,
    Resume,
}

// What the socket reports: the track for your presence (None while paused or idle), and the whole player for the disc.
enum Change {
    Listening(Option<Listening>),
    Player(Option<model::PlayerState>),
}

/// A track (or podcast episode) playing, and when it started by the wall clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    pub track: Track,
    // Unix milliseconds.
    pub started: i64,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    // None for a local file, which can't be listened along to.
    pub id: Option<String>,
    // What playing it asks for; None for a local file.
    pub uri: Option<String>,
    pub name: String,
    // (id, name), in Spotify's order.
    pub artists: Vec<(String, String)>,
    pub album_id: String,
    pub album: String,
    // "album", "single", "compilation", or "show" for an episode.
    pub album_kind: String,
    // The album's largest art and its smallest, for rows.
    pub cover: Option<String>,
    pub thumb: Option<String>,
    pub duration_ms: i64,
    // "track" or "episode".
    pub kind: String,
    pub context_uri: Option<String>,
    // When it went into the playlist it was read from (ISO 8601, which sorts as text).
    pub added_at: Option<String>,
    // Its place in a playlist, which taking it out names.
    pub uid: Option<String>,
}

impl Waffle {
    // Listens for the signed-in account; a new connection replaces the old socket.
    pub(crate) fn watch_spotify(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.spotify.playing = None;
        let token = api::Token::default();
        let linked = self.spotify.linked.clone();
        let api = api::Api::new(client.clone(), token.clone(), linked.clone());
        // Signing in or out keeps the client and what it shows; only its session changes, and it reloads.
        match self.spotify.view.clone() {
            Some(player) => player.update(cx, |player, cx| player.relink(api, cx)),
            None => {
                let player = cx.new(|cx| SpotifyPlayer::new(api, cx));
                self.mount_spotify(player.clone(), cx);
                self.spotify.view = Some(player);
            }
        }
        let (send, mut changes) = mpsc::unbounded();
        // Ends itself once `watch` (the receiver) is dropped.
        discord::runtime().spawn(listen(client, token, linked, send));
        self.resume_spotify(cx);
        self.spotify.watch = Some(cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                let shown = this.update(cx, |this, cx| match change {
                    Change::Listening(playing) => {
                        this.spotify.playing = playing;
                        // Your rows and profile follow when the gateway reports your merged presence back (SESSIONS_REPLACE).
                        this.publish_presence();
                    }
                    Change::Player(state) => {
                        if let Some(view) = this.spotify.view.clone() {
                            view.update(cx, |view, cx| view.set_state(state, cx));
                        }
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
    }

    // Opens Spotify's sign-in in the browser; once it comes back, Waffle is a Connect device and the player runs on
    // your own session.
    pub(crate) fn sign_in_spotify(&mut self, cx: &mut Context<Self>) {
        self.link_spotify(Linking::SignIn, cx);
    }

    // The session from last time, once per launch.
    fn resume_spotify(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.spotify.resumed, true) {
            return;
        }
        self.link_spotify(Linking::Resume, cx);
    }

    fn link_spotify(&mut self, how: Linking, cx: &mut Context<Self>) {
        self.spotify.linking = Some(cx.spawn(async move |this, cx| {
            let linked = discord::runtime()
                .spawn(async move {
                    match how {
                        Linking::SignIn => Some(link::sign_in().await),
                        Linking::Resume => link::resume().await,
                    }
                })
                .await
                .ok()
                .flatten();
            this.update(cx, |this, cx| {
                match linked {
                    Some(Ok(link)) => {
                        this.spotify.linked.set(Some(link));
                        // The socket and the player start over on the session's token.
                        this.watch_spotify(cx);
                    }
                    Some(Err(why)) => {
                        eprintln!("spotify: {why}");
                        if how == Linking::SignIn {
                            this.show_toast("Couldn't sign in to Spotify. Try again.".to_owned(), cx);
                        }
                    }
                    None => {}
                }
                this.spotify.linking = None;
            })
            .ok();
        }));
    }

    pub(crate) fn sign_out_spotify(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.spotify.linked.get() {
            link.sign_out();
        }
        self.spotify.linked.set(None);
        self.watch_spotify(cx);
    }

    // Your track as your presence carries it.
    pub(crate) fn listening_activity(&self) -> Option<Value> {
        Some(self.spotify.playing.as_ref()?.activity(&self.me.as_ref()?.id))
    }
}

// Sends the track whenever it changes (None: stopped or paused), and the player on every report, until the
// receiver is gone. Each session gets a fresh token (they last an hour), shared with the player's own requests,
// so a dropped socket reconnects with one.
async fn listen(client: discord::Client, shared: api::Token, linked: api::Linked, send: mpsc::UnboundedSender<Change>) {
    let mut player = Player { send, current: None };
    let mut retry = Duration::from_secs(1);
    while !player.send.is_closed() {
        if let Some(link) = linked.get() {
            follow(&link, &mut player).await;
            continue;
        }
        match api::fresh_token(&client, &linked).await {
            Ok(Some(token)) => {
                shared.set(Some(token.clone()));
                let began = std::time::Instant::now();
                if let Err(e) = session(&client, &token, &mut player).await {
                    eprintln!("spotify: {e}");
                }
                retry = if began.elapsed() > RETRY_MAX { Duration::from_secs(1) } else { (retry * 2).min(RETRY_MAX) };
                tokio::time::sleep(retry).await;
            }
            Ok(None) => {
                shared.set(None);
                player.send.unbounded_send(Change::Player(None)).ok();
                tokio::time::sleep(LINK_CHECK_EVERY).await
            }
            Err(_) => tokio::time::sleep(RETRY_MAX).await,
        }
    }
}

// Signed in: Spotify Connect's cluster and Waffle's own playback as they change, until the player goes or the session's dealer closes.
async fn follow(link: &link::Link, player: &mut Player) {
    let mut cluster = link.cluster.clone();
    let mut local = link.local.subscribe();
    loop {
        let now = cluster.borrow_and_update().clone();
        let here = local.borrow_and_update().clone();
        if let Some(now) = now {
            let uri: Vec<String> = internal::playing_uri(&now, &here).into_iter().collect();
            let item = internal::tracks(link, &uri).await.into_iter().next().unwrap_or(Value::Null);
            player.show(&internal::player(&now, link.session.device_id(), &here, item, chrono::Utc::now().timestamp_millis()));
            // The next track's details, fetched ahead so a skip shows its title at once; ends with the one request.
            let next: Vec<String> = internal::next_uris(&now).into_iter().take(1).collect();
            let ahead = link.clone();
            tokio::spawn(async move { internal::tracks(&ahead, &next).await });
        }
        tokio::select! {
            changed = cluster.changed() => if changed.is_err() { return },
            changed = local.changed() => if changed.is_err() { return },
            _ = tokio::time::sleep(PING_EVERY) => if player.send.is_closed() { return },
        }
    }
}

struct Player {
    send: mpsc::UnboundedSender<Change>,
    current: Option<Listening>,
}

impl Player {
    fn show(&mut self, state: &Value) {
        let now = chrono::Utc::now().timestamp_millis();
        self.send.unbounded_send(Change::Player(model::state(state, now))).ok();
        let found = parse_player(state).map(|(track, progress)| listening(track, progress, self.current.as_ref(), now));
        if found != self.current {
            self.current = found;
            self.send.unbounded_send(Change::Listening(self.current.clone())).ok();
        }
    }
}

// One socket, until it closes or the receiver is gone.
async fn session(client: &discord::Client, token: &str, player: &mut Player) -> Result<(), String> {
    let fetch = || client.spotify(Method::GET, "/me/player?additional_types=track,episode", token);
    player.show(&fetch().await?);
    // The URL carries the token: errors name the socket, not it.
    let mut socket = discord::transport::websocket(&format!("{DEALER}{token}")).await.map_err(|_| "dealer socket refused")?;
    let mut tick = tokio::time::interval(PING_EVERY);
    tick.tick().await;
    loop {
        tokio::select! {
            message = socket.next() => {
                let Some(Ok(message)) = message else { return Err("dealer socket closed".into()) };
                let Message::Text(text) = message else { continue };
                for event in dealer_events(&text) {
                    match event {
                        Dealer::Connection(id) => {
                            let path = format!("/me/notifications/player?connection_id={}", percent_encoding::utf8_percent_encode(&id, percent_encoding::NON_ALPHANUMERIC));
                            client.spotify(Method::PUT, &path, token).await?;
                        }
                        Dealer::Player(state) => player.show(&state),
                        Dealer::Devices => player.show(&fetch().await?),
                    }
                }
            }
            _ = tick.tick() => {
                if player.send.is_closed() {
                    return Ok(());
                }
                socket.send(Message::Text(json!({ "type": "ping" }).to_string())).await.map_err(|e| e.to_string())?;
                if player.current.is_some() {
                    player.show(&fetch().await?);
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Dealer {
    // The socket's connection id, to subscribe with.
    Connection(String),
    // A player state, shaped as `/me/player`'s.
    Player(Value),
    // The active device changed: ask the player again.
    Devices,
}

// What one dealer message says, as Discord's client reads it.
fn dealer_events(text: &str) -> Vec<Dealer> {
    let Ok(message) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    if message["type"] != "message" {
        return Vec::new();
    }
    if let Some(id) = message["uri"].as_str().and_then(|uri| uri.strip_prefix(CONNECTION_URI)) {
        return vec![Dealer::Connection(percent_encoding::percent_decode_str(id).decode_utf8_lossy().into_owned())];
    }
    let events = message["payloads"].as_array().into_iter().flatten().flat_map(|p| p["events"].as_array().into_iter().flatten());
    events
        .filter_map(|e| match e["type"].as_str()? {
            "PLAYER_STATE_CHANGED" => e["event"]["state"].is_object().then(|| Dealer::Player(e["event"]["state"].clone())),
            "DEVICE_STATE_CHANGED" => Some(Dealer::Devices),
            _ => None,
        })
        .collect()
}

// As Discord: the start is now minus the position, kept from the last poll unless it moved (a seek).
fn listening(track: Track, progress_ms: i64, last: Option<&Listening>, now: i64) -> Listening {
    let start = now - progress_ms;
    let started = last.filter(|l| l.track == track && (l.started - start).abs() <= SAME_START_MS).map_or(start, |l| l.started);
    Listening { track, started }
}

/// The track `/me/player` says is playing, with its position in milliseconds; None while paused or idle.
pub fn parse_player(body: &Value) -> Option<(Track, i64)> {
    if body["is_playing"] != true {
        return None;
    }
    let mut track = model::track(&body["item"])?;
    // GAP: Discord also names a public playlist as the context, which takes a fetch to tell from a private one.
    track.context_uri = body["context"].as_object().filter(|c| c.get("type").and_then(Value::as_str) == Some("album")).and_then(|c| c.get("uri")?.as_str().map(str::to_owned));
    Some((track, body["progress_ms"].as_i64().unwrap_or(0)))
}

impl Listening {
    /// Discord's shape for a Spotify activity (SpotifyStore.getActivity), as type 2 "Listening".
    pub fn activity(&self, user_id: &str) -> Value {
        let t = &self.track;
        let mut assets = Map::new();
        if let Some(key) = t.cover.as_deref().and_then(|url| url.strip_prefix(IMAGE_CDN)) {
            assets.insert("large_image".into(), format!("spotify:{key}").into());
        }
        if t.album_kind != "single" {
            assets.insert("large_text".into(), t.album.clone().into());
        }
        let details = match t.name.chars().count() > 128 {
            true => format!("{}...", t.name.chars().take(125).collect::<String>()),
            false => t.name.clone(),
        };
        let artists = &t.artists[..t.artists.len().min(5)];
        let mut activity = json!({
            "type": 2,
            "name": "Spotify",
            "assets": assets,
            "details": details,
            "timestamps": { "start": self.started, "end": self.started + t.duration_ms },
            "party": { "id": format!("spotify:{user_id}") },
        });
        if !artists.is_empty() {
            activity["state"] = artists.iter().map(|(_, name)| name.replace(';', "")).collect::<Vec<_>>().join("; ").into();
        }
        if let Some(id) = &t.id {
            let mut metadata = json!({ "album_id": t.album_id, "artist_ids": artists.iter().map(|(id, _)| id).collect::<Vec<_>>(), "type": t.kind, "button_urls": [] });
            if let Some(uri) = &t.context_uri {
                metadata["context_uri"] = uri.clone().into();
            }
            activity["sync_id"] = id.clone().into();
            activity["flags"] = SYNC_AND_PLAY.into();
            activity["metadata"] = metadata;
        }
        activity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> Value {
        json!({
            "is_playing": true,
            "progress_ms": 30_000,
            "context": { "type": "album", "uri": "spotify:album:al1" },
            "item": {
                "type": "track", "id": "relinked", "linked_from": { "id": "t1" }, "name": "Midnight City", "duration_ms": 240_000, "is_local": false,
                "artists": [{ "id": "a1", "name": "M83" }, { "id": "a2", "name": "Anthony; Gonzalez" }, { "id": null, "name": "nobody" }],
                "album": { "id": "al1", "name": "Hurry Up, We're Dreaming", "album_type": "album", "images": [{ "url": "https://i.scdn.co/image/ab67cover" }] }
            }
        })
    }

    #[test]
    fn a_playing_track_becomes_discords_activity() {
        let (track, progress) = parse_player(&player()).expect("a playing track");
        assert_eq!((track.id.as_deref(), progress, track.artists.len()), (Some("t1"), 30_000, 2));
        let a = listening(track, progress, None, 1_000_000).activity("42");
        assert_eq!(a["type"], 2);
        assert_eq!(a["name"], "Spotify");
        assert_eq!(a["details"], "Midnight City");
        assert_eq!(a["state"], "M83; Anthony Gonzalez");
        assert_eq!(a["assets"], json!({ "large_image": "spotify:ab67cover", "large_text": "Hurry Up, We're Dreaming" }));
        assert_eq!(a["timestamps"], json!({ "start": 970_000, "end": 1_210_000 }));
        assert_eq!(a["party"]["id"], "spotify:42");
        assert_eq!((a["sync_id"].clone(), a["flags"].clone()), (json!("t1"), json!(48)));
        assert_eq!(a["metadata"], json!({ "album_id": "al1", "artist_ids": ["a1", "a2"], "type": "track", "button_urls": [], "context_uri": "spotify:album:al1" }));
        // It reads back as others' Spotify does.
        let rich = discord::parse_rich(&a).expect("parses");
        assert!(crate::profile::activity_text::is_spotify(&rich));
        assert_eq!(rich.image.as_deref(), Some("https://i.scdn.co/image/ab67cover"));
    }

    #[test]
    fn dealer_messages_read_as_discord_reads_them() {
        let hello = json!({ "type": "message", "uri": "hm://pusher/v1/connections/abc%2Bdef%3D", "headers": {} }).to_string();
        assert_eq!(dealer_events(&hello), vec![Dealer::Connection("abc+def=".into())]);
        let change = json!({ "type": "message", "payloads": [{ "events": [
            { "type": "PLAYER_STATE_CHANGED", "event": { "state": player() } },
            { "type": "DEVICE_STATE_CHANGED", "event": {} },
            { "type": "PLAYER_STATE_CHANGED", "event": {} },
            { "type": "SOMETHING_ELSE" }
        ] }] })
        .to_string();
        assert_eq!(dealer_events(&change), vec![Dealer::Player(player()), Dealer::Devices]);
        assert!(dealer_events(r#"{"type":"pong"}"#).is_empty());
        assert!(dealer_events("not json").is_empty());
    }

    #[test]
    fn paused_or_idle_is_nothing() {
        let mut paused = player();
        paused["is_playing"] = false.into();
        assert!(parse_player(&paused).is_none());
        assert!(parse_player(&Value::Null).is_none());
        assert!(parse_player(&json!({ "is_playing": true, "item": { "type": "ad" } })).is_none());
    }

    #[test]
    fn a_local_file_and_a_single_carry_less() {
        let mut body = player();
        body["item"]["is_local"] = true.into();
        body["item"]["album"]["album_type"] = "single".into();
        let (track, progress) = parse_player(&body).expect("plays");
        let a = listening(track, progress, None, 0).activity("42");
        assert!(a.get("sync_id").is_none() && a.get("metadata").is_none() && a.get("flags").is_none());
        assert!(a["assets"].get("large_text").is_none());
    }

    #[test]
    fn the_start_holds_through_poll_lag_and_moves_on_a_seek() {
        let (track, _) = parse_player(&player()).expect("plays");
        let first = listening(track.clone(), 30_000, None, 100_000);
        assert_eq!(listening(track.clone(), 35_000, Some(&first), 106_000).started, first.started);
        assert_eq!(listening(track, 90_000, Some(&first), 106_000).started, 16_000);
    }
}
