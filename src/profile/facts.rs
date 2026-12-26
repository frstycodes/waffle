// What a linked account says about itself, in Discord's words: "Member since Mar 4, 2021", "1.2K Karma".
use super::{parse_time, short_date};
use crate::discord::{Connection, LinkedApp, LinkedFact};

pub(crate) fn account_facts(c: &Connection) -> Vec<String> {
    let text = |key: &str| c.about.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let on = |key: &str| text(key) == Some("1");
    let count = |key: &str, one: &str, many: &str| text(key).and_then(|v| v.parse::<i64>().ok()).filter(|n| *n >= 0).map(|n| format!("{} {}", short(n), if n == 1 { one } else { many }));
    let since = text("created_at").and_then(parse_time).map(|at| format!("Member since {}", short_date(&at)));
    let rest: Vec<Option<String>> = match c.kind.as_str() {
        "twitter" | "twitter_legacy" | "bluesky" | "mastodon" => vec![count("statuses_count", "Post", "Posts"), count("followers_count", "Follower", "Followers")],
        "steam" => vec![count("game_count", "Game", "Games"), count("item_count_dota2", "DOTA 2 item", "DOTA 2 items"), count("item_count_tf2", "Team Fortress 2 item", "Team Fortress 2 items")],
        "reddit" => vec![count("total_karma", "Karma", "Karma"), on("gold").then(|| "Gold".into()), on("mod").then(|| "Mod".into())],
        "tiktok" => vec![count("follower_count", "Follower", "Followers"), count("following_count", "Following", "Following"), count("likes_count", "Like", "Likes"), on("verified").then(|| "Verified".into())],
        "ebay" => vec![text("positive_feedback_percentage").and_then(|p| p.parse::<f64>().ok()).filter(|p| *p > 0.).map(|p| format!("{p}% Positive Ratings")), on("top_rated_seller").then(|| "Top Rated Seller".into())],
        "paypal" => vec![on("verified").then(|| "Verified Bank Account".into())],
        "letterboxd" => vec![count("watches", "Film Watched", "Films Watched"), count("films_in_diary_this_year", "Film Logged This Year", "Films Logged This Year")],
        _ => Vec::new(),
    };
    since.into_iter().chain(rest.into_iter().flatten()).collect()
}

pub(super) fn app_facts(app: &LinkedApp) -> Vec<String> {
    app.facts
        .iter()
        .filter_map(|fact| match fact {
            LinkedFact::Is(name) => Some(name.clone()),
            LinkedFact::Count(name, n) => Some(format!("{} {name}", short(*n))),
            LinkedFact::Since(name, at) => Some(format!("{name} {}", short_date(&parse_time(at)?))),
        })
        .collect()
}

// 999, 1.2K, 34K, 5.1M: one decimal under ten, as JavaScript's compact notation.
fn short(n: i64) -> String {
    let (unit, mark) = match n.abs() {
        ..1_000 => return n.to_string(),
        1_000..1_000_000 => (1e3, "K"),
        1_000_000..1_000_000_000 => (1e6, "M"),
        _ => (1e9, "B"),
    };
    let scaled = n as f64 / unit;
    match scaled.abs() < 9.95 {
        true => format!("{}{mark}", (scaled * 10.).round() / 10.),
        false => format!("{}{mark}", scaled.round()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(kind: &str, about: &[(&str, &str)]) -> Connection {
        Connection { kind: kind.into(), id: "1".into(), name: "wren".into(), verified: false, twitter_verified: false, about: about.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect() }
    }

    #[test]
    fn facts_by_service() {
        assert_eq!(account_facts(&account("reddit", &[("total_karma", "12400"), ("gold", "1"), ("mod", "0")])), vec!["12K Karma", "Gold"]);
        assert_eq!(account_facts(&account("steam", &[("game_count", "1")])), vec!["1 Game"]);
        assert_eq!(account_facts(&account("ebay", &[("positive_feedback_percentage", "99.5"), ("top_rated_seller", "1")])), vec!["99.5% Positive Ratings", "Top Rated Seller"]);
        assert!(account_facts(&account("github", &[("odd", "3")])).is_empty());
        assert!(account_facts(&account("github", &[("created_at", "2021-03-04T12:00:00+00:00")]))[0].starts_with("Member since Mar "));
    }

    #[test]
    fn numbers_shorten() {
        assert_eq!([999, 1_234, 9_960, 34_000, 5_100_000].map(short), ["999", "1.2K", "10K", "34K", "5.1M"]);
    }
}
