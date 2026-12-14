// Spotify's Web API shapes as the player reads them: tracks, the player's state, the queue and devices.
use serde_json::Value;

use super::Track;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shuffle {
    #[default]
    Off,
    On,
    // Spotify's Smart Shuffle: shuffled, with recommendations mixed in. Its public API can read it but not set it.
    Smart,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    Context,
    Track,
}

impl Repeat {
    // The next state a click moves to, in Spotify's order, and how its API names it.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Context,
            Self::Context => Self::Track,
            Self::Track => Self::Off,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Context => "context",
            Self::Track => "track",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: Option<String>,
    pub name: String,
    // Spotify's device type: "Computer", "Smartphone", "Speaker", …
    pub kind: String,
    pub volume: Option<u8>,
}

/// What Spotify's player holds right now, playing or paused.
// Default: nothing loaded anywhere, as the client shows before you play.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerState {
    pub track: Track,
    pub playing: bool,
    // Asked to play, sound not started yet: the clock holds.
    pub waiting: bool,
    pub progress_ms: i64,
    // Unix milliseconds when `progress_ms` was read, so the position can run on between reports.
    pub read_at: i64,
    pub shuffle: Shuffle,
    pub repeat: Repeat,
    pub device: Option<Device>,
    pub context_uri: Option<String>,
}

impl PlayerState {
    // Where the track is at `now` (Unix ms): the reported position, run on by the clock while playing.
    pub fn position_ms(&self, now: i64) -> i64 {
        let ran = if self.playing && !self.waiting { (now - self.read_at).max(0) } else { 0 };
        (self.progress_ms + ran).clamp(0, self.track.duration_ms)
    }
}

/// A track or episode object from any of Spotify's endpoints.
pub fn track(item: &Value) -> Option<Track> {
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
    let (cover, thumb) = images(&album["images"]);
    Some(Track {
        id: id.map(str::to_owned),
        uri: item["uri"].as_str().filter(|_| item["is_local"] != true).map(str::to_owned),
        name: item["name"].as_str()?.to_owned(),
        artists: artists.collect(),
        album_id: text(&album["id"]),
        album: text(&album["name"]),
        album_kind: album["album_type"].as_str().unwrap_or(if kind == "episode" { "show" } else { "album" }).to_owned(),
        cover,
        thumb,
        duration_ms: item["duration_ms"].as_i64()?,
        kind: kind.to_owned(),
        context_uri: None,
        added_at: item["added_at"].as_str().map(str::to_owned),
        uid: item["uid"].as_str().map(str::to_owned),
    })
}

// Spotify lists images largest first: the largest for big art, the smallest for rows.
fn images(images: &Value) -> (Option<String>, Option<String>) {
    let urls: Vec<&str> = images.as_array().into_iter().flatten().filter_map(|i| i["url"].as_str()).collect();
    (urls.first().map(|u| (*u).to_owned()), urls.last().map(|u| (*u).to_owned()))
}

/// The player as `/me/player` (or the dealer's PLAYER_STATE_CHANGED) reports it; None with nothing loaded.
pub fn state(body: &Value, now: i64) -> Option<PlayerState> {
    let track = track(&body["item"])?;
    let shuffle = match (body["smart_shuffle"] == true, body["shuffle_state"] == true) {
        (true, _) => Shuffle::Smart,
        (false, true) => Shuffle::On,
        (false, false) => Shuffle::Off,
    };
    let repeat = match body["repeat_state"].as_str() {
        Some("context") => Repeat::Context,
        Some("track") => Repeat::Track,
        _ => Repeat::Off,
    };
    let device = device(&body["device"]);
    Some(PlayerState {
        track,
        playing: body["is_playing"] == true,
        waiting: body["is_waiting"] == true,
        progress_ms: body["progress_ms"].as_i64().unwrap_or(0),
        read_at: now,
        shuffle,
        repeat,
        device,
        context_uri: body["context"]["uri"].as_str().map(str::to_owned),
    })
}

/// What plays after the current track, from `/me/player/queue`.
pub fn queue(body: &Value) -> Vec<Track> {
    body["queue"].as_array().into_iter().flatten().filter_map(track).collect()
}

// One device as Spotify describes it, in the player's report or the list of devices.
fn device(v: &Value) -> Option<Device> {
    Some(Device {
        id: v["id"].as_str().map(str::to_owned),
        name: v["name"].as_str()?.to_owned(),
        kind: v["type"].as_str().unwrap_or("Computer").to_owned(),
        volume: v["volume_percent"].as_u64().map(|v| v.min(100) as u8),
    })
}

// `/me/player/devices`: every device Spotify Connect can play on now. A restricted one takes no commands.
pub fn devices(body: &Value) -> Vec<Device> {
    let Some(list) = body["devices"].as_array() else { return Vec::new() };
    list.iter().filter(|d| d["is_restricted"].as_bool() != Some(true)).filter_map(device).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(name: &str) -> Value {
        json!({ "type": "track", "id": name, "uri": format!("spotify:track:{name}"), "name": name, "duration_ms": 200_000,
            "artists": [{ "id": "a", "name": "Artist" }],
            "album": { "id": "al", "name": "Album", "images": [{ "url": "big" }, { "url": "mid" }, { "url": "small" }] } })
    }

    #[test]
    fn a_track_keeps_its_uri_and_both_ends_of_its_art() {
        let t = track(&item("x")).expect("a track");
        assert_eq!((t.uri.as_deref(), t.cover.as_deref(), t.thumb.as_deref()), (Some("spotify:track:x"), Some("big"), Some("small")));
        let mut local = item("y");
        local["is_local"] = true.into();
        let t = track(&local).expect("a local file still shows");
        assert!(t.uri.is_none() && t.id.is_none());
    }

    #[test]
    fn the_player_state_reads_shuffle_repeat_device_and_runs_on() {
        let body = json!({ "item": item("x"), "is_playing": true, "progress_ms": 10_000, "shuffle_state": true, "smart_shuffle": false, "repeat_state": "track",
            "device": { "id": "d", "name": "Mac", "type": "Computer", "volume_percent": 64 }, "context": { "uri": "spotify:playlist:p" } });
        let s = state(&body, 1_000).expect("a state");
        assert_eq!((s.shuffle, s.repeat, s.context_uri.as_deref()), (Shuffle::On, Repeat::Track, Some("spotify:playlist:p")));
        assert_eq!(s.device.as_ref().map(|d| (d.name.as_str(), d.volume)), Some(("Mac", Some(64))));
        assert_eq!(s.position_ms(6_000), 15_000);
        assert_eq!(s.position_ms(1_000_000), 200_000);
        let mut smart = body.clone();
        smart["smart_shuffle"] = true.into();
        smart["is_playing"] = false.into();
        let s = state(&smart, 1_000).expect("a state");
        assert_eq!((s.shuffle, s.position_ms(9_000)), (Shuffle::Smart, 10_000));
        assert!(state(&json!({ "is_playing": false }), 0).is_none());
    }

    #[test]
    fn lists_read_from_each_endpoint() {
        assert_eq!(queue(&json!({ "currently_playing": item("now"), "queue": [item("a"), { "type": "ad" }, item("b")] })).len(), 2);
        assert_eq!(Repeat::Off.next().next().next(), Repeat::Off);
        let found = devices(&json!({ "devices": [{ "id": "p", "name": "Pixel", "type": "Smartphone", "volume_percent": 40 }, { "id": "tv", "name": "TV", "is_restricted": true }, { "id": "x" }] }));
        assert_eq!(found.iter().map(|d| (d.name.as_str(), d.kind.as_str())).collect::<Vec<_>>(), vec![("Pixel", "Smartphone")]);
    }
}
