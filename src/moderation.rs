// Timing a member out, lifting it, and kicking: one dialog each, with the reason the audit log keeps. The user
// menu, Mod View and the server's member list open them. Banning has its own (ban.rs).
use std::{rc::Rc, time::Duration};

use chrono::{DateTime, Utc};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::{App, Context, Entity, Focusable, Render, SharedString, Task, Window, div, prelude::*};
use serde_json::json;

use crate::Waffle;
use crate::discord::{Method, perm};
use crate::ui::prelude::*;

// Discord's timeout lengths, in seconds; the first is where the dialog starts.
pub(crate) const TIMEOUTS: [(&str, i64); 6] = [("60 secs", 60), ("5 mins", 300), ("10 mins", 600), ("1 hour", 3600), ("1 day", 86_400), ("1 week", 604_800)];
// Discord's limit on an audit log reason.
const REASON_MAX: usize = 512;

const FAILED: &str = "Something went wrong. Please try again later or contact support.";

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Timeout,
    // Lifting one that ends then.
    Lift(DateTime<Utc>),
    Kick,
}

// The part of the dialog under its question: how long, or how long is left, and why.
pub(crate) struct ModerationForm {
    act: Act,
    length: usize,
    reason: Entity<TextareaState>,
    _tick: Option<Task<()>>,
}

// What a confirmed kick does with the reason given.
type Kick = Rc<dyn Fn(&mut Waffle, Option<String>, &mut Context<Waffle>)>;

impl ModerationForm {
    fn new(act: Act, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hint = match act {
            Act::Timeout | Act::Lift(_) => "Enter a reason. This will only be visible in the Audit Log and will not be shown to the member.",
            Act::Kick => "",
        };
        let reason = cx.new(|cx| TextareaState::new(window, cx).placeholder(hint).auto_grow(2, 6));
        cx.observe(&reason, |_, _, cx| cx.notify()).detach(); // lint-allow(detached-task): the observation ends with the dialog that owns the field
        let tick = matches!(act, Act::Lift(_)).then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    // lint-allow(hot-notify): the countdown is whole seconds, so it changes on every tick; only this form redraws
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
        Self { act, length: 0, reason, _tick: tick }
    }

    // What the audit log gets; Err while it's too long.
    fn reason(&self, cx: &App) -> Result<Option<String>, ()> {
        checked_reason(&self.reason.read(cx).value())
    }
}

fn checked_reason(text: &str) -> Result<Option<String>, ()> {
    let text = text.trim();
    match text.chars().count() {
        0 => Ok(None),
        n if n > REASON_MAX => Err(()),
        _ => Ok(Some(text.to_owned())),
    }
}

impl Render for ModerationForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ModerationForm");
        let this = cx.weak_entity();
        let top = match self.act {
            Act::Timeout => {
                let lengths = ui::ToggleGroup::new("timeout-length").items(&TIMEOUTS.map(|(label, _)| ui::Tab::new(label))).value(self.length).on_value_change(move |i, _, cx| {
                    this.update(cx, |this, cx| {
                        if this.length != i {
                            this.length = i;
                            cx.notify();
                        }
                    })
                    .ok();
                });
                Some(ui::Field::new("Duration", cx).child(lengths))
            }
            Act::Lift(until) => {
                let left = (until - Utc::now()).num_seconds().max(0);
                Some(ui::Field::new("Time left", cx).child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(time_left(left))))
            }
            Act::Kick => None,
        };
        let len = self.reason.read(cx).value().trim().chars().count();
        let focus = self.reason.read(cx).focus_handle(cx);
        let field = ui::Textarea::new("moderation-reason", Textarea::new(&self.reason).appearance(false).px_0().text_size(ui::TEXT_SM), &focus).error(len > REASON_MAX);
        let label = if self.act == Act::Kick { "Reason for Kick" } else { "Reason" };
        let over = (len > REASON_MAX).then(|| ui::FieldError::new(format!("Keep it to {REASON_MAX} characters ({len} now)."), cx));
        ui::col().gap_4().children(top).child(ui::Field::new(label, cx).child(field).children(over))
    }
}

// "6d 23:59:58", "1:02:09", "4:07".
fn time_left(seconds: i64) -> String {
    match seconds / 86_400 {
        0 => ui::clock(seconds),
        days => format!("{days}d {}:{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60),
    }
}

// Who, and what the dialog says about them; kept so a confirm that can't go yet opens it again.
struct Ask {
    guild_id: String,
    user_id: String,
    name: String,
}

impl Waffle {
    // When a member's timeout ends, while they're in one.
    pub(crate) fn timed_out_until(&self, guild_id: &str, user_id: &str, cx: &App) -> Option<DateTime<Utc>> {
        self.members.read(cx).timeouts.get(guild_id)?.get(user_id).copied().filter(|t| *t > Utc::now())
    }

    // Discord's timeout gate: canManageUser(MODERATE_MEMBERS), and the target isn't an administrator.
    pub(crate) fn can_timeout(&self, guild_id: &str, target: &str, cx: &App) -> bool {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return false };
        let Some(theirs) = self.members.read(cx).roles.get(guild_id).and_then(|r| r.get(target)) else { return false };
        let admin = guild.roles.iter().any(|r| (r.id == guild.id || theirs.contains(&r.id)) && r.permissions & perm::ADMINISTRATOR != 0);
        !admin && self.can_manage(guild_id, target, perm::MODERATE_MEMBERS, cx)
    }

    pub(crate) fn ask_timeout(&mut self, guild_id: String, user_id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_moderation(Rc::new(Ask { guild_id, user_id, name }), Act::Timeout, window, cx);
    }

    pub(crate) fn ask_lift_timeout(&mut self, guild_id: String, user_id: String, name: String, until: DateTime<Utc>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_moderation(Rc::new(Ask { guild_id, user_id, name }), Act::Lift(until), window, cx);
    }

    pub(crate) fn ask_kick(&mut self, guild_id: String, user_id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_moderation(Rc::new(Ask { guild_id, user_id, name }), Act::Kick, window, cx);
    }

    // Kicking several at once: the caller's question and its own call, with the reason this dialog asks for.
    pub(crate) fn ask_kick_many(&mut self, title: String, body: String, verb: String, go: impl Fn(&mut Waffle, Option<String>, &mut Context<Waffle>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| ModerationForm::new(Act::Kick, window, cx));
        form.read(cx).reason.clone().update(cx, |state, cx| state.focus(window, cx));
        self.show_kick_many(title, body, verb, Rc::new(go), form, cx);
    }

    fn show_kick_many(&mut self, title: String, body: String, verb: String, go: Kick, form: Entity<ModerationForm>, cx: &mut Context<Self>) {
        let (again, view) = ((title.clone(), body.clone(), verb.clone()), form.clone());
        self.confirm(title, body, verb, move |this, _, cx| match form.read(cx).reason(cx) {
            Ok(reason) => go(this, reason, cx),
            // Too long: the dialog stays, saying so.
            Err(()) => this.show_kick_many(again.0.clone(), again.1.clone(), again.2.clone(), go.clone(), form.clone(), cx),
        }, cx);
        self.set_dialog_view(view.into());
    }

    fn open_moderation(&mut self, ask: Rc<Ask>, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| ModerationForm::new(act, window, cx));
        form.read(cx).reason.clone().update(cx, |state, cx| state.focus(window, cx));
        self.show_moderation(ask, form, cx);
    }

    fn show_moderation(&mut self, ask: Rc<Ask>, form: Entity<ModerationForm>, cx: &mut Context<Self>) {
        let name = &ask.name;
        let act = form.read(cx).act;
        let (title, body, confirm) = match act {
            Act::Timeout => (
                format!("Timeout {name}"),
                "Members who are in timeout are temporarily not allowed to chat or react in text channels. They are also not allowed to connect to voice or Stage channels.".to_owned(),
                "Timeout",
            ),
            Act::Lift(_) => ("Remove Timeout".to_owned(), format!("{name} can chat, react and connect to voice again as soon as you remove it."), "Remove Timeout"),
            Act::Kick => (format!("Kick {name} from Server"), format!("Are you sure you want to kick {name} from the server? They will be able to rejoin again with a new invite."), "Kick"),
        };
        let (again, view) = (ask, form.clone());
        self.confirm(title, body, confirm, move |this, _, cx| {
            let (reason, length) = (form.read(cx).reason(cx), form.read(cx).length);
            let Ok(reason) = reason else { return this.show_moderation(again.clone(), form.clone(), cx) };
            match act {
                Act::Timeout => {
                    let (label, seconds) = TIMEOUTS[length];
                    this.time_out(&again.guild_id, &again.user_id, Some(seconds), reason, format!("{} has been timed out for {label}", again.name), cx);
                }
                Act::Lift(_) => this.time_out(&again.guild_id, &again.user_id, None, reason, "Timeout Removed".into(), cx),
                Act::Kick => this.kick(&again.guild_id, &again.user_id, &again.name, reason, cx),
            }
        }, cx);
        self.set_dialog_view(view.into());
        if matches!(act, Act::Lift(_)) {
            self.set_dialog_plain();
        }
    }

    // Times a member out for `seconds` from now, or lifts their timeout with None. `done` shows once Discord agrees.
    pub(crate) fn time_out(&mut self, guild_id: &str, user_id: &str, seconds: Option<i64>, reason: Option<String>, done: String, cx: &mut Context<Self>) {
        let until = seconds.map(|s| Utc::now() + chrono::Duration::seconds(s));
        let body = json!({ "communication_disabled_until": until.map(|t| t.to_rfc3339()) });
        let (guild, user) = (guild_id.to_owned(), user_id.to_owned());
        self.moderate(Method::PATCH, format!("/guilds/{guild_id}/members/{user_id}"), Some(body), reason, done, FAILED.into(), move |this, cx| {
            crate::members::Members::write(&this.members, cx, |m| m.set_timeout(&guild, &user, until));
            this.mod_view_timed_out(&guild, &user, until, cx);
        }, cx);
    }

    fn kick(&mut self, guild_id: &str, user_id: &str, name: &str, reason: Option<String>, cx: &mut Context<Self>) {
        let (done, failed) = (format!("'{name}' has been kicked from the server."), format!("Whoops... {name} could not be kicked. Please try again!"));
        self.moderate(Method::DELETE, format!("/guilds/{guild_id}/members/{user_id}"), None, reason, done, failed, |_, _| {}, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn moderate(&mut self, method: Method, path: String, body: Option<serde_json::Value>, reason: Option<String>, done: String, failed: String, then: impl FnOnce(&mut Waffle, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.call_with_reason(method, path, body, reason.as_deref()).await;
            this.update(cx, |this, cx| match result {
                Ok(_) => {
                    then(this, cx);
                    this.show_toast(SharedString::from(done), cx);
                }
                Err(_) => this.show_failure(SharedString::from(failed), cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_optional_and_capped() {
        assert_eq!(checked_reason("  "), Ok(None));
        assert_eq!(checked_reason(" spam "), Ok(Some("spam".into())));
        assert_eq!(checked_reason(&"x".repeat(REASON_MAX)).map(|r| r.map(|r| r.len())), Ok(Some(REASON_MAX)));
        assert_eq!(checked_reason(&"x".repeat(REASON_MAX + 1)), Err(()));
    }

    #[test]
    fn the_time_left_counts_days_past_one() {
        assert_eq!(time_left(247), "4:07");
        assert_eq!(time_left(86_400 * 6 + 3_600 * 23 + 59 * 60 + 58), "6d 23:59:58");
    }
}
