// A Community server's moderators during a raid: Security Actions (pausing invites and DMs between members for
// a while) and Report a Raid. Discord keeps both pauses in the server's `incidents_data`, and its route
// replaces the two together, so every call here carries the one that isn't being changed.
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement, Render, SharedString, Styled, WeakEntity, Window, div, StatefulInteractiveElement};
use serde_json::{Value, json};

use crate::{
    Waffle, admin_dialog,
    discord::{Guild, Method, perm},
    palette,
    server_settings::api::Call,
    ui,
};

// How long Discord calls activity unusual after it saw it.
const ALERT_LASTS: i64 = 2;
const RAID_HELP: &str = "https://support.discord.com/hc/en-us/articles/10989121220631";
const HOURS: [u8; 6] = [1, 2, 4, 6, 12, 24];
const DEFAULT_HOURS: u8 = 2;
const INVITES_DISABLED: &str = "INVITES_DISABLED";
const RAID_SIGNS: [&str; 5] = ["Spamming DMs", "Spamming mentions", "Spamming channels", "Changing server and channel settings", "Nothing yet, but suspicious new members"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Incidents {
    pub invites_until: Option<DateTime<Utc>>,
    pub dms_until: Option<DateTime<Utc>>,
    pub raid_at: Option<DateTime<Utc>>,
    pub dm_spam_at: Option<DateTime<Utc>>,
}

impl Incidents {
    pub fn parse(v: &Value) -> Self {
        let time = |key: &str| v[key].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc));
        Incidents { invites_until: time("invites_disabled_until"), dms_until: time("dms_disabled_until"), raid_at: time("raid_detected_at"), dm_spam_at: time("dm_spam_detected_at") }
    }

    pub fn invites_paused(&self, now: DateTime<Utc>) -> bool {
        self.invites_until.is_some_and(|t| t > now)
    }

    pub fn dms_paused(&self, now: DateTime<Utc>) -> bool {
        self.dms_until.is_some_and(|t| t > now)
    }

    pub fn joins_unusual(&self, now: DateTime<Utc>) -> bool {
        self.raid_at.is_some_and(|t| t + Duration::hours(ALERT_LASTS) > now)
    }

    pub fn dms_unusual(&self, now: DateTime<Utc>) -> bool {
        self.dm_spam_at.is_some_and(|t| t + Duration::hours(ALERT_LASTS) > now)
    }

    pub fn any_paused(&self, now: DateTime<Utc>) -> bool {
        self.invites_paused(now) || self.dms_paused(now)
    }
}

impl Incidents {
    // When what is paused resumes ("12/25, 9:00 PM"), or None once it all has.
    pub fn ends(&self, now: DateTime<Utc>) -> Option<String> {
        let until = self.dms_until.filter(|t| *t > now).or(self.invites_until.filter(|t| *t > now))?.with_timezone(&chrono::Local);
        Some(until.format(&format!("%m/%d, {}", crate::chat::time_format(false))).to_string())
    }

    pub fn paused_title(&self, now: DateTime<Utc>) -> Option<&'static str> {
        Some(match (self.dms_paused(now), self.invites_paused(now)) {
            (true, true) => "Direct messages and invites are paused",
            (true, false) => "Direct messages are paused",
            (false, true) => "Invites are paused",
            (false, false) => return None,
        })
    }
}

// Who gets Security Actions, and is told while they run.
// Not verified: Discord's exact permission for Security Actions; this takes the same set as Report Raid.
pub fn can_secure(guild: &Guild, me: &str) -> bool {
    guild.can(me, perm::BAN_MEMBERS | perm::KICK_MEMBERS | perm::MODERATE_MEMBERS | perm::MANAGE_GUILD)
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

// Both pauses as they should stand, `hours` the length picked for them when one was.
pub fn incident_actions(guild_id: &str, invites: Option<DateTime<Utc>>, dms: Option<DateTime<Utc>>, hours: Option<u8>) -> Call {
    let body = json!({ "invites_disabled_until": invites.map(iso), "dms_disabled_until": dms.map(iso), "lockdown_duration_hours": hours });
    Call::new(Method::PUT, format!("/guilds/{guild_id}/incident-actions"), Some(body))
}

// Pausing or resuming invites alone: a DM pause still running is sent back as it stands.
pub fn pause_invites(guild_id: &str, now: DateTime<Utc>, current: &Incidents, hours: Option<u8>) -> Call {
    let dms = current.dms_until.filter(|t| *t > now);
    incident_actions(guild_id, hours.map(|h| now + Duration::hours(h.into())), dms, hours)
}

// What Save sends. A length picked now restarts every pause that is on; with none picked, a pause already
// running keeps its end and a new one ends with it.
fn plan(before: &Incidents, invites: bool, dms: bool, hours: Option<u8>, now: DateTime<Utc>) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>, Option<u8>) {
    let running = [before.invites_until, before.dms_until].map(|t| t.filter(|t| *t > now));
    let picked = hours.or(running.iter().all(Option::is_none).then_some(DEFAULT_HOURS));
    let fresh = picked.map(|h| now + Duration::hours(h.into()));
    let shared = running.into_iter().flatten().max();
    let end = |on: bool, own: Option<DateTime<Utc>>| on.then(|| fresh.or(own).or(shared)).flatten();
    let (invites_end, dms_end) = (end(invites, running[0]), end(dms, running[1]));
    (invites_end, dms_end, picked.filter(|_| invites || dms))
}

fn changed(before: &Incidents, invites: bool, dms: bool, hours: Option<u8>, now: DateTime<Utc>) -> bool {
    invites != before.invites_paused(now) || dms != before.dms_paused(now) || (hours.is_some() && (invites || dms))
}

// How a raid was settled: the reason sent, its choice, and what the alert's button reads after.
pub static RESOLUTIONS: [(&str, &str, &str); 4] = [
    ("LEGITIMATE_ACTIVITY", "Increased activity from normal members. No action needed.", "Resolved: No action"),
    ("DM_SPAM", "DM spam. Spammers were removed.", "Resolved: DM spam"),
    ("JOIN_RAID", "Join raid. Raiders were removed.", "Resolved: Join raid"),
    ("OTHER", "Other", "Resolved: Other"),
];

// Tells Discord how a raid was settled, on its alert when there is one to mark.
pub fn resolve_alert(guild_id: &str, message_id: Option<&str>, reason: &str) -> Call {
    let mut body = json!({ "reason": reason });
    if let Some(id) = message_id {
        body["alert_message_id"] = json!(id);
    }
    Call::new(Method::POST, format!("/guilds/{guild_id}/auto-moderation/false-alarm"), Some(body))
}

fn hours_label(hours: u8) -> String {
    if hours == 1 { "1 hour".into() } else { format!("{hours} hours") }
}

// Whether the server has somewhere for Discord to answer a raid report, about activity Discord hasn't flagged itself.
pub fn can_report_raid(guild: &Guild, now: DateTime<Utc>) -> bool {
    let flagged = guild.incidents.joins_unusual(now) || guild.incidents.dms_unusual(now);
    !flagged && (guild.safety_alerts_channel_id.is_some() || guild.public_updates_channel_id.is_some())
}

struct SecurityActions {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    before: Incidents,
    // The server turned invites off for good, which a pause can't change.
    invites_off: bool,
    invites: bool,
    dms: bool,
    hours: Option<u8>,
    choosing: bool,
    busy: bool,
    error: Option<SharedString>,
}

impl SecurityActions {
    fn save(&mut self, cx: &mut Context<Self>) {
        let now = Utc::now();
        let (invites, dms, hours) = plan(&self.before, self.invites, self.dms, self.hours, now);
        let call = incident_actions(&self.guild_id, invites, dms, hours);
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (view, guild_id) = (cx.weak_entity(), self.guild_id.clone());
        self.waffle
            .update(cx, |this, cx| {
                let sent = Incidents { invites_until: invites, dms_until: dms, ..this.incidents(&guild_id) };
                let lifted = this.incidents(&guild_id).any_paused(now) && !sent.any_paused(now);
                this.server_call(call, move |this, result, cx| match result {
                    Ok(body) => {
                        this.incidents_changed(&guild_id, if body["invites_disabled_until"].is_string() || body["dms_disabled_until"].is_string() { Incidents::parse(&body) } else { sent });
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                            if lifted {
                                this.open_resolve(guild_id.clone(), cx);
                            }
                        }
                        this.show_toast(if sent.any_paused(Utc::now()) { "Security actions are on" } else { "Security actions are off" }, cx);
                    }
                    Err(error) => {
                        let shown = view.update(cx, |form, cx| {
                            (form.busy, form.error) = (false, Some(error.clone().into()));
                            cx.notify(); // lint-allow(waffle-notify): notifies the dialog's own entity, not Waffle
                        });
                        if shown.is_err() {
                            this.show_toast(error, cx);
                        }
                    }
                }, cx);
            })
            .ok();
    }
}

impl Render for SecurityActions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("SecurityActions");
        let now = Utc::now();
        let running = self.before.any_paused(now);
        let options: Vec<(String, String)> = HOURS.iter().map(|h| (h.to_string(), hours_label(*h))).collect();
        let chosen = self.hours.or((!running).then_some(DEFAULT_HOURS)).map(|h| h.to_string()).unwrap_or_default();
        let time = admin_dialog::select("security-hours", &options, &chosen, "Select a time", self.choosing, |v: &mut Self, open| v.choosing = open, |v, id, _| v.hours = id.parse().ok(), cx);
        let locked = self.invites_off.then_some("Invites to this server are currently permanently disabled.");
        let invites = admin_dialog::switch_row("security-invites", "Pause Invites", "Temporarily stop new members from joining this server via invite or vanity links.", self.invites || self.invites_off, locked, |v: &mut Self| v.invites = !v.invites, cx);
        let dms = admin_dialog::switch_row(
            "security-dms",
            "Pause DMs",
            "Temporarily stop new direct messages from being sent between members in your server. Friends can still DM each other, moderators can still DM members, and your Apps can still DM members.",
            self.dms,
            None,
            |v: &mut Self| v.dms = !v.dms,
            cx,
        );
        let ready = changed(&self.before, self.invites, self.dms, self.hours, now);
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Security Actions", "", cx))
            .child(time)
            .child(invites)
            .child(dms)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Save", ui::ButtonVariant::Default, ready, self.busy.then_some("Saving"), |v: &mut Self, _, cx| v.save(cx), cx))
    }
}

// Asked once the last pause is lifted: what the trouble turned out to be.
struct Resolve {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    picked: Option<usize>,
    busy: bool,
    error: Option<SharedString>,
}

impl Resolve {
    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some((reason, ..)) = self.picked.and_then(|i| RESOLUTIONS.get(i)) else { return };
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (call, view) = (resolve_alert(&self.guild_id, None, reason), cx.weak_entity());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                    }
                    Err(error) => admin_dialog::refused(&view, error, |form, error| (form.busy, form.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
    }
}

impl Render for Resolve {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ResolveAlert");
        let rows: Vec<_> = RESOLUTIONS
            .iter()
            .enumerate()
            .map(|(i, (_, label, _))| {
                ui::DropdownMenuItem::new(("resolve", i), cx).child(ui::RadioGroupItem::mark(self.picked == Some(i))).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(*label)).on_click(cx.listener(move |this, _, _, cx| {
                    this.picked = Some(i);
                    cx.notify();
                }))
            })
            .collect();
        ui::col()
            .gap_4()
            .child(admin_dialog::head("What happened?", "Let your mods know how this alert was resolved. Discord will use your response to improve our alerts and tools.", cx))
            .child(ui::col().children(rows))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Mark as resolved", ui::ButtonVariant::Default, self.picked.is_some(), self.busy.then_some("Saving"), |v: &mut Self, _, cx| v.submit(cx), cx))
    }
}

struct ReportRaid {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    // Discord counts these for itself; the report carries none of them.
    signs: [bool; RAID_SIGNS.len()],
    busy: bool,
    error: Option<SharedString>,
}

impl ReportRaid {
    fn submit(&mut self, cx: &mut Context<Self>) {
        (self.busy, self.error) = (true, None);
        cx.notify();
        let call = Call::new(Method::POST, format!("/guilds/{}/auto-moderation/report-raid", self.guild_id), Some(json!({})));
        let view = cx.weak_entity();
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        this.show_toast("Raid reported", cx);
                    }
                    Err(error) => {
                        let shown = view.update(cx, |form, cx| {
                            (form.busy, form.error) = (false, Some(error.clone().into()));
                            cx.notify(); // lint-allow(waffle-notify): notifies the dialog's own entity, not Waffle
                        });
                        if shown.is_err() {
                            this.show_toast(error, cx);
                        }
                    }
                }, cx);
            })
            .ok();
    }
}

impl Render for ReportRaid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ReportRaid");
        let rows: Vec<_> = RAID_SIGNS
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let on = if self.signs[i] { ui::Check::On } else { ui::Check::Off };
                ui::DropdownMenuItem::new(("raid-sign", i), cx).child(ui::Checkbox::mark(on)).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(*label)).on_click(cx.listener(move |this, _, _, cx| {
                    this.signs[i] = !this.signs[i];
                    cx.notify();
                }))
            })
            .collect();
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Report a Raid", "Which behavior best describes how this raid is currently disrupting your server?", cx))
            .child(ui::row().child(ui::Button::new("raid-help").variant(ui::ButtonVariant::Link).child("Learn more about raids").on_click(|_, _, cx| cx.open_url(RAID_HELP))))
            .child(ui::col().children(rows))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Submit", ui::ButtonVariant::Default, self.signs.contains(&true), self.busy.then_some("Submitting"), |v: &mut Self, _, cx| v.submit(cx), cx))
    }
}

impl Waffle {
    pub(crate) fn incidents(&self, guild_id: &str) -> Incidents {
        self.guilds.iter().find(|g| g.id == guild_id).map(|g| g.incidents).unwrap_or_default()
    }

    pub(crate) fn incidents_changed(&mut self, guild_id: &str, incidents: Incidents) {
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
            guild.incidents = incidents;
        }
    }

    pub(crate) fn open_security_actions(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let (before, invites_off, now) = (guild.incidents, guild.has_feature(INVITES_DISABLED), Utc::now());
        let waffle = cx.weak_entity();
        let view = cx.new(|_| SecurityActions { waffle, guild_id, before, invites_off, invites: before.invites_paused(now), dms: before.dms_paused(now), hours: None, choosing: false, busy: false, error: None });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    pub(crate) fn open_resolve(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let view = cx.new(|_| Resolve { waffle, guild_id, picked: None, busy: false, error: None });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    pub(crate) fn open_report_raid(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let view = cx.new(|_| ReportRaid { waffle, guild_id, signs: Default::default(), busy: false, error: None });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).expect("a valid time") + Duration::hours(hours)
    }

    #[test]
    fn paused_only_while_the_end_is_ahead() {
        let i = Incidents::parse(&json!({ "invites_disabled_until": iso(at(1)), "dms_disabled_until": null }));
        assert!(i.invites_paused(at(0)) && !i.dms_paused(at(0)));
        assert!(!i.any_paused(at(1)));
        assert_eq!((i.paused_title(at(0)), i.ends(at(1))), (Some("Invites are paused"), None));
        assert_eq!(Incidents::parse(&Value::Null), Incidents::default());
    }

    #[test]
    fn pausing_invites_keeps_a_running_dm_pause() {
        let current = Incidents { dms_until: Some(at(3)), ..Default::default() };
        let body = pause_invites("1", at(0), &current, Some(24)).body.unwrap();
        assert_eq!(body, json!({ "invites_disabled_until": iso(at(24)), "dms_disabled_until": iso(at(3)), "lockdown_duration_hours": 24 }));
        let body = pause_invites("1", at(5), &current, None).body.unwrap();
        assert_eq!(body, json!({ "invites_disabled_until": null, "dms_disabled_until": null, "lockdown_duration_hours": null }));
    }

    #[test]
    fn save_plans_both_pauses() {
        let idle = Incidents::default();
        assert_eq!(plan(&idle, true, false, None, at(0)), (Some(at(2)), None, Some(2)), "two hours unless picked");
        assert_eq!(plan(&idle, true, true, Some(6), at(0)), (Some(at(6)), Some(at(6)), Some(6)));
        let running = Incidents { invites_until: Some(at(4)), ..idle };
        assert_eq!(plan(&running, true, true, None, at(0)), (Some(at(4)), Some(at(4)), None), "a new pause joins the running one");
        assert_eq!(plan(&running, false, false, None, at(0)), (None, None, None));
    }

    #[test]
    fn a_resolution_names_its_alert_only_when_it_has_one() {
        assert_eq!(resolve_alert("1", Some("9"), "DM_SPAM").body.unwrap(), json!({ "alert_message_id": "9", "reason": "DM_SPAM" }));
        assert_eq!(resolve_alert("1", None, "OTHER").body.unwrap(), json!({ "reason": "OTHER" }));
    }

    #[test]
    fn a_flagged_raid_needs_no_report() {
        let guild = |raid_at| Guild { public_updates_channel_id: Some("1".into()), incidents: Incidents { raid_at, ..Default::default() }, ..Default::default() };
        assert!(can_report_raid(&guild(None), at(0)));
        assert!(!can_report_raid(&guild(Some(at(0))), at(1)));
        assert!(can_report_raid(&guild(Some(at(0))), at(2)), "an alert passes");
        assert!(!can_report_raid(&Guild::default(), at(0)));
    }

    #[test]
    fn save_waits_for_a_change() {
        let running = Incidents { dms_until: Some(at(4)), ..Default::default() };
        assert!(!changed(&running, false, true, None, at(0)));
        assert!(changed(&running, false, true, Some(1), at(0)));
        assert!(changed(&running, false, false, None, at(0)));
        assert!(!changed(&Incidents::default(), false, false, Some(4), at(0)), "a length alone pauses nothing");
    }
}
