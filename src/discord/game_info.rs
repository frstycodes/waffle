// Discord's catalogue of games, the widgets a profile's Board is made of, and what apps say about someone on their
// profile: linked roles' accounts and app identities.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Client, Method, app_icon_url};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    pub about: String,
    pub icon: Option<String>,
    pub cover: Option<String>,
    pub banner: Option<String>,
    pub genres: Vec<&'static str>,
    pub platforms: Vec<&'static str>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    // YYYY-MM-DD, or less of it.
    pub released: Option<String>,
    pub links: Vec<(&'static str, String)>,
    pub screenshots: Vec<String>,
}

// Not verified against a live response: read from Discord's client, which holds these fields.
pub fn parse_game(v: &Value) -> Option<GameInfo> {
    let id = v["id"].as_str()?.to_owned();
    let picture = |part: &Value, size: u32| match (part["type"].as_str()?, part["value"].as_str().filter(|p| !p.is_empty())?) {
        ("hash", hash) => Some(app_icon_url(&id, hash).replace("size=64", &format!("size={size}"))),
        ("url", url) if url.starts_with("https://") => Some(url.to_owned()),
        _ => None,
    };
    let company = |role: u64| v["companies"].as_array().into_iter().flatten().filter(|c| c["roles"].as_array().is_some_and(|r| r.iter().any(|r| r.as_u64() == Some(role)))).filter_map(|c| c["name"].as_str().map(str::to_owned)).collect();
    let mut platforms: Vec<&'static str> = Vec::new();
    for name in v["platforms"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(platform_name) {
        if !platforms.contains(&name) {
            platforms.push(name);
        }
    }
    Some(GameInfo {
        name: v["name"].as_str()?.to_owned(),
        about: [&v["summary_localized"], &v["description"]].into_iter().find_map(|t| t.as_str().filter(|t| !t.is_empty())).unwrap_or_default().to_owned(),
        icon: picture(&v["media"]["icon"], 128),
        cover: picture(&v["media"]["cover"], 512),
        banner: picture(&v["media"]["banner"], 1024),
        genres: v["genres"].as_array().into_iter().flatten().filter_map(Value::as_u64).filter_map(genre).collect(),
        platforms,
        developers: company(2),
        publishers: company(1),
        released: v["first_release_date"].as_str().map(|d| d.split('T').next().unwrap_or(d).to_owned()),
        links: v["websites"].as_array().into_iter().flatten().filter_map(|w| Some((site(w["category"].as_u64()?)?, w["url"].as_str().filter(|u| u.starts_with("https://"))?.to_owned()))).collect(),
        screenshots: v["screenshot_urls"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|u| u.starts_with("https://")).map(str::to_owned).collect(),
        id,
    })
}

fn platform_name(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "desktop" | "macos" | "linux" | "windows" => "Desktop",
        "ios" | "android" | "mobile" => "Mobile",
        "xbox" => "Xbox",
        "playstation" => "PlayStation",
        "nintendo" => "Nintendo",
        "roblox" => "Roblox",
        _ => return None,
    })
}

fn site(category: u64) -> Option<&'static str> {
    Some(match category {
        1 => "Official Website",
        2 => "Wikia",
        3 => "Wikipedia",
        4 => "Facebook",
        5 => "X",
        6 => "Twitch",
        8 => "Instagram",
        9 => "YouTube",
        10 | 11 => "App Store",
        12 => "Google Play",
        13 => "Steam",
        14 => "Reddit",
        15 => "itch.io",
        16 => "Epic Games",
        17 => "GOG",
        18 => "Discord",
        19 => "Bluesky",
        20 => "Battle.net",
        21 => "Riot Games",
        22 => "Roblox",
        23 => "Minecraft",
        _ => return None,
    })
}

const GENRES: [&str; 69] = [
    "Action", "Action RPG", "Beat 'Em Up/Brawler", "Hack and Slash", "Platformer", "Stealth", "Survival", "Adventure", "Action-Adventure", "Metroidvania", "Open-World", "Psychological Horror", "Sandbox", "Survival Horror",
    "Visual Novel", "Driving/Racing", "Vehicular Combat", "Massively Multiplayer", "MMORPG", "Role-Playing", "Dungeon Crawler", "Roguelike", "Shooter", "Light-Gun", "Shoot 'Em Up", "FPS", "Dual-Joystick Shooter",
    "Simulation", "Flight Simulator", "Train Simulator", "Life Simulator", "Fishing", "Sports", "Baseball", "Basketball", "Billiards", "Bowling", "Boxing", "Football", "Golf", "Hockey", "Skateboarding/Skating",
    "Snowboarding/Skiing", "Soccer", "Track & Field", "Surfing/Wakeboarding", "Wrestling", "Strategy", "4X", "Artillery", "RTS", "Tower Defense", "Turn Based Strategy", "Wargame", "MOBA", "Fighting", "Puzzle",
    "Card Game", "Education", "Fitness", "Gambling", "Music/Rhythm", "Party/Mini-Game", "Pinball", "Trivia/Board Game", "Tactical", "Indie", "Arcade", "Point and Click",
];

fn genre(id: u64) -> Option<&'static str> {
    GENRES.get((id as usize).checked_sub(1)?).copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardKind {
    Favorite,
    Rotation,
    Wanted,
    Played,
}

impl BoardKind {
    // As Discord's client orders them.
    pub const ALL: [BoardKind; 4] = [BoardKind::Favorite, BoardKind::Played, BoardKind::Rotation, BoardKind::Wanted];

    pub fn title(self) -> &'static str {
        match self {
            BoardKind::Favorite => "Favorite Game",
            BoardKind::Rotation => "Games in Rotation",
            BoardKind::Wanted => "Want to Play",
            BoardKind::Played => "Games I Like",
        }
    }

    pub fn most(self) -> usize {
        match self {
            BoardKind::Favorite => 1,
            BoardKind::Rotation => 5,
            BoardKind::Wanted | BoardKind::Played => 20,
        }
    }

    fn wire(self) -> &'static str {
        match self {
            BoardKind::Favorite => "favorite_games",
            BoardKind::Rotation => "current_games",
            BoardKind::Wanted => "want_to_play_games",
            BoardKind::Played => "played_games",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: Option<String>,
    pub shows: Shows,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shows {
    Games(BoardKind, Vec<BoardGame>),
    // An app's own widget, a clips gallery, or a kind newer than this: kept as it came, so saving never drops it.
    Other(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BoardGame {
    pub id: String,
    pub comment: Option<String>,
    pub tags: Vec<String>,
}

impl Widget {
    pub fn games(kind: BoardKind, games: Vec<BoardGame>) -> Self {
        Self { id: None, shows: Shows::Games(kind, games) }
    }

    pub fn submission(&self) -> Value {
        let data = match &self.shows {
            Shows::Games(kind, games) => json!({ "type": kind.wire(), "games": games.iter().map(|g| json!({ "game_id": g.id, "comment": g.comment, "tags": g.tags })).collect::<Vec<_>>() }),
            Shows::Other(raw) => serde_json::from_str(raw).unwrap_or(Value::Null),
        };
        match &self.id {
            Some(id) => json!({ "id": id, "data": data }),
            None => json!({ "data": data }),
        }
    }
}

pub fn parse_widgets(v: &Value) -> Vec<Widget> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let data = &w["data"];
            let kind = data["type"].as_str()?;
            let shows = match BoardKind::ALL.into_iter().find(|k| k.wire() == kind) {
                Some(kind) => {
                    let mut games: Vec<BoardGame> = Vec::new();
                    for g in data["games"].as_array().into_iter().flatten() {
                        let Some(id) = g["game_id"].as_str().filter(|id| !games.iter().any(|g| g.id == *id)) else { continue };
                        games.push(BoardGame { id: id.to_owned(), comment: g["comment"].as_str().filter(|c| !c.is_empty()).map(str::to_owned), tags: g["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect() });
                    }
                    Shows::Games(kind, games)
                }
                None => Shows::Other(data.to_string()),
            };
            Some(Widget { id: w["id"].as_str().map(str::to_owned), shows })
        })
        .collect()
}

// An app that tells servers about an account of theirs, for linked roles (`application_role_connections[]`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkedApp {
    pub app_id: String,
    pub app_name: String,
    pub icon: Option<String>,
    pub platform: Option<String>,
    pub username: Option<String>,
    // The metadata as facts, in their names' order.
    pub facts: Vec<LinkedFact>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LinkedFact {
    Is(String),
    Count(String, i64),
    // The name and an ISO 8601 moment.
    Since(String, String),
}

pub fn parse_linked_apps(v: &Value) -> Vec<LinkedApp> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let app = &c["application"];
            let app_id = app["id"].as_str()?.to_owned();
            let known = &c["application_metadata"];
            let mut facts: Vec<(String, LinkedFact)> = c["metadata"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(key, value)| {
                    let field = &known[key];
                    let name = field["name"].as_str()?.to_owned();
                    let value = value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string());
                    // Discord's comparison types: 1 to 4 whole numbers, 5 and 6 dates, 7 is and 8 is not.
                    let fact = match field["type"].as_u64()? {
                        1..=4 => LinkedFact::Count(name.clone(), value.parse().ok()?),
                        5 | 6 => LinkedFact::Since(name.clone(), value),
                        7 if value == "1" => LinkedFact::Is(name.clone()),
                        8 if value != "1" => LinkedFact::Is(name.clone()),
                        _ => return None,
                    };
                    Some((name, fact))
                })
                .collect();
            facts.sort_by(|a, b| a.0.cmp(&b.0));
            let text = |key: &str| c[key].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
            Some(LinkedApp { icon: app["icon"].as_str().map(|i| app_icon_url(&app_id, i)), app_name: app["name"].as_str().unwrap_or_default().to_owned(), platform: text("platform_name"), username: text("platform_username"), facts: facts.into_iter().map(|(_, f)| f).collect(), app_id })
        })
        .collect()
}

// Who someone is to a game or app that shares it with Discord.
#[derive(Clone, Debug, PartialEq)]
pub struct AppIdentity {
    pub app_id: String,
    pub username: String,
    pub app_name: String,
    pub icon: Option<String>,
}

// Not verified against a live response: where the name sits is read from Discord's client.
fn parse_identities(v: &Value) -> Vec<AppIdentity> {
    v["identities"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| Some(AppIdentity { app_id: i["application_id"].as_str()?.to_owned(), username: [&i["profile"]["username"], &i["username"]].into_iter().find_map(|n| n.as_str().filter(|n| !n.is_empty()))?.to_owned(), app_name: String::new(), icon: None }))
        .collect()
}

impl Client {
    // At most twenty at a time, as Discord's client asks for them.
    pub async fn games(&self, ids: &[String]) -> Result<Vec<GameInfo>, String> {
        let mut out = Vec::new();
        for ids in ids.chunks(20) {
            let query = ids.iter().map(|id| format!("game_ids={id}")).collect::<Vec<_>>().join("&");
            let body = self.call(Method::GET, format!("/games?{query}"), None).await?;
            out.extend(body.as_array().into_iter().flatten().filter_map(parse_game));
        }
        Ok(out)
    }

    pub async fn similar_games(&self, id: &str) -> Result<Vec<String>, String> {
        let body = self.call(Method::GET, format!("/content-inventory/users/@me/similar-games/{id}"), None).await?;
        Ok(body["similar_games"].as_array().into_iter().flatten().filter_map(|g| g.as_str().or_else(|| g["id"].as_str())).map(str::to_owned).collect())
    }

    // Games by what someone typed, best first.
    pub async fn find_games(&self, text: &str) -> Result<Vec<GameInfo>, String> {
        let body = self.call(Method::GET, format!("/games/search?q={}&filter_group=default&offset=0&limit=25", crate::profile::connections::encode_component(text)), None).await?;
        Ok(body["games"].as_array().into_iter().flatten().filter_map(parse_game).collect())
    }

    // (games you play, games you may want to).
    pub async fn suggested_games(&self) -> Result<(Vec<String>, Vec<String>), String> {
        let body = self.call(Method::GET, "/users/@me/widgets/suggested-games".into(), None).await?;
        let ids = |key: &str| body[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        Ok((ids("suggested_games"), ids("suggested_wishlist_games")))
    }

    pub async fn save_widgets(&self, widgets: &[Widget]) -> Result<Vec<Widget>, String> {
        let body = self.call(Method::PUT, "/users/@me/widgets".into(), Some(json!({ "widgets": widgets.iter().map(Widget::submission).collect::<Vec<_>>() }))).await?;
        Ok(parse_widgets(&body["widgets"]))
    }

    pub async fn app_identities(&self, user_id: &str) -> Result<Vec<AppIdentity>, String> {
        let mut list = parse_identities(&self.call(Method::GET, format!("/users/{user_id}/application-identities?with_profiles=true"), None).await?);
        for identity in &mut list {
            // An app that won't say its name still shows theirs.
            let Ok(app) = self.call(Method::GET, format!("/applications/{}/rpc", identity.app_id), None).await else { continue };
            identity.app_name = app["name"].as_str().unwrap_or_default().to_owned();
            identity.icon = app["icon"].as_str().map(|i| app_icon_url(&identity.app_id, i));
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_reads_its_facts() {
        let game = parse_game(&json!({
            "id": "7", "name": "Hollow Knight", "description": "Descend.", "genres": [10, 999], "platforms": ["macos", "desktop", "nintendo", "abacus"],
            "companies": [{ "name": "Team Cherry", "roles": [1, 2] }], "first_release_date": "2017-02-24T00:00:00+00:00",
            "websites": [{ "category": 13, "url": "https://store.steampowered.com/app/367520" }, { "category": 1, "url": "javascript:alert(1)" }],
            "media": { "cover": { "type": "url", "value": "https://x/c.png" }, "icon": { "type": "hash", "value": "abc" } }
        }))
        .unwrap();
        assert_eq!((game.genres, game.platforms), (vec!["Metroidvania"], vec!["Desktop", "Nintendo"]));
        assert_eq!((game.developers, game.publishers), (vec!["Team Cherry".to_owned()], vec!["Team Cherry".to_owned()]));
        assert_eq!((game.released.as_deref(), game.links.len()), (Some("2017-02-24"), 1));
        assert!(game.icon.unwrap().contains("/7/abc"));
    }

    #[test]
    fn widgets_go_back_as_they_came() {
        let sent = json!([{ "id": "1", "data": { "type": "current_games", "games": [{ "game_id": "7", "comment": "again", "tags": ["lfg"] }, { "game_id": "7" }] } }, { "id": "2", "data": { "type": "application", "application_id": "9" } }]);
        let widgets = parse_widgets(&sent);
        assert!(matches!(&widgets[0].shows, Shows::Games(BoardKind::Rotation, games) if games.len() == 1));
        assert_eq!(widgets[1].submission(), sent[1]);
        assert_eq!(widgets[0].submission()["data"]["games"][0]["comment"], "again");
    }

    #[test]
    fn linked_apps_keep_the_facts_that_hold() {
        let apps = parse_linked_apps(&json!([{
            "platform_name": "Climbing log", "platform_username": "wren", "application": { "id": "9", "name": "Crag", "icon": null },
            "metadata": { "sends": "12", "member": "1", "banned": "1", "unknown": "4" },
            "application_metadata": { "sends": { "type": 2, "name": "Sends" }, "member": { "type": 7, "name": "Member" }, "banned": { "type": 8, "name": "Not banned" } }
        }]));
        assert_eq!(apps[0].facts, vec![LinkedFact::Is("Member".into()), LinkedFact::Count("Sends".into(), 12)]);
        assert_eq!(apps[0].username.as_deref(), Some("wren"));
    }

    #[test]
    fn identities_need_a_name() {
        let list = parse_identities(&json!({ "identities": [{ "application_id": "9", "profile": { "username": "Wren#EUW" } }, { "application_id": "8" }] }));
        assert_eq!(list, vec![AppIdentity { app_id: "9".into(), username: "Wren#EUW".into(), app_name: String::new(), icon: None }]);
    }
}
