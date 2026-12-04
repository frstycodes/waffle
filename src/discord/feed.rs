// The member list's Activity feed: `GET /content-inventory/users/@me`, what people this account knows played,
// watched or heard lately. Shapes as discord-userdoccers documents them; not checked against a live response.
use serde_json::{Value, json};

use super::{Client, Message, http::message_body, parse_message, snowflake};

impl Client {
    // A message to a DM about a feed entry, as its popout sends one: Discord attaches the entry so the message
    // shows what it answers. Not verified against a live send; the field is read from Discord's client.
    pub async fn feed_reply(&self, channel_id: &str, content: &str, nonce: &str, entry: &Value) -> Result<Message, String> {
        let mut body = message_body(content, nonce, None, false, &[]);
        body["content_inventory_entry"] = json!({ "unverified_content": entry });
        let req = self.request(super::Method::POST, &format!("/channels/{channel_id}/messages")).json(&body);
        self.run(req).await.and_then(|v| parse_message(&v).ok_or_else(|| "Unexpected response".into()))
    }

    // A game's cover (portrait box art), from Discord's game records, as its feed popout shows it. Not verified:
    // the route and shape are read from Discord's client, not seen in a live response.
    pub async fn game_cover(&self, game_id: &str) -> Result<Option<String>, String> {
        let req = self.request(super::Method::GET, "/games").query(&[("game_ids", game_id)]);
        Ok(self.run(req).await?.as_array().and_then(|games| games.iter().find(|g| g["id"].as_str() == Some(game_id))).and_then(|g| cover_url(game_id, &g["media"]["cover"])))
    }
}

// Discord's game media: a CDN hash under the game's app icons, or a URL it proxies.
fn cover_url(game_id: &str, cover: &Value) -> Option<String> {
    let value = cover["value"].as_str().filter(|v| !v.is_empty())?;
    match cover["type"].as_str()? {
        "hash" => Some(format!("https://cdn.discordapp.com/app-icons/{game_id}/{value}.png?size={COVER_SIZE}&keep_aspect_ratio=true")),
        "url" => value.starts_with("https://").then(|| value.to_owned()),
        _ => None,
    }
}

// The cover's longer side as asked of the CDN: the popout draws it 96px tall, twice that on a Retina screen.
const COVER_SIZE: u32 = 256;

// The entry types the member list draws (Discord's ContentInventoryEntryType). Listened media (4), custom
// statuses (7) and leaderboards (9) never show there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FeedKind {
    #[default]
    PlayedGame,
    WatchedMedia,
    TopGame,
    ListenedSession,
    TopArtist,
    LaunchedActivity,
}

impl FeedKind {
    fn from_type(content_type: u64) -> Option<Self> {
        Some(match content_type {
            1 => FeedKind::PlayedGame,
            2 => FeedKind::WatchedMedia,
            3 => FeedKind::TopGame,
            5 => FeedKind::ListenedSession,
            6 => FeedKind::TopArtist,
            8 => FeedKind::LaunchedActivity,
            _ => return None,
        })
    }
}

// One card of the member list's Activity section.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FeedEntry {
    pub id: String,
    pub author_id: String,
    pub kind: FeedKind,
    // The game, show, artist or activity; a listening session's comes from what the author plays now.
    pub title: String,
    // Album art or a show's poster; a game has none here, only its application (for its icon).
    pub image: Option<String>,
    pub app_id: Option<String>,
    // Everyone who took part, the author included.
    pub participants: Vec<String>,
    // Unix milliseconds the entry was made (its id), which Discord's "5m ago" counts from.
    pub made: i64,
    // Unix milliseconds after which Discord stops drawing it.
    pub expires: Option<i64>,
    pub traits: Traits,
    // A show's "Season 1, Episode 2".
    pub episode: Option<String>,
    // A listening session or top artist from Spotify, which a Spotify listening status can match.
    pub spotify: bool,
    // The entry's `content` as Discord sent it, which a reply from its popout carries back.
    pub raw: Value,
}

// What the entry's traits say, each a fact its card may show.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Traits {
    pub live: bool,
    pub first_time: bool,
    pub duration_secs: Option<u64>,
    pub marathon: bool,
    // Unix milliseconds they last played before coming back.
    pub resurrected: Option<i64>,
    pub trending: bool,
    pub streak_days: Option<u64>,
    // A top game or artist counted over the last week, the only range Discord draws.
    pub weekly: bool,
    pub count: Option<u64>,
}

impl FeedEntry {
    pub fn expired(&self, now: i64) -> bool {
        self.expires.is_some_and(|at| at < now)
    }
}

// The feed and when to ask again: the server's `wait_ms_until_next_fetch`, and the token that asks only for what
// changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub entries: Vec<FeedEntry>,
    pub refresh_token: Option<String>,
    pub wait_ms: Option<u64>,
}

pub fn parse_activity_feed(body: &Value) -> Feed {
    Feed {
        entries: body["entries"].as_array().into_iter().flatten().filter_map(|e| parse_feed_entry(&e["content"])).collect(),
        refresh_token: body["refresh_token"].as_str().map(str::to_owned),
        wait_ms: body["wait_ms_until_next_fetch"].as_u64(),
    }
}

fn parse_feed_entry(c: &Value) -> Option<FeedEntry> {
    let kind = FeedKind::from_type(c["content_type"].as_u64()?)?;
    let extra = &c["extra"];
    let text = |v: &Value| v.as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    let url = |v: &Value| text(v).filter(|u| u.starts_with("https://"));
    let session = &extra["entries"][0]["media"];
    let (title, image) = match kind {
        FeedKind::PlayedGame | FeedKind::TopGame => (text(&extra["game_name"])?, None),
        FeedKind::WatchedMedia => (text(&extra["media_title"])?, url(&extra["media_assets_large_image"])),
        FeedKind::ListenedSession => (text(&session["artists"][0]["name"]).or_else(|| text(&session["title"]))?, url(&session["image_url"])),
        FeedKind::TopArtist => (text(&extra["artist"]["name"])?, url(&extra["media"]["image_url"])),
        FeedKind::LaunchedActivity => (text(&extra["activity_name"])?, None),
    };
    let time = |v: &Value| v.as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis());
    let author_id = text(&c["author_id"])?;
    let mut participants: Vec<String> = c["participants"].as_array().into_iter().flatten().filter_map(&text).collect();
    if !participants.contains(&author_id) {
        participants.insert(0, author_id.clone());
    }
    Some(FeedEntry {
        id: text(&c["id"])?,
        made: ((snowflake(&c["id"]) >> 22) as i64) + 1_420_070_400_000,
        author_id,
        kind,
        title,
        image,
        app_id: text(&extra["application_id"]),
        participants,
        expires: time(&c["expires_at"]),
        traits: parse_traits(c["traits"].as_array().map(Vec::as_slice).unwrap_or_default(), &time),
        episode: text(&extra["media_assets_large_text"]),
        // Provider 1 is Spotify.
        spotify: session["provider"].as_u64().or(extra["media"]["provider"].as_u64()) == Some(1),
        raw: c.clone(),
    })
}

// Discord's trait types: 1 first time, 2 duration, 3 live, 4 range (1 = week), 5 resurrected, 6 marathon,
// 8 streak, 9 trending, 12 count.
fn parse_traits(traits: &[Value], time: &impl Fn(&Value) -> Option<i64>) -> Traits {
    let mut out = Traits::default();
    for t in traits {
        match t["type"].as_u64() {
            Some(1) => out.first_time = t["first_time"].as_bool() == Some(true),
            Some(2) => out.duration_secs = t["duration_seconds"].as_u64(),
            Some(3) => out.live = t["is_live"].as_bool() == Some(true),
            Some(4) => out.weekly = t["range"].as_u64() == Some(1),
            Some(5) => out.resurrected = time(&t["resurrected_last_played"]),
            Some(6) => out.marathon = t["marathon"].as_bool() == Some(true),
            Some(8) => out.streak_days = t["streak_count_days"].as_u64(),
            // Any trend but TRENDING_TYPE_UNSPECIFIED (0).
            Some(9) => out.trending = t["trending"].as_u64().is_some_and(|k| k > 0) || t["trending"].as_str().is_some_and(|k| !k.is_empty() && k != "TRENDING_TYPE_UNSPECIFIED"),
            Some(12) => out.count = t["count"].as_u64(),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_only_the_types_the_member_list_draws() {
        let body = json!({ "refresh_token": "r1", "wait_ms_until_next_fetch": 120000, "entries": [
            { "content": { "id": "1300000000000000000", "author_id": "7", "content_type": 1, "participants": ["7", "8"],
                "extra": { "game_name": "EA SPORTS FC 26", "application_id": "42" },
                "traits": [{ "type": 8, "streak_count_days": 6 }, { "type": 3, "is_live": true }, { "type": 1, "first_time": true }] } },
            { "content": { "id": "1300000000000000001", "author_id": "8", "content_type": 5,
                "extra": { "entries": [{ "media": { "provider": 1, "title": "Bad Apple!!", "artists": [{ "name": "Alstroemeria" }], "image_url": "https://i.scdn.co/image/x" } }] } } },
            { "content": { "id": "2", "author_id": "9", "content_type": 6, "extra": { "artist": { "name": "Mitski" }, "media": { "image_url": "https://i.scdn.co/a" } },
                "traits": [{ "type": 4, "range": 1 }, { "type": 12, "count": 31 }] } },
            { "content": { "id": "3", "author_id": "9", "content_type": 4, "extra": { "media": { "title": "Listened media" } } } },
            { "content": { "id": "4", "author_id": "9", "content_type": 7, "extra": {} } },
            { "content": { "id": "5", "author_id": "9", "content_type": 9, "extra": {} } }
        ]});
        let feed = parse_activity_feed(&body);
        assert_eq!((feed.refresh_token.as_deref(), feed.wait_ms), (Some("r1"), Some(120_000)));
        let kinds: Vec<_> = feed.entries.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [FeedKind::PlayedGame, FeedKind::ListenedSession, FeedKind::TopArtist]);
        let game = &feed.entries[0];
        assert_eq!((game.traits.streak_days, game.traits.live, game.traits.first_time, game.participants.len()), (Some(6), true, true, 2));
        assert_eq!(game.made, (1_300_000_000_000_000_000i64 >> 22) + 1_420_070_400_000);
        assert_eq!((feed.entries[1].title.as_str(), feed.entries[1].spotify), ("Alstroemeria", true));
        assert_eq!((feed.entries[2].traits.weekly, feed.entries[2].traits.count), (true, Some(31)));
    }

    #[test]
    fn a_cover_is_a_cdn_hash_or_a_proxied_url() {
        assert_eq!(cover_url("9", &json!({ "type": "hash", "value": "abc" })).as_deref(), Some("https://cdn.discordapp.com/app-icons/9/abc.png?size=256&keep_aspect_ratio=true"));
        assert_eq!(cover_url("9", &json!({ "type": "url", "value": "https://images.igdb.com/x.jpg" })).as_deref(), Some("https://images.igdb.com/x.jpg"));
        assert_eq!(cover_url("9", &Value::Null), None);
    }

    #[test]
    fn an_entry_past_its_expiry_is_expired() {
        let entry = FeedEntry { expires: Some(1_000), ..Default::default() };
        assert!(entry.expired(1_001));
        assert!(!entry.expired(999));
        assert!(!FeedEntry::default().expired(i64::MAX));
    }
}
