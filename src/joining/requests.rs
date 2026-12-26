// Servers you've applied to join: one tile over the servers, whose menu says where each application stands.
use std::collections::{HashMap, HashSet};

use gpui_kit::{Context, MouseButton, Pixels, Point, prelude::*};
use serde_json::Value;

use super::{Call, Method};
use crate::{
    Waffle,
    icons::Glyph,
    menu::{Entry, item, label, submenu},
    ui,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    Approved,
    Rejected,
    // Begun and not sent in.
    Started,
    Submitted,
}

impl Standing {
    fn note(self) -> &'static str {
        match self {
            Standing::Approved => "Approved",
            Standing::Rejected => "Rejected",
            Standing::Started => "Not submitted",
            Standing::Submitted => "Pending",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct JoinRequest {
    pub id: String,
    pub guild_id: String,
    pub user_id: Option<String>,
    pub standing: Standing,
    pub reason: Option<String>,
    // You've been told how it ended.
    pub seen: bool,
}

impl JoinRequest {
    pub fn parse(v: &Value) -> Option<Self> {
        let text = |key: &str| v[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        Some(JoinRequest {
            id: text("join_request_id").or_else(|| text("id")).unwrap_or_default(),
            guild_id: text("guild_id")?,
            user_id: text("user_id"),
            standing: match v["application_status"].as_str()? {
                "STARTED" => Standing::Started,
                "SUBMITTED" => Standing::Submitted,
                "REJECTED" => Standing::Rejected,
                "APPROVED" => Standing::Approved,
                _ => return None,
            },
            reason: text("rejection_reason"),
            seen: !v["last_seen"].is_null(),
        })
    }

    pub fn list(v: &Value) -> Vec<Self> {
        v.as_array().into_iter().flatten().filter_map(Self::parse).filter(|r| !r.settled()).collect()
    }

    fn settled(&self) -> bool {
        self.standing == Standing::Approved && self.seen
    }
}

#[derive(Default)]
pub struct Requests {
    // Newest news first: approved, rejected, then what waits.
    pub mine: Vec<JoinRequest>,
    // The servers' names and icons, which only Discord knows until you're in.
    pub places: HashMap<String, (String, Option<String>)>, // lint-allow(unbounded-growth): one per server applied to, replaced on each fetch
    // Who applied to a server you moderate since you last looked at its applications, by server.
    pub waiting: HashMap<String, HashSet<String>>, // lint-allow(unbounded-growth): one entry per server you moderate, emptied when its page opens or a request is answered
}

impl Requests {
    pub fn set(&mut self, request: JoinRequest) {
        self.mine.retain(|r| r.guild_id != request.guild_id);
        if !request.settled() {
            self.mine.push(request);
        }
        self.mine.sort_by(|a, b| (a.standing, &a.guild_id).cmp(&(b.standing, &b.guild_id)));
    }

    pub fn drop_server(&mut self, guild_id: &str) {
        self.mine.retain(|r| r.guild_id != guild_id);
    }

    // Someone else's application came in, was answered or was withdrawn.
    fn hear(&mut self, guild_id: &str, user_id: &str, standing: Option<Standing>) {
        if standing == Some(Standing::Submitted) {
            self.waiting.entry(guild_id.to_owned()).or_default().insert(user_id.to_owned());
        } else if let Some(waiting) = self.waiting.get_mut(guild_id) {
            waiting.remove(user_id);
        }
    }

    pub fn unseen(&self, guild_id: &str) -> u32 {
        self.waiting.get(guild_id).map_or(0, |w| w.len() as u32)
    }

    fn news(&self) -> u32 {
        self.mine.iter().filter(|r| !r.seen && matches!(r.standing, Standing::Approved | Standing::Rejected)).count() as u32
    }
}

// An application of ours that was waiting, approved just now.
fn let_in(was: Option<Standing>, request: &JoinRequest) -> bool {
    was == Some(Standing::Submitted) && request.standing == Standing::Approved && !request.seen
}

// GET /users/@me/join-request-guilds.
fn places(v: &Value) -> HashMap<String, (String, Option<String>)> {
    let place = |g: &Value| {
        let id = g["id"].as_str()?;
        let icon = g["icon"].as_str().map(|hash| format!("{}/icons/{id}/{hash}.png?size=48", crate::discord::CDN));
        Some((id.to_owned(), (g["name"].as_str()?.to_owned(), icon)))
    };
    v.as_array().into_iter().flatten().filter_map(place).collect()
}

impl Waffle {
    // GUILD_JOIN_REQUEST_CREATE, _UPDATE and _DELETE. Moderators hear everyone's, which count on
    // the server's own page of them.
    pub(crate) fn on_join_request(&mut self, guild_id: &str, user_id: Option<&str>, request: Option<JoinRequest>, cx: &mut Context<Self>) {
        if let Some(id) = user_id.filter(|id| *id != self.my_id()) {
            self.join.requests.hear(guild_id, id, request.map(|r| r.standing));
            self.applications_changed(guild_id, cx);
            return;
        }
        match request {
            Some(request) => {
                if !self.join.requests.places.contains_key(guild_id) {
                    self.fetch_join_request_places(cx);
                }
                let was = self.join.requests.mine.iter().find(|r| r.guild_id == guild_id).map(|r| r.standing);
                self.join.requests.set(request.clone());
                if let_in(was, &request) {
                    self.welcome_in(request, cx);
                }
            }
            None => self.join.requests.drop_server(guild_id),
        }
        self.redraw(crate::part::Column::Nav, cx);
    }

    // Only over nothing else: with a dialog up, the rail's mark says it instead.
    fn welcome_in(&mut self, request: JoinRequest, cx: &mut Context<Self>) {
        if self.dialog_open() {
            return;
        }
        let name = self.guilds.iter().find(|g| g.id == request.guild_id).map(|g| g.name.clone()).or_else(|| self.join.requests.places.get(&request.guild_id).map(|(name, _)| name.clone()));
        let title = name.map_or_else(|| "You're in!".to_owned(), |name| format!("Welcome to {name}!"));
        self.confirm(title, "Your application to join the server has been approved.", "Go to Server", move |this, _, cx| {
            this.see_application(&request, cx);
            this.open_joined_guild(request.guild_id.clone(), cx);
        }, cx);
        self.set_dialog_plain();
        self.set_dialog_cancel("Later");
    }

    fn fetch_join_request_places(&mut self, cx: &mut Context<Self>) {
        self.server_call(Call::new(Method::GET, "/users/@me/join-request-guilds".into(), None), |this, result, _| {
            if let Ok(v) = result {
                this.join.requests.places.extend(places(&v));
            }
        }, cx);
    }

    pub(crate) fn applications_tile(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.join.requests.mine.is_empty() {
            return None;
        }
        let news = self.join.requests.news();
        let tile = crate::sidebar::rail_action("rail-applications", ui::Icon::new(Glyph::Clock), "Pending Applications", cx)
            .relative()
            .when(news > 0, |t| t.child(ui::Badge::dot().absolute().top_1p5().right_1p5()))
            .on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, _, cx| this.open_applications(e.position(), cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_applications(e.position, cx)));
        Some(ui::icon_area("rail-applications", tile))
    }

    /// Where you stand with a server you're not yet a full member of, for its hover card.
    pub(crate) fn membership_note(&self, guild: &crate::discord::Guild) -> Option<&'static str> {
        let standing = self.join.requests.mine.iter().find(|r| r.guild_id == guild.id).map(|r| r.standing);
        match standing {
            Some(Standing::Submitted) => Some("Membership In Review"),
            Some(Standing::Rejected) => Some("Membership Rejected"),
            Some(Standing::Approved) => Some("Membership Approved"),
            Some(Standing::Started) => Some("Membership Incomplete"),
            None => guild.me.pending.then_some("Membership Incomplete"),
        }
    }

    pub(crate) fn open_applications(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.join.requests.mine.iter().any(|r| !self.join.requests.places.contains_key(&r.guild_id)) {
            self.fetch_join_request_places(cx);
        }
        self.open_live_menu(at, |this, _| this.application_entries(), cx);
    }

    fn application_entries(&self) -> Vec<Entry> {
        let mut entries = vec![label("Pending Applications")];
        for request in &self.join.requests.mine {
            let known = self.join.requests.places.get(&request.guild_id);
            let (name, icon) = known.map_or(("Loading…", None), |(name, icon)| (name.as_str(), icon.clone()));
            entries.push(submenu(name.to_owned(), self.application_actions(request, name)).hint(request.standing.note()).server(icon, name.to_owned()).entry());
        }
        entries
    }

    pub(super) fn withdraw_application(&mut self, guild_id: String, cx: &mut Context<Self>) {
        let before = self.join.requests.mine.iter().find(|r| r.guild_id == guild_id).cloned();
        let gone = guild_id.clone();
        self.rest_optimistic(
            Method::DELETE,
            format!("/guilds/{guild_id}/requests/@me"),
            None,
            move |this, _| this.join.requests.drop_server(&gone),
            move |this, _| {
                if let Some(before) = before {
                    this.join.requests.set(before);
                }
            },
            cx,
        );
    }

    // An ended application's mark goes once you've dealt with it.
    fn see_application(&mut self, request: &JoinRequest, cx: &mut Context<Self>) {
        self.join.requests.set(JoinRequest { seen: true, ..request.clone() });
        self.redraw(crate::part::Column::Nav, cx);
        if request.seen || request.id.is_empty() {
            return;
        }
        // Not asked for by name, so a failure says nothing: the mark returns with the next sign-in.
        self.server_call(Call::new(Method::POST, format!("/guilds/{}/requests/{}/ack", request.guild_id, request.id), None), |_, _, _| {}, cx);
    }

    fn application_actions(&self, request: &JoinRequest, name: &str) -> Vec<Entry> {
        let (guild_id, asked, name) = (request.guild_id.clone(), request.clone(), name.to_owned());
        let mut out: Vec<Entry> = Vec::new();
        if let Some(reason) = &request.reason {
            out.push(label(format!("Reason: {reason}")));
        }
        if request.standing == Standing::Approved {
            out.push(item("Go to Server", move |this, _, cx| {
                this.see_application(&asked, cx);
                this.open_joined_guild(asked.guild_id.clone(), cx);
            }).icon(Glyph::ArrowRight).entry());
        } else {
            match request.standing {
                Standing::Rejected => out.push(item("Reapply", move |this, _, cx| {
                    this.see_application(&asked, cx);
                    this.reapply(asked.guild_id.clone(), name.clone(), cx);
                }).icon(Glyph::Pen).entry()),
                Standing::Started => out.push(item("Open Application", move |this, _, cx| this.open_application(&asked.guild_id, name.clone(), None, cx)).icon(Glyph::Pen).entry()),
                Standing::Submitted | Standing::Approved => {}
            }
            let (title, body) = match request.standing {
                Standing::Submitted => ("Withdraw Application", "If you withdraw, you can start a new application from an invite link."),
                _ => ("Discard Application", "If you discard, you can start a new application from an invite link."),
            };
            out.push(item(title, move |this, _, cx| {
                let guild_id = guild_id.clone();
                this.confirm("Are you sure?", body, title, move |this, _, cx| this.withdraw_application(guild_id.clone(), cx), cx);
            }).icon(Glyph::Trash).danger().entry());
        }
        if let Some(copy) = self.copy_id_entry("Copy Server ID", &request.guild_id) {
            out.extend([Entry::Separator, copy]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(guild: &str, status: &str) -> JoinRequest {
        JoinRequest::parse(&json!({ "join_request_id": "9", "guild_id": guild, "user_id": "1", "application_status": status, "last_seen": null })).unwrap()
    }

    #[test]
    fn news_leads_and_a_seen_approval_leaves() {
        let mut requests = Requests::default();
        for (guild, status) in [("1", "SUBMITTED"), ("2", "REJECTED"), ("3", "APPROVED"), ("4", "STARTED")] {
            requests.set(request(guild, status));
        }
        assert_eq!(requests.mine.iter().map(|r| r.guild_id.as_str()).collect::<Vec<_>>(), ["3", "2", "4", "1"]);
        assert_eq!(requests.news(), 2);
        requests.set(JoinRequest { seen: true, ..request("3", "APPROVED") });
        requests.set(JoinRequest { seen: true, ..request("2", "REJECTED") });
        assert_eq!((requests.mine.len(), requests.news()), (3, 0), "a rejection stays until it's discarded");
        requests.drop_server("1");
        assert_eq!(requests.mine.len(), 2);
    }

    #[test]
    fn others_applications_count_until_answered() {
        let mut requests = Requests::default();
        requests.hear("1", "7", Some(Standing::Started));
        assert_eq!(requests.unseen("1"), 0);
        for user in ["7", "8", "7"] {
            requests.hear("1", user, Some(Standing::Submitted));
        }
        assert_eq!((requests.unseen("1"), requests.unseen("2")), (2, 0));
        requests.hear("1", "7", Some(Standing::Approved));
        requests.hear("1", "8", None);
        assert_eq!(requests.unseen("1"), 0);
    }

    #[test]
    fn ready_leaves_out_what_is_settled_or_unknown() {
        let list = JoinRequest::list(&json!([
            { "guild_id": "1", "application_status": "APPROVED", "last_seen": "2026-01-01" },
            { "guild_id": "2", "application_status": "SUBMITTED" },
            { "guild_id": "3", "application_status": "SOMETHING_NEW" },
            { "application_status": "SUBMITTED" },
        ]));
        assert_eq!(list.iter().map(|r| r.guild_id.as_str()).collect::<Vec<_>>(), ["2"]);
    }

    #[test]
    fn only_an_application_that_was_waiting_is_welcomed() {
        let approved = request("3", "APPROVED");
        assert!(let_in(Some(Standing::Submitted), &approved));
        assert!(!let_in(None, &approved) && !let_in(Some(Standing::Approved), &approved));
        assert!(!let_in(Some(Standing::Submitted), &JoinRequest { seen: true, ..approved }));
    }
}
