//! discordstatus.com: what Discord says is wrong, for the connecting screen, and the maintenance it has planned.
use std::time::Duration;

use chrono::{DateTime, Utc};
use gpui_kit::Context;
use serde_json::Value;

use crate::{Waffle, discord};

pub(crate) const PAGE: &str = "https://discordstatus.com";
const WAIT: Duration = Duration::from_secs(10);

/// An incident or a maintenance under way: its name and the latest word on it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Incident {
    pub name: String,
    pub update: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Maintenance {
    pub id: String,
    pub starts: DateTime<Utc>,
}

impl Maintenance {
    pub fn url(&self) -> String {
        format!("{PAGE}/incidents/{}", self.id)
    }
}

fn incident(body: &Value, list: &str) -> Option<Incident> {
    let first = &body[list][0];
    let update = first["incident_updates"][0]["body"].as_str().unwrap_or_default().trim().to_owned();
    Some(Incident { name: first["name"].as_str()?.to_owned(), update })
}

fn maintenance(body: &Value, now: DateTime<Utc>) -> Option<Maintenance> {
    let first = &body["scheduled_maintenances"][0];
    let starts = DateTime::parse_from_rfc3339(first["scheduled_for"].as_str()?).ok()?.with_timezone(&Utc);
    (starts > now).then_some(Maintenance { id: first["id"].as_str()?.to_owned(), starts })
}

// A public page: nothing of the account goes with the request.
async fn get(path: &'static str) -> Option<Value> {
    let fetch = async move { reqwest::Client::new().get(format!("{PAGE}/api/v2/{path}")).timeout(WAIT).send().await?.error_for_status()?.json::<Value>().await };
    discord::runtime().spawn(fetch).await.ok()?.ok()
}

/// An unresolved incident, else a maintenance under way.
pub(crate) async fn current_incident() -> Option<Incident> {
    let unresolved = get("incidents/unresolved.json").await.and_then(|b| incident(&b, "incidents"));
    match unresolved {
        Some(found) => Some(found),
        None => get("scheduled-maintenances/active.json").await.and_then(|b| incident(&b, "scheduled_maintenances")),
    }
}

impl Waffle {
    // Once a session: the planned maintenance the bar tells of, unless it was dismissed before.
    pub(crate) fn check_maintenance(&mut self, cx: &mut Context<Self>) {
        if self.notices.maintenance_asked {
            return;
        }
        self.notices.maintenance_asked = true;
        cx.spawn(async move |this, cx| {
            let Some(planned) = get("scheduled-maintenances/upcoming.json").await.and_then(|b| maintenance(&b, Utc::now())) else { return };
            this.update(cx, |this, cx| {
                if this.prefs.maintenance_seen.as_ref() != Some(&planned.id) {
                    this.notices.maintenance = Some(planned);
                    this.redraw_main(cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only a WeakEntity
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_newest_word_on_the_first_incident() {
        let body = json!({ "incidents": [{ "name": "API errors", "incident_updates": [{ "body": "We are looking into it.\n" }, { "body": "Older" }] }] });
        assert_eq!(incident(&body, "incidents"), Some(Incident { name: "API errors".into(), update: "We are looking into it.".into() }));
        assert_eq!(incident(&json!({ "incidents": [] }), "incidents"), None);
    }

    #[test]
    fn a_maintenance_counts_until_it_starts() {
        let body = json!({ "scheduled_maintenances": [{ "id": "a1", "scheduled_for": "2026-01-02T03:00:00.000Z" }] });
        let at = |t: &str| DateTime::parse_from_rfc3339(t).expect("a time").with_timezone(&Utc);
        assert_eq!(maintenance(&body, at("2026-01-01T00:00:00Z")).map(|m| m.url()), Some("https://discordstatus.com/incidents/a1".into()));
        assert_eq!(maintenance(&body, at("2026-01-02T04:00:00Z")), None);
    }
}
