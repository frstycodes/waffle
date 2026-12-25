// Friending, blocking, ignoring and nicknaming people, and the dialogs each asks with.
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{App, Context, Entity, Focusable, FontWeight, Render, SharedString, WeakEntity, Window, div, prelude::*};
use serde_json::{Value, json};

use crate::Waffle;
use crate::discord::{ApiError, Channel, Method, Relation, Relationship, User};
use crate::ui::prelude::*;

// Discord's limit on a nickname, a friend's or a server's.
const NICKNAME_MAX: usize = 32;
// Discord's error for accepting someone you share nothing with, until you say you meant it.
const STRANGER: u64 = 80013;
pub(crate) const TRY_LATER: &str = "Something went wrong! Please try again later.";

// What a relationship becomes, and what to say about it once Discord agrees.
struct Change {
    user_id: String,
    next: Option<(User, Relation)>,
    method: Method,
    body: Option<Value>,
    done: Option<String>,
}

impl Waffle {
    // A friend request, or accepting theirs: Discord takes the same PUT for both.
    pub(crate) fn befriend(&mut self, user: User, cx: &mut Context<Self>) {
        let known = self.relationships.iter().find(|r| r.user.id == user.id);
        if known.is_some_and(|r| r.kind == Relation::Incoming && r.stranger) {
            return self.ask_accept_stranger(user, cx);
        }
        self.send_befriend(user, false, cx);
    }

    fn send_befriend(&mut self, user: User, sure: bool, cx: &mut Context<Self>) {
        let next = if self.relation(&user.id) == Some(Relation::Incoming) { Relation::Friend } else { Relation::Outgoing };
        let body = if sure { json!({ "confirm_stranger_request": true }) } else { json!({}) };
        self.change_relation(Change { user_id: user.id.clone(), next: Some((user, next)), method: Method::PUT, body: Some(body), done: None }, cx);
    }

    fn ask_accept_stranger(&mut self, user: User, cx: &mut Context<Self>) {
        let body = "This may be someone you don't know. You don't share any mutual friends or small mutual servers with them.";
        self.confirm("Accept friend request?", body, "Accept", move |this, _, cx| this.send_befriend(user.clone(), true, cx), cx);
        self.set_dialog_plain();
    }

    // Unfriends, unblocks, or cancels or ignores a request.
    pub(crate) fn drop_relation(&mut self, user_id: &str, cx: &mut Context<Self>) {
        let blocked = self.relationships.iter().find(|r| r.user.id == user_id && r.kind == Relation::Blocked);
        let done = blocked.map(|r| format!("{} unblocked", r.user.name));
        self.change_relation(Change { user_id: user_id.to_owned(), next: None, method: Method::DELETE, body: None, done }, cx);
    }

    pub(crate) fn block(&mut self, user: User, cx: &mut Context<Self>) {
        let done = format!("{} blocked", user.name);
        self.change_relation(Change { user_id: user.id.clone(), next: Some((user, Relation::Blocked)), method: Method::PUT, body: Some(json!({ "type": 2 })), done: Some(done) }, cx);
    }

    pub(crate) fn relation_optimistic(&mut self, user_id: &str, next: Option<(User, Relation)>, method: Method, body: Option<Value>, cx: &mut Context<Self>) {
        self.change_relation(Change { user_id: user_id.to_owned(), next, method, body, done: None }, cx);
    }

    // Friends, blocks and requests change at once; Discord's refusal restores the old relationship. It may want a
    // captcha first, whose page opens in the browser.
    fn change_relation(&mut self, change: Change, cx: &mut Context<Self>) {
        let Change { user_id, next, method, body, done } = change;
        let before = self.relationships.iter().find(|r| r.user.id == user_id).cloned();
        let befriended = next.as_ref().filter(|(_, kind)| matches!(kind, Relation::Friend | Relation::Outgoing)).map(|(user, _)| user.clone());
        let was = self.relationships.clone();
        put_relation(&mut self.relationships, &user_id, next);
        self.name_dms(&was);
        cx.notify(); // lint-allow(global-notify): a relationship shows in the DM list, the feed, the member list and any open card
        let Some(client) = self.client.clone() else { return };
        let captcha_url = open_captcha_pages(cx);
        cx.spawn(async move |this, cx| {
            let result = client.call_with_captcha(method, format!("/users/@me/relationships/{user_id}"), body, captcha_url).await;
            this.update(cx, |this, cx| {
                let error = match result {
                    Ok(_) => return done.into_iter().for_each(|done| this.show_toast(done, cx)),
                    Err(error) => error,
                };
                let was = this.relationships.clone();
                this.relationships.retain(|r| r.user.id != user_id);
                this.relationships.extend(before);
                this.name_dms(&was);
                cx.notify(); // lint-allow(global-notify): the relationship is back wherever it was drawn
                match befriended {
                    Some(user) if error.code == Some(STRANGER) => this.ask_accept_stranger(user, cx),
                    Some(user) => this.show_failure(befriend_error(&error, &user.name), cx),
                    None => this.show_failure(TRY_LATER, cx),
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
    }

    pub(crate) fn set_ignored(&mut self, user_id: String, ignore: bool, cx: &mut Context<Self>) {
        let method = if ignore { Method::PUT } else { Method::DELETE };
        self.mark_ignored(&user_id, ignore);
        cx.notify(); // lint-allow(global-notify): an ignored person's messages, rows and mentions change in every column
        let Some(client) = self.client.clone() else { return };
        let name = self.name_of(&user_id, cx);
        cx.spawn(async move |this, cx| {
            let result = client.call(method, format!("/users/@me/relationships/{user_id}/ignore"), None).await;
            this.update(cx, |this, cx| match result {
                Ok(_) => this.show_toast(format!("{name} {}", if ignore { "ignored" } else { "unignored" }), cx),
                Err(_) => {
                    this.mark_ignored(&user_id, !ignore);
                    cx.notify(); // lint-allow(global-notify): the same places take their old state back
                    this.show_failure(TRY_LATER, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
    }

    fn mark_ignored(&mut self, user_id: &str, ignored: bool) {
        match ignored {
            true => self.ignored.insert(user_id.to_owned()),
            false => self.ignored.remove(user_id),
        };
        if let Some(r) = self.relationships.iter_mut().find(|r| r.user.id == user_id) {
            r.ignored = ignored;
        }
    }

    // Someone's name from wherever we know them: their relationship, the open server, a DM, or the open card.
    pub(crate) fn name_of(&self, user_id: &str, cx: &App) -> String {
        let related = self.relationships.iter().map(|r| &r.user).find(|u| u.id == user_id);
        let card = self.profile_card.as_ref().map(|c| &c.user).filter(|u| u.id == user_id);
        related.or(card).map_or_else(|| self.user_name(user_id, cx), |u| self.friend_name(u).to_owned())
    }

    pub(crate) fn ask_block(&mut self, user: User, cx: &mut Context<Self>) {
        let ignored = self.ignored.contains(&user.id);
        let view = Explain::view(&BLOCK, (!ignored).then(|| user.clone()), cx);
        let reported = user.clone();
        self.confirm(format!("Block {}?", user.name), BLOCK.line, "Block", move |this, _, cx| this.block(user.clone(), cx), cx);
        self.set_dialog_view(view.into());
        if !reported.bot {
            self.set_dialog_also("Block and report", move |this, _, cx| {
                this.block(reported.clone(), cx);
                this.open_report(crate::report::ReportTarget::User { user: Box::new(reported.clone()), guild_id: this.guild_id.clone() }, cx);
            });
        }
    }

    pub(crate) fn ask_ignore(&mut self, user: User, cx: &mut Context<Self>) {
        let view = Explain::view(&IGNORE, Some(user.clone()), cx);
        self.confirm(format!("Ignore {}?", user.name), IGNORE.line, "Ignore", move |this, _, cx| this.set_ignored(user.id.clone(), true, cx), cx);
        self.set_dialog_view(view.into());
        self.set_dialog_plain();
    }

    pub(crate) fn ask_remove_friend(&mut self, user: &User, cx: &mut Context<Self>) {
        let (id, who) = (user.id.clone(), self.friend_name(user).to_owned());
        self.confirm(format!("Remove '{who}'"), format!("Are you sure you want to remove {who} from your friends?"), "Remove Friend", move |this, _, cx| this.drop_relation(&id, cx), cx);
    }

    // Your own name for a friend, starting from the one it has.
    pub(crate) fn edit_friend_nickname(&mut self, user: &User, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.friend_nickname(&user.id).map(str::to_owned).unwrap_or_default();
        let title = if current.is_empty() { "Add Friend Nickname" } else { "Change Friend Nickname" };
        let form = NameForm::view("Friend Nickname", "Reset Friend Nickname", &current, &user.name, window, cx);
        let (id, field) = (user.id.clone(), form.clone());
        self.confirm(title, "Find a friend faster with a personal nickname. It will only be visible to you in your direct messages.", "Save", move |this, _, cx| {
            let nickname = field.read(cx).value(cx);
            this.set_friend_nickname(&id, nickname, cx);
        }, cx);
        self.set_dialog_view(form.into());
        self.set_dialog_plain();
    }

    // A server nickname, ours ("@me", as Discord's API spells it) or a member's. `account` is the name it hides.
    pub(crate) fn edit_nickname(&mut self, guild_id: String, user_id: String, current: String, account: String, window: &mut Window, cx: &mut Context<Self>) {
        let value = if current == account { "" } else { current.as_str() };
        let form = NameForm::view("Nickname", "Reset Nickname", value, &account, window, cx);
        let (field, before) = (form.clone(), Some(value.to_owned()).filter(|v| !v.is_empty()));
        self.confirm("Change Nickname", "Everyone in this server sees this name.", "Save", move |this, _, cx| {
            let nick = field.read(cx).value(cx);
            if nick != before {
                this.nickname_optimistic(&guild_id, &user_id, nick, cx);
            }
        }, cx);
        self.set_dialog_view(form.into());
        self.set_dialog_plain();
    }

    // Our 1:1 DM with someone, made if there isn't one; failing to make it says so.
    pub(crate) fn with_dm(&mut self, user_id: &str, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Waffle, Channel, &mut Window, &mut Context<Waffle>) + 'static) {
        if let Some(dm) = self.dms.iter().chain(&self.dm_requests).find(|d| d.raw_type == 1 && d.recipient.as_ref().is_some_and(|r| r.id == user_id)).cloned() {
            return then(self, dm, window, cx);
        }
        let Some(client) = self.client.clone() else { return };
        let user_id = user_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let opened = client.open_dm(&user_id).await;
            this.update_in(cx, |this, window, cx| match opened {
                Ok(dm) => {
                    if !this.dms.iter().any(|d| d.id == dm.id) {
                        this.upsert_dm(dm.clone(), cx);
                    }
                    let dm = this.dms.iter().find(|d| d.id == dm.id).cloned().unwrap_or(dm);
                    then(this, dm, window, cx);
                }
                Err(error) => this.show_failure(error, cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends when the DM request returns, and holds only a WeakEntity.
    }

    // Discord asks before a call you start from a menu, until told not to.
    pub(crate) fn ask_start_call(&mut self, user_id: String, video: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.call_without_asking {
            return self.start_call(user_id, video, window, cx);
        }
        self.confirm("Ready to start a call?", "Enjoy this moment. Then jump in when you're ready.", "Start Call", move |this, window, cx| this.start_call(user_id.clone(), video, window, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_check("Don't ask again", |this, cx| this.update_prefs(cx, |p| p.call_without_asking = true));
    }

    // Opens (or creates) our DM with `user_id` and joins its call, camera on with `video`; it rings once connected.
    pub(crate) fn start_call(&mut self, user_id: String, video: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.with_dm(&user_id, window, cx, move |this, dm, window, cx| {
            this.guild_id = None;
            this.open_channel(dm.clone(), window, cx);
            this.start_dm_call(dm, video, cx);
        });
    }

    // Discord's "Invite to Server": a single-use invite to that server, sent to their DMs, or its vanity link where
    // we can't make one.
    pub(crate) fn invite_person(&mut self, guild_id: String, user_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(me) = self.me.as_ref() else { return };
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let (channel, vanity) = (guild.invite_channel(&me.id).map(|c| c.id.clone()), guild.vanity_url_code.clone());
        let key = (guild_id, user_id.clone());
        if !self.invited_to.insert(key.clone()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = async {
                let code = match (channel, vanity) {
                    (Some(channel), _) => {
                        let invite = client.call(Method::POST, format!("/channels/{channel}/invites"), Some(json!({ "max_uses": 1, "unique": true }))).await?;
                        invite["code"].as_str().ok_or("Discord didn't return an invite")?.to_owned()
                    }
                    (None, Some(code)) => code,
                    (None, None) => return Err("You can't create invites for this server.".to_owned()),
                };
                let dm = client.open_dm(&user_id).await?;
                client.call(Method::POST, format!("/channels/{}/messages", dm.id), Some(json!({ "content": format!("https://discord.gg/{code}") }))).await?;
                Ok::<_, String>(())
            }
            .await;
            if let Err(error) = result {
                this.update(cx, |this, cx| {
                    this.invited_to.remove(&key);
                    this.show_failure(error, cx);
                })
                .ok();
            }
        })
        // lint-allow(detached-task): ends when the invite request returns, and holds only a WeakEntity.
        .detach();
    }
}

// What you know of them stays; only what they are to you changes.
fn put_relation(relationships: &mut Vec<Relationship>, user_id: &str, next: Option<(User, Relation)>) {
    let known = relationships.iter().position(|r| r.user.id == user_id).map(|i| relationships.remove(i));
    let Some((user, kind)) = next else { return };
    let since = matches!(kind, Relation::Friend | Relation::Outgoing).then(|| chrono::Utc::now().to_rfc3339());
    let known = known.unwrap_or_default();
    relationships.push(Relationship { user, kind, since, nickname: known.nickname.filter(|_| kind == Relation::Friend), stranger: false, spam: false, ..known });
}

// The browser pages Discord's captchas need; the sender goes with the request that may ask for one.
pub(crate) fn open_captcha_pages(cx: &mut Context<Waffle>) -> futures::channel::mpsc::UnboundedSender<String> {
    let (send, mut urls) = futures::channel::mpsc::unbounded::<String>();
    cx.spawn(async move |_, cx| {
        while let Some(url) = futures::StreamExt::next(&mut urls).await {
            cx.update(|cx: &mut App| cx.open_url(&url));
        }
    })
    .detach(); // lint-allow(detached-task): ends when the captcha channel closes with the request, holding no entity
    send
}

// Discord's copy per relationship error code. No answer at all, or a signed-out session, keeps its own words
// rather than blaming the username.
pub(crate) fn befriend_error(error: &ApiError, username: &str) -> String {
    match (error.status, error.code) {
        (0 | 401, _) => error.text.clone(),
        (429, _) => "You're sending friend requests too quickly!".into(),
        (_, Some(80000)) => format!("{username} is not accepting friend requests. They'll have to add you to become friends."),
        (_, Some(80007)) => "You're already friends with that user!".into(),
        (_, Some(30002)) => "You've maxed out your friend list. Welcome to the elite 1,000 friends club!".into(),
        (_, Some(30059)) => "You've maxed out your block list.".into(),
        (_, Some(30078)) => "You've maxed out your pending outgoing friend requests.".into(),
        (_, Some(40068 | 340007)) => "Your account has limited access".into(),
        _ => "Hm, didn't work. Double check that the username is correct.".into(),
    }
}

// One of the Block and Ignore questions: what it does, point by point, and the other one offered at its foot.
struct Question {
    line: &'static str,
    points: [(Glyph, &'static str, &'static str); 3],
    // "Too much?", then the other question's name and line.
    other: (&'static str, &'static str, &'static str),
    open_other: fn(&mut Waffle, User, &mut Context<Waffle>),
}

const BLOCK: Question = Question {
    line: "Stop direct contact and limit what they view",
    points: [
        (Glyph::ChatRound, "Stop direct messages", "You can unhide past messages if you want"),
        (Glyph::UserCircle, "Limit access to your profile and activity", "They won't see your mutual friends, bio, or status"),
        (Glyph::Users, "They can interact with you in GDMs and servers", "If you join a voice channel they're active in, we'll let you know"),
    ],
    other: ("Too much?", "Ignore instead", "Get space from them without letting them know"),
    open_other: |this, user, cx| this.ask_ignore(user, cx),
};

const IGNORE: Question = Question {
    line: "Get space without letting them know",
    points: [
        (Glyph::EyeSlash, "Hide their profile and messages", "You can unhide them at any time"),
        (Glyph::BellSlash, "Mute their notifications and activity", "You'll see less of them on Discord"),
        (Glyph::Eye, "They can still message you and see your activity", "They won't know you ignored them"),
    ],
    other: ("Not enough?", "Block instead", "Stop direct contact and limit what they view"),
    open_other: |this, user, cx| this.ask_block(user, cx),
};

struct Explain {
    question: &'static Question,
    // Who the other question would be about; None leaves it out.
    other: Option<User>,
    waffle: WeakEntity<Waffle>,
}

impl Explain {
    fn view(question: &'static Question, other: Option<User>, cx: &mut Context<Waffle>) -> Entity<Self> {
        let waffle = cx.weak_entity();
        cx.new(|_| Self { question, other, waffle })
    }
}

impl Render for Explain {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Explain");
        let point = |(glyph, title, detail): (Glyph, &'static str, &'static str)| {
            ui::row().items_start().gap_3().child(div().flex_none().pt_0p5().text_color(palette::muted(cx)).child(Icon::new(glyph).size(ui::ICON_XL))).child(ui::settings_text(title, Some(detail), cx))
        };
        let points = ui::col().gap_3().children(self.question.points.map(point));
        let other = self.other.clone().map(|user| {
            let (ask, name, line) = self.question.other;
            let (waffle, open) = (self.waffle.clone(), self.question.open_other);
            let details = ui::Button::new("relation-other").variant(ui::ButtonVariant::Link).child("View details").on_click(move |_, _, cx| {
                waffle.update(cx, |this, cx| open(this, user.clone(), cx)).ok();
            });
            ui::col()
                .gap_2()
                .child(div().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child(ask))
                .child(ui::row().gap_3().child(ui::settings_text(name, Some(line), cx).flex_1()).child(details.flex_none()))
        });
        ui::col().gap_5().child(points).children(other)
    }
}

// One name to type: its field, up to Discord's limit, and a link that empties it.
struct NameForm {
    label: &'static str,
    reset: &'static str,
    input: Entity<InputState>,
}

impl NameForm {
    fn view(label: &'static str, reset: &'static str, value: &str, placeholder: &str, window: &mut Window, cx: &mut Context<Waffle>) -> Entity<Self> {
        let waffle = cx.weak_entity();
        cx.new(|cx| Self::new((label, reset), value, placeholder, waffle, window, cx))
    }

    fn new((label, reset): (&'static str, &'static str), value: &str, placeholder: &str, waffle: WeakEntity<Waffle>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_owned()).default_value(value.to_owned()).validate(|text, _| text.chars().count() <= NICKNAME_MAX));
        cx.subscribe_in(&input, window, move |_, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                let waffle = waffle.clone();
                window.defer(cx, move |window, cx| drop(waffle.update(cx, |this, cx| this.confirm_dialog(window, cx))));
            }
            InputEvent::Change => cx.notify(), // lint-allow(waffle-notify): notifies this form's own view, for its reset button, not Waffle
            _ => {}
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the form that owns the field
        input.update(cx, |state, cx| state.focus(window, cx));
        Self { label, reset, input }
    }

    fn value(&self, cx: &App) -> Option<String> {
        Some(self.input.read(cx).value().trim().to_owned()).filter(|v| !v.is_empty())
    }
}

impl Render for NameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("NameForm");
        let focus = self.input.read(cx).focus_handle(cx);
        let field = ui::Input::new("name-form-field", Input::new(&self.input), &focus);
        let reset = self.value(cx).is_some().then(|| {
            let label: SharedString = self.reset.into();
            ui::row().child(ui::Button::new("name-form-reset").variant(ui::ButtonVariant::Link).child(label).on_click(cx.listener(|this, _, window, cx| {
                this.input.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                    state.focus(window, cx);
                });
                cx.notify();
            })))
        });
        ui::Field::new(self.label, cx).child(field).children(reset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str) -> User {
        User { id: id.into(), name: id.into(), ..Default::default() }
    }

    #[test]
    fn a_changed_relationship_keeps_what_was_known() {
        let mut people = vec![Relationship { user: person("1"), kind: Relation::Incoming, note: Some("hi".into()), stranger: true, ..Default::default() }];
        put_relation(&mut people, "1", Some((person("1"), Relation::Friend)));
        assert_eq!((people.len(), people[0].kind, people[0].note.as_deref(), people[0].stranger), (1, Relation::Friend, Some("hi"), false));
        people[0].nickname = Some("birdie".into());
        put_relation(&mut people, "1", Some((person("1"), Relation::Blocked)));
        assert_eq!((people[0].nickname.clone(), people[0].since.clone()), (None, None));
        put_relation(&mut people, "1", None);
        assert!(people.is_empty());
    }

    #[test]
    fn request_errors_use_discords_copy() {
        let error = |status, code| ApiError { status, code, text: "raw".into() };
        assert_eq!(befriend_error(&error(400, Some(80000)), "rosa"), "rosa is not accepting friend requests. They'll have to add you to become friends.");
        assert_eq!(befriend_error(&error(400, Some(80007)), "rosa"), "You're already friends with that user!");
        assert_eq!(befriend_error(&error(400, Some(30059)), "rosa"), "You've maxed out your block list.");
        assert_eq!(befriend_error(&error(429, None), "rosa"), "You're sending friend requests too quickly!");
        assert_eq!(befriend_error(&error(404, None), "rosa"), "Hm, didn't work. Double check that the username is correct.");
        assert_eq!(befriend_error(&error(0, None), "rosa"), "raw");
    }
}
