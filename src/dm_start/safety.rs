// Discord's safety alerts over a DM: an unwanted message, a conversation that may not be safe, a stolen account.
use chrono::{DateTime, Utc};
use gpui_kit::{AnyElement, Context, div, prelude::*};
use serde_json::json;

use crate::{
    Waffle,
    discord::{Channel, Method, Relation, SafetyWarning},
    icons::Glyph,
    ui::prelude::*,
};

const SCAMS: &str = "https://discord.com/safety/understanding-and-avoiding-common-scams";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Risk {
    Stranger,
    Unsafe,
    StolenAccount,
}

impl Risk {
    fn of(kind: u64) -> Option<Self> {
        match kind {
            1 => Some(Risk::Stranger),
            2 | 3 => Some(Risk::Unsafe),
            4 => Some(Risk::StolenAccount),
            _ => None,
        }
    }

    fn words(self) -> (&'static str, &'static str) {
        match self {
            Risk::Stranger => ("Unwanted message?", "If you don't want to chat with this person, you can block or mute them."),
            Risk::Unsafe => ("It looks like this conversation may not be safe", "Take action to protect yourself."),
            Risk::StolenAccount => ("Watch out for stolen accounts", "Unexpected asks with unusual urgency may be a sign of a stolen account. Stay vigilant!"),
        }
    }
}

// The one alert to show: still open, not run out, the gravest first. Discord warns of strangers only on a minor's
// account.
fn alert(warnings: &[SafetyWarning], minor: bool, now: DateTime<Utc>) -> Option<(&SafetyWarning, Risk)> {
    let current = |w: &&SafetyWarning| !w.dismissed && w.expiry.as_deref().and_then(|at| DateTime::parse_from_rfc3339(at).ok()).is_none_or(|at| at > now);
    let risks = warnings.iter().filter(current).filter_map(|w| Some((w, Risk::of(w.kind)?)));
    risks.filter(|(_, risk)| minor || *risk != Risk::Stranger).max_by_key(|(_, risk)| match risk {
        Risk::Unsafe => 2,
        Risk::Stranger => 1,
        Risk::StolenAccount => 0,
    })
}

impl Waffle {
    pub(crate) fn dm_safety_alert(&self, channel: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        let person = channel.recipient.clone().filter(|_| !channel.is_request())?;
        if self.account_settings.pick(crate::settings::proto::picks::Pick::DmSafetyAlerts) == 0 || self.relation(&person.id) == Some(Relation::Blocked) {
            return None;
        }
        let (warning, risk) = alert(&channel.props.safety_warnings, self.my_account.nsfw_allowed == Some(false), Utc::now())?;
        let (title, body) = risk.words();
        let button = |id: &'static str, label: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(label);
        let mute = |cx: &mut Context<Self>| {
            let (dm, warning) = (channel.clone(), warning.id.clone());
            button("dm-safety-mute", "Mute").on_click(cx.listener(move |this, _, _, cx| {
                if !this.settings_for("@me").channel_muted(&dm.id) {
                    this.toggle_dm_mute(&dm, cx);
                }
                this.dismiss_safety_warning(&dm.id, &warning, cx);
            }))
        };
        let first = match risk {
            Risk::Stranger | Risk::Unsafe => button("dm-safety-block", "Block").variant(ui::ButtonVariant::Destructive).on_click(cx.listener(move |this, _, _, cx| this.ask_block(person.clone(), cx))),
            Risk::StolenAccount => button("dm-safety-scams", "Learn more about common scams").on_click(|_, _, cx| crate::link_preview::open_web(SCAMS, cx)),
        };
        let mute = (risk != Risk::Unsafe).then(|| mute(cx));
        let (dm, id) = (channel.id.clone(), warning.id.clone());
        let dismiss = button("dm-safety-dismiss", "Dismiss").variant(ui::ButtonVariant::Ghost).on_click(cx.listener(move |this, _, _, cx| this.dismiss_safety_warning(&dm, &id, cx)));
        let actions = ui::row().pt_2().flex_wrap().gap_2().child(first).children(mute).child(dismiss);
        let card = ui::Alert::with_actions(ui::Notice::Warning, Glyph::Shield, title, body, actions, cx);
        Some(div().flex_none().px_4().pt_4().child(card).into_any_element())
    }

    fn dismiss_safety_warning(&mut self, channel_id: &str, warning: &str, cx: &mut Context<Self>) {
        let mark = |channel: String, warning: String, dismissed: bool| {
            move |this: &mut Waffle, _: &mut Context<Self>| {
                for dm in this.dms.iter_mut().chain(&mut this.channel).filter(|d| d.id == channel) {
                    for w in dm.props.safety_warnings.iter_mut().filter(|w| w.id == warning) {
                        w.dismissed = dismissed;
                    }
                }
            }
        };
        let (apply, revert) = (mark(channel_id.to_owned(), warning.to_owned(), true), mark(channel_id.to_owned(), warning.to_owned(), false));
        self.rest_optimistic(Method::POST, format!("/channels/{channel_id}/safety-warnings/ack"), Some(json!({ "warning_ids": [warning] })), apply, revert, cx);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_dm_safety(&mut self, kind: u64) {
        let warning = SafetyWarning { id: "1".into(), kind, ..Default::default() };
        if let Some(channel) = &mut self.channel {
            channel.props.safety_warnings = vec![warning];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(id: &str, kind: u64) -> SafetyWarning {
        SafetyWarning { id: id.into(), kind, ..Default::default() }
    }

    #[test]
    fn only_an_open_alert_shows_and_the_gravest_first() {
        let now = DateTime::parse_from_rfc3339("2026-12-25T09:00:00Z").unwrap().to_utc();
        let shown = |warnings: &[SafetyWarning], minor| alert(warnings, minor, now).map(|(w, _)| w.id.clone());
        assert_eq!(shown(&[warning("a", 4), warning("b", 3)], false).as_deref(), Some("b"));
        assert_eq!(shown(&[SafetyWarning { dismissed: true, ..warning("a", 3) }], false), None);
        let until = |at: &str| SafetyWarning { expiry: Some(at.into()), ..warning("a", 4) };
        assert_eq!(shown(&[until("2026-12-25T08:59:00Z")], false), None);
        assert_eq!(shown(&[until("2026-12-25T09:01:00Z")], false).as_deref(), Some("a"));
        assert_eq!(shown(&[warning("a", 9)], true), None, "a kind Discord adds later");
    }

    #[test]
    fn strangers_are_a_minors_alert() {
        assert!(alert(&[warning("a", 1)], false, Utc::now()).is_none());
        assert!(alert(&[warning("a", 1)], true, Utc::now()).is_some());
    }
}
