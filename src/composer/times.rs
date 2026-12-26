//! `@time`, or a day or an hour after `@` ("@tomorrow 5pm"): a moment to put in the message, which everyone reads
//! in their own time zone.
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Weekday};

use super::suggest::{SuggestLead, Suggestion};
use crate::icons::Glyph;

const LEAD: &str = "time";
// The hour a day named without one gets.
const NOON: u32 = 12;

fn clock(word: &str) -> Option<NaiveTime> {
    match word {
        "noon" => return NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" => return NaiveTime::from_hms_opt(0, 0, 0),
        _ => {}
    }
    let (digits, late) = match word.strip_suffix("pm") {
        Some(digits) => (digits, Some(true)),
        None => word.strip_suffix("am").map_or((word, None), |digits| (digits, Some(false))),
    };
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "0"));
    // A bare number is no time of day.
    if late.is_none() && !digits.contains(':') {
        return None;
    }
    let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match late {
        Some(_) if hour == 0 || hour > 12 => return None,
        Some(true) => hour % 12 + 12,
        Some(false) => hour % 12,
        None => hour,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

fn day(word: &str, today: NaiveDate) -> Option<NaiveDate> {
    match word {
        "today" | "tonight" => return Some(today),
        "tomorrow" => return today.succ_opt(),
        "yesterday" => return today.pred_opt(),
        _ => {}
    }
    if let Ok(date) = NaiveDate::parse_from_str(word, "%Y-%m-%d") {
        return Some(date);
    }
    // The next one: today's own name means a week from now.
    let weekday: Weekday = (word.len() >= 3).then(|| word.parse().ok())??;
    let ahead = (7 + weekday.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
    today.checked_add_signed(Duration::days(i64::from(if ahead == 0 { 7 } else { ahead })))
}

fn span(count: &str, unit: &str) -> Option<Duration> {
    let count: i64 = count.parse().ok().filter(|n| (1..=100_000).contains(n))?;
    match unit.strip_suffix('s').unwrap_or(unit) {
        "minute" | "min" => Some(Duration::minutes(count)),
        "hour" | "hr" => Some(Duration::hours(count)),
        "day" => Some(Duration::days(count)),
        "week" => Some(Duration::weeks(count)),
        _ => None,
    }
}

/// The moment `phrase` (what follows the `@`) names; None when it names none.
pub(super) fn moment(phrase: &str, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let phrase = phrase.to_lowercase();
    let mut words: Vec<&str> = phrase.split_whitespace().filter(|w| *w != "at").collect();
    if words.first() == Some(&LEAD) {
        words.remove(0);
        if words.is_empty() {
            return Some(now);
        }
    }
    if let ["in", count, unit] = words[..] {
        return now.checked_add_signed(span(count, unit)?);
    }
    let (mut date, mut time) = (None, None);
    for word in words {
        if let Some(found) = clock(word).filter(|_| time.is_none()) {
            time = Some(found);
        } else {
            date = Some(day(word, now.date_naive()).filter(|_| date.is_none())?);
        }
    }
    if date.is_none() && time.is_none() {
        return None;
    }
    let time = time.or_else(|| NaiveTime::from_hms_opt(NOON, 0, 0))?;
    Local.from_local_datetime(&date.unwrap_or(now.date_naive()).and_time(time)).earliest()
}

/// The phrase after the last `@` before the caret, and where its `@` is.
pub(super) fn phrase_at(text: &str, caret: usize) -> Option<(usize, &str)> {
    let before = text.get(..caret)?;
    let at = before.rfind('@').filter(|at| before[..*at].chars().next_back().is_none_or(char::is_whitespace))?;
    let phrase = &before[at + 1..];
    (!phrase.is_empty() && !phrase.contains('\n') && !phrase.ends_with(' ')).then_some((at, phrase))
}

fn ago(at: DateTime<Local>, now: DateTime<Local>) -> String {
    let gap = at - now;
    let (count, unit) = match gap.num_minutes().abs() {
        0 => return "now".into(),
        m if m < 60 => (m, "minute"),
        m if m < 60 * 24 => (m / 60, "hour"),
        m => (m / (60 * 24), "day"),
    };
    let many = if count == 1 { "" } else { "s" };
    if gap > Duration::zero() { format!("in {count} {unit}{many}") } else { format!("{count} {unit}{many} ago") }
}

pub(super) fn rows(at: DateTime<Local>, now: DateTime<Local>) -> Vec<Suggestion> {
    let shapes = [
        ("t", "Short time", at.format(crate::chat::time_format(false)).to_string()),
        ("T", "Long time", at.format(&crate::chat::time_format(false).replace("%M", "%M:%S")).to_string()),
        ("d", "Short date", at.format("%-m/%-d/%y").to_string()),
        ("D", "Long date", at.format("%B %-d, %Y").to_string()),
        ("f", "Long date with time", at.format(&format!("%B %-d, %Y at {}", crate::chat::time_format(false))).to_string()),
        ("R", "Relative", ago(at, now)),
    ];
    shapes
        .into_iter()
        .map(|(style, name, shown)| Suggestion { label: shown.clone(), insert: shown, wire: format!("<t:{}:{style}>", at.timestamp()), lead: SuggestLead::Command(Glyph::Clock), detail: Some(name.into()), color: None })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // A Thursday.
    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 24, 9, 30, 0).unwrap()
    }

    fn at(phrase: &str) -> Option<String> {
        moment(phrase, now()).map(|t| t.format("%m-%d %H:%M").to_string())
    }

    #[test]
    fn words_name_a_moment() {
        assert_eq!(at("time").as_deref(), Some("12-24 09:30"));
        assert_eq!(at("time 5pm").as_deref(), Some("12-24 17:00"));
        assert_eq!(at("Tomorrow at 5:30pm").as_deref(), Some("12-25 17:30"));
        assert_eq!(at("fri 14:00").as_deref(), Some("12-25 14:00"));
        assert_eq!(at("thursday").as_deref(), Some("12-31 12:00"));
        assert_eq!(at("in 2 hours").as_deref(), Some("12-24 11:30"));
        assert_eq!(at("12am").as_deref(), Some("12-24 00:00"));
    }

    #[test]
    fn names_are_not_moments() {
        for name in ["", "mo", "sam", "5", "13pm", "25:00", "tomorrow sam", "in five hours"] {
            assert_eq!(at(name), None, "{name}");
        }
    }

    #[test]
    fn the_phrase_starts_at_a_word_of_its_own() {
        assert_eq!(phrase_at("see you @tomorrow 5pm", 21), Some((8, "tomorrow 5pm")));
        assert_eq!(phrase_at("me@time", 7), None);
        assert_eq!(phrase_at("@time ", 6), None);
        assert_eq!(phrase_at("@a\nb", 4), None);
    }

    #[test]
    fn six_ways_to_write_it() {
        let rows = rows(now() + Duration::hours(26), now());
        assert_eq!(rows.len(), 6);
        assert_eq!((rows[4].label.as_str(), rows[5].label.as_str()), ("December 25, 2026 at 11:30 AM", "in 1 day"));
        assert!(rows[5].wire.starts_with("<t:") && rows[5].wire.ends_with(":R>"));
    }
}
