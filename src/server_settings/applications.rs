// Member applications: who asked to join, what they answered, and taking or turning them down.
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    component::input::{Textarea, TextareaState},
    div, px,
};
use serde_json::{Value, json};

use super::{
    access::Page,
    api::Call,
    view::{failed, loading_rows},
};
use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::{Method, User, parse_user},
    palette,
    ui,
};

const PAGE_SIZE: usize = 25;
// Not verified: Discord's limit on a rejection's reason.
const REASON_MAX: usize = 160;
const INELIGIBLE: u64 = 150023;
const ANSWERS_HEIGHT: f32 = 360.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pile {
    #[default]
    Pending,
    Approved,
    Rejected,
}

impl Pile {
    const ALL: [Pile; 3] = [Pile::Pending, Pile::Approved, Pile::Rejected];

    fn label(self) -> &'static str {
        match self {
            Pile::Pending => "Pending",
            Pile::Approved => "Approved",
            Pile::Rejected => "Rejected",
        }
    }

    fn wire(self) -> &'static str {
        match self {
            Pile::Pending => "SUBMITTED",
            Pile::Approved => "APPROVED",
            Pile::Rejected => "REJECTED",
        }
    }

    fn none(self) -> &'static str {
        match self {
            Pile::Pending => "No applications are waiting.",
            Pile::Approved => "Nobody has been approved yet.",
            Pile::Rejected => "Nobody has been rejected.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Applicant {
    pub id: String,
    user: User,
    applied: String,
    answers: Vec<(String, String)>,
    reason: Option<String>,
    by: Option<String>,
}

// What was answered, as words: a choice comes back as its place in the list.
fn answer(field: &Value) -> String {
    match &field["response"] {
        Value::Number(n) => n.as_u64().and_then(|n| field["choices"][n as usize].as_str()).unwrap_or("No answer").to_owned(),
        Value::String(text) if !text.trim().is_empty() => text.clone(),
        _ => "No answer".into(),
    }
}

pub fn parse(v: &Value) -> Option<Applicant> {
    let at = v["created_at"].as_str().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
    Some(Applicant {
        id: v["join_request_id"].as_str().or(v["id"].as_str())?.to_owned(),
        user: v["user"].is_object().then(|| parse_user(&v["user"]))?,
        applied: at.map(|at| at.with_timezone(&chrono::Local).format("%b %-d, %Y").to_string()).unwrap_or_default(),
        answers: v["form_responses"].as_array().into_iter().flatten().filter(|f| f["field_type"] != "TERMS").map(|f| (f["label"].as_str().unwrap_or_default().to_owned(), answer(f))).collect(),
        reason: v["rejection_reason"].as_str().filter(|r| !r.is_empty()).map(str::to_owned),
        by: v["actioned_by_user"].is_object().then(|| parse_user(&v["actioned_by_user"]).name),
    })
}

pub struct Queue {
    pile: Pile,
    rows: Load<Vec<Applicant>>,
    total: usize,
    more: bool,
}

impl Default for Queue {
    fn default() -> Self {
        Queue { pile: Pile::default(), rows: Load::Loading, total: 0, more: false }
    }
}

impl Queue {
    pub fn reset(&mut self) {
        (self.rows, self.more) = (Load::Loading, false);
    }

    fn take(&mut self, result: Result<Value, String>, first: bool) {
        self.more = false;
        match result {
            Ok(v) => {
                let found: Vec<Applicant> = v["guild_join_requests"].as_array().into_iter().flatten().filter_map(parse).collect();
                match &mut self.rows {
                    Load::Ready(rows) if !first => rows.extend(found),
                    rows => *rows = Load::Ready(found),
                }
                self.total = v["total"].as_u64().map_or_else(|| self.count(), |n| n as usize);
            }
            Err(error) if first => self.rows = Load::Failed(error),
            Err(_) => {}
        }
    }

    fn count(&self) -> usize {
        if let Load::Ready(rows) = &self.rows { rows.len() } else { 0 }
    }

    fn drop_row(&mut self, id: &str) {
        if let Load::Ready(rows) = &mut self.rows {
            let before = rows.len();
            rows.retain(|r| r.id != id);
            self.total = self.total.saturating_sub(before - rows.len());
        }
    }
}

fn list_call(guild_id: &str, pile: Pile, before: Option<&str>) -> Call {
    let before = before.map(|id| format!("&before={id}")).unwrap_or_default();
    Call::new(Method::GET, format!("/guilds/{guild_id}/requests?status={}&limit={PAGE_SIZE}{before}", pile.wire()), None)
}

fn decide_call(guild_id: &str, request_id: &str, approve: bool, reason: Option<&str>) -> Call {
    let action = if approve { Pile::Approved } else { Pile::Rejected }.wire();
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/requests/{request_id}"), Some(json!({ "action": action, "rejection_reason": reason })))
}

// One application, read in full.
pub struct Review {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    applicant: Applicant,
    pile: Pile,
    rejecting: bool,
    reason: Entity<TextareaState>,
    busy: Option<&'static str>,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl Review {
    fn decide(&mut self, approve: bool, cx: &mut Context<Self>) {
        let typed = self.reason.read(cx).value().trim().to_owned();
        if !approve && typed.chars().count() > REASON_MAX {
            self.error = Some(format!("Keep it to {REASON_MAX} characters ({} now).", typed.chars().count()).into());
            return cx.notify();
        }
        (self.busy, self.error) = (Some(if approve { "Approving" } else { "Rejecting" }), None);
        let call = decide_call(&self.guild_id, &self.applicant.id, approve, (!approve && !typed.is_empty()).then_some(typed.as_str()));
        let (view, guild_id, id, name) = (cx.weak_entity(), self.guild_id.clone(), self.applicant.id.clone(), self.applicant.user.name.clone());
        self.waffle.update(cx, |this, cx| this.decide_application(call, guild_id, id, name, approve, view, cx)).ok();
        cx.notify();
    }

    fn interview(&mut self, cx: &mut Context<Self>) {
        (self.busy, self.error) = (Some("Opening"), None);
        let (view, id) = (cx.weak_entity(), self.applicant.id.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(Call::new(Method::POST, format!("/join-requests/{id}/interview"), None), move |this, result, cx| match result {
                    Ok(v) => {
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        if let Some(channel) = crate::discord::parse_dm(&v, &Value::Null) {
                            this.server_settings = None;
                            this.open_private_channel(channel, cx);
                        }
                    }
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (None, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ApplicationReview");
        let user = &self.applicant.user;
        if self.rejecting {
            let focus = self.reason.read(cx).focus_handle(cx);
            let field = ui::Textarea::new("application-reason", Textarea::new(&self.reason).appearance(false).px_0().text_size(ui::TEXT_SM), &focus);
            return ui::col()
                .gap_4()
                .child(admin_dialog::head(format!("Reject {}'s application?", user.name), "They'll see your reason.", cx))
                .child(ui::Field::new("Reason", cx).child(field))
                .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
                .child(admin_dialog::actions(&self.waffle, "Reject", ui::ButtonVariant::Destructive, true, self.busy, |v: &mut Self, _, cx| v.decide(false, cx), cx));
        }
        let answers = self.applicant.answers.iter().map(|(asked, said)| {
            ui::col().gap_1().child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(asked.clone())).child(div().line_height(ui::LINE_SM).text_color(palette::text(cx)).child(said.clone()))
        });
        let list = ui::col().id("application-answers").gap_4().max_h(px(ANSWERS_HEIGHT)).children(answers);
        let busy = self.busy.is_some();
        let buttons = (self.pile == Pile::Pending).then(|| {
            ui::DialogFooter::new()
                .child(ui::Button::new("application-interview").variant(ui::ButtonVariant::Ghost).disabled(busy).child("Interview").on_click(cx.listener(|this, _, _, cx| this.interview(cx))))
                .child(ui::Button::new("application-reject").variant(ui::ButtonVariant::Secondary).disabled(busy).child("Reject").on_click(cx.listener(|this, _, _, cx| {
                    this.rejecting = true;
                    cx.notify();
                })))
                .child(ui::Button::new("application-approve").disabled(busy).loading(self.busy).child("Approve").on_click(cx.listener(|this, _, _, cx| this.decide(true, cx))))
        });
        let who = ui::row().gap_3().child(ui::Avatar::new(user.avatar.clone(), ui::AVATAR_XL).flex_none()).child(admin_dialog::head(format!("{}'s application", user.name), format!("Applied {}", self.applicant.applied), cx).flex_1());
        let ended = self.applicant.by.as_ref().map(|by| ui::settings_caption(format!("{} by {by}", self.pile.label()), cx));
        let reason = self.applicant.reason.as_ref().map(|r| ui::settings_caption(format!("Reason: {r}"), cx));
        ui::col()
            .gap_4()
            .child(who)
            .child(ui::ScrollArea::faded(list, &self.scroll, palette::surface(palette::Level::Overlay, cx)))
            .children(ended)
            .children(reason)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .children(buttons)
    }
}

impl Waffle {
    pub(super) fn load_applications(&mut self, first: bool, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_mut() else { return };
        let queue = &mut view.lists.applications;
        let last = match &queue.rows {
            Load::Ready(rows) if !first => rows.last().map(|r| r.id.clone()),
            _ => None,
        };
        let pile = queue.pile;
        queue.more = !first;
        let call = list_call(&view.guild_id, pile, last.as_deref());
        self.settings_call(call, move |this, result, _| {
            if let Some(queue) = this.lists().map(|l| &mut l.applications).filter(|q| q.pile == pile) {
                queue.take(result, first);
            }
        }, cx);
    }

    pub(super) fn ss_applications_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let queue = &view.lists.applications;
        let at = Pile::ALL.iter().position(|p| *p == queue.pile).unwrap_or_default();
        let this = cx.weak_entity();
        let piles = ui::ToggleGroup::new("ss-applications-pile").items(&Pile::ALL.map(|p| ui::Tab::new(p.label()))).value(at).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| this.pick_pile(Pile::ALL[i.min(Pile::ALL.len() - 1)], cx)).ok();
        });
        let mut out = vec![piles.into_any_element()];
        let rows = match &queue.rows {
            Load::Loading => {
                out.push(loading_rows());
                return out;
            }
            Load::Failed(error) => {
                out.push(failed("Couldn't load applications", error, cx));
                return out;
            }
            Load::Ready(rows) => rows,
        };
        if rows.is_empty() {
            out.push(ui::Empty::new("ss-applications-none", crate::mascot::Mood::Idle, "Member applications", queue.pile.none(), cx).into_any_element());
            return out;
        }
        let items: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let id = a.id.clone();
                let row = ui::Item::setting(SharedString::from(format!("ss-application-{id}")), i > 0, cx)
                    .child(ui::Avatar::new(a.user.avatar.clone(), ui::AVATAR_MD).flex_none())
                    .child(ui::settings_text(a.user.name.clone(), Some(a.reason.clone().map_or_else(|| format!("Applied {}", a.applied), |r| format!("Reason: {r}"))), cx));
                ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, window, cx| this.review_application(&id, window, cx))).into_any_element()
            })
            .collect();
        let more = (rows.len() < queue.total).then(|| ui::Button::new("ss-applications-more").variant(ui::ButtonVariant::Secondary).loading(queue.more.then_some("Loading")).disabled(queue.more).child("Load more").on_click(cx.listener(|this, _, _, cx| {
            this.load_applications(false, cx);
            cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        })));
        let title = format!("{} - ({})", queue.pile.label(), queue.total.max(rows.len()));
        out.push(ui::settings_group(title, cx).child(ui::Card::new(cx).children(items)).children(more).into_any_element());
        out
    }

    fn pick_pile(&mut self, pile: Pile, cx: &mut Context<Self>) {
        let Some(queue) = self.lists().map(|l| &mut l.applications).filter(|q| q.pile != pile) else { return };
        (queue.pile, queue.total) = (pile, 0);
        queue.reset();
        self.load_applications(true, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn review_application(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_ref() else { return };
        let queue = &view.lists.applications;
        let Load::Ready(rows) = &queue.rows else { return };
        let Some(applicant) = rows.iter().find(|r| r.id == id).cloned() else { return };
        let (waffle, guild_id, pile) = (cx.weak_entity(), view.guild_id.clone(), queue.pile);
        let reason = cx.new(|cx| TextareaState::new(window, cx).placeholder("Optional").auto_grow(2, 6));
        let review = cx.new(|_| Review { waffle, guild_id, applicant, pile, rejecting: false, reason, busy: None, error: None, scroll: ScrollHandle::new() });
        self.open_admin_dialog(review, ui::DIALOG_MD, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn decide_application(&mut self, call: Call, guild_id: String, id: String, name: String, approve: bool, view: WeakEntity<Review>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = call.send_coded(&client).await;
            this.update(cx, |this, cx| match result {
                Ok(_) => {
                    if view.upgrade().is_some() {
                        this.close_admin_dialog(cx);
                    }
                    if let Some(settings) = this.server_settings.as_mut().filter(|v| v.guild_id == guild_id) {
                        settings.lists.applications.drop_row(&id);
                    }
                    this.show_toast(if approve { format!("{name} can join now") } else { format!("Rejected {name}'s application") }, cx);
                    cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
                }
                Err(error) => {
                    let said = if error.code == Some(INELIGIBLE) { "The user is not eligible to join this server.".to_owned() } else { error.text };
                    admin_dialog::refused(&view, said, |v, error| (v.busy, v.error) = (None, Some(error)), this, cx);
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when its one request answers, and holds only weak handles
        .detach();
    }

    // Someone applied, or another moderator answered: the open list asks again.
    pub(crate) fn applications_changed(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_ref().filter(|v| v.guild_id == guild_id) else { return };
        let loaded = view.loaded.contains(&Page::Applications);
        if view.page == Page::Applications {
            self.join.requests.waiting.remove(guild_id);
        }
        if loaded {
            self.reload_server_page(Page::Applications, cx);
        }
        cx.notify(); // lint-allow(global-notify): the server settings window, whose nav counts them, is built by the root render over the columns
    }
}

pub fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    let one = |id: &str, name: &str, how: u64| json!({ "join_request_id": id, "created_at": "2026-12-20T10:00:00Z", "user": { "id": id, "username": name }, "form_responses": [
        { "field_type": "TEXT_INPUT", "label": "What should we call you?", "response": name },
        { "field_type": "MULTIPLE_CHOICE", "label": "How did you find us?", "choices": ["A friend", "Server Discovery"], "response": how },
        { "field_type": "PARAGRAPH", "label": "What are you building?", "response": "A small synth that runs in a terminal, mostly to learn how audio threads behave." },
    ] });
    let Some(lists) = waffle.lists() else { return };
    lists.applications.take(Ok(json!({ "total": 41, "guild_join_requests": [one("71", "wren", 0), one("72", "marlow-who-has-a-very-long-display-name-indeed", 1), one("73", "juniper", 1)] })), true);
    if scene == "server-settings-applications-new" {
        if let Some(guild_id) = waffle.server_settings.as_ref().map(|v| v.guild_id.clone()) {
            waffle.join.requests.waiting.insert(guild_id, ["71", "72", "73"].map(str::to_owned).into());
        }
        waffle.open_server_page(Page::Profile, cx);
    }
    if scene == "server-settings-application" {
        waffle.review_application("71", window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str) -> Value {
        json!({ "join_request_id": id, "user": { "id": "4", "username": "wren" }, "created_at": "2026-12-20T10:00:00Z", "form_responses": [
            { "field_type": "TERMS", "label": "Rules", "response": true },
            { "field_type": "MULTIPLE_CHOICE", "label": "How", "choices": ["a", "b"], "response": 1 },
            { "field_type": "TEXT_INPUT", "label": "Name", "response": " " },
        ] })
    }

    #[test]
    fn answers_read_as_words_without_the_rules() {
        let a = parse(&request("1")).expect("an application");
        assert_eq!(a.answers, [("How".to_owned(), "b".to_owned()), ("Name".to_owned(), "No answer".to_owned())]);
    }

    #[test]
    fn a_next_page_adds_and_a_decision_removes() {
        let mut queue = Queue::default();
        queue.take(Ok(json!({ "total": 3, "guild_join_requests": [request("3"), request("2")] })), true);
        queue.take(Ok(json!({ "total": 3, "guild_join_requests": [request("1")] })), false);
        assert_eq!((queue.count(), queue.total), (3, 3));
        queue.drop_row("2");
        assert_eq!((queue.count(), queue.total), (2, 2));
        queue.take(Err("no".into()), false);
        assert_eq!(queue.count(), 2, "a failed next page keeps what was loaded");
    }

    #[test]
    fn a_rejection_carries_its_reason() {
        assert_eq!(decide_call("9", "1", false, Some("Full")), Call::new(Method::PATCH, "/guilds/9/requests/1".into(), Some(json!({ "action": "REJECTED", "rejection_reason": "Full" }))));
        assert_eq!(decide_call("9", "1", true, None).body, Some(json!({ "action": "APPROVED", "rejection_reason": null })));
    }
}
