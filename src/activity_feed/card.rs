// One Activity card per kind, as Discord's member list draws them: which facts each kind shows, in its order,
// worked out from the entry and what its author is doing now, then drawn as a `ui::FeedCard`.
use chrono::{Datelike, TimeZone, Utc};
use gpui_kit::{AnyElement, App, Hsla, SharedString, Window, component::Icon};

use crate::{
    discord::{ActivityKind, FeedEntry, FeedKind, RichPresence},
    icons::Glyph,
    sidebar::Nav,
    ui::{Elapsed, FeedCard, FeedMeta},
};

const BOLT: &[u8] = include_bytes!("../../assets/icons/reicon/bolt.svg");
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
// "10:00:00": a clock is measured as if it read at least this many seconds.
const CLOCK_WIDEST: i64 = 36_000;

// Who a card is about: the author's name in their role's colour, then everyone's faces (16px), the author first,
// and the names known of the others.
pub(crate) struct Byline {
    pub name: String,
    pub ink: Option<Hsla>,
    pub faces: Vec<AnyElement>,
    pub others: Vec<String>,
}

// What the author is doing as the card draws: their status matching this entry, the voice channel they're in
// here with whether they're live in it, and the time (Unix milliseconds) the card counts from.
#[derive(Default)]
pub(crate) struct Now<'a> {
    pub activity: Option<&'a RichPresence>,
    pub voice: Option<(String, bool)>,
    pub at: i64,
}

// A fact on a card, before it's drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fact {
    Time { glyph: TimeGlyph, when: When, live: bool },
    Party(String),
    Voice(String),
    NewRelease,
    NewPlayer,
    Streak(u64),
    Trending,
    Returning(String),
    Marathon { hours: i64, live: bool },
    Episode(String),
    MostPlayed(i64),
    Tracks(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TimeGlyph {
    Game,
    App,
    Screen,
    Tv,
    Music,
}

// "5m ago", or a clock counting up from a start (Unix milliseconds).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum When {
    Ago(String),
    Since(i64),
}

// The author's status this entry is about, which Discord matches only while the entry is live: the game by its
// application or name, a listening session by a Spotify status.
pub(crate) fn matching<'a>(entry: &FeedEntry, activities: &'a [RichPresence]) -> Option<&'a RichPresence> {
    if !entry.traits.live {
        return None;
    }
    activities.iter().find(|a| match entry.kind {
        FeedKind::PlayedGame | FeedKind::TopGame | FeedKind::LaunchedActivity => a.kind == ActivityKind::Playing && (entry.app_id.is_some() && a.app_id == entry.app_id || a.name == entry.title),
        FeedKind::ListenedSession => a.kind == ActivityKind::Listening && entry.spotify && a.party_id.as_deref().is_some_and(|p| p.starts_with("spotify:")),
        FeedKind::WatchedMedia | FeedKind::TopArtist => false,
    })
}

// The card's title: a listening session names the artist playing now, Discord's "; " list read as ", ".
pub(crate) fn title(entry: &FeedEntry, now: &Now) -> String {
    match (entry.kind, now.activity.and_then(|a| a.state.as_deref())) {
        (FeedKind::ListenedSession, Some(artist)) => artist.replace("; ", ", "),
        _ => entry.title.clone(),
    }
}

// The facts in Discord's order for the entry's kind; none when Discord leaves the card out (a top game or artist
// over any range but a week, a listening session nobody's listening to now).
pub(crate) fn facts(entry: &FeedEntry, now: &Now) -> Option<Vec<Fact>> {
    let (t, at) = (&entry.traits, now.at);
    let live = t.live && !entry.expired(at);
    let when = match now.activity.and_then(|a| a.started) {
        Some(start) => When::Since(start),
        None if live => When::Since(entry.made),
        None => When::Ago(ago(at - entry.made)),
    };
    let streaming = now.voice.as_ref().is_some_and(|(_, live)| *live);
    let time = |glyph, live| Fact::Time { glyph, when: when.clone(), live };
    let played = |glyph| {
        let mut out = vec![time(if streaming { TimeGlyph::Screen } else { glyph }, live)];
        out.extend(party(now.activity).map(Fact::Party));
        out.extend(now.voice.as_ref().filter(|_| live).map(|(channel, _)| Fact::Voice(channel.clone())));
        out.extend(entry.app_id.as_deref().filter(|id| released_within_week(id, at)).map(|_| Fact::NewRelease));
        out
    };
    let marathon = t.marathon.then_some(t.duration_secs).flatten().map(|s| (s as f64 / 3600.).round() as i64).filter(|&h| h > 0).map(|hours| Fact::Marathon { hours, live });
    let facts = match entry.kind {
        FeedKind::PlayedGame => {
            let mut out = played(TimeGlyph::Game);
            out.extend(t.first_time.then_some(Fact::NewPlayer));
            out.extend(t.streak_days.filter(|&d| d >= 3 && at - entry.made <= 2 * DAY).map(Fact::Streak));
            out.extend(t.trending.then_some(Fact::Trending));
            out.extend(t.resurrected.map(|last| Fact::Returning(returning_after(last, at))));
            out.extend(marathon);
            out
        }
        FeedKind::LaunchedActivity => {
            let mut out = played(TimeGlyph::App);
            out.extend(t.trending.then_some(Fact::Trending));
            out.extend(marathon);
            out
        }
        FeedKind::WatchedMedia => {
            let mut out = vec![time(TimeGlyph::Tv, false)];
            out.extend(entry.episode.as_deref().and_then(short_episode).map(Fact::Episode));
            out
        }
        FeedKind::TopGame if t.weekly => t.duration_secs.map(|s| Fact::MostPlayed((s as f64 / 3600.).round() as i64)).into_iter().collect(),
        FeedKind::TopArtist if t.weekly => t.count.map(Fact::Tracks).into_iter().collect(),
        FeedKind::ListenedSession if now.activity.is_some() => vec![time(TimeGlyph::Music, live)],
        FeedKind::TopGame | FeedKind::TopArtist | FeedKind::ListenedSession => return None,
    };
    Some(facts)
}

// The card itself. `art` is the picture to show (the status's, the entry's, else the game's icon).
pub(crate) fn feed_card(id: SharedString, entry: &FeedEntry, byline: Byline, now: &Now, art: Option<String>, window: &mut Window, cx: &mut App) -> Option<FeedCard> {
    let meta = metas(entry, now, &id, window, cx)?;
    Some(FeedCard::new(id, byline.name, title(entry, now)).name_ink(byline.ink).faces(byline.faces).others(entry.participants.len().saturating_sub(1), byline.others).meta(meta).art(art, fallback(entry.kind)))
}

// The entry's facts drawn; `key` keeps each clock's state apart from another drawing of the same entry.
pub(crate) fn metas(entry: &FeedEntry, now: &Now, key: &str, window: &mut Window, cx: &mut App) -> Option<Vec<FeedMeta>> {
    Some(facts(entry, now)?.into_iter().enumerate().map(|(i, fact)| meta(fact, format!("{key}-clock-{i}").into(), window, cx)).collect())
}

fn meta(fact: Fact, key: SharedString, window: &mut Window, cx: &mut App) -> FeedMeta {
    match fact {
        Fact::Time { glyph, when, live } => {
            let icon = match glyph {
                TimeGlyph::Game => Nav::GameFill.icon(),
                TimeGlyph::App => Icon::new(Glyph::Activities),
                TimeGlyph::Screen => Icon::new(Glyph::ShareScreen),
                TimeGlyph::Tv => Nav::TvFill.icon(),
                TimeGlyph::Music => Nav::MusicFill.icon(),
            };
            let text = match when {
                When::Ago(text) => FeedMeta::new(icon, text),
                // Measured at its widest likely reading, so the row needn't refit as the clock ticks.
                When::Since(start) => FeedMeta::element(icon, Elapsed::keyed(key, start, window, cx), crate::ui::clock(((chrono::Utc::now().timestamp_millis() - start) / 1000).max(CLOCK_WIDEST))),
            };
            text.positive(live)
        }
        Fact::Party(text) => FeedMeta::new(Icon::new(Glyph::Users), text),
        Fact::Voice(channel) => FeedMeta::new(Icon::new(Glyph::VolumeHigh), channel),
        Fact::NewRelease => FeedMeta::new(Icon::new(Glyph::Star), "New Release"),
        Fact::NewPlayer => FeedMeta::new(Icon::new(Glyph::User), "New Player").positive_icon(),
        Fact::Streak(days) => FeedMeta::new(Icon::default().data(BOLT), format!("{days}x Streak")).tooltip(Some(format!("Played {days} days in a row"))),
        Fact::Trending => FeedMeta::new(Icon::new(Glyph::Fire), "Trending"),
        Fact::Returning(after) => FeedMeta::new(Icon::new(Glyph::Retry), "Returning").tooltip(Some(after)),
        Fact::Marathon { hours, live } => FeedMeta::new(Icon::new(Glyph::Timer), format!("{hours}h Marathon")).tooltip((!live).then(|| format!("Played for {hours}h"))),
        Fact::Episode(episode) => FeedMeta::new(Icon::new(Glyph::Note), episode),
        Fact::MostPlayed(hours) => FeedMeta::new(Icon::new(Glyph::Trophy), format!("Most played: {hours}h")),
        Fact::Tracks(count) => FeedMeta::new(Icon::new(Glyph::Trophy), format!("{count} tracks this week")),
    }
}

// The art tile's glyph when there's no picture.
pub(crate) fn fallback(kind: FeedKind) -> Icon {
    match kind {
        FeedKind::PlayedGame | FeedKind::TopGame => Nav::GameFill.icon(),
        FeedKind::LaunchedActivity => Icon::new(Glyph::Activities),
        FeedKind::WatchedMedia => Nav::TvFill.icon(),
        FeedKind::ListenedSession | FeedKind::TopArtist => Nav::MusicFill.icon(),
    }
}

// Discord's party line: "Ranked (3 of 5)", the state alone, or the size alone.
fn party(activity: Option<&RichPresence>) -> Option<String> {
    let activity = activity?;
    let size = activity.party.and_then(|(n, max)| match (n, max) {
        (0, _) => None,
        (n, 0) => Some(n.to_string()),
        (n, max) => Some(format!("{n} of {max}")),
    });
    match (activity.state.clone(), size) {
        (Some(state), Some(size)) => Some(format!("{state} ({size})")),
        (state, size) => state.or(size),
    }
}

// A game whose application was made in the last week (its id's timestamp).
fn released_within_week(app_id: &str, at: i64) -> bool {
    let made = (app_id.parse::<u64>().unwrap_or(0) >> 22) as i64 + 1_420_070_400_000;
    made > 1_420_070_400_000 && (at - made) / DAY <= 7
}

// "S1E2" from a show's "Season 1, Episode 2".
fn short_episode(text: &str) -> Option<String> {
    let mut numbers = text.split(", ").map(|part| part.rsplit(' ').next()?.parse::<u32>().ok());
    Some(format!("S{}E{}", numbers.next()??, numbers.next()??))
}

// Discord's tooltip on Returning: whole calendar months away, or days when under one.
fn returning_after(last: i64, at: i64) -> String {
    let (Some(from), Some(to)) = (Utc.timestamp_millis_opt(last).single(), Utc.timestamp_millis_opt(at).single()) else { return "Returning".into() };
    let months = (to.year() - from.year()) * 12 + to.month() as i32 - from.month() as i32 - i32::from(to.day() < from.day());
    match months {
        m if m > 0 => format!("Returning after {m} {}", if m == 1 { "month" } else { "months" }),
        _ => {
            let days = (at - last) / DAY;
            format!("Returning after {days} {}", if days == 1 { "day" } else { "days" })
        }
    }
}

// Discord's short "ago": seconds under a minute, minutes under an hour, hours under 12, days under 9, weeks
// under 4, then months, each rounded.
pub(crate) fn ago(ms: i64) -> String {
    let secs = ms / 1000;
    let round = |unit: i64| (secs as f64 / unit as f64).round() as i64;
    match secs.abs() {
        s if s < 60 => format!("{secs}s ago"),
        s if s < 3600 => format!("{}m ago", round(60)),
        s if s < 12 * 3600 => format!("{}h ago", round(3600)),
        s if s < 9 * 86_400 => format!("{}d ago", round(86_400)),
        s if s < 28 * 86_400 => format!("{}w ago", round(7 * 86_400)),
        _ => format!("{}mo ago", round(30 * 86_400)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Traits;

    const AT: i64 = 1_800_000_000_000;

    fn entry(kind: FeedKind, traits: Traits) -> FeedEntry {
        FeedEntry { kind, title: "Hades II".into(), app_id: Some("1".into()), made: AT - 5 * 60_000, traits, ..Default::default() }
    }

    #[test]
    fn ago_rounds_like_discord() {
        assert_eq!(ago(42_000), "42s ago");
        assert_eq!(ago(90 * 60_000), "2h ago");
        assert_eq!(ago(11 * HOUR), "11h ago");
        assert_eq!(ago(13 * HOUR), "1d ago");
        assert_eq!(ago(10 * DAY), "1w ago");
        assert_eq!(ago(40 * DAY), "1mo ago");
    }

    #[test]
    fn a_played_game_lists_its_facts_in_discords_order() {
        let traits = Traits { first_time: true, streak_days: Some(4), trending: true, marathon: true, duration_secs: Some(5 * 3600), ..Default::default() };
        let facts = facts(&entry(FeedKind::PlayedGame, traits), &Now { at: AT, ..Default::default() }).unwrap();
        assert_eq!(
            facts,
            [Fact::Time { glyph: TimeGlyph::Game, when: When::Ago("5m ago".into()), live: false }, Fact::NewPlayer, Fact::Streak(4), Fact::Trending, Fact::Marathon { hours: 5, live: false }]
        );
    }

    #[test]
    fn a_streak_shows_from_three_days_and_only_while_fresh() {
        let streak = |days, age| facts(&FeedEntry { made: AT - age, ..entry(FeedKind::PlayedGame, Traits { streak_days: Some(days), ..Default::default() }) }, &Now { at: AT, ..Default::default() }).unwrap().contains(&Fact::Streak(days));
        assert!(!streak(2, HOUR));
        assert!(streak(3, HOUR));
        assert!(!streak(3, 3 * DAY));
    }

    #[test]
    fn live_counts_up_from_the_status_and_shows_the_party_and_voice() {
        let status = RichPresence { kind: ActivityKind::Playing, name: "Hades II".into(), state: Some("Ranked".into()), party: Some((3, 5)), started: Some(AT - HOUR), ..Default::default() };
        let mut live = entry(FeedKind::PlayedGame, Traits { live: true, ..Default::default() });
        live.app_id = None;
        let statuses = [status];
        let now = Now { activity: matching(&live, &statuses), voice: Some(("Lounge".into(), true)), at: AT };
        let facts = facts(&live, &now).unwrap();
        assert_eq!(facts[..3], [Fact::Time { glyph: TimeGlyph::Screen, when: When::Since(AT - HOUR), live: true }, Fact::Party("Ranked (3 of 5)".into()), Fact::Voice("Lounge".into())]);
    }

    #[test]
    fn top_items_and_sessions_hide_when_discord_would() {
        let none = Now { at: AT, ..Default::default() };
        assert!(facts(&entry(FeedKind::TopGame, Traits { duration_secs: Some(7200), ..Default::default() }), &none).is_none());
        assert_eq!(facts(&entry(FeedKind::TopGame, Traits { weekly: true, duration_secs: Some(7200), ..Default::default() }), &none), Some(vec![Fact::MostPlayed(2)]));
        assert!(facts(&entry(FeedKind::ListenedSession, Traits { live: true, ..Default::default() }), &none).is_none());
    }

    #[test]
    fn a_spotify_session_matches_only_a_spotify_status() {
        let session = FeedEntry { spotify: true, ..entry(FeedKind::ListenedSession, Traits { live: true, ..Default::default() }) };
        let spotify = RichPresence { kind: ActivityKind::Listening, party_id: Some("spotify:1".into()), ..Default::default() };
        let other = RichPresence { kind: ActivityKind::Listening, party_id: None, ..Default::default() };
        assert!(matching(&session, std::slice::from_ref(&spotify)).is_some());
        assert!(matching(&session, std::slice::from_ref(&other)).is_none());
    }

    #[test]
    fn episodes_and_returns_read_like_discord() {
        assert_eq!(short_episode("Season 1, Episode 12").as_deref(), Some("S1E12"));
        assert_eq!(short_episode("Movie"), None);
        assert_eq!(returning_after(AT - 70 * DAY, AT), "Returning after 2 months");
        assert_eq!(returning_after(AT - DAY, AT), "Returning after 1 day");
    }
}
