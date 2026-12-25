// What a linked role asks of an account: Discord's fields and numbers, and the words for them. A role takes
// any one of its groups, and a group wants all of what it lists.
use serde_json::{Value, json};

use super::integration::Integration;

pub const CONNECTIONS: [&str; 16] = ["steam", "reddit", "twitter", "youtube", "twitch", "github", "spotify", "xbox", "playstation", "epicgames", "battlenet", "roblox", "tiktok", "bluesky", "ebay", "paypal"];
pub const APPLICATION: &str = "application";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Equal = 1,
    NotEqual = 2,
    LessThan = 3,
    GreaterThan = 4,
}

impl Operator {
    fn parse(n: u64) -> Option<Self> {
        [Operator::Equal, Operator::NotEqual, Operator::LessThan, Operator::GreaterThan].into_iter().find(|o| *o as u64 == n)
    }

    // Discord keeps "at least 5" as "greater than 4", and "at most 5" as "less than 6".
    fn stored(self, shown: u64) -> u64 {
        match self {
            Operator::LessThan => shown + 1,
            Operator::GreaterThan => shown.saturating_sub(1),
            Operator::Equal | Operator::NotEqual => shown,
        }
    }

    fn shown(self, stored: u64) -> u64 {
        match self {
            Operator::LessThan => stored.saturating_sub(1),
            Operator::GreaterThan => stored + 1,
            Operator::Equal | Operator::NotEqual => stored,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Requirement {
    pub connection: String,
    pub app_id: Option<String>,
    pub field: Option<String>,
    pub operator: Option<Operator>,
    pub value: Option<String>,
}

impl Requirement {
    pub fn parse(v: &Value) -> Option<Self> {
        let text = |v: &Value| v.as_str().map(str::to_owned).or_else(|| v.as_u64().map(|n| n.to_string()));
        Some(Requirement { connection: v["connection_type"].as_str()?.to_owned(), app_id: text(&v["application_id"]), field: text(&v["connection_metadata_field"]), operator: v["operator"].as_u64().and_then(Operator::parse), value: text(&v["value"]) })
    }

    pub fn json(&self) -> Value {
        json!({ "connection_type": self.connection, "connection_metadata_field": self.field, "application_id": self.app_id, "operator": self.operator.map(|o| o as u8), "value": self.value })
    }

    // One account, and the fields asked of it, sit together.
    pub fn same_account(&self, other: &Requirement) -> bool {
        self.connection == other.connection && self.app_id == other.app_id
    }

    // "At least 30 days old account". `described` is an app's own words for its field.
    pub fn words(&self, described: Option<&str>) -> Option<String> {
        let (field, operator) = (self.field.as_deref()?, self.operator?);
        let value = self.value.as_deref().and_then(|v| v.parse::<f64>().ok()).map_or(0, |v| v.round().max(0.) as u64);
        let n = operator.shown(value);
        if let Some(text) = described {
            return Some(match operator {
                Operator::Equal | Operator::NotEqual => text.to_owned(),
                Operator::LessThan | Operator::GreaterThan => format!("{text} - {n}"),
            });
        }
        let thing = quantity(&self.connection, field, n);
        Some(match operator {
            Operator::Equal if (self.connection.as_str(), field) == ("paypal", "verified") => format!("Must have a {thing}"),
            Operator::Equal => format!("Must be {thing}"),
            Operator::NotEqual => format!("Must not be {thing}"),
            Operator::LessThan => format!("Must have at most {thing}"),
            Operator::GreaterThan => format!("Must have at least {thing}"),
        })
    }
}

fn many(n: u64, one: &str, more: &str) -> String {
    format!("{} {}", crate::link_preview::grouped(n), if n == 1 { one } else { more })
}

fn quantity(connection: &str, field: &str, n: u64) -> String {
    match (connection, field) {
        (_, "created_at") => format!("{} old account", many(n, "day", "days")),
        (_, "total_karma") => format!("{} Karma", crate::link_preview::grouped(n)),
        (_, "gold") => "Reddit Gold".into(),
        (_, "mod") => "a subreddit moderator".into(),
        (_, "game_count") => format!("{} in library", many(n, "game", "games")),
        (_, "item_count_tf2") => format!("{} in Team Fortress 2 inventory", many(n, "item", "items")),
        (_, "item_count_dota2") => format!("{} in DOTA 2 inventory", many(n, "item", "items")),
        ("paypal", "verified") => "verified bank account".into(),
        (_, "verified") => "verified".into(),
        (_, "followers_count" | "follower_count") => many(n, "follower", "followers"),
        (_, "following_count") => format!("{} following", crate::link_preview::grouped(n)),
        (_, "statuses_count") => many(n, "post", "posts"),
        (_, "likes_count") => many(n, "like", "likes"),
        (_, "positive_feedback_percentage") => format!("{n}% Positive Ratings"),
        (_, "top_rated_seller") => "Top Rated Seller".into(),
        (_, "unique_positive_feedback_count") => many(n, "positive rating", "positive ratings"),
        (_, "unique_negative_feedback_count") => many(n, "negative rating", "negative ratings"),
        (_, "watches") => format!("{} watched", many(n, "film", "films")),
        (_, "films_in_diary_this_year") => format!("{} in this year's diary", many(n, "film", "films")),
        _ => format!("{} {n}", field.replace('_', " ")),
    }
}

// A field an account can be asked about: its key, its label, and whether it's a number to fill in.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub operator: Operator,
    pub number: bool,
}

pub fn fields(connection: &str) -> Vec<Field> {
    const YES: Operator = Operator::Equal;
    const LEAST: Operator = Operator::GreaterThan;
    let all: &[(&str, &str, Operator)] = match connection {
        "reddit" => &[("created_at", "Account age, in days", LEAST), ("total_karma", "Karma", LEAST), ("gold", "Has Reddit Gold", YES), ("mod", "Is a subreddit moderator", YES)],
        "steam" => &[("created_at", "Account age, in days", LEAST), ("game_count", "Games in library", LEAST), ("item_count_tf2", "Team Fortress 2 items", LEAST), ("item_count_dota2", "DOTA 2 items", LEAST)],
        "twitter" => &[("created_at", "Account age, in days", LEAST), ("verified", "Is verified", YES), ("followers_count", "Followers", LEAST), ("statuses_count", "Posts", LEAST)],
        "bluesky" => &[("created_at", "Account age, in days", LEAST), ("followers_count", "Followers", LEAST), ("statuses_count", "Posts", LEAST)],
        "tiktok" => &[("verified", "Is verified", YES), ("follower_count", "Followers", LEAST), ("following_count", "Following", LEAST), ("likes_count", "Likes", LEAST)],
        "paypal" => &[("created_at", "Account age, in days", LEAST), ("verified", "Has a verified bank account", YES)],
        "ebay" => &[("created_at", "Account age, in days", LEAST), ("top_rated_seller", "Is a Top Rated Seller", YES), ("positive_feedback_percentage", "Positive ratings, in percent", LEAST), ("unique_positive_feedback_count", "Positive ratings", LEAST), ("unique_negative_feedback_count", "Negative ratings, at most", Operator::LessThan)],
        _ => &[],
    };
    all.iter().map(|(key, label, operator)| Field { key: (*key).into(), label: (*label).into(), operator: *operator, number: *operator != YES }).collect()
}

// An app says what it knows about an account, each with one way of comparing it.
pub fn app_fields(metadata: &Value) -> Vec<Field> {
    metadata
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let (operator, number) = match m["type"].as_u64()? {
                1 | 5 => (Operator::LessThan, true),
                2 | 6 => (Operator::GreaterThan, true),
                3 => (Operator::Equal, true),
                4 => (Operator::NotEqual, true),
                7 => (Operator::Equal, false),
                8 => (Operator::NotEqual, false),
                _ => return None,
            };
            Some(Field { key: m["key"].as_str()?.to_owned(), label: m["description"].as_str().or(m["name"].as_str())?.to_owned(), operator, number })
        })
        .collect()
}

// The account itself, then every field filled in.
pub fn build(connection: &str, app: Option<&Integration>, asked: &[(Field, u64)]) -> Vec<Requirement> {
    let one = |field: Option<String>, operator, value| Requirement { connection: connection.to_owned(), app_id: app.and_then(|a| a.app_id.clone()), field, operator, value };
    let mut out = vec![one(None, None, None)];
    out.extend(asked.iter().map(|(f, n)| one(Some(f.key.clone()), Some(f.operator), Some(f.operator.stored(*n).to_string()))));
    out
}

pub fn parse_groups(v: &Value) -> Vec<Vec<Requirement>> {
    v.as_array().into_iter().flatten().map(|g| g.as_array().into_iter().flatten().filter_map(Requirement::parse).collect()).collect()
}

pub fn groups_json(groups: &[Vec<Requirement>]) -> Value {
    groups.iter().filter(|g| !g.is_empty()).map(|g| Value::Array(g.iter().map(Requirement::json).collect())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_least_and_at_most_come_back_as_typed() {
        for operator in [Operator::GreaterThan, Operator::LessThan, Operator::Equal, Operator::NotEqual] {
            assert_eq!(operator.shown(operator.stored(5)), 5);
        }
        let asked = [(fields("steam")[0].clone(), 30)];
        let built = build("steam", None, &asked);
        assert_eq!(built[1].value.as_deref(), Some("29"));
        assert_eq!(built[1].words(None).as_deref(), Some("Must have at least 30 days old account"));
        assert_eq!(built[0].words(None), None);
    }

    #[test]
    fn an_app_speaks_for_itself() {
        let field = &app_fields(&json!([{ "type": 2, "key": "wins", "name": "Wins", "description": "Games won" }, { "type": 99, "key": "x", "name": "?" }]))[0];
        let r = Requirement { connection: APPLICATION.into(), app_id: Some("9".into()), field: Some(field.key.clone()), operator: Some(field.operator), value: Some("9".into()) };
        assert_eq!(r.words(Some("Games won")).as_deref(), Some("Games won - 10"));
    }

    #[test]
    fn groups_survive_the_trip() {
        let groups = vec![build("reddit", None, &[]), build("paypal", None, &[(fields("paypal")[1].clone(), 1)])];
        assert_eq!(parse_groups(&groups_json(&groups)), groups);
        assert_eq!(groups_json(&[Vec::new()]), json!([]));
    }
}
