// A role's Links tab: the accounts and app facts that earn it. Each group is one way in, and wants all of what
// it lists. Changes save at once, as adding someone to the role does.
use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    div,
};
use serde_json::Value;

use super::RoleRow;
use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    discord::Method,
    icons::Glyph,
    palette,
    profile::connections::{brand_tile, platform},
    server_settings::{
        api::Call,
        integration::Integration,
        requirement::{APPLICATION, CONNECTIONS, Field, Requirement, app_fields, build, fields, groups_json, parse_groups},
    },
    ui::{self, Notice},
};

const LEARN: &str = "Linking a connection or app requires members to connect their accounts before being added to the role.";
const EXISTING: &str = "Adding connection or app requirements to an existing role will remove members from that role unless they already pass the new requirements. Consider creating a new role instead.";

// An app of the server's that knows things about its accounts.
#[derive(Clone, Debug)]
pub struct Knowing {
    app: Integration,
    fields: Vec<Field>,
}

pub struct Links {
    role_id: String,
    groups: Load<Vec<Vec<Requirement>>>,
    apps: Vec<Knowing>,
}

fn path(guild_id: &str, role_id: &str) -> String {
    format!("/guilds/{guild_id}/roles/{role_id}/connections/configuration")
}

fn knowing(v: &Value) -> Vec<Knowing> {
    let one = |v: &Value| {
        let fields = app_fields(&v["role_connections_metadata"]);
        let app = Integration::parse(v)?;
        (!fields.is_empty() && app.app_id.is_some()).then_some(Knowing { app, fields })
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

impl Links {
    fn app(&self, id: Option<&str>) -> Option<&Knowing> {
        let id = id?;
        self.apps.iter().find(|k| k.app.app_id.as_deref() == Some(id))
    }
}

// Each account once, with what is asked of it.
fn by_account(group: &[Requirement]) -> Vec<Vec<&Requirement>> {
    let mut out: Vec<Vec<&Requirement>> = Vec::new();
    for r in group {
        match out.iter_mut().find(|a| a[0].same_account(r)) {
            Some(account) => account.push(r),
            None => out.push(vec![r]),
        }
    }
    out
}

// `group` past the end starts another way in; an account already in the group is asked anew.
fn with(mut groups: Vec<Vec<Requirement>>, group: usize, added: Vec<Requirement>) -> Vec<Vec<Requirement>> {
    if groups.len() <= group {
        groups.push(added);
        return groups;
    }
    if let Some(first) = added.first() {
        groups[group].retain(|r| !r.same_account(first));
    }
    groups[group].extend(added);
    groups
}

fn without(mut groups: Vec<Vec<Requirement>>, group: usize, account: &Requirement) -> Vec<Vec<Requirement>> {
    if let Some(list) = groups.get_mut(group) {
        list.retain(|r| !r.same_account(account));
    }
    groups.retain(|g| !g.is_empty());
    groups
}

impl Waffle {
    fn links(&mut self, role_id: &str) -> Option<&mut Links> {
        self.server_settings.as_mut()?.roles.links.as_mut().filter(|l| l.role_id == role_id)
    }

    pub(super) fn load_role_links(&mut self, role_id: String, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_mut() else { return };
        let guild_id = view.guild_id.clone();
        let apps = view.roles.links.take().map(|l| l.apps).unwrap_or_default();
        view.roles.links = Some(Links { role_id: role_id.clone(), groups: Load::Loading, apps });
        let role = role_id.clone();
        self.settings_call(Call::new(Method::GET, path(&guild_id, &role_id), None), move |this, result, _| {
            if let Some(links) = this.links(&role) {
                links.groups = match result {
                    Ok(v) => Load::Ready(parse_groups(&v)),
                    Err(error) => Load::Failed(error),
                };
            }
        }, cx);
        self.settings_call(Call::new(Method::GET, format!("/guilds/{guild_id}/integrations?include_applications=true&include_role_connections_metadata=true"), None), move |this, result, _| {
            if let (Some(links), Ok(v)) = (this.links(&role_id), result) {
                links.apps = knowing(&v);
            }
        }, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    // Shown now, put back if Discord refuses.
    fn save_links(&mut self, role_id: String, groups: Vec<Vec<Requirement>>, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        let Some(links) = self.links(&role_id) else { return };
        let body = groups_json(&groups);
        let Load::Ready(before) = std::mem::replace(&mut links.groups, Load::Ready(groups)) else { return };
        self.settings_call(Call::new(Method::PUT, path(&guild_id, &role_id), Some(body)), move |this, result, cx| match result {
            Ok(v) => {
                if let Some(links) = this.links(&role_id).filter(|_| v.is_array()) {
                    links.groups = Load::Ready(parse_groups(&v));
                }
            }
            Err(error) => {
                if let Some(links) = this.links(&role_id) {
                    links.groups = Load::Ready(before);
                }
                this.show_failure(error, cx);
            }
        }, cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn ss_role_links(&mut self, row: &RoleRow, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let holders = view.roles.counts.get(&row.id).copied().unwrap_or(0);
        let Some(links) = view.roles.links.as_ref().filter(|l| l.role_id == row.id) else { return vec![crate::server_settings::view::loading_rows()] };
        let groups = match &links.groups {
            Load::Loading => return vec![crate::server_settings::view::loading_rows()],
            Load::Failed(error) => {
                let id = row.id.clone();
                let retry = ui::Button::retry("ss-links-retry").on_click(cx.listener(move |this, _, _, cx| this.load_role_links(id.clone(), cx)));
                return vec![ui::row().gap_3().child(div().flex_1().min_w_0().child(ui::FieldError::new(error.clone(), cx))).child(retry).into_any_element()];
            }
            Load::Ready(groups) => groups,
        };
        let mut out = vec![ui::settings_caption(LEARN, cx).into_any_element()];
        if holders > 0 && groups.is_empty() {
            out.push(ui::Alert::new(Notice::Warning, Glyph::Warning, "People already have this role", EXISTING, cx).into_any_element());
        }
        let add = |id: SharedString, label: &'static str, group: usize, cx: &mut Context<Self>| {
            let role = row.id.clone();
            ui::Button::new(id).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).disabled(!editable).child(label).on_click(cx.listener(move |this, _, window, cx| this.open_add_link(role.clone(), group, window, cx)))
        };
        for (g, group) in groups.iter().enumerate() {
            let mut card = ui::Card::new(cx);
            for (i, account) in by_account(group).into_iter().enumerate() {
                let first = account[0].clone();
                let (named, color) = platform(&first.connection);
                let app = links.app(first.app_id.as_deref());
                let name = app.map_or_else(|| if first.connection == APPLICATION { "App".to_owned() } else { named.to_owned() }, |k| k.app.name.clone());
                let asked: Vec<String> = account.iter().filter_map(|r| r.words(app.and_then(|k| k.fields.iter().find(|f| Some(&f.key) == r.field.as_ref())).map(|f| f.label.as_str()))).collect();
                let detail = if asked.is_empty() { format!("Must connect {name} account") } else { asked.join(" · ") };
                let (role, now) = (row.id.clone(), groups.clone());
                let gone = first.clone();
                let remove = editable.then(|| {
                    ui::Button::new(SharedString::from(format!("ss-link-remove-{g}-{i}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text("Remove").on_click(cx.listener(move |this, _, _, cx| this.save_links(role.clone(), without(now.clone(), g, &gone), cx)))
                });
                card = card.child(ui::Item::setting(SharedString::from(format!("ss-link-{g}-{i}")), i > 0, cx).child(brand_tile(&first.connection, &name, color)).child(ui::settings_text(name, Some(detail), cx)).children(remove));
            }
            let title = if g == 0 { "Must connect all" } else { "Or must connect all" };
            out.push(ui::settings_group(title, cx).child(card).child(ui::row().child(add(format!("ss-link-add-{g}").into(), "Add requirement", g, cx))).into_any_element());
        }
        let (role, more) = (row.id.clone(), if groups.is_empty() { "Add requirement" } else { "Add another way in" });
        let clear = (editable && !groups.is_empty()).then(|| {
            ui::Button::new("ss-links-clear").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Clear all").on_click(cx.listener(move |this, _, _, cx| {
                let role = role.clone();
                this.confirm("Clear all", "Anyone will be able to be given this role again, without connecting an account.", "Clear all", move |this, _, cx| this.save_links(role.clone(), Vec::new(), cx), cx);
            }))
        });
        out.push(ui::row().gap_2().child(add("ss-link-add-new".into(), more, groups.len(), cx)).children(clear).into_any_element());
        out
    }

    fn open_add_link(&mut self, role_id: String, group: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(links) = self.links(&role_id) else { return };
        let apps = links.apps.clone();
        let waffle = cx.weak_entity();
        let form = cx.new(|cx| {
            let mut form = AddLink { waffle, role_id, group, apps, chosen: String::new(), choosing: false, fields: Vec::new(), inputs: HashMap::new(), on: Vec::new() };
            form.choose(CONNECTIONS[0].to_owned(), window, cx);
            form
        });
        self.open_admin_dialog(form, ui::DIALOG_SM, cx);
    }
}

// Picking an account and what to ask of it.
struct AddLink {
    waffle: WeakEntity<Waffle>,
    role_id: String,
    group: usize,
    apps: Vec<Knowing>,
    // A connection's type, or an app's id.
    chosen: String,
    choosing: bool,
    fields: Vec<Field>,
    // A number to type for each field that takes one, by its key.
    // lint-allow(unbounded-growth): one account's fields, replaced when another is picked
    inputs: HashMap<String, (Entity<InputState>, Subscription)>,
    // The yes-or-no fields that are asked.
    // lint-allow(unbounded-growth): one account's fields, replaced when another is picked
    on: Vec<String>,
}

impl AddLink {
    fn choose(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.fields = self.apps.iter().find(|k| k.app.app_id.as_deref() == Some(id.as_str())).map_or_else(|| fields(&id), |k| k.fields.clone());
        self.inputs = self
            .fields
            .iter()
            .filter(|f| f.number)
            .map(|f| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder("Any"));
                let typing = cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()); // lint-allow(global-notify): this is the dialog's own view, not the app
                (f.key.clone(), (input, typing))
            })
            .collect();
        (self.chosen, self.choosing, self.on) = (id, false, Vec::new());
        cx.notify();
    }

    // What is typed, or the field that isn't a whole number.
    fn asked(&self, cx: &gpui_kit::App) -> Result<Vec<(Field, u64)>, String> {
        let mut out = Vec::new();
        for f in &self.fields {
            if !f.number {
                out.extend(self.on.contains(&f.key).then(|| (f.clone(), 1)));
                continue;
            }
            let typed = self.inputs.get(&f.key).map(|(i, _)| i.read(cx).value().trim().to_owned()).unwrap_or_default();
            if !typed.is_empty() {
                let n: u64 = typed.replace(',', "").parse().map_err(|_| format!("{} needs a whole number.", f.label))?;
                out.push((f.clone(), n));
            }
        }
        Ok(out)
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Ok(asked) = self.asked(cx) else { return };
        let app = self.apps.iter().find(|k| k.app.app_id.as_deref() == Some(self.chosen.as_str()));
        let added = match app {
            // An app is asked only for the facts it gives; on its own it would mean nothing.
            Some(k) => build(APPLICATION, Some(&k.app), &asked).into_iter().skip(1).collect(),
            None => build(&self.chosen, None, &asked),
        };
        let (role_id, group) = (self.role_id.clone(), self.group);
        self.waffle
            .update(cx, |this, cx| {
                this.close_admin_dialog(cx);
                let Some(now) = this.links(&role_id).and_then(|l| if let Load::Ready(g) = &l.groups { Some(g.clone()) } else { None }) else { return };
                this.save_links(role_id, with(now, group, added), cx);
            })
            .ok();
    }
}

impl Render for AddLink {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("AddLink");
        let mut options: Vec<(String, String)> = CONNECTIONS.iter().map(|c| ((*c).to_owned(), platform(c).0.to_owned())).collect();
        options.extend(self.apps.iter().filter_map(|k| Some((k.app.app_id.clone()?, k.app.name.clone()))));
        let trigger = ui::Select::new("link-account", None, options.iter().find(|(id, _)| *id == self.chosen).map(|(_, n)| n.clone()).unwrap_or_default(), self.choosing, cx).on_click(cx.listener(|this, _, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        }));
        let list = self.choosing.then(|| {
            let (picker, closer) = (cx.weak_entity(), cx.weak_entity());
            let pick = move |id: String, window: &mut Window, cx: &mut gpui_kit::App| {
                picker.update(cx, |this, cx| this.choose(id, window, cx)).ok();
            };
            let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                closer
                    .update(cx, |this, cx| {
                        this.choosing = false;
                        cx.notify();
                    })
                    .ok();
            };
            ui::Select::options("link-account-options", &options, &self.chosen, 40., pick, dismiss, cx)
        });
        let rows: Vec<AnyElement> = self
            .fields
            .iter()
            .map(|f| {
                if let Some((input, _)) = self.inputs.get(&f.key) {
                    let focus = input.read(cx).focus_handle(cx);
                    return ui::Field::new(f.label.clone(), cx).child(ui::Input::new(SharedString::from(format!("link-{}", f.key)), Input::new(input).appearance(false), &focus)).into_any_element();
                }
                let (key, on) = (f.key.clone(), self.on.contains(&f.key));
                ui::DropdownMenuItem::new(SharedString::from(format!("link-{key}")), cx)
                    .child(ui::Checkbox::new(SharedString::from(format!("link-check-{key}"))).checked(if on { ui::Check::On } else { ui::Check::Off }))
                    .child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(f.label.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match on {
                            true => this.on.retain(|k| *k != key),
                            false => this.on.push(key.clone()),
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let asked = self.asked(cx);
        let is_app = self.apps.iter().any(|k| k.app.app_id.as_deref() == Some(self.chosen.as_str()));
        let ready = asked.as_ref().is_ok_and(|a| !is_app || !a.is_empty());
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Add requirement", LEARN, cx))
            .child(ui::Field::new("Connection or app", cx).child(div().relative().w_full().child(trigger).children(list)))
            .children(rows)
            .children(asked.err().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Add", ui::ButtonVariant::Default, ready, None, |v: &mut Self, _, cx| v.add(cx), cx))
    }
}

pub(super) fn demo(waffle: &mut Waffle, dialog: bool, window: &mut Window, cx: &mut Context<Waffle>) {
    let Some(view) = waffle.server_settings.as_mut() else { return };
    let Some(edit) = view.roles.open.as_mut() else { return };
    edit.tab = super::RoleTab::Links;
    let role_id = edit.id.clone();
    let take = |kind: &str, at: &[(usize, u64)]| build(kind, None, &at.iter().map(|(i, n)| (fields(kind)[*i].clone(), *n)).collect::<Vec<_>>());
    let mut first = take("steam", &[(0, 365), (1, 100)]);
    first.extend(take("reddit", &[(1, 500)]));
    view.roles.links = Some(Links { role_id: role_id.clone(), groups: Load::Ready(vec![first, take("github", &[])]), apps: Vec::new() });
    if dialog {
        waffle.open_add_link(role_id, 0, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_again_replaces_and_removing_the_last_drops_the_way_in() {
        let steam = |n| build("steam", None, &[(fields("steam")[1].clone(), n)]);
        let groups = with(with(Vec::new(), 0, steam(5)), 0, steam(9));
        assert_eq!(groups, vec![steam(9)]);
        let two = with(groups, 1, build("github", None, &[]));
        assert_eq!(two.len(), 2);
        let github = two[1][0].clone();
        assert_eq!(without(two, 1, &github), vec![steam(9)]);
    }

    #[test]
    fn an_account_is_one_row_however_much_it_asks() {
        let group = build("steam", None, &[(fields("steam")[0].clone(), 3), (fields("steam")[1].clone(), 4)]);
        assert_eq!(by_account(&group).iter().map(Vec::len).collect::<Vec<_>>(), [3]);
    }
}
