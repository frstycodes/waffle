// Applying to a server that asks questions first: its form, answered here, and what happens to it afterwards.
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    component::input::{Input, InputState, Textarea, TextareaState},
    div, px,
};
use serde_json::{Value, json};

use super::{Form, api, features, requests::{JoinRequest, Standing}};
use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    icons::Glyph,
    palette,
    ui::{self, Notice},
};

const FORM_HEIGHT: f32 = 420.;

enum Answer {
    Rules(bool),
    Short(Entity<InputState>),
    Long(Entity<TextareaState>),
    Choice(Option<usize>),
    // Whether the account has a verified email or phone: nothing to type, but it counts as the answer.
    Account(bool),
    Unknown,
}

pub struct Application {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    name: String,
    invite: Option<String>,
    form: Load<Form>,
    answers: Vec<Answer>,
    // Submit was pressed with something required left out.
    nudged: bool,
    busy: bool,
    sent: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl Answer {
    fn of(field: &Value, verified: bool, window: &mut Window, cx: &mut Context<Application>) -> Self {
        let hint = field["placeholder"].as_str().filter(|p| !p.is_empty()).unwrap_or("Enter your answer").to_owned();
        match field["field_type"].as_str().unwrap_or_default() {
            "TERMS" => Answer::Rules(false),
            "TEXT_INPUT" => Answer::Short(cx.new(|cx| InputState::new(window, cx).placeholder(hint))),
            "PARAGRAPH" => Answer::Long(cx.new(|cx| TextareaState::new(window, cx).placeholder(hint).auto_grow(3, 8))),
            "MULTIPLE_CHOICE" => Answer::Choice(None),
            "VERIFICATION" => Answer::Account(verified),
            _ => Answer::Unknown,
        }
    }

    // What Discord takes back for it, if it was answered.
    fn response(&self, cx: &App) -> Option<Value> {
        let text = |typed: String| (!typed.trim().is_empty()).then(|| json!(typed.trim()));
        match self {
            Answer::Rules(yes) | Answer::Account(yes) => yes.then(|| json!(true)),
            Answer::Short(state) => text(state.read(cx).value().to_string()),
            Answer::Long(state) => text(state.read(cx).value().to_string()),
            Answer::Choice(picked) => picked.map(|i| json!(i)),
            Answer::Unknown => None,
        }
    }
}

// The form back with its answers. Err when a required one is missing.
fn answered(form: &Form, responses: &[Option<Value>]) -> Result<Value, ()> {
    let mut fields = form.fields.clone();
    for (field, response) in fields.iter_mut().zip(responses) {
        match response {
            Some(response) => field["response"] = response.clone(),
            None if field["required"].as_bool().unwrap_or(false) => return Err(()),
            None => {}
        }
    }
    Ok(json!({ "version": form.version, "form_fields": fields }))
}

// Every kind of question here can be answered in Waffle.
fn answerable(form: &Form) -> bool {
    form.fields.iter().all(|f| matches!(f["field_type"].as_str(), Some("TERMS" | "TEXT_INPUT" | "PARAGRAPH" | "MULTIPLE_CHOICE" | "VERIFICATION")) || !f["required"].as_bool().unwrap_or(false))
}

impl Application {
    // Something was typed, picked or ticked and not sent.
    pub fn dirty(&self, cx: &App) -> bool {
        !self.sent && self.answers.iter().any(|a| !matches!(a, Answer::Account(_)) && a.response(cx).is_some())
    }

    fn take(&mut self, result: Result<Value, String>, window: &mut Window, cx: &mut Context<Self>) {
        self.form = result.map(|v| Form::parse(&v)).map_or_else(Load::Failed, Load::Ready);
        let verified = self.waffle.read_with(cx, |this, _| this.my_account.email_verified == Some(true) || this.my_account.has_phone == Some(true)).unwrap_or(false);
        self.answers = match &self.form {
            Load::Ready(form) => form.fields.iter().map(|field| Answer::of(field, verified, window, cx)).collect(),
            _ => Vec::new(),
        };
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.form = Load::Loading;
        let (view, guild_id, invite) = (cx.weak_entity(), self.guild_id.clone(), self.invite.clone());
        self.waffle.update(cx, |this, cx| this.fetch_application(&guild_id, invite.as_deref(), view, cx)).ok();
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Load::Ready(form) = &self.form else { return };
        let responses: Vec<_> = self.answers.iter().map(|a| a.response(cx)).collect();
        let Ok(body) = answered(form, &responses) else {
            self.nudged = true;
            return cx.notify();
        };
        (self.busy, self.error, self.nudged) = (true, None, false);
        let (view, guild_id) = (cx.weak_entity(), self.guild_id.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(api::apply(&guild_id, body), move |this, result, cx| match result {
                    Ok(answer) => {
                        this.application_sent(&guild_id, &answer, cx);
                        view.update(cx, |v, cx| {
                            (v.busy, v.sent) = (false, true);
                            cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                        })
                        .ok();
                    }
                    Err(error) => admin_dialog::refused(&view, super::rules::refused_words(&error), |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }

    fn question(&self, i: usize, field: &Value, cx: &mut Context<Self>) -> Option<AnyElement> {
        let answer = self.answers.get(i)?;
        let missing = self.nudged && field["required"].as_bool().unwrap_or(false) && answer.response(cx).is_none();
        let label = field["label"].as_str().unwrap_or_default().to_owned();
        let control = match answer {
            Answer::Rules(agreed) => {
                let agreed = *agreed;
                let rules = super::strings(&field["values"]).into_iter().enumerate().map(|(n, rule)| ui::row().items_start().gap_3().child(ui::number_mark(n + 1, cx)).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(rule)));
                let agree = ui::DropdownMenuItem::new(SharedString::from(format!("apply-rules-{i}")), cx).child(ui::Checkbox::new(SharedString::from(format!("apply-rules-check-{i}"))).checked(if agreed { ui::Check::On } else { ui::Check::Off })).child(div().flex_1().min_w_0().text_color(palette::strong(cx)).child("I have read and agree to the rules"));
                let agree = agree.on_click(cx.listener(move |this, _, _, cx| {
                    this.answers[i] = Answer::Rules(!agreed);
                    cx.notify();
                }));
                ui::col().gap_3().children(rules).child(agree).into_any_element()
            }
            Answer::Short(state) => {
                let focus = state.read(cx).focus_handle(cx);
                ui::Input::new(SharedString::from(format!("apply-short-{i}")), Input::new(state).appearance(false), &focus).error(missing).into_any_element()
            }
            Answer::Long(state) => {
                let focus = state.read(cx).focus_handle(cx);
                ui::Textarea::new(SharedString::from(format!("apply-long-{i}")), Textarea::new(state).appearance(false).px_0().text_size(ui::TEXT_SM), &focus).error(missing).into_any_element()
            }
            Answer::Choice(picked) => {
                let rows = super::strings(&field["choices"]).into_iter().enumerate().map(|(n, choice)| {
                    ui::DropdownMenuItem::new(SharedString::from(format!("apply-choice-{i}-{n}")), cx).child(ui::RadioGroupItem::mark(*picked == Some(n))).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(choice)).on_click(cx.listener(move |this, _, _, cx| {
                        this.answers[i] = Answer::Choice(Some(n));
                        cx.notify();
                    }))
                });
                ui::col().children(rows).into_any_element()
            }
            Answer::Account(true) => ui::row().gap_2().text_color(palette::text(cx)).child(ui::Icon::new(Glyph::CheckCircle).size(ui::ICON_MD).text_color(palette::success())).child("Your account is verified.").into_any_element(),
            Answer::Account(false) => {
                let waffle = self.waffle.clone();
                let send = ui::Button::new("apply-verify").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Resend Verification Email").on_click(move |_, _, cx| _ = waffle.update(cx, |this, cx| this.resend_verification(cx)));
                let words = div().flex_1().min_w_0().text_color(if missing { palette::danger_ink(cx) } else { palette::text(cx) }).child("Verify your account's email or phone, then open this form again.");
                ui::row().gap_3().child(words).child(send).into_any_element()
            }
            Answer::Unknown => return None,
        };
        Some(ui::Field::marked(label, field["required"].as_bool().unwrap_or(false), cx).child(control).into_any_element())
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        admin_dialog::head(format!("Answer a few questions to join {}", self.name), "The server admin will get back to you shortly after you submit.", cx)
    }
}

impl Render for Application {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Application");
        let close = |label: &'static str| {
            let waffle = self.waffle.clone();
            ui::DialogFooter::new().child(ui::Button::new("apply-close").child(label).on_click(move |_, _, cx| admin_dialog::close(&waffle, cx)))
        };
        if self.sent {
            return ui::col().gap_4().child(admin_dialog::head("Your application is pending!", "The server admin will get back to you soon.", cx)).child(close("Got it"));
        }
        let body = ui::col().gap_4().child(self.head(cx));
        let form = match &self.form {
            Load::Loading => return body.child(ui::col().gap_3().children((0..3usize).map(|i| ui::Skeleton::new(("apply-loading", i)).h_10().w_full()))),
            Load::Failed(error) => {
                let retry = ui::Button::retry("apply-retry").on_click(cx.listener(|this, _, _, cx| this.load(cx)));
                return body.child(ui::Alert::with_actions(Notice::Danger, Glyph::WarningCircle, "Couldn't load the questions", error.clone(), retry, cx));
            }
            Load::Ready(form) => form.clone(),
        };
        if !answerable(&form) {
            let url = format!("https://discord.com/channels/{}", self.guild_id);
            let open = ui::Button::new("apply-open-discord").child(ui::Icon::new(Glyph::Open).size(ui::ICON_MD)).child("Open in Discord").on_click(move |_, _, cx| cx.open_url(&url));
            return body.child(ui::Alert::new(Notice::Info, Glyph::InfoFill, "This form asks something Waffle can't show yet", "Open it in Discord to apply.", cx)).child(ui::DialogFooter::new().child(open));
        }
        let questions: Vec<AnyElement> = form.fields.iter().enumerate().filter_map(|(i, field)| self.question(i, field, cx)).collect();
        let list = ui::col().id("apply-questions").gap_4().max_h(px(FORM_HEIGHT)).children(questions);
        let rules = form.fields.iter().any(|f| f["field_type"] == "TERMS");
        let nudge = self.nudged.then(|| ui::FieldError::new(if rules { "All required fields must be filled, including agreeing to the rules." } else { "All required fields must be filled." }, cx));
        body.children(form.description.clone().map(|d| div().text_color(palette::text(cx)).child(d)))
            .child(ui::ScrollArea::faded(list, &self.scroll, palette::surface(palette::Level::Overlay, cx)))
            .children(nudge)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::settings_caption("By applying, you give the server admins permission to message you regarding your application.", cx))
            .child(admin_dialog::actions(&self.waffle, "Submit", ui::ButtonVariant::Default, true, self.busy.then_some("Submitting"), |v: &mut Self, _, cx| v.submit(cx), cx))
    }
}

// What the bar in place of the composer says while an application stands.
pub fn bar_words(standing: Option<Standing>) -> (&'static str, Option<&'static str>, &'static str) {
    match standing {
        Some(Standing::Submitted) => ("Your application to join the server is awaiting review.", Some("You'll get notified when there's an update."), "Withdraw Application"),
        Some(Standing::Rejected) => ("Your application to join the server has been rejected.", None, "Learn more"),
        Some(Standing::Started | Standing::Approved) | None => ("You must complete a few more steps before you can talk.", None, "Complete"),
    }
}

impl Waffle {
    // Whether joining this server means answering questions first.
    pub(crate) fn applies(&self, guild_id: &str, server: &[String]) -> bool {
        let has = |f: &str| server.iter().any(|s| s == f);
        (has(features::MANUAL_APPROVAL) && has(features::RULES_GATE)) || matches!(self.join.forms.get(guild_id), Some(Load::Ready(f)) if f.has_questions)
    }

    pub(crate) fn open_application(&mut self, guild_id: &str, name: String, invite: Option<String>, cx: &mut Context<Self>) {
        let view = self.show_application(guild_id, name, invite.clone(), cx);
        self.fetch_application(guild_id, invite.as_deref(), view.downgrade(), cx);
    }

    fn show_application(&mut self, guild_id: &str, name: String, invite: Option<String>, cx: &mut Context<Self>) -> Entity<Application> {
        let waffle = cx.weak_entity();
        let view = cx.new(|_| Application { waffle, guild_id: guild_id.to_owned(), name, invite, form: Load::Loading, answers: Vec::new(), nudged: false, busy: false, sent: false, error: None, scroll: ScrollHandle::new() });
        self.open_admin_dialog(view.clone(), ui::DIALOG_LG, cx);
        view
    }

    fn fetch_application(&mut self, guild_id: &str, invite: Option<&str>, view: WeakEntity<Application>, cx: &mut Context<Self>) {
        let main = self.main_window;
        self.server_call(api::application(guild_id, invite), move |_, result, cx| {
            // The answers' fields need the window, which is borrowed until this update ends.
            cx.defer(move |cx| {
                main.update(cx, |_, window, cx| view.update(cx, |v, cx| v.take(result, window, cx))).ok();
            });
        }, cx);
    }

    fn application_sent(&mut self, guild_id: &str, answer: &Value, cx: &mut Context<Self>) {
        let mut answer = answer.clone();
        if answer["guild_id"].is_null() && answer.is_object() {
            answer["guild_id"] = json!(guild_id);
        }
        if let Some(request) = JoinRequest::parse(&answer) {
            self.on_join_request(guild_id, None, Some(request), cx);
        }
        self.redraw(crate::part::Column::Main, cx);
    }

    // "Reapply": Discord clears the rejected application, then the questions open again.
    pub(crate) fn reapply(&mut self, guild_id: String, name: String, cx: &mut Context<Self>) {
        self.server_call(api::reset_application(&guild_id), move |this, result, cx| match result {
            Ok(_) => {
                this.join.requests.drop_server(&guild_id);
                this.open_application(&guild_id, name, None, cx);
            }
            Err(error) => this.show_failure(error, cx),
        }, cx);
    }

    // The bar's button: what it does depends on where the application stands.
    pub(crate) fn act_on_application(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let request = self.join.requests.mine.iter().find(|r| r.guild_id == guild_id).cloned();
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let (name, features) = (guild.name.clone(), guild.features.clone());
        let id = guild_id.to_owned();
        match request.as_ref().map(|r| r.standing) {
            Some(Standing::Submitted) => self.confirm("Are you sure?", "If you want to join in the future, you'll have to apply again.", "Withdraw Application", move |this, _, cx| this.withdraw_application(id.clone(), cx), cx),
            Some(Standing::Rejected) => {
                let reason = request.and_then(|r| r.reason).map(|r| format!("Reason: {r}")).unwrap_or_default();
                self.confirm(format!("Your application to join {name} has been denied."), reason, "Reapply", move |this, _, cx| this.reapply(id.clone(), name.clone(), cx), cx);
            }
            Some(Standing::Started | Standing::Approved) | None if self.applies(guild_id, &features) => self.open_application(guild_id, name, None, cx),
            Some(Standing::Started | Standing::Approved) | None => self.open_rules(guild_id, cx),
        }
    }

    // Leaving the questions with answers typed asks first.
    pub(crate) fn leave_admin_dialog(&mut self, cx: &mut Context<Self>) {
        if self.admin_form::<Application>().is_some_and(|form| form.read(cx).dirty(cx)) {
            return self.confirm("Are you sure?", "Are you sure? Your progress will be lost.", "Close Anyway", |this, _, cx| this.close_admin_dialog(cx), cx);
        }
        self.close_admin_dialog(cx);
    }
}

pub fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
        guild.owner_id = Some("8388608".into());
    }
    let mut stand = |status: &str| {
        if let Some(request) = JoinRequest::parse(&json!({ "join_request_id": "9", "guild_id": "1", "application_status": status, "rejection_reason": "We're full for this season." })) {
            waffle.join.requests.set(request);
        }
    };
    match scene {
        "apply-pending" => return stand("SUBMITTED"),
        "apply-rejected" => return stand("REJECTED"),
        _ => {}
    }
    let form = waffle.show_application("1", "Rust & gpui".into(), None, cx);
    let missing = scene == "apply-missing";
    // It reads Waffle, which this is still building.
    window.defer(cx, move |window, cx| form.update(cx, |form, cx| {
        form.take(Ok(json!({ "version": "1", "description": "We read every one of these, usually within a day.", "form_fields": [
            { "field_type": "TEXT_INPUT", "label": "What should we call you?", "required": true },
            { "field_type": "MULTIPLE_CHOICE", "label": "How did you find us?", "required": true, "choices": ["A friend", "Server Discovery", "Somewhere else"] },
            { "field_type": "PARAGRAPH", "label": "What are you building?", "required": false },
            { "field_type": "TERMS", "label": "Server rules", "required": true, "values": ["Be kind.", "No self-promotion without asking a moderator."] },
        ] })), window, cx);
        form.nudged = missing;
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        Form::parse(&json!({ "version": "7", "form_fields": [
            { "field_type": "TEXT_INPUT", "label": "Name", "required": true },
            { "field_type": "MULTIPLE_CHOICE", "label": "How", "choices": ["a", "b"], "required": false },
        ] }))
    }

    #[test]
    fn answers_go_back_on_the_fields_they_were_asked_on() {
        let body = answered(&form(), &[Some(json!("Wren")), Some(json!(1))]).expect("every required field is filled");
        assert_eq!((&body["version"], &body["form_fields"][0]["response"], &body["form_fields"][1]["response"]), (&json!("7"), &json!("Wren"), &json!(1)));
        assert_eq!(body["form_fields"][0]["label"], "Name");
    }

    #[test]
    fn a_required_answer_left_out_stops_it_and_an_optional_one_does_not() {
        assert!(answered(&form(), &[None, Some(json!(0))]).is_err());
        let body = answered(&form(), &[Some(json!("Wren")), None]).expect("only the optional one is missing");
        assert!(body["form_fields"][1]["response"].is_null());
    }

    #[test]
    fn a_form_that_checks_your_phone_is_not_ours_to_send() {
        assert!(answerable(&form()));
        assert!(answerable(&Form::parse(&json!({ "form_fields": [{ "field_type": "VERIFICATION", "required": true }] }))));
        assert!(!answerable(&Form::parse(&json!({ "form_fields": [{ "field_type": "NEW_KIND", "required": true }] }))));
    }

    #[test]
    fn the_bar_follows_the_application() {
        assert_eq!(bar_words(Some(Standing::Submitted)).2, "Withdraw Application");
        assert_eq!(bar_words(Some(Standing::Rejected)).2, "Learn more");
        assert_eq!(bar_words(None).2, "Complete");
    }
}
