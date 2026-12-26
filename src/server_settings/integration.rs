// One app in the server: who added it, what it may do, who may use its commands and where, and taking it out.
mod abilities;

use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};
use serde_json::{Value, json};

use abilities::Look;

use super::{access::Page, api::{self, Call}, perms};
use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::{ChannelKind, ListItem, Method, avatar_url, perm},
    icons::Glyph,
    palette,
    ui::{self, Notice},
};

const MOST: usize = 100;
const MEMBER_CAP: usize = 100;
const LIST_HEIGHT: f32 = 380.;
// How far under its trigger a list opens.
const DROP: f32 = 40.;

#[derive(Clone, Debug, PartialEq)]
pub struct Integration {
    pub id: String,
    pub name: String,
    pub by: Option<String>,
    pub app_id: Option<String>,
    bot_id: Option<String>,
    face: Option<String>,
    added: Option<String>,
    scopes: Vec<String>,
}

impl Integration {
    pub fn parse(v: &Value) -> Option<Self> {
        let app = &v["application"];
        let id = v["id"].as_str()?.to_owned();
        Some(Integration {
            app_id: app["id"].as_str().map(str::to_owned),
            bot_id: app["bot"]["id"].as_str().map(str::to_owned),
            face: app["bot"]["id"].as_str().map(|bot| avatar_url(bot, app["bot"]["avatar"].as_str())),
            // Not verified: that an integration's own id is the moment it was added; one that is the app's or bot's id says nothing.
            added: (![&app["id"], &app["bot"]["id"]].iter().any(|v| v.as_str() == Some(id.as_str()))).then(|| crate::system_message::snowflake_ms(&id)).filter(|&ms| ms > 0).and_then(|ms| chrono::DateTime::from_timestamp_millis(ms as i64)).map(|at| at.with_timezone(&chrono::Local).format("%b %-d, %Y").to_string()),
            scopes: v["scopes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
            name: v["name"].as_str().unwrap_or("App").to_owned(),
            by: v["user"]["global_name"].as_str().or(v["user"]["username"].as_str()).map(str::to_owned),
            id,
        })
    }

    pub fn added_line(&self) -> Option<String> {
        match (&self.added, &self.by) {
            (Some(on), Some(by)) => Some(format!("Added on {on} by {by}")),
            (Some(on), None) => Some(format!("Added on {on}")),
            (None, by) => by.as_ref().map(|by| format!("Added by {by}")),
        }
    }

    pub fn mark(&self, cx: &gpui_kit::App) -> AnyElement {
        match &self.face {
            Some(face) => ui::Avatar::new(face.clone(), ui::AVATAR_MD).flex_none().into_any_element(),
            None => ui::ItemMedia::icon(Glyph::AppWindow, palette::selected(cx), palette::strong(cx)).flex_none().into_any_element(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Role = 1,
    User = 2,
    Channel = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Override {
    id: String,
    kind: Kind,
    allow: bool,
}

fn parse_overrides(v: &Value) -> Vec<Override> {
    let one = |v: &Value| {
        let kind = match v["type"].as_u64()? {
            1 => Kind::Role,
            2 => Kind::User,
            3 => Kind::Channel,
            _ => return None,
        };
        Some(Override { id: v["id"].as_str()?.to_owned(), kind, allow: v["permission"].as_bool()? })
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

struct Command {
    id: String,
    name: String,
    detail: String,
    // The permissions Discord asks of members for it.
    needs: Option<u64>,
}

fn parse_command(v: &Value) -> Option<Command> {
    let name = v["name_default"].as_str().or(v["name"].as_str())?;
    // 1 is a slash command; the others sit in the user and message menus.
    let slash = v["type"].as_u64().unwrap_or(1) == 1;
    Some(Command { id: v["id"].as_str()?.to_owned(), name: if slash { format!("/{name}") } else { name.to_owned() }, detail: v["description"].as_str().unwrap_or_default().to_owned(), needs: v["default_member_permissions"].as_str().and_then(|s| s.parse().ok()) })
}

// Discord's stand-in id for every channel of a server.
fn all_channels(guild_id: &str) -> String {
    guild_id.parse::<u64>().map_or_else(|_| "0".into(), |id| id.saturating_sub(1).to_string())
}

fn value(list: &[Override], id: &str) -> Option<bool> {
    list.iter().find(|o| o.id == id).map(|o| o.allow)
}

// Whether a member may use a command: their own override, then their roles (one that allows is enough), then
// everyone's; the command's own answers come before the app's.
fn usable(layers: [&[Override]; 2], user: &str, roles: &[String], guild_id: &str) -> bool {
    for list in layers {
        if let Some(own) = value(list, user) {
            return own;
        }
        let said: Vec<bool> = roles.iter().filter(|r| *r != guild_id).filter_map(|r| value(list, r)).collect();
        if !said.is_empty() {
            return said.contains(&true);
        }
        if let Some(all) = value(list, guild_id) {
            return all;
        }
    }
    true
}

fn save_call(app_id: &str, guild_id: &str, target: &str, list: &[Override]) -> Call {
    // On the app itself everyone and every channel are allowed unless said otherwise, so that goes unsaid.
    let everywhere = [guild_id.to_owned(), all_channels(guild_id)];
    let sent: Vec<Value> = list.iter().filter(|o| target != app_id || !o.allow || !everywhere.contains(&o.id)).map(|o| json!({ "id": o.id, "type": o.kind as u8, "permission": o.allow })).collect();
    Call::new(Method::PUT, format!("/applications/{app_id}/guilds/{guild_id}/commands/{target}/permissions"), Some(json!({ "permissions": sent })))
}

// Us, for the two things Discord won't let you deny.
#[derive(Default)]
struct Us {
    id: String,
    roles: Vec<String>,
    admin: bool,
    owner: bool,
    top: i64,
    // Manage Server and Manage Roles together.
    may_edit: bool,
}

struct Pick {
    id: String,
    name: String,
    kind: Kind,
    position: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choosing {
    People,
    Channels,
}

pub struct ManageApp {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    app: Integration,
    us: Us,
    picks: Vec<Pick>,
    commands: Load<Vec<Command>>,
    // Saved overrides by the command they're for, the app's own under its id.
    // lint-allow(unbounded-growth): one app's commands, 100 at most
    saved: HashMap<String, Vec<Override>>,
    // The command (or app) open for editing, and its list as edited.
    editing: Option<String>,
    draft: Vec<Override>,
    choosing: Option<Choosing>,
    look: Option<Look>,
    // The roles' permissions, and everyone's, for what the bot may do.
    everyone: u64,
    role_bits: Vec<(String, u64)>,
    members: Entity<crate::members::Members>,
    hooks: Vec<super::lists::Hook>,
    busy: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl ManageApp {
    fn app_id(&self) -> &str {
        self.app.app_id.as_deref().unwrap_or_default()
    }

    fn list(&self, target: &str) -> &[Override] {
        self.saved.get(target).map_or(&[], Vec::as_slice)
    }

    fn name_of(&self, id: &str) -> String {
        if id == self.guild_id {
            return "@everyone".into();
        }
        if id == all_channels(&self.guild_id) {
            return "All Channels".into();
        }
        self.picks.iter().find(|p| p.id == id).map_or_else(|| "Unknown".into(), |p| p.name.clone())
    }

    // Why this can't be denied, if it can't.
    fn refusal(&self, after: &[Override], changed: &str) -> Option<String> {
        let role = self.picks.iter().find(|p| p.id == changed && p.kind == Kind::Role);
        if role.is_some_and(|r| r.position >= self.us.top) && !self.us.owner && value(after, changed) == Some(false) {
            return Some("Cannot modify permission to explicitly deny a role higher or equal to your highest role!".into());
        }
        let target = self.editing.as_deref().unwrap_or_default();
        let app: &[Override] = if target == self.app_id() { &[] } else { self.list(self.app_id()) };
        let locked = !self.us.admin && !usable([after, app], &self.us.id, &self.us.roles, &self.guild_id) && usable([&self.draft, app], &self.us.id, &self.us.roles, &self.guild_id);
        locked.then(|| format!("You cannot deny access for {} because it will remove your access as well. Grant access to another role or yourself before trying again.", self.name_of(changed)))
    }

    fn change(&mut self, id: String, kind: Kind, to: Option<bool>, cx: &mut Context<Self>) {
        let mut after = self.draft.clone();
        after.retain(|o| o.id != id);
        if let Some(allow) = to {
            let at = self.draft.iter().position(|o| o.id == id).unwrap_or(after.len()).min(after.len());
            after.insert(at, Override { id: id.clone(), kind, allow });
        }
        self.error = match after.len() > MOST {
            true => Some("You have reached the maximum number of permission overrides.".into()),
            false => self.refusal(&after, &id).map(SharedString::from),
        };
        if self.error.is_none() {
            self.draft = after;
        }
        cx.notify();
    }

    fn open(&mut self, target: String, cx: &mut Context<Self>) {
        self.draft = self.list(&target).to_vec();
        (self.editing, self.choosing, self.error) = (Some(target), None, None);
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.editing.clone() else { return };
        (self.busy, self.error) = (true, None);
        let (call, view, draft) = (save_call(self.app_id(), &self.guild_id, &target, &self.draft), cx.weak_entity(), self.draft.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(v) => {
                        let kept = if v["permissions"].is_array() { parse_overrides(&v["permissions"]) } else { draft };
                        view.update(cx, |v, cx| {
                            v.saved.insert(target, kept);
                            (v.busy, v.editing, v.choosing) = (false, None, None);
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

    fn remove(&mut self, cx: &mut Context<Self>) {
        let (gid, id, name) = (self.guild_id.clone(), self.app.id.clone(), self.app.name.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.close_admin_dialog(cx);
                this.confirm_delete(format!("Are you sure you want to remove {name}?"), "Removing this integration will remove any apps (including bots and webhooks) on this page from your server. This action cannot be undone.", "Remove App", move |this, _, cx| this.act_and_reload(api::remove_integration(&gid, &id), Page::Integrations, cx), cx);
            })
            .ok();
    }

    // One subject: allowed or not, and off the list again unless it's everyone or every channel.
    fn subject(&self, id: String, kind: Kind, base: Option<bool>, cx: &mut Context<Self>) -> AnyElement {
        let explicit = value(&self.draft, &id);
        let on = explicit.or(base).unwrap_or(true);
        let locked = !self.us.may_edit;
        let (flip, clear) = (id.clone(), id.clone());
        let switch = ui::Switch::new(SharedString::from(format!("app-allow-{id}"))).checked(on);
        let switch = if locked { switch.opacity(admin_dialog::RESTING) } else { switch.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.change(flip.clone(), kind, Some(!on), cx))) };
        let remove = (explicit.is_some() && !locked).then(|| {
            let tip = if base.is_some() { "Reset" } else { "Remove" };
            ui::Button::new(SharedString::from(format!("app-clear-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text(tip).on_click(cx.listener(move |this, _, _, cx| this.change(clear.clone(), kind, None, cx)))
        });
        ui::row().gap_3().py_1p5().child(ui::line(self.name_of(&id)).flex_1().text_color(palette::text(cx))).children(remove).child(switch).into_any_element()
    }

    fn section(&self, which: Choosing, base: Option<bool>, cx: &mut Context<Self>) -> AnyElement {
        let people = which == Choosing::People;
        let first = if people { self.guild_id.clone() } else { all_channels(&self.guild_id) };
        let kind_of = |k: Kind| (k == Kind::Channel) != people;
        let mut rows = vec![self.subject(first.clone(), if people { Kind::Role } else { Kind::Channel }, base, cx)];
        rows.extend(self.draft.iter().filter(|o| kind_of(o.kind) && o.id != first).map(|o| (o.id.clone(), o.kind)).collect::<Vec<_>>().into_iter().map(|(id, kind)| self.subject(id, kind, None, cx)));
        let open = self.choosing == Some(which);
        let trigger = ui::Select::new(if people { "app-add-people" } else { "app-add-channels" }, None, if people { "Add roles or members" } else { "Add channels" }.to_owned(), open, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.choosing = (!open).then_some(which);
            cx.notify();
        }));
        let list = open.then(|| {
            let options: Vec<(String, String, bool)> = self.picks.iter().filter(|p| kind_of(p.kind)).map(|p| (p.id.clone(), p.name.clone(), value(&self.draft, &p.id).is_some())).collect();
            let (toggler, closer) = (cx.weak_entity(), cx.weak_entity());
            let toggle = move |id: String, _: &mut Window, cx: &mut gpui_kit::App| {
                toggler
                    .update(cx, |this, cx| {
                        let Some(kind) = this.picks.iter().find(|p| p.id == id).map(|p| p.kind) else { return };
                        let to = value(&this.draft, &id).is_none().then_some(true);
                        this.change(id, kind, to, cx);
                    })
                    .ok();
            };
            let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                closer
                    .update(cx, |this, cx| {
                        this.choosing = None;
                        cx.notify();
                    })
                    .ok();
            };
            ui::Select::check_options(if people { "app-people-options" } else { "app-channel-options" }, &options, DROP, toggle, dismiss, cx)
        });
        let add = self.us.may_edit.then(|| div().relative().w_full().child(trigger).children(list));
        ui::Field::new(if people { "Roles & Members" } else { "Channels" }, cx).child(ui::col().children(rows)).children(add).into_any_element()
    }

    fn editor(&self, target: &str, cx: &mut Context<Self>) -> AnyElement {
        let on_app = target == self.app_id();
        let app = self.list(self.app_id());
        let base = |id: &str| if on_app { Some(true) } else { Some(value(app, id).unwrap_or(true)) };
        let title = match &self.commands {
            Load::Ready(all) if !on_app => all.iter().find(|c| c.id == target).map(|c| c.name.clone()),
            _ => None,
        };
        let body = if self.us.may_edit { "Restrict usage of this application's commands to roles, users, and channels." } else { "You need Manage Server and Manage Roles to change these." };
        let content = ui::col()
            .id("app-overrides")
            .gap_5()
            .max_h(px(LIST_HEIGHT))
            .child(self.section(Choosing::People, base(&self.guild_id), cx))
            .child(self.section(Choosing::Channels, base(&all_channels(&self.guild_id)), cx));
        let changed = self.draft != self.list(target);
        let back = ui::Button::new("app-overrides-back").variant(ui::ButtonVariant::Secondary).child("Back").on_click(cx.listener(|this, _, _, cx| {
            (this.editing, this.choosing, this.error) = (None, None, None);
            cx.notify();
        }));
        let save = ui::Button::new("app-overrides-save").disabled(!changed || self.busy).loading(self.busy.then_some("Saving")).child("Save Changes").on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        ui::col()
            .gap_4()
            .child(admin_dialog::head(title.unwrap_or_else(|| "Command Permissions".into()), body, cx))
            .children(self.needs(target, cx))
            .child(ui::ScrollArea::faded(content, &self.scroll, palette::surface(palette::Level::Overlay, cx)))
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::DialogFooter::new().child(back).child(save))
            .into_any_element()
    }

    fn command_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Load::Ready(all) = &self.commands else { return Vec::new() };
        let whole = Command { id: self.app_id().to_owned(), name: "All commands".into(), detail: String::new(), needs: None };
        let row = |c: &Command, cx: &mut Context<Self>| {
            let (id, marked) = (c.id.clone(), !self.list(&c.id).is_empty());
            ui::DropdownMenuItem::new(SharedString::from(format!("app-command-{id}")), cx)
                .child(ui::col().flex_1().child(ui::line(c.name.clone()).text_color(palette::strong(cx))).when(!c.detail.is_empty(), |d| d.child(ui::line(c.detail.clone()).text_size(ui::TEXT_XS).text_color(palette::muted(cx)))))
                .when(marked, |d| d.child(div().flex_none().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("Has Overrides")))
                .on_click(cx.listener(move |this, _, _, cx| this.open(id.clone(), cx)))
                .into_any_element()
        };
        let mut rows = vec![row(&whole, cx)];
        rows.extend(all.iter().map(|c| row(c, cx)));
        rows
    }
}

impl Render for ManageApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ManageApp");
        if let Some(look) = self.look.clone() {
            return self.look_page(&look, cx);
        }
        if let Some(target) = self.editing.clone() {
            return self.editor(&target, cx);
        }
        let who = ui::row().gap_3().child(self.app.mark(cx)).child(admin_dialog::head(self.app.name.clone(), self.app.added_line().unwrap_or_default(), cx).flex_1());
        let scopes = (!self.app.scopes.is_empty()).then(|| ui::Field::new("Scopes", cx).child(div().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::text(cx)).child(self.app.scopes.join(", "))));
        let commands = self.app.app_id.is_some().then(|| {
            let inner = match &self.commands {
                Load::Loading => ui::Skeleton::new("app-commands-loading").h_3().w_full().into_any_element(),
                Load::Failed(error) => ui::FieldError::new(format!("Couldn't load its commands: {error}"), cx).into_any_element(),
                Load::Ready(_) => {
                    let rows = self.command_rows(cx);
                    // lint-allow(unvirtualized-list): one app's commands, 100 slash and 10 menu ones at most
                    let list = ui::col().id("app-commands").max_h(px(LIST_HEIGHT)).children(rows);
                    ui::ScrollArea::faded(list, &self.scroll, palette::surface(palette::Level::Overlay, cx)).into_any_element()
                }
            };
            ui::Field::new("Command Permissions", cx).child(inner)
        });
        let waffle = self.waffle.clone();
        let footer = ui::DialogFooter::new()
            .child(ui::Button::new("app-remove").variant(ui::ButtonVariant::Destructive).child("Remove App").on_click(cx.listener(|this, _, _, cx| this.remove(cx))))
            .child(ui::Button::new("app-done").variant(ui::ButtonVariant::Secondary).child("Close").on_click(move |_, _, cx| admin_dialog::close(&waffle, cx)));
        ui::col().gap_4().child(who).children(scopes).children(self.bot_row(cx)).children(self.hook_rows(cx)).children(commands).child(footer).into_any_element()
    }
}

impl Waffle {
    pub(super) fn open_integration(&mut self, app: Integration, cx: &mut Context<Self>) {
        let Some(guild) = self.server_settings.as_ref().and_then(|v| self.guilds.iter().find(|g| g.id == v.guild_id)) else { return };
        let guild_id = guild.id.clone();
        let mut roles: Vec<_> = guild.roles.iter().filter(|r| r.id != guild.id).collect();
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        let mut picks: Vec<Pick> = roles.into_iter().map(|r| Pick { id: r.id.clone(), name: format!("@{}", r.name), kind: Kind::Role, position: r.position }).collect();
        let listed = self.members.read(cx).lists.get(&guild_id).into_iter().flatten().filter_map(|item| match item {
            ListItem::Member(m) => Some(&m.user),
            ListItem::Group { .. } => None,
        });
        let mut people: Vec<Pick> = listed.map(|u| Pick { id: u.id.clone(), name: u.name.clone(), kind: Kind::User, position: 0 }).collect();
        people.sort_by_cached_key(|p| p.name.to_lowercase());
        people.dedup_by(|a, b| a.id == b.id);
        people.truncate(MEMBER_CAP);
        if let Some(me) = &self.me
            && !people.iter().any(|p| p.id == me.id)
        {
            people.push(Pick { id: me.id.clone(), name: me.name.clone(), kind: Kind::User, position: 0 });
        }
        picks.extend(people);
        picks.extend(guild.channels.iter().filter(|c| c.kind != ChannelKind::Category).map(|c| Pick { id: c.id.clone(), name: format!("#{}", c.name), kind: Kind::Channel, position: 0 }));
        let (my, top) = (guild.my_roles.clone(), guild.top_position(self.my_id()));
        let owner = guild.owner_id.as_deref() == Some(self.my_id());
        let can = |bit| guild.can(self.my_id(), bit);
        let us = Us { id: self.my_id().to_owned(), roles: my, admin: owner || can(perms::ADMINISTRATOR), owner, top, may_edit: can(perms::MANAGE_GUILD) && can(perm::MANAGE_ROLES) };
        let everyone = guild.roles.iter().find(|r| r.id == guild.id).map_or(0, |r| r.permissions);
        let role_bits = guild.roles.iter().map(|r| (r.id.clone(), r.permissions)).collect();
        if let (Some(client), Some(bot)) = (&self.client, &app.bot_id) {
            client.request_members(&guild_id, vec![bot.clone()]);
        }
        let members = self.members.clone();
        let (waffle, app_id) = (cx.weak_entity(), app.app_id.clone());
        let view = cx.new(|cx: &mut Context<ManageApp>| {
            cx.observe(&members, |_, _, cx| cx.notify()).detach(); // lint-allow(global-notify, detached-task): the dialog's own entity, and the observation ends with it
            ManageApp { look: None, everyone, role_bits, members, hooks: Vec::new(), waffle, guild_id: guild_id.clone(), app, us, picks, commands: Load::Loading, saved: HashMap::new(), editing: None, draft: Vec::new(), choosing: None, busy: false, error: None, scroll: ScrollHandle::new() }
        });
        if let Some(app_id) = app_id {
            let weak = view.downgrade();
            self.server_call(Call::new(Method::GET, format!("/guilds/{guild_id}/application-commands/{app_id}"), None), move |_, result, cx| {
                weak.update(cx, |v, cx| {
                    v.took(result);
                    cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                })
                .ok();
            }, cx);
        }
        self.open_admin_dialog(view, ui::DIALOG_MD, cx);
        self.fill_app_hooks(cx);
    }
}

impl ManageApp {
    fn took(&mut self, result: Result<Value, String>) {
        match result {
            Ok(v) => {
                self.commands = Load::Ready(v["application_commands"].as_array().into_iter().flatten().filter_map(parse_command).collect());
                self.saved = v["permissions"].as_array().into_iter().flatten().filter_map(|p| Some((p["id"].as_str()?.to_owned(), parse_overrides(&p["permissions"])))).collect();
            }
            Err(error) => self.commands = Load::Failed(error),
        }
    }
}

pub fn demo(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    let made = |id: &str, name: &str| json!({ "id": id, "name": name, "scopes": ["bot", "applications.commands"], "user": { "username": "kiwi" }, "application": { "id": "900", "bot": { "id": "901" } } });
    let apps: Vec<Integration> = [made("1101234567890123456", "Clip bot"), made("1101234567890123457", "An app whose name keeps going well past where any sensible label would stop")].iter().filter_map(Integration::parse).collect();
    let first = apps.first().cloned();
    if let Some(lists) = waffle.lists() {
        lists.integrations = Load::Ready(apps);
    }
    let Some(app) = first.filter(|_| scene != "server-settings-integrations") else { return };
    waffle.open_integration(app, cx);
    let Some(view) = waffle.admin_form::<ManageApp>() else { return };
    let (editing, bot) = (scene == "server-settings-command-permissions", scene == "server-settings-integration-bot");
    crate::members::Members::write(&waffle.members, cx, |m| {
        m.roles.entry("1".into()).or_default().insert("901".into(), vec!["bot".into()]);
    });
    // After the offline request has failed, so its answer doesn't replace this.
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
        view.update(cx, |v, cx| {
            let role = v.picks.iter().find(|p| p.kind == Kind::Role).map(|p| p.id.clone()).unwrap_or_default();
            v.took(Ok(json!({ "application_commands": [{ "id": "1", "name": "clip", "description": "Save the last thirty seconds", "default_member_permissions": "8200" }, { "id": "2", "name": "clips", "description": "List the clips made here" }, { "id": "3", "name": "Report clip", "type": 3 }], "permissions": [{ "id": "1", "permissions": [{ "id": v.guild_id, "type": 1, "permission": false }, { "id": role, "type": 1, "permission": true }] }] })));
            v.us.may_edit = true;
            if editing {
                v.open("1".into(), cx);
            }
            if bot {
                v.show_look(Some(Look::Bot), cx);
            }
            cx.notify(); // lint-allow(global-notify, waffle-notify): notifies the dialog's own entity, not Waffle
        });
    })
    // lint-allow(detached-task): one short timer in a demo scene
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(id: &str, kind: Kind, allow: bool) -> Override {
        Override { id: id.into(), kind, allow }
    }

    #[test]
    fn your_own_answer_beats_your_roles_and_the_command_beats_the_app() {
        let roles = ["mod".to_owned(), "art".to_owned()];
        let app = [set("9", Kind::Role, false)];
        assert!(!usable([&[], &app], "me", &roles, "9"));
        assert!(usable([&[set("mod", Kind::Role, true), set("art", Kind::Role, false)], &app], "me", &roles, "9"));
        assert!(!usable([&[set("me", Kind::User, false), set("mod", Kind::Role, true)], &app], "me", &roles, "9"));
        assert!(usable([&[], &[]], "me", &roles, "9"));
    }

    #[test]
    fn the_app_leaves_its_defaults_unsaid_and_a_command_does_not() {
        let list = [set("9", Kind::Role, true), set("8", Kind::Channel, false)];
        let sent = |target: &str| save_call("app", "9", target, &list).body.map(|b| b["permissions"].as_array().map_or(0, Vec::len));
        assert_eq!((sent("app"), sent("cmd")), (Some(1), Some(2)));
        assert_eq!(all_channels("9"), "8");
    }

    #[test]
    fn reads_an_integration() {
        let app = Integration::parse(&json!({ "id": "1101234567890123456", "name": "Clip bot", "scopes": ["bot"], "user": { "username": "kiwi" }, "application": { "id": "900", "bot": { "id": "5" } } })).expect("an integration");
        assert!(app.added_line().is_some_and(|l| l.starts_with("Added on ") && l.ends_with(" by kiwi")));
        assert_eq!(app.app_id.as_deref(), Some("900"));
    }
}
