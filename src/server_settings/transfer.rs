// Transfer Ownership: who gets the server, that you know what it means, then the code Discord wants. An account
// with 2FA is asked by the shared code dialog (mfa.rs); one without gets a code by email, typed here.
use gpui_kit::{
    AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    div,
};
use serde_json::json;

use super::api::Call;
use crate::{
    Waffle, admin_dialog,
    discord::Method,
    icons::Glyph,
    menu::{Entry, item},
    palette,
    ui::{self, Notice},
};

const CODE_DIGITS: usize = 6;

pub struct TransferOwnership {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    server: String,
    user_id: String,
    // Their username, the name shown in this server when it differs, and both faces.
    username: String,
    nick: Option<String>,
    mine: String,
    theirs: String,
    // Partnered or Verified: Discord moves those itself.
    blocked: bool,
    two_factor: bool,
    known: bool,
    code: Entity<InputState>,
    // The code is on its way to our email.
    mailed: bool,
    busy: bool,
    error: Option<SharedString>,
    _typing: Subscription,
}

fn transfer_call(guild_id: &str, user_id: &str, code: Option<&str>) -> Call {
    Call::new(Method::PATCH, format!("/guilds/{guild_id}"), Some(json!({ "owner_id": user_id, "code": code })))
}

fn digits(typed: &str) -> String {
    typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect()
}

impl TransferOwnership {
    fn next(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !self.two_factor && !self.mailed {
            return self.mail(cx);
        }
        let code = digits(&self.code.read(cx).value());
        if self.mailed && code.len() < CODE_DIGITS {
            return;
        }
        (self.busy, self.error) = (true, None);
        let call = transfer_call(&self.guild_id, &self.user_id, self.mailed.then_some(code.as_str()));
        let (view, guild_id, user_id) = (cx.weak_entity(), self.guild_id.clone(), self.user_id.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        if let Some(guild) = this.guilds.iter_mut().find(|g| g.id == guild_id) {
                            guild.owner_id = Some(user_id);
                        }
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        this.show_toast("Transfer successful!", cx);
                        cx.notify(); // lint-allow(global-notify): the crown in the member list, the server's menu and its settings all follow the owner
                    }
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }

    fn mail(&mut self, cx: &mut Context<Self>) {
        (self.busy, self.error) = (true, None);
        let view = cx.weak_entity();
        let call = Call::new(Method::PUT, format!("/guilds/{}/pincode", self.guild_id), None);
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        view.update(cx, |v, cx| {
                            (v.busy, v.mailed) = (false, true);
                            cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                        })
                        .ok();
                    }
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }
}

fn what(server: &str, username: &str, nick: Option<&str>) -> String {
    let aka = nick.map(|n| format!(", AKA {n}")).unwrap_or_default();
    format!("This will transfer ownership of {server} to {username}{aka}. This cannot be undone!")
}

impl Render for TransferOwnership {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("TransferOwnership");
        let head = |body: String, cx: &Context<Self>| admin_dialog::head("Transfer Ownership", body, cx);
        if self.blocked {
            let words = "Partnered or Verified servers must reach out to the Community team for ownership transfer requests.";
            let waffle = self.waffle.clone();
            return ui::col().gap_4().child(head(String::new(), cx)).child(ui::Alert::new(Notice::Warning, Glyph::Warning, "This server can't be transferred here", words, cx)).child(ui::DialogFooter::new().child(ui::Button::new("transfer-close").child("Okay").on_click(move |_, _, cx| admin_dialog::close(&waffle, cx))));
        }
        let error = self.error.clone().map(|e| ui::FieldError::new(e, cx));
        let ready = if self.mailed { digits(&self.code.read(cx).value()).len() >= CODE_DIGITS } else { self.known };
        let actions = admin_dialog::actions(&self.waffle, "Transfer Ownership", ui::ButtonVariant::Destructive, ready, self.busy.then_some("Transferring"), |v: &mut Self, _, cx| v.next(cx), cx);
        if self.mailed {
            let focus = self.code.read(cx).focus_handle(cx);
            let resend = ui::Button::new("transfer-resend").variant(ui::ButtonVariant::Link).disabled(self.busy).child("Resend Code").on_click(cx.listener(|this, _, _, cx| this.mail(cx)));
            return ui::col()
                .gap_4()
                .child(head("Check your email: we sent you a verification code. Enter it here to verify you're really you.".into(), cx))
                .child(ui::Field::new("Verification code", cx).child(ui::Input::new("transfer-code", Input::new(&self.code).appearance(false), &focus)))
                .children(error)
                .child(ui::row().child(resend))
                .child(actions);
        }
        let known = self.known;
        let faces = ui::row().justify_center().gap_3().child(ui::Avatar::new(self.mine.clone(), ui::AVATAR_XL)).child(ui::Icon::new(Glyph::ArrowRight).size(ui::ICON_LG).text_color(palette::muted(cx))).child(ui::Avatar::new(self.theirs.clone(), ui::AVATAR_XL));
        let acknowledge = ui::DropdownMenuItem::new("transfer-known", cx)
            .child(ui::Checkbox::new("transfer-known-check").checked(if known { ui::Check::On } else { ui::Check::Off }))
            .child(div().flex_1().min_w_0().line_height(ui::LINE_SM).text_color(palette::text(cx)).child(format!("I acknowledge that by transferring ownership of this server to {}, it officially belongs to them.", self.username)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.known = !known;
                cx.notify();
            }));
        ui::col().gap_4().child(head(what(&self.server, &self.username, self.nick.as_deref()), cx)).child(faces).child(acknowledge).children(error).child(actions)
    }
}

impl Waffle {
    pub(crate) fn transfer_entry(&self, guild: &crate::discord::Guild, user: &crate::discord::User) -> Option<Entry> {
        let mine = guild.owner_id.as_deref() == Some(self.my_id());
        let (gid, user) = (guild.id.clone(), user.clone());
        (mine && !user.bot).then(|| item("Transfer Ownership", move |this, window, cx| this.open_transfer(&gid, &user, window, cx)).danger().icon(Glyph::UserGear).entry())
    }

    pub(crate) fn open_transfer(&mut self, guild_id: &str, user: &crate::discord::User, window: &mut Window, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let (server, blocked) = (guild.name.clone(), guild.has_feature(crate::joining::features::PARTNERED) || guild.has_feature(crate::joining::features::VERIFIED));
        let username = if user.username.is_empty() { user.name.clone() } else { user.username.clone() };
        let nick = Some(user.name.clone()).filter(|n| *n != username);
        let mine = self.me.as_ref().map(|me| me.avatar.clone()).unwrap_or_default();
        let two_factor = self.my_account.mfa_enabled.unwrap_or(false);
        let (waffle, guild_id, user_id, theirs) = (cx.weak_entity(), guild_id.to_owned(), user.id.clone(), user.avatar.clone());
        let view = cx.new(|cx| {
            let code = cx.new(|cx| InputState::new(window, cx).placeholder("6-digit code"));
            let typing = cx.subscribe(&code, |this: &mut TransferOwnership, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.next(cx),
                // lint-allow(global-notify): this is the dialog's own view, not the app
                _ => cx.notify(),
            });
            TransferOwnership { waffle, guild_id, server, user_id, username, nick, mine, theirs, blocked, two_factor, known: false, code, mailed: false, busy: false, error: None, _typing: typing }
        });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    // "Require 2FA for moderator actions": the owner's to turn, and only with 2FA of their own.
    pub(super) fn ss_two_factor_row(&self, guild_id: &str, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        const TITLE: &str = "Require 2FA for moderator actions";
        const BODY: &str = "Moderators must have two-factor authentication enabled to ban, kick, or timeout members and delete messages. Only the server owner can change this setting if they have 2FA enabled.";
        // lint-allow(render-scan): one lookup of the open server per redraw, only while its settings page is open
        let guild = self.guilds.iter().find(|g| g.id == guild_id);
        let on = guild.is_some_and(|g| g.mfa_level == 1);
        let lock = two_factor_lock(guild.is_some_and(|g| g.owner_id.as_deref() == Some(self.my_id())), self.my_account.mfa_enabled.unwrap_or(false), guild.is_some_and(|g| g.has_feature("DISCOVERABLE")) && on);
        let Some(why) = lock else {
            let gid = guild_id.to_owned();
            return ui::settings_switch("ss-two-factor", TITLE, BODY, on, true, window, cx).on_click(cx.listener(move |this, _, _, cx| this.set_two_factor(gid.clone(), !on, cx))).into_any_element();
        };
        let link = (why == NEEDS_OWN).then(|| ui::Button::new("ss-two-factor-enable").variant(ui::ButtonVariant::Link).child("Enable it here").on_click(|_, _, cx| cx.open_url("https://discord.com/channels/@me")));
        let switch = ui::Switch::new("ss-two-factor-switch").checked(on).opacity(admin_dialog::RESTING);
        ui::Item::setting("ss-two-factor", true, cx).child(ui::settings_text(TITLE, Some(format!("{BODY} {why}")), cx)).children(link).child(switch).into_any_element()
    }

    fn set_two_factor(&mut self, guild_id: String, on: bool, cx: &mut Context<Self>) {
        let call = Call::new(Method::POST, format!("/guilds/{guild_id}/mfa"), Some(json!({ "level": u8::from(on) })));
        self.server_call(call, move |this, result, cx| match result {
            Ok(v) => {
                if let Some(guild) = this.guilds.iter_mut().find(|g| g.id == guild_id) {
                    guild.mfa_level = v["level"].as_u64().map_or(u8::from(on), |n| n as u8);
                }
                cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, and the sidebar's 2FA notice follows it
            }
            Err(error) => this.show_failure(error, cx),
        }, cx);
    }
}

const NEEDS_OWN: &str = "In order to change this setting, you must have 2FA enabled on your account.";

fn two_factor_lock(owner: bool, mine: bool, discoverable: bool) -> Option<&'static str> {
    match (owner, mine, discoverable) {
        (false, ..) => Some("Only the server owner is allowed to do this."),
        (true, false, _) => Some(NEEDS_OWN),
        (true, true, true) => Some("A server in Server Discovery keeps it on."),
        (true, true, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_who_gets_the_server() {
        assert_eq!(what("Night Owls", "wren", Some("Wren")), "This will transfer ownership of Night Owls to wren, AKA Wren. This cannot be undone!");
        assert_eq!(what("Night Owls", "wren", None), "This will transfer ownership of Night Owls to wren. This cannot be undone!");
    }

    #[test]
    fn the_emailed_code_goes_with_the_new_owner() {
        assert_eq!(digits(" 123-456 "), "123456");
        assert_eq!(transfer_call("9", "4", Some("123456")).body, Some(json!({ "owner_id": "4", "code": "123456" })));
    }

    #[test]
    fn only_an_owner_with_two_factor_turns_it() {
        assert_eq!(two_factor_lock(true, true, false), None);
        assert_eq!(two_factor_lock(true, false, false), Some(NEEDS_OWN));
        assert!(two_factor_lock(false, true, false).is_some() && two_factor_lock(true, true, true).is_some());
    }
}
