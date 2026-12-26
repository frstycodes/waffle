// Times in messages: `<t:…>` in each of Discord's styles, the full date a time's tooltip shows, and a relative time
// that keeps itself right while it's on screen.
use std::time::Duration;

use chrono::{DateTime, Local, TimeDelta};
use gpui_kit::{AnyView, App, Context, IntoElement, ParentElement, Render, StatefulInteractiveElement, Task, Window, div};

use super::{clock_24, format::time_format, local};
use crate::ui;

// Discord's message times wait this long before their date shows.
const STAMP_DELAY: Duration = Duration::from_millis(750);

// `<t:secs>` or `<t:secs:style>`'s inside: whole seconds up to 17 digits and one of Discord's style letters.
pub(super) fn parse(stamp: &str) -> Option<(i64, char)> {
    let (secs, style) = stamp.split_once(':').unwrap_or((stamp, "f"));
    let digits = secs.strip_prefix('-').unwrap_or(secs);
    let whole = (1..=17).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    let mut letters = style.chars();
    let style = letters.next().filter(|c| "tTdDfFsSR".contains(*c) && letters.next().is_none())?;
    whole.then(|| secs.parse().ok()).flatten().map(|secs| (secs, style))
}

pub(super) fn label(secs: i64, style: char) -> Option<String> {
    let time = DateTime::from_timestamp(secs, 0)?.with_timezone(&Local);
    Some(match style {
        'R' => relative(Local::now().signed_duration_since(time)),
        _ => styled(&time, style),
    })
}

fn styled(time: &DateTime<Local>, style: char) -> String {
    let short = time.format(time_format(false)).to_string();
    let long = || time.format(if clock_24() { "%H:%M:%S" } else { "%-I:%M:%S %p" }).to_string();
    match style {
        't' => short,
        'T' => long(),
        'd' => time.format("%-m/%-d/%Y").to_string(),
        'D' => time.format("%B %-d, %Y").to_string(),
        's' => format!("{}, {short}", time.format("%-m/%-d/%Y")),
        'S' => format!("{}, {}", time.format("%-m/%-d/%Y"), long()),
        'F' => format!("{} at {short}", time.format("%A, %B %-d, %Y")),
        _ => format!("{} at {short}", time.format("%B %-d, %Y")),
    }
}

// "Friday, December 25, 2026 at 9:41 PM": what every message time shows on hover.
pub(crate) fn full_stamp(timestamp: &str) -> Option<String> {
    Some(styled(&local(timestamp)?, 'F'))
}

pub(super) fn full_label(secs: i64) -> Option<String> {
    label(secs, 'F')
}

// A message's time with its full date in a tooltip.
pub(crate) fn dated<E: StatefulInteractiveElement>(el: E, timestamp: &str) -> E {
    let timestamp = timestamp.to_owned();
    el.tooltip_show_delay(STAMP_DELAY).tooltip(move |window, cx| ui::Tooltip::new(full_stamp(&timestamp).unwrap_or_default()).build(window, cx))
}

// How long ago, rounded as Discord rounds: "a minute ago", "in 5 hours", days up to 25, then months.
pub(crate) fn relative(delta: TimeDelta) -> String {
    let (secs, future) = (delta.num_seconds().abs(), delta.num_seconds() < 0);
    let round = |per: f64| (secs as f64 / per).round() as i64;
    let (minutes, hours, days) = (round(60.), round(3600.), round(86_400.));
    let (months, years) = (round(86_400. * 30.436_875), round(86_400. * 365.2425));
    let words = match () {
        _ if secs == 1 => "a second".to_owned(),
        _ if secs < 45 => format!("{secs} seconds"),
        _ if minutes <= 1 => "a minute".to_owned(),
        _ if minutes < 45 => format!("{minutes} minutes"),
        _ if hours <= 1 => "an hour".to_owned(),
        _ if hours < 22 => format!("{hours} hours"),
        _ if days <= 1 => "a day".to_owned(),
        _ if days < 26 => format!("{days} days"),
        _ if months <= 1 => "a month".to_owned(),
        _ if months < 11 => format!("{months} months"),
        _ if years <= 1 => "a year".to_owned(),
        _ => format!("{years} years"),
    };
    if future { format!("in {words}") } else { format!("{words} ago") }
}

// How long until a relative time may read differently: each second while it counts them, else a few times a minute.
fn next_look(distance_secs: i64) -> Duration {
    match distance_secs.abs() {
        0..=60 => Duration::from_secs(1),
        61..=7200 => Duration::from_secs(15),
        _ => Duration::from_secs(300),
    }
}

// `<t:…:R>`'s words, redrawn only when they change.
pub(super) struct Relative {
    secs: i64,
    shown: String,
    _tick: Task<()>,
}

impl Relative {
    pub(super) fn keyed(secs: i64, window: &mut Window, cx: &mut App) -> AnyView {
        window.use_keyed_state("relative-time", cx, |_, cx| Self::new(secs, cx)).into()
    }

    fn new(secs: i64, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(next_look(Local::now().timestamp() - secs)).await;
                let alive = this.update(cx, |this, cx| {
                    let now = label(this.secs, 'R').unwrap_or_default();
                    if now != this.shown {
                        this.shown = now;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        Self { secs, shown: label(secs, 'R').unwrap_or_default(), _tick: tick }
    }
}

impl Render for Relative {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("RelativeTime");
        div().child(self.shown.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_parse_like_discords() {
        assert_eq!(parse("1731590400:R"), Some((1_731_590_400, 'R')));
        assert_eq!(parse("-5"), Some((-5, 'f')));
        for bad in ["", "x", "5:x", "5:RR", "123456789012345678", "+5", "5:"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn each_style_reads_as_discord_writes_it() {
        let time = chrono::TimeZone::with_ymd_and_hms(&Local, 2026, 12, 25, 21, 41, 7).single().expect("a plain evening exists in every zone");
        let clock = time.format(time_format(false)).to_string();
        assert_eq!(styled(&time, 'f'), format!("December 25, 2026 at {clock}"));
        assert_eq!(styled(&time, 'F'), format!("Friday, December 25, 2026 at {clock}"));
        assert_eq!(styled(&time, 'd'), "12/25/2026");
        assert_eq!(styled(&time, 's'), format!("12/25/2026, {clock}"));
        assert!(styled(&time, 'S').contains(":07"));
        assert_eq!(full_stamp(&time.to_rfc3339()), Some(styled(&time, 'F')));
    }

    #[test]
    fn relative_times_round() {
        let ago = |secs| relative(TimeDelta::seconds(secs));
        assert_eq!(ago(5), "5 seconds ago");
        assert_eq!(ago(60), "a minute ago");
        assert_eq!(ago(100), "2 minutes ago");
        assert_eq!(ago(46 * 60), "an hour ago");
        assert_eq!(ago(-7200), "in 2 hours");
        assert_eq!(ago(23 * 3600), "a day ago");
        assert_eq!(ago(25 * 86_400), "25 days ago");
        assert_eq!(ago(28 * 86_400), "a month ago");
        assert_eq!(ago(400 * 86_400), "a year ago");
        assert_eq!(ago(800 * 86_400), "2 years ago");
    }
}
