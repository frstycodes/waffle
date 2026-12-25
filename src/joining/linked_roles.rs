// Linked Roles, from the member's side: the server's roles that ask for an account, what each one wants, and
// taking or leaving the role. Accounts are linked in the browser; the list is checked again when Discord says so.
use gpui_kit::{AnyElement, AppContext as _, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div, px};
use serde_json::{Value, json};

use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::{Method, Role},
    icons::Glyph,
    menu::{Entry, item},
    palette,
    profile::connections::{brand_tile, platform},
    server_settings::{api::Call, requirement::Requirement},
    ui::{self, Icon},
};

const LIST_HEIGHT: f32 = 360.;

// One thing asked, whether we have it, and the app that asks.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    wants: Requirement,
    met: bool,
    described: Option<String>,
    app: Option<String>,
    verify_at: Option<String>,
}

pub(crate) type Groups = Vec<Vec<Asked>>;

fn parse_asked(v: &Value) -> Option<Asked> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    Some(Asked { wants: Requirement::parse(v)?, met: v["result"] == true, described: text(&v["description"]), app: text(&v["application"]["name"]), verify_at: text(&v["application"]["role_connections_verification_url"]).filter(|u| u.starts_with("https://")) })
}

pub(crate) fn parse_groups(v: &Value) -> Groups {
    v.as_array().into_iter().flatten().map(|g| g.as_array().into_iter().flatten().filter_map(parse_asked).collect()).collect()
}

// Any one whole group is enough.
fn earned(groups: &Groups) -> bool {
    groups.iter().any(|g| !g.is_empty() && g.iter().all(|a| a.met))
}

fn intro(groups: &Groups, role: &str) -> String {
    match (groups.len(), groups.first().map_or(0, Vec::len)) {
        (1, 1) => format!("You must verify the following account to get the role {role}"),
        (0 | 1, _) => format!("You must verify all of the following accounts to get the role {role}"),
        _ => format!("You must verify at least one of the following accounts to get the role {role}"),
    }
}

// The accounts asked for, each once with everything wanted of it.
pub(crate) fn accounts(groups: &Groups) -> Vec<Vec<Asked>> {
    let mut out: Vec<Vec<Asked>> = Vec::new();
    for asked in groups.iter().flatten() {
        match out.iter_mut().find(|a| a[0].wants.same_account(&asked.wants)) {
            Some(account) if account.iter().any(|a| a.wants == asked.wants) => {}
            Some(account) => account.push(asked.clone()),
            None => out.push(vec![asked.clone()]),
        }
    }
    out.sort_by_key(|a| a.iter().all(|a| a.met));
    out
}

// An account and what is asked of it, as someone who holds the role met it.
pub(crate) fn account_lines(account: &[Asked], cx: &gpui_kit::App) -> AnyElement {
    let first = &account[0];
    let (named, color) = platform(&first.wants.connection);
    let name = first.app.clone().unwrap_or_else(|| named.to_owned());
    let lines = account.iter().filter_map(|a| a.wants.words(a.described.as_deref())).map(|words| div().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)).child(words));
    ui::row().gap_3().child(brand_tile(&first.wants.connection, &name, color)).child(ui::col().flex_1().gap_0p5().child(ui::line(name.clone()).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx))).children(lines)).into_any_element()
}

pub(crate) struct LinkedRoles {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    roles: Vec<Role>,
    held: Vec<String>,
    open: Option<Role>,
    asked: Load<Groups>,
    busy: bool,
    error: Option<SharedString>,
    scroll: ScrollHandle,
}

impl LinkedRoles {
    fn show(&mut self, role: Role, cx: &mut Context<Self>) {
        (self.open, self.asked, self.error) = (Some(role), Load::Loading, None);
        self.check(cx);
        cx.notify();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        let Some(role) = self.open.as_ref().map(|r| r.id.clone()) else { return };
        let (view, call) = (cx.weak_entity(), Call::new(Method::GET, format!("/guilds/{}/roles/{role}/connections/eligibility", self.guild_id), None));
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |_, result, cx| {
                    view.update(cx, |v, cx| {
                        if v.open.as_ref().is_some_and(|r| r.id == role) {
                            v.asked = match result {
                                Ok(body) => Load::Ready(parse_groups(&body)),
                                Err(error) => Load::Failed(error),
                            };
                            cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                        }
                    })
                    .ok();
                }, cx);
            })
            .ok();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(role) = self.open.clone() else { return };
        (self.busy, self.error) = (true, None);
        let (view, gid) = (cx.weak_entity(), self.guild_id.clone());
        let call = Call::new(Method::POST, format!("/guilds/{gid}/roles/{}/connections/assign", role.id), None);
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        view.update(cx, |v, cx| {
                            v.held.push(role.id.clone());
                            (v.busy, v.open) = (false, None);
                            cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
                        })
                        .ok();
                        this.show_toast("Role granted!", cx);
                    }
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }

    fn leave(&mut self, role: Role, cx: &mut Context<Self>) {
        let gid = self.guild_id.clone();
        self.waffle
            .update(cx, |this, cx| {
                this.close_admin_dialog(cx);
                this.confirm("Leave Role", "You might lose access to certain channels and permissions if you leave this role.", "Leave Role", move |this, _, cx| this.leave_linked_role(&gid, &role, cx), cx);
            })
            .ok();
    }

    fn connect(&mut self, asked: &Asked, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(url) = &asked.verify_at {
            return cx.open_url(url);
        }
        let kind = asked.wants.connection.clone();
        self.waffle.update(cx, |this, cx| this.link_account(&kind, window, cx)).ok();
    }

    fn account_row(&self, i: usize, account: &[Asked], cx: &mut Context<Self>) -> AnyElement {
        let first = account[0].clone();
        let met = account.iter().all(|a| a.met);
        let (named, color) = platform(&first.wants.connection);
        let name = first.app.clone().unwrap_or_else(|| named.to_owned());
        let lines = account.iter().filter_map(|a| Some((a.wants.words(a.described.as_deref())?, a.met))).map(|(words, met)| div().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(if met { palette::muted(cx) } else { palette::danger_ink(cx) }).child(words));
        // An app that names no page of its own, and no service, can only be linked on Discord.
        let reachable = first.app.is_none() || first.verify_at.is_some();
        let end: AnyElement = match (met, reachable) {
            (true, _) => Icon::new(Glyph::Checkmark).size(ui::ICON_LG).flex_none().text_color(palette::status_in(crate::discord::Status::Online, cx)).into_any_element(),
            (false, true) => ui::Button::new(("linked-connect", i)).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Connect").on_click(cx.listener(move |this, _, window, cx| this.connect(&first, window, cx))).into_any_element(),
            (false, false) => div().flex_none().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("Link it on Discord").into_any_element(),
        };
        ui::row().gap_3().child(brand_tile(&account[0].wants.connection, &name, color)).child(ui::col().flex_1().gap_0p5().child(ui::line(name).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx))).children(lines)).child(end).into_any_element()
    }

    fn role_step(&self, role: &Role, cx: &mut Context<Self>) -> AnyElement {
        let (body, words, ready) = match &self.asked {
            Load::Loading => (ui::Skeleton::new("linked-loading").h_3().w_full().into_any_element(), String::new(), false),
            Load::Failed(error) => {
                let retry = ui::Button::retry("linked-retry").on_click(cx.listener(|this, _, _, cx| {
                    this.asked = Load::Loading;
                    this.check(cx);
                    cx.notify();
                }));
                (ui::row().gap_3().child(div().flex_1().min_w_0().child(ui::FieldError::new(error.clone(), cx))).child(retry).into_any_element(), String::new(), false)
            }
            Load::Ready(groups) => {
                let rows: Vec<AnyElement> = accounts(groups).iter().enumerate().map(|(i, a)| self.account_row(i, a, cx)).collect();
                // lint-allow(unvirtualized-list): the accounts one role asks for, a handful
                let list = ui::col().id("linked-accounts").gap_4().max_h(px(LIST_HEIGHT)).children(rows);
                (ui::ScrollArea::faded(list, &self.scroll, palette::surface(palette::Level::Overlay, cx)).into_any_element(), intro(groups, &role.name), earned(groups))
            }
        };
        let back = ui::Button::new("linked-back").variant(ui::ButtonVariant::Secondary).child("Back").on_click(cx.listener(|this, _, _, cx| {
            (this.open, this.error) = (None, None);
            cx.notify();
        }));
        let again = ui::Button::new("linked-again").variant(ui::ButtonVariant::Ghost).child("Check again").on_click(cx.listener(|this, _, _, cx| this.check(cx)));
        let finish = ui::Button::new("linked-finish").disabled(!ready || self.busy).loading(self.busy.then_some("Finishing")).child("Finish").on_click(cx.listener(|this, _, _, cx| this.finish(cx)));
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Connect your accounts", words, cx))
            .child(body)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::settings_caption("This information will be used to verify your identity to the server.", cx))
            .child(ui::DialogFooter::new().child(back).child(again).child(finish))
            .into_any_element()
    }
}

impl Render for LinkedRoles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("LinkedRoles");
        if let Some(role) = self.open.clone() {
            return self.role_step(&role, cx);
        }
        let rows: Vec<AnyElement> = self
            .roles
            .iter()
            .map(|role| {
                let (held, picked) = (self.held.contains(&role.id), role.clone());
                let tint = if role.color == 0 { palette::muted(cx) } else { palette::data_color(role.color) };
                let name = ui::row().gap_2().flex_1().child(Icon::new(Glyph::Link).size(ui::ICON_MD).flex_none().text_color(tint)).child(ui::line(role.name.clone()).flex_1().text_color(palette::text(cx)));
                let end = match held {
                    true => ui::Button::new(SharedString::from(format!("linked-leave-{}", role.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Leave Role").on_click(cx.listener(move |this, _, _, cx| this.leave(picked.clone(), cx))),
                    false => ui::Button::new(SharedString::from(format!("linked-get-{}", role.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Connect").on_click(cx.listener(move |this, _, _, cx| this.show(picked.clone(), cx))),
                };
                ui::row().gap_3().child(name).child(end).into_any_element()
            })
            .collect();
        // lint-allow(unvirtualized-list): a server's linked roles, a dozen at most
        let list = ui::col().id("linked-roles").gap_3().max_h(px(LIST_HEIGHT)).children(rows);
        let waffle = self.waffle.clone();
        let close = ui::Button::new("linked-close").variant(ui::ButtonVariant::Secondary).child("Close").on_click(move |_, _, cx| admin_dialog::close(&waffle, cx));
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Linked Roles", "Connect your accounts or apps to get Linked Roles in this server.", cx))
            .child(ui::ScrollArea::faded(list, &self.scroll, palette::surface(palette::Level::Overlay, cx)))
            .child(ui::DialogFooter::new().child(close))
            .into_any_element()
    }
}

impl Waffle {
    pub(crate) fn linked_roles_entry(&self, guild: &crate::discord::Guild) -> Option<Entry> {
        let gid = guild.id.clone();
        guild.roles.iter().any(|r| r.linked).then(|| item("Linked Roles", move |this, _, cx| this.open_linked_roles(&gid, cx)).icon(Glyph::Link).entry())
    }

    pub(crate) fn open_linked_roles(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return };
        let mut roles: Vec<Role> = guild.roles.iter().filter(|r| r.linked).cloned().collect();
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        let (waffle, guild_id, held) = (cx.weak_entity(), guild.id.clone(), guild.my_roles.clone());
        let view = cx.new(|_| LinkedRoles { waffle, guild_id, roles, held, open: None, asked: Load::Loading, busy: false, error: None, scroll: ScrollHandle::new() });
        self.open_admin_dialog(view, ui::DIALOG_SM, cx);
    }

    // An account was linked in the browser: what it was linked for may be met now.
    pub(crate) fn recheck_linked_roles(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.admin_form::<LinkedRoles>() {
            cx.defer(move |cx| view.update(cx, |v, cx| v.check(cx)));
        }
    }
}

pub(crate) fn demo(waffle: &mut Waffle, scene: &str, cx: &mut Context<Waffle>) {
    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
        let everyone = guild.id.clone();
        guild.roles.iter_mut().filter(|r| r.id != everyone).take(3).for_each(|r| r.linked = true);
    }
    waffle.open_linked_roles("1", cx);
    let Some(view) = waffle.admin_form::<LinkedRoles>().filter(|_| scene == "linked-role") else { return };
    view.update(cx, |v, _| {
        v.open = v.roles.first().cloned();
        let ask = |kind: &str, field: Value, value: Value, met: bool| json!({ "connection_type": kind, "connection_metadata_field": field, "operator": if field.is_null() { Value::Null } else { json!(4) }, "value": value, "result": met });
        v.asked = Load::Ready(parse_groups(&json!([[ask("steam", Value::Null, Value::Null, true), ask("steam", json!("created_at"), json!("29"), true), ask("steam", json!("game_count"), json!("99"), false), ask("reddit", Value::Null, Value::Null, true)]])));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups() -> Groups {
        let ask = |kind: &str, met: bool| json!({ "connection_type": kind, "result": met });
        parse_groups(&json!([[ask("steam", true), ask("reddit", false)], [ask("github", true)]]))
    }

    #[test]
    fn one_whole_group_earns_the_role() {
        assert!(earned(&groups()));
        assert!(!earned(&groups()[..1].to_vec()));
        assert!(!earned(&vec![Vec::new()]), "a role that asks for nothing isn't given for nothing");
    }

    #[test]
    fn unmet_accounts_come_first_and_once() {
        let mut twice = groups();
        twice.push(twice[0].clone());
        let kinds: Vec<String> = accounts(&twice).iter().map(|a| a[0].wants.connection.clone()).collect();
        assert_eq!(kinds, ["reddit", "steam", "github"]);
        assert!(intro(&twice, "Mods").contains("at least one"));
    }
}
