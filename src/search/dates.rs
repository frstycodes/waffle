// The dates `before:` `after:` `during:` take: a day, a month or a year, or today and yesterday, each meaning
// the reader's own days, and the message ids that bound them.
use chrono::{Datelike, Days, Local, Months, NaiveDate, TimeZone};

// Discord's epoch (2015-01-01) in milliseconds; a message id is (ms since it) << 22.
const DISCORD_EPOCH: i64 = 1_420_070_400_000;
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

// Discord's calendar starts the day it opened.
pub fn first_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2015, 5, 15).expect("a real date")
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Day(NaiveDate),
    // From the first of the month.
    Month(NaiveDate),
    Year(NaiveDate),
}

impl Period {
    // A month named alone is its latest one, this month included.
    pub fn parse(text: &str, today: NaiveDate) -> Option<Self> {
        let text = text.trim_matches('"').to_lowercase();
        let digits = |s: &str, len: usize| (s.len() == len && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten();
        match text.as_str() {
            "today" => return Some(Self::Day(today)),
            "yesterday" => return today.pred_opt().map(Self::Day),
            _ => {}
        }
        if let Ok(day) = NaiveDate::parse_from_str(&text, "%Y-%m-%d") {
            return Some(Self::Day(day));
        }
        if let Some(year) = digits(&text, 4) {
            return NaiveDate::from_ymd_opt(year as i32, 1, 1).map(Self::Year);
        }
        if let Some((year, month)) = text.split_once('-') {
            return NaiveDate::from_ymd_opt(digits(year, 4)? as i32, month.parse().ok()?, 1).map(Self::Month);
        }
        let month = MONTHS.iter().position(|m| text.len() >= 3 && m.starts_with(&text))? as u32 + 1;
        let year = if month > today.month() { today.year() - 1 } else { today.year() };
        NaiveDate::from_ymd_opt(year, month, 1).map(Self::Month)
    }

    pub fn start(self) -> NaiveDate {
        match self {
            Self::Day(day) | Self::Month(day) | Self::Year(day) => day,
        }
    }

    // The first day after it.
    pub fn end(self) -> NaiveDate {
        match self {
            Self::Day(day) => day + Days::new(1),
            Self::Month(first) => first + Months::new(1),
            Self::Year(first) => first + Months::new(12),
        }
    }

    // As a filter's text holds it, which parses back to the same period on any later day.
    pub fn text(self) -> String {
        let format = match self {
            Self::Day(_) => "%Y-%m-%d",
            Self::Month(_) => "%Y-%m",
            Self::Year(_) => "%Y",
        };
        self.start().format(format).to_string()
    }

    pub fn label(self) -> String {
        let format = match self {
            Self::Day(_) => "%b %-d, %Y",
            Self::Month(_) => "%B %Y",
            Self::Year(_) => "%Y",
        };
        self.start().format(format).to_string()
    }
}

// The first possible message id on the reader's `day`.
pub fn snowflake(day: NaiveDate) -> String {
    snowflake_in(&Local, day)
}

fn snowflake_in(zone: &impl TimeZone, day: NaiveDate) -> String {
    let midnight = day.and_hms_opt(0, 0, 0).expect("midnight");
    // Clocks that jump over midnight have no such moment: the day then starts an hour in.
    let start = zone.from_local_datetime(&midnight).earliest().or_else(|| zone.from_local_datetime(&(midnight + chrono::Duration::hours(1))).earliest());
    let ms = start.map_or_else(|| midnight.and_utc().timestamp_millis(), |t| t.timestamp_millis());
    (((ms - DISCORD_EPOCH).max(0) as u64) << 22).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("a real date")
    }

    #[test]
    fn periods_read_days_months_and_years() {
        let today = day(2026, 3, 10);
        let parse = |text: &str| Period::parse(text, today);
        assert_eq!(parse("today"), Some(Period::Day(today)));
        assert_eq!(parse("Yesterday"), Some(Period::Day(day(2026, 3, 9))));
        assert_eq!(parse("2026-02").map(|p| (p.start(), p.end(), p.label())), Some((day(2026, 2, 1), day(2026, 3, 1), "February 2026".to_owned())));
        assert_eq!(parse("2024").map(|p| (p.start(), p.end())), Some((day(2024, 1, 1), day(2025, 1, 1))));
        assert_eq!(parse("march"), Some(Period::Month(day(2026, 3, 1))));
        assert_eq!(parse("nov"), Some(Period::Month(day(2025, 11, 1))), "a month still to come is last year's");
        assert_eq!((parse("someday"), parse("2026-13"), parse("20")), (None, None, None));
        for text in ["today", "nov", "2024"] {
            let period = parse(text).expect("a period");
            assert_eq!(parse(&period.text()), Some(period));
        }
    }

    #[test]
    fn a_day_starts_at_the_readers_midnight() {
        let kathmandu = chrono::FixedOffset::east_opt(5 * 3600 + 45 * 60).expect("an offset");
        let utc = chrono::FixedOffset::east_opt(0).expect("an offset");
        let hours = |zone: &chrono::FixedOffset| snowflake_in(zone, day(2015, 1, 2)).parse::<u64>().expect("an id") >> 22;
        assert_eq!(hours(&kathmandu), (18 * 60 + 15) * 60 * 1000, "18:15 UTC the day before");
        assert_eq!(hours(&utc), 86_400_000);
    }
}
