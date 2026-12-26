// What you play on Spotify, published as your "Listening to Spotify" presence the way Discord's client does it
// (SpotifyStore, web client build 355a76): a token for your linked Spotify account from Discord, Spotify's push
// socket (dealer.spotify.com) for player changes, `/me/player` for the state on connect and every 30 s while
// playing, and a type-2 activity with the track's id, cover, album and a `spotify:{you}` party. Nothing playing
// or paused clears it, and being idle hides it (status_menu.rs).
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures::{SinkExt, StreamExt, channel::mpsc};
use gpui_kit::{Context, Task};
use serde_json::{Map, Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    Waffle,
    discord::{self, Method},
};

mod along;
pub(crate) use along::Part;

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
    // The friend whose songs yours follow.
    along: Option<along::Along>,
    unlinked: Arc<AtomicBool>,
    // Your account is known not to be Premium, so it can't listen along.
    free: Arc<AtomicBool>,
    // Dropping it ends the socket.
    watch: Option<Task<()>>,
}

/// A track (or podcast episode) playing, and when it started by the wall clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    pub track: Track,
    // Unix milliseconds.
    pub started: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    // None for a local file, which can't be listened along to.
    pub id: Option<String>,
    pub name: String,
    // (id, name), in Spotify's order.
    pub artists: Vec<(String, String)>,
    pub album_id: String,
    pub album: String,
    pub album_kind: String,
    pub cover: Option<String>,
    pub duration_ms: i64,
    // "track" or "episode".
    pub kind: String,
    pub context_uri: Option<String>,
}

impl Listening {
    fn ended(&self, now: i64) -> bool {
        self.started + self.track.duration_ms <= now
    }
}

impl Waffle {
    // Follows your linked Spotify account; a new connection replaces the old socket.
    pub(crate) fn watch_spotify(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.spotify.playing = None;
        let (send, mut changes) = mpsc::unbounded();
        // Ends itself once `watch` (the receiver) is dropped.
        discord::runtime().spawn(listen(client, send, self.spotify.unlinked.clone(), self.spotify.free.clone()));
        self.spotify.watch = Some(cx.spawn(async move |this, cx| {
            while let Some(playing) = changes.next().await {
                let shown = this.update(cx, |this, _| {
                    this.spotify.playing = playing;
                    // Your rows and profile follow when the gateway reports your merged presence back (SESSIONS_REPLACE).
                    this.publish_presence();
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
    }

    // Your track as your presence carries it.
    pub(crate) fn listening_activity(&self) -> Option<Value> {
        Some(self.spotify.playing.as_ref()?.activity(&self.me.as_ref()?.id))
    }
}

// Sends the track whenever it changes (None: stopped or paused) until the receiver is gone. Each session gets a
// fresh token (they last an hour), so a dropped socket reconnects with one.
async fn listen(client: discord::Client, send: mpsc::UnboundedSender<Option<Listening>>, unlinked: Arc<AtomicBool>, free: Arc<AtomicBool>) {
    let mut player = Player { send, current: None };
    let mut retry = Duration::from_secs(1);
    while !player.send.is_closed() {
        let token = client.spotify_token().await;
        if let Ok(token) = &token {
            unlinked.store(token.is_none(), Ordering::Relaxed);
        }
        match token {
            Ok(Some(token)) => {
                let began = std::time::Instant::now();
                if let Ok(me) = client.spotify(Method::GET, "/me", &token).await {
                    free.store(me["product"].as_str().is_some_and(|product| product != "premium"), Ordering::Relaxed);
                }
                if let Err(e) = session(&client, &token, &mut player).await {
                    eprintln!("spotify: {e}");
                    player.expire();
                }
                retry = if began.elapsed() > RETRY_MAX { Duration::from_secs(1) } else { (retry * 2).min(RETRY_MAX) };
                tokio::time::sleep(retry).await;
            }
            Ok(None) => {
                player.clear();
                tokio::time::sleep(LINK_CHECK_EVERY).await;
            }
            Err(_) => {
                player.expire();
                tokio::time::sleep(RETRY_MAX).await;
            }
        }
    }
}

struct Player {
    send: mpsc::UnboundedSender<Option<Listening>>,
    current: Option<Listening>,
}

impl Player {
    // Unlinked, or its sharing turned off: nothing is known to play.
    fn clear(&mut self) {
        if self.current.take().is_some() {
            self.send.unbounded_send(None).ok();
        }
    }

    // Out of touch with Spotify, a track is still playing only until its end.
    fn expire(&mut self) {
        if self.current.as_ref().is_some_and(|c| c.ended(chrono::Utc::now().timestamp_millis())) {
            self.clear();
        }
    }

    fn show(&mut self, state: &Value) {
        let now = chrono::Utc::now().timestamp_millis();
        let found = parse_player(state).map(|(track, progress)| listening(track, progress, self.current.as_ref(), now));
        if found != self.current {
            self.current = found;
            self.send.unbounded_send(self.current.clone()).ok();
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
    let mut track = track(&body["item"])?;
    // GAP: Discord also names a public playlist as the context, which takes a fetch to tell from a private one.
    track.context_uri = body["context"].as_object().filter(|c| c.get("type").and_then(Value::as_str) == Some("album")).and_then(|c| c.get("uri")?.as_str().map(str::to_owned));
    Some((track, body["progress_ms"].as_i64().unwrap_or(0)))
}

// A track or an episode as the Web API reports it; anything else (an ad) is nothing.
fn track(item: &Value) -> Option<Track> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let (kind, album) = match item["type"].as_str()? {
        "episode" => ("episode", &item["show"]),
        "track" => ("track", &item["album"]),
        _ => return None,
    };
    let artists = item["artists"].as_array().into_iter().flatten();
    let artists = artists.filter_map(|a| Some((a["id"].as_str().filter(|s| !s.is_empty())?.to_owned(), a["name"].as_str().filter(|s| !s.is_empty())?.to_owned())));
    // A track relinked for your market keeps the id the others' clients know.
    let id = item["linked_from"]["id"].as_str().or(item["id"].as_str()).filter(|_| item["is_local"] != true);
    Some(Track {
        id: id.map(str::to_owned),
        name: item["name"].as_str()?.to_owned(),
        artists: artists.collect(),
        album_id: text(&album["id"]),
        album: text(&album["name"]),
        album_kind: album["album_type"].as_str().unwrap_or(if kind == "episode" { "show" } else { "album" }).to_owned(),
        // Spotify lists images largest first.
        cover: album["images"][0]["url"].as_str().map(str::to_owned),
        duration_ms: item["duration_ms"].as_i64()?,
        kind: kind.to_owned(),
        context_uri: None,
    })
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