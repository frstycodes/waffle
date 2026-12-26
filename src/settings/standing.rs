// Account standing: how the account stands with Discord's rules, on the My account page, and the violations
// behind it.
use chrono::{DateTime, Local, Utc};
use gpui_kit::{Context, FontWeight, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _};
use serde_json::Value;

use super::{
    Page, Section,
    access::{Fetched, failed, loading},
};
use crate::{Waffle, palette, ui};

pub(super) const GROUP: &str = "Account standing";
const APPEALS: &str = "https://discord.com/settings/account-standing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    AllGood,
    Limited,
    VeryLimited,
    AtRisk,
    Suspended,
}

const LEVELS: [Level; 5] = [Level::AllGood, Level::Limited, Level::VeryLimited, Level::AtRisk, Level::Suspended];

#[derive(Clone, Debug, PartialEq)]
struct Violation {
    id: String,
    about: String,
    until: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Standing {
    level: Level,
    violations: Vec<Violation>,
}

impl Level {
    fn parse(state: u64) -> Self {
        match state {
            200 => Level::Limited,
            300 => Level::VeryLimited,
            400 => Level::AtRisk,
            500 => Level::Suspended,
            _ => Level::AllGood,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Level::AllGood => "All good",
            Level::Limited => "Limited",
            Level::VeryLimited => "Very limited",
            Level::AtRisk => "At risk",
            Level::Suspended => "Suspended",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Level::AllGood => "Your account is all good",
            Level::Limited => "Your account is limited",
            Level::VeryLimited => "Your account is very limited",
            Level::AtRisk => "Your account is at risk",
            Level::Suspended => "Your account is suspended",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Level::AllGood => "Thank you for upholding Discord's Terms of Service and Community Guidelines. If you have a violation, it will appear here.",
            Level::Suspended => "Due to serious policy violations, your account is permanently suspended. You can no longer use Discord.",
            Level::Limited | Level::VeryLimited | Level::AtRisk => "You may lose access to some parts of Discord if you break the rules again.",
        }
    }
}

pub(super) fn parse_standing(body: &Value) -> Vec<Standing> {
    let lists = [&body["classifications"], &body["guild_classifications"]];
    let violations = lists.into_iter().flat_map(|l| l.as_array().into_iter().flatten()).filter_map(|c| {
        Some(Violation {
            id: c["id"].as_str().map(str::to_owned).or_else(|| c["id"].as_u64().map(|n| n.to_string()))?,
            about: c["description"].as_str().unwrap_or("Broke Discord's rules").to_owned(),
            until: c["max_expiration_time"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.to_utc()),
        })
    });
    vec![Standing { level: Level::parse(body["account_standing"]["state"].as_u64().unwrap_or(0)), violations: violations.collect() }]
}

impl Standing {
    // Those that still count, then those that don't, each as they came. One with no end never expires.
    fn split(&self, now: DateTime<Utc>) -> (Vec<&Violation>, Vec<&Violation>) {
        self.violations.iter().partition(|v| v.until.is_none_or(|t| t > now))
    }
}

impl Waffle {
    pub(super) fn standing_section(&self, cx: &mut Context<Self>) -> Section {
        let body = match self.settings.as_ref().map(|v| &v.access.standing) {
            None | Some(Fetched::Loading) => loading("standing", cx),
            Some(Fetched::Failed(error)) => failed("standing", "your account standing", error, Page::Account, cx),
            Some(Fetched::Ready(list)) => match list.first() {
                Some(standing) => standing_card(standing, cx),
                None => loading("standing", cx),
            },
        };
        Section::keyed(GROUP, ui::settings_group(GROUP, cx).child(body))
    }
}

fn standing_card(standing: &Standing, cx: &mut Context<Waffle>) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement;
    let level = standing.level;
    let ink = match level {
        Level::AllGood => palette::positive_ink(cx),
        Level::Limited | Level::VeryLimited => palette::warning_ink(cx),
        Level::AtRisk | Level::Suspended => palette::danger_ink(cx),
    };
    let at = LEVELS.iter().position(|l| *l == level).unwrap_or(0);
    let track = palette::line_strong(cx);
    let steps = ui::row().items_start().gap_1().children(LEVELS.iter().enumerate().map(|(i, step)| {
        ui::col()
            .flex_1()
            .gap_1p5()
            .child(div().h_1().w_full().rounded_full().bg(if i <= at { ink } else { track }))
            .child(ui::line(step.name()).text_size(ui::TEXT_XS).text_color(palette::muted(cx)).when(i == at, |d| d.text_color(ink).font_weight(FontWeight::SEMIBOLD)))
    }));
    let head = ui::Item::setting("account-standing", false, cx).child(ui::col().flex_1().gap_4().child(ui::settings_text(level.title(), Some(level.detail()), cx)).child(steps));
    let (active, expired) = standing.split(Utc::now());
    let mut card = ui::Card::new(cx).child(head);
    let groups = [("Active violations", "Violations affect your account status until they expire", active), ("Expired violations", "These violations no longer affect your account", expired)];
    for (title, detail, list) in groups.into_iter().filter(|(.., list)| !list.is_empty()) {
        card = card.child(ui::Item::setting(SharedString::from(title), true, cx).child(ui::settings_text(format!("{title} \u{b7} {}", list.len()), Some(detail), cx)));
        for violation in list {
            let until = violation.until.map(|t| format!("Until {}", t.with_timezone(&Local).format("%b %-d, %Y")));
            card = card.child(ui::Item::setting(SharedString::from(format!("violation-{}", violation.id)), true, cx).child(ui::settings_text(violation.about.clone(), until, cx)));
        }
    }
    let card = card.when(!standing.violations.is_empty(), |card| {
        card.child(ui::Item::setting("violations-review", true, cx).child(ui::settings_text("Think one is wrong?", Some("Ask for a review on discord.com"), cx)).child(ui::Button::new("violations-open").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Open").on_click(|_, _, cx| cx.open_url(APPEALS))))
    });
    card.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_violation_counts_until_its_end() {
        let now: DateTime<Utc> = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let day = |d| (now + chrono::Duration::days(d)).to_rfc3339();
        let body = json!({ "account_standing": { "state": 200 }, "classifications": [{ "id": "1", "description": "Spam", "max_expiration_time": day(3) }, { "id": 2, "max_expiration_time": day(-3) }], "guild_classifications": null });
        let standing = parse_standing(&body).remove(0);
        assert_eq!(standing.level, Level::Limited);
        let (active, expired) = standing.split(now);
        assert_eq!(active.iter().chain(&expired).map(|v| v.id.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    }

    #[test]
    fn nothing_against_you_is_all_good() {
        assert_eq!(parse_standing(&json!({ "account_standing": { "state": 100 }, "classifications": [] })), [Standing { level: Level::AllGood, violations: vec![] }]);
    }
}
