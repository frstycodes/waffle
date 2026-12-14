// Spotify through your own session, as its desktop and web clients talk to it: pathfinder (GraphQL) for your
// library, playlists, search and track details, and Connect (the cluster from link.rs, and connect-state
// commands) for what plays where. The public Web API rate-limits the session's client id, so none of it goes
// there. Everything comes back in the Web API's shapes, so the player, its parsers and your presence read one
// format whoever answered.
use librespot_connect::{LoadRequest, LoadRequestOptions, PlayingTrack};
use librespot_core::{SpotifyUri, dealer::protocol::TransferOptions, spclient::TransferRequest};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use librespot_protocol::{connect::Cluster, player::ProvidedTrack};
use reqwest::{Method, header::HeaderMap};
use serde_json::{Value, json};

use super::{
    local::Local,
    api::Command,
    link::Link,
    model::{Repeat, Shuffle},
};

const PATHFINDER: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
// Pathfinder's persisted queries, by the web player's names. They rotate with its builds; a stale one answers
// PersistedQueryNotFound.
const TRACK: (&str, &str) = ("getTrack", "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b");
// Connect's volume runs to this; the Web API's, to 100.
const VOLUME_MAX: f64 = 65535.;
pub(super) static HTTP: LazyLock<reqwest::Client> = LazyLock::new(reqwest::Client::new);
// Track details by uri; Connect repeats the same few (what plays, what's next) on every update.
static TRACKS: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Mutex::default);
const TRACKS_KEPT: usize = 500;
// How many upcoming tracks the queue names; each is a fetch the first time.
pub const QUEUE_SHOWN: usize = 20;

pub(super) async fn query(link: &Link, op: (&str, &str), variables: Value) -> Result<Value, String> {
    query_as(&link.session, op, variables).await
}

// `query` for a bare session, one without a Connect device.
pub(super) async fn query_as(session: &librespot_core::Session, (name, hash): (&str, &str), variables: Value) -> Result<Value, String> {
    let token = session.login5().auth_token().await.map(|t| t.access_token).map_err(|e| e.to_string())?;
    let client_token = session.spclient().client_token().await.map_err(|e| e.to_string())?;
    let body = json!({ "variables": variables, "operationName": name, "extensions": { "persistedQuery": { "version": 1, "sha256Hash": hash } } });
    let response = HTTP
        .post(PATHFINDER)
        .bearer_auth(token)
        .header("client-token", client_token)
        .header("app-platform", "WebPlayer")
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() || body["errors"].is_array() {
        return Err(format!("{name}: {status} {}", body["errors"][0]["message"].as_str().unwrap_or_default()));
    }
    Ok(body["data"].clone())
}

// Tracks' details by uri, in order, each fetched once: Connect names what plays and what's queued by uri alone.
pub async fn tracks(link: &Link, uris: &[String]) -> Vec<Value> {
    let missing: Vec<&String> = uris.iter().filter(|u| !known().contains_key(*u)).collect();
    let fetched = futures::future::join_all(missing.iter().map(|uri| async move { (uri.to_string(), query(link, TRACK, json!({ "uri": uri })).await) })).await;
    let mut known = known();
    // GAP: forgets everything at the cap rather than the least recent; refetching costs one request a track.
    if known.len() > TRACKS_KEPT {
        known.clear();
    }
    for (uri, data) in fetched {
        if let Some(t) = data.ok().and_then(|d| track(&d["trackUnion"])) {
            known.insert(uri, t);
        }
    }
    uris.iter().filter_map(|u| known.get(u).cloned()).collect()
}

fn known() -> std::sync::MutexGuard<'static, HashMap<String, Value>> {
    TRACKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// A pathfinder track in the Web API's shape. Search and playlists list artists under `artists`; getTrack splits
// them into `firstArtist` and `otherArtists`.
pub(super) fn track(t: &Value) -> Option<Value> {
    if t["__typename"] != "Track" {
        return None;
    }
    let uri = t["uri"].as_str()?;
    let artists = ["artists", "firstArtist", "otherArtists"].iter().flat_map(|k| t[*k]["items"].as_array().cloned().unwrap_or_default());
    let artists: Vec<Value> = artists.map(|a| json!({ "id": tail(a["uri"].as_str().unwrap_or_default()), "name": a["profile"]["name"] })).collect();
    let album = &t["albumOfTrack"];
    let duration = t["trackDuration"]["totalMilliseconds"].as_i64().or(t["duration"]["totalMilliseconds"].as_i64())?;
    Some(json!({
        "type": "track",
        "id": tail(uri),
        "uri": uri,
        "name": t["name"],
        "duration_ms": duration,
        "artists": artists,
        "album": {
            "id": tail(album["uri"].as_str().unwrap_or_default()),
            "name": album["name"],
            "album_type": album["type"].as_str().map_or("album".to_owned(), str::to_lowercase),
            "images": images(&album["coverArt"]["sources"]),
        },
    }))
}

// Pathfinder's image sources, largest first as the Web API lists them.
pub(super) fn images(sources: &Value) -> Value {
    let mut sources = sources.as_array().cloned().unwrap_or_default();
    sources.sort_by_key(|s| std::cmp::Reverse(s["width"].as_u64().unwrap_or_else(|| width_in(s["url"].as_str().unwrap_or_default()))));
    Value::Array(sources.iter().map(|s| json!({ "url": s["url"] })).collect())
}

// Some answers leave an image's width out; Spotify's cover URLs name their size in the key.
pub(super) fn width_in(url: &str) -> u64 {
    match () {
        _ if url.contains("00004851") => 64,
        _ if url.contains("00001e02") => 300,
        _ if url.contains("0000b273") => 640,
        _ => 0,
    }
}

pub(super) fn tail(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or(uri)
}

// The player as `/me/player` reports it, from Connect's cluster and the playing track's details. With nothing active,
// Waffle is where a play goes, so it shows as the device, as Spotify's own apps show themselves.
// While Waffle plays, what plays and where come from its own playback, ahead of the cluster.
pub fn player(cluster: &Cluster, own: &str, local: &Local, item: Value, now: i64) -> Value {
    let Some(state) = cluster.player_state.as_ref() else { return Value::Null };
    let reported = state.is_playing && !state.is_paused;
    let ran = if reported { (now - state.timestamp).max(0) } else { 0 };
    // A press on an idle Waffle, while Spirc takes over: shown as playing, waiting for sound.
    let starting = !local.active && local.playing && now - local.at < STARTING_MS;
    let (playing, progress) = match local.active {
        true => (local.playing, local.position(now)),
        false if starting => (true, state.position_as_of_timestamp),
        // No device active, or Spotify still naming Waffle after it restarted: its last state says playing, but
        // nothing plays until something loads.
        false if cluster.active_device_id.is_empty() || cluster.active_device_id == own => (false, state.position_as_of_timestamp),
        false => (reported, state.position_as_of_timestamp + ran),
    };
    let options = state.options.as_ref();
    let flag = |f: fn(&librespot_protocol::player::ContextPlayerOptions) -> bool| options.is_some_and(f);
    let repeat = match (flag(|o| o.repeating_track), flag(|o| o.repeating_context)) {
        (true, _) => "track",
        (false, true) => "context",
        (false, false) => "off",
    };
    let smart = options.and_then(|o| o.modes.get("context_enhancement")).is_some_and(|m| m == "RECOMMENDATION");
    // The local track may be ahead of the cluster's.
    let duration = item["duration_ms"].as_i64().unwrap_or(state.duration);
    json!({
        "item": item,
        "is_playing": playing,
        "is_waiting": starting || (local.active && local.playing && !local.sounding),
        "progress_ms": progress.min(duration).max(0),
        "shuffle_state": flag(|o| o.shuffling_context),
        "smart_shuffle": smart,
        "repeat_state": repeat,
        "device": shown_device(cluster, own, local.active),
        "context": { "uri": state.context_uri, "type": state.context_uri.split(':').nth(1) },
    })
}

// How long a press on an idle Waffle shows as starting before Spotify's state is believed again.
const STARTING_MS: i64 = 10_000;

fn shown_device(cluster: &Cluster, own: &str, here: bool) -> Option<Value> {
    let id = if here || (cluster.active_device_id.is_empty() && PLAYS_HERE) { own } else { cluster.active_device_id.as_str() };
    cluster.device.get(id).map(|d| device(id, d))
}

// The uri of what plays, and of what's queued next (the queue first, then the context), to fetch details for.
pub fn playing_uri(cluster: &Cluster, local: &Local) -> Option<String> {
    if let Some(track) = local.track.clone().filter(|_| local.active) {
        return Some(track);
    }
    cluster.player_state.as_ref().and_then(|s| s.track.as_ref()).map(|t| t.uri.clone()).filter(|u| !u.is_empty())
}

pub fn next_uris(cluster: &Cluster) -> Vec<String> {
    let next = cluster.player_state.as_ref().map(|s| s.next_tracks.as_slice()).unwrap_or_default();
    next.iter().filter(|t| is_track(t)).map(|t| t.uri.clone()).take(QUEUE_SHOWN).collect()
}

// Connect pads the queue with delimiters and page markers; only real tracks count.
fn is_track(t: &ProvidedTrack) -> bool {
    t.uri.starts_with("spotify:track:") || t.uri.starts_with("spotify:episode:")
}

// Every device signed in to the account that could play, as `/me/player/devices` lists them: no observers, and
// Waffle's own only where it plays (see `PLAYS_HERE`).
pub fn devices(cluster: &Cluster, own: &str) -> Value {
    let shown = cluster.device.iter().filter(|(id, d)| (PLAYS_HERE || *id != own) && d.capabilities.as_ref().is_none_or(|c| !c.hidden));
    json!({ "devices": shown.map(|(id, d)| device(id, d)).collect::<Vec<_>>() })
}

fn device(id: &str, d: &librespot_protocol::connect::DeviceInfo) -> Value {
    let kind = format!("{:?}", d.device_type.enum_value_or_default());
    json!({
        "id": id,
        "name": d.name,
        // Connect's enum is SCREAMING_CASE; the Web API's names are CamelCase.
        "type": camel(&kind),
        "volume_percent": (f64::from(d.volume) / VOLUME_MAX * 100.).round() as u64,
    })
}

fn camel(kind: &str) -> String {
    kind.split('_').map(|w| w[..1].to_uppercase() + &w[1..].to_lowercase()).collect()
}

// Does what the player asks on the device that plays, or on Waffle when nothing does, as Spotify's clients do.
pub async fn send(link: &Link, command: Command) -> Result<(), String> {
    let from = link.session.device_id().to_owned();
    let elsewhere = matches!(&command, Command::Transfer { device, .. } if *device != from);
    // Waffle's player knows it plays before Spotify's cluster says so.
    if link.local.borrow().active && !elsewhere {
        return here(link, command).await;
    }
    let to = link.cluster.borrow().as_deref().and_then(|c| target(c, &from)).ok_or("Open Spotify on your phone or computer to play there.")?;
    if to == from && !elsewhere {
        return here(link, command).await;
    }
    match command {
        Command::Volume(percent) => {
            let level = (f64::from(percent.min(100)) / 100. * VOLUME_MAX).round();
            connect(link, Method::PUT, &format!("/connect-state/v1/connect/volume/from/{from}/to/{to}"), &json!({ "volume": level })).await
        }
        Command::Transfer { device, play } if device == from => here(link, Command::Transfer { device, play }).await,
        Command::Transfer { device, play } => {
            let body = json!({ "transfer_options": { "restore_paused": if play { "resume" } else { "pause" } } });
            connect(link, Method::POST, &format!("/connect-state/v1/connect/transfer/from/{from}/to/{device}"), &body).await
        }
        command => connect(link, Method::POST, &format!("/connect-state/v1/player/command/from/{from}/to/{to}"), &json!({ "command": player_command(&command) })).await,
    }
}

// A command for Waffle's own device goes to its Spirc: Spotify mishandles commands and transfers sent from a device to
// itself. Spirc ignores everything but a transfer or activation until it's the active device.
async fn here(link: &Link, command: Command) -> Result<(), String> {
    let spirc = &link.spirc;
    let mut active = link.local.borrow().active;
    // A press while Waffle's own transfer is still landing waits for it: Spirc would drop it as inactive, and a second
    // transfer races the first, whose paused or playing state wins.
    let landing = link.transferred.lock().ok().and_then(|t| *t).is_some_and(|at| at.elapsed() < TRANSFER_LANDS);
    if !active && landing {
        let mut here = link.local.subscribe();
        active = tokio::time::timeout(TRANSFER_LANDS, here.wait_for(|l| l.active)).await.is_ok_and(|landed| landed.is_ok());
    }
    let transfer = |restore: &str| {
        if let Ok(mut at) = link.transferred.lock() {
            *at = Some(std::time::Instant::now());
        }
        spirc.transfer(Some(TransferRequest { transfer_options: TransferOptions { restore_paused: Some(restore.into()), ..TransferOptions::default() } }))
    };
    // The track starts here at once; Spirc fetches its context meanwhile and takes it over when it loads it.
    let start = |track: &str, position_ms: u32| {
        if let Ok(track) = SpotifyUri::from_uri(track) {
            link.player.load(track, true, position_ms);
        }
    };
    let load = |context: String, track: Option<String>| {
        start(track.as_deref().unwrap_or(&context), 0);
        spirc.activate()?;
        // Shuffle and repeat stay as they were, as when you pick a song in Spotify.
        let context_options = Some(librespot_connect::LoadContextOptions::Options(modes(link)));
        let options = LoadRequestOptions { start_playing: true, playing_track: track.map(PlayingTrack::Uri), context_options, ..LoadRequestOptions::default() };
        spirc.load(LoadRequest::from_context_uri(context, options))
    };
    show_here(link, &command);
    let sent = match command {
        Command::Resume if active => {
            link.player.play();
            spirc.play()
        }
        // Spirc ignores play until it's the active device. Picking up where Spotify last was is a load here, as
        // Spotify's own apps resume; a transfer to itself costs Spotify's round trip and seconds.
        Command::Resume => match resume_load(link, true) {
            Some((request, track, position_ms)) => {
                start(&track, position_ms);
                spirc.activate().and_then(|_| spirc.load(request))
            }
            None => transfer("resume"),
        },
        // Spirc drops these until it's the active device: Waffle first picks up where Spotify last was, paused, as
        // Spotify's own apps do, and the press applies to that. Spirc handles them in order, so it lands after the load.
        Command::Next | Command::Previous | Command::Seek(_) | Command::Shuffle(_) | Command::Repeat(_) | Command::Queue(_) if !active => match resume_load(link, false) {
            Some((request, ..)) => spirc.activate().and_then(|_| spirc.load(request)).and_then(|_| press(link, &command)),
            None => return Err("Nothing has played on your account yet.".into()),
        },
        Command::Pause => {
            if active {
                link.player.pause();
            }
            spirc.pause()
        }
        Command::Seek(ms) => {
            let ms = u32::try_from(ms.max(0)).unwrap_or(u32::MAX);
            link.player.seek(ms);
            spirc.set_position_ms(ms)
        }
        Command::Next | Command::Previous => press(link, &command),
        Command::Volume(percent) => {
            let level = (f64::from(percent.min(100)) / 100. * VOLUME_MAX).round() as u16;
            link.mixer.set_volume(level);
            spirc.set_volume(level)
        }
        Command::Shuffle(_) | Command::Repeat(_) => press(link, &command),
        Command::PlayIn { context, uri } => load(context, Some(uri)),
        Command::PlayTrack(uri) => load(uri, None),
        Command::Transfer { play, .. } => transfer(if play { "resume" } else { "pause" }),
        // Spotify mishandles a Connect add_to_queue a device sends itself: Spirc takes it directly.
        Command::Queue(_) => press(link, &command),
    };
    sent.map_err(|e| e.to_string())
}

// A press Spirc applies as it stands, once it's the active device.
fn press(link: &Link, command: &Command) -> Result<(), librespot_core::Error> {
    let spirc = &link.spirc;
    match command {
        Command::Next => spirc.next(),
        Command::Previous => spirc.prev(),
        Command::Seek(ms) => spirc.set_position_ms(u32::try_from((*ms).max(0)).unwrap_or(u32::MAX)),
        // GAP: Spirc has no Smart Shuffle; it shuffles the context alone.
        Command::Shuffle(mode) => spirc.shuffle(*mode != Shuffle::Off),
        Command::Repeat(repeat) => spirc.repeat(*repeat != Repeat::Off).and_then(|_| spirc.repeat_track(*repeat == Repeat::Track)),
        Command::Queue(uri) => spirc.add_to_queue(uri.clone()),
        Command::Resume | Command::Pause | Command::Volume(_) | Command::PlayIn { .. } | Command::PlayTrack(_) | Command::Transfer { .. } => Ok(()),
    }
}

// Where Spotify last was, as a load that picks up from there: its context, track and position, and its modes.
fn resume_load(link: &Link, playing: bool) -> Option<(LoadRequest, String, u32)> {
    let cluster = link.cluster.borrow().clone()?;
    let state = cluster.player_state.as_ref()?;
    let track = state.track.as_ref().map(|t| t.uri.clone()).filter(|u| !u.is_empty())?;
    let context = Some(state.context_uri.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| track.clone());
    let seek_to = u32::try_from(state.position_as_of_timestamp.max(0)).unwrap_or(0);
    let options = LoadRequestOptions {
        start_playing: playing,
        seek_to,
        context_options: Some(librespot_connect::LoadContextOptions::Options(modes(link))),
        playing_track: Some(PlayingTrack::Uri(track.clone())),
    };
    Some((LoadRequest::from_context_uri(context, options), track, seek_to))
}

// Shuffle and repeat as Spotify last had them.
fn modes(link: &Link) -> librespot_connect::Options {
    let cluster = link.cluster.borrow();
    let options = cluster.as_deref().and_then(|c| c.player_state.as_ref()).and_then(|s| s.options.as_ref());
    let flag = |f: fn(&librespot_protocol::player::ContextPlayerOptions) -> bool| options.is_some_and(f);
    librespot_connect::Options { shuffle: flag(|o| o.shuffling_context), repeat: flag(|o| o.repeating_context), repeat_track: flag(|o| o.repeating_track) }
}

// What a press on Waffle changes, shown before Spirc and the player act on it.
fn show_here(link: &Link, command: &Command) {
    let now = chrono::Utc::now().timestamp_millis();
    let next = link.cluster.borrow().as_deref().and_then(|c| next_uris(c).into_iter().next());
    link.local.send_if_modified(|local| {
        let was = local.clone();
        match command {
            Command::Resume => local.press(true, None, now),
            Command::Pause => local.press(false, None, now),
            Command::Seek(ms) => local.press(local.playing, Some(*ms), now),
            Command::PlayIn { uri, .. } | Command::PlayTrack(uri) => local.start(uri.clone(), now),
            Command::Next => {
                if let Some(next) = next {
                    local.track = Some(next);
                    local.press(local.playing, Some(0), now);
                }
            }
            // Spirc's rule: past three seconds, previous restarts the track.
            Command::Previous if local.position(now) >= PREVIOUS_RESTARTS_MS => local.press(local.playing, Some(0), now),
            Command::Previous | Command::Volume(_) | Command::Shuffle(_) | Command::Repeat(_) | Command::Transfer { .. } | Command::Queue(_) => {}
        }
        *local != was
    });
}

const PREVIOUS_RESTARTS_MS: i64 = 3000;

// How long Spotify takes, at most, to confirm Waffle took playback over.
const TRANSFER_LANDS: std::time::Duration = std::time::Duration::from_secs(5);

// Whether Waffle's own device plays: on macOS through FairPlay. Elsewhere it's librespot's player, which Spotify
// refuses the keys to play for accounts made since 2024 (librespot-org/librespot#1649).
const PLAYS_HERE: bool = cfg!(target_os = "macos");

// Where a command goes: the device that plays, else Waffle itself where it plays, else one of yours that could.
fn target(cluster: &Cluster, own: &str) -> Option<String> {
    let playable = |id: &&String| (PLAYS_HERE || *id != own) && cluster.device.get(*id).is_some_and(|d| d.capabilities.as_ref().is_none_or(|c| !c.hidden && c.can_be_player));
    let active = Some(&cluster.active_device_id).filter(playable).cloned();
    let here = PLAYS_HERE.then(|| own.to_owned()).filter(|id| cluster.device.contains_key(id));
    active.or(here).or_else(|| cluster.device.keys().find(playable).cloned())
}

async fn connect(link: &Link, method: Method, path: &str, body: &Value) -> Result<(), String> {
    let mut headers = HeaderMap::new();
    headers.insert("content-type", "application/json".parse().map_err(|_| "header")?);
    let body = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    link.session.spclient().request(&method, path, Some(headers), Some(&body)).await.map(|_| ()).map_err(|e| e.to_string())
}

// The player's command as Connect names it.
fn player_command(command: &Command) -> Value {
    let repeat = |context: bool, track: bool| json!({ "endpoint": "set_options", "repeating_context": context, "repeating_track": track });
    match command {
        Command::Resume => json!({ "endpoint": "resume" }),
        Command::Pause => json!({ "endpoint": "pause" }),
        Command::Next => json!({ "endpoint": "skip_next" }),
        Command::Previous => json!({ "endpoint": "skip_prev" }),
        Command::Seek(ms) => json!({ "endpoint": "seek_to", "value": ms.max(&0) }),
        // Smart Shuffle is shuffling with Spotify's recommendations mixed into the context.
        Command::Shuffle(mode) => json!({
            "endpoint": "set_options",
            "shuffling_context": *mode != Shuffle::Off,
            "modes": { "context_enhancement": if *mode == Shuffle::Smart { "RECOMMENDATION" } else { "NONE" } },
        }),
        Command::Repeat(Repeat::Off) => repeat(false, false),
        Command::Repeat(Repeat::Context) => repeat(true, false),
        Command::Repeat(Repeat::Track) => repeat(true, true),
        Command::PlayIn { context, uri } => json!({
            "endpoint": "play",
            "context": { "uri": context, "url": format!("context://{context}") },
            "options": { "skip_to": { "track_uri": uri } },
        }),
        Command::PlayTrack(uri) => json!({ "endpoint": "play", "context": { "uri": uri, "url": format!("context://{uri}") } }),
        // Queued as Spotify's own clients queue: marked as queued by you, ahead of the context.
        Command::Queue(uri) => json!({ "endpoint": "add_to_queue", "track": { "uri": uri, "metadata": { "is_queued": "true" }, "provider": "queue" } }),
        // Sent through their own endpoints in `send`.
        Command::Volume(_) | Command::Transfer { .. } => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_commands_read_as_connects() {
        assert_eq!(player_command(&Command::Seek(1500)), json!({ "endpoint": "seek_to", "value": 1500 }));
        assert_eq!(player_command(&Command::Repeat(Repeat::Track))["repeating_track"], json!(true));
        let smart = player_command(&Command::Shuffle(Shuffle::Smart));
        assert_eq!((smart["shuffling_context"].clone(), smart["modes"]["context_enhancement"].clone()), (json!(true), json!("RECOMMENDATION")));
        assert_eq!(camel("SMARTPHONE"), "Smartphone");
        let mut cluster = Cluster::new();
        for id in ["waffle", "phone"] {
            cluster.device.insert(id.into(), librespot_protocol::connect::DeviceInfo { capabilities: Some(librespot_protocol::connect::Capabilities { can_be_player: true, ..Default::default() }).into(), ..Default::default() });
        }
        cluster.active_device_id = "phone".into();
        assert_eq!(target(&cluster, "waffle").as_deref(), Some("phone"), "the device that plays");
        cluster.active_device_id = String::new();
        let idle = if PLAYS_HERE { "waffle" } else { "phone" };
        assert_eq!(target(&cluster, "waffle").as_deref(), Some(idle), "Waffle itself where it plays");
        assert_eq!(camel("CAST_AUDIO"), "CastAudio");
    }

    #[test]
    fn a_pathfinder_track_reads_as_the_web_apis() {
        let t = json!({ "__typename": "Track", "uri": "spotify:track:x", "name": "X", "trackDuration": { "totalMilliseconds": 1000 },
            "firstArtist": { "items": [{ "uri": "spotify:artist:a", "profile": { "name": "A" } }] },
            "albumOfTrack": { "uri": "spotify:album:b", "name": "B", "type": "SINGLE", "coverArt": { "sources": [{ "url": "small", "width": 64 }, { "url": "big", "width": 640 }] } } });
        let t = super::super::model::track(&track(&t).expect("a track")).expect("parses");
        assert_eq!((t.id.as_deref(), t.artists[0].1.as_str(), t.album_kind.as_str(), t.cover.as_deref(), t.thumb.as_deref()), (Some("x"), "A", "single", Some("big"), Some("small")));
    }
}
