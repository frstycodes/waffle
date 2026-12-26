// Discord's short relative times, in one place.

/// How long ago, rounded in Discord's steps: "42s ago", "5m ago", "3h ago", "2d ago", "1w ago", "2mo ago". `ms` is how
/// long has passed.
// Keywords: ago, relative time, time since, age, timestamp, last seen, elapsed
pub fn ago(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    let round = |unit: i64| (secs as f64 / unit as f64).round() as i64;
    match secs {
        0..60 => format!("{secs}s ago"),
        60..3600 => format!("{}m ago", round(60)),
        3600..43_200 => format!("{}h ago", round(3600)),
        43_200..777_600 => format!("{}d ago", round(86_400)),
        777_600..2_419_200 => format!("{}w ago", round(7 * 86_400)),
        _ => format!("{}mo ago", round(30 * 86_400)),
    }
}

/// How long ago a forum post was active, which stops counting at a month: "5m ago", "3h ago", "2d ago", ">30d ago".
// Keywords: ago, relative time, forum, post age, last active, thread activity
pub fn ago_within_month(ms: i64) -> String {
    let minutes = (ms / 60_000).max(0);
    match minutes {
        0 => "Just now".to_owned(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        1440..=43_200 => format!("{}d ago", minutes / 1440),
        _ => ">30d ago".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    #[test]
    fn steps_follow_discords() {
        assert_eq!(ago(42_000), "42s ago");
        assert_eq!(ago(90 * 60_000), "2h ago");
        assert_eq!(ago(13 * HOUR), "1d ago");
        assert_eq!(ago(10 * 24 * HOUR), "1w ago");
        assert_eq!(ago(40 * 24 * HOUR), "1mo ago");
        assert_eq!(ago_within_month(5 * 60_000), "5m ago");
        assert_eq!(ago_within_month(3 * HOUR), "3h ago");
        assert_eq!(ago_within_month(30 * 24 * HOUR), "30d ago");
        assert_eq!(ago_within_month(31 * 24 * HOUR), ">30d ago");
    }
}
