// Roles: the list (highest first, @everyone as Default permissions), reordering with Undo, and one
// role's editor (Display, Permissions, Members). The editor's draft rides in the window's save bar.
use std::collections::HashMap;

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        ActiveTheme, 
        input::{InputEvent, InputState},
    },
    div, prelude::FluentBuilder, px,
};
use serde_json::Value;

mod links;
#[cfg(debug_assertions)]
mod demo;
mod display;
mod icon;
mod members;
mod menu;
mod permissions;
mod templates;
mod view_as;

#[cfg(debug_assertions)]
pub use demo::demo;
pub use display::COLORS;
pub use members::MemberPicker;

use super::{
    access::{self, RoleLock},
    api::{self, RoleDraft},
    view::{Save, failed, loading_rows, plural},
};
use crate::ui::Icon;
use crate::{
    Waffle,
    channel_settings::Load,
    drag::{Look, RowDrag},
    sortable::{Board, Finished, Place},
    icons::Glyph,
    palette,
    ui::{self, Notice},
};

// The size a role row has before its first measure, for the drag ghost.
const ROLE_ROW_WIDTH: f32 = 480.;
const ROLE_ROW_HEIGHT: f32 = 56.;
// The roles list's sortable list and its drag (sortable.rs).
const ROLE_LIST: &str = "roles";
const IN_PROMPT: u64 = 1;

#[derive(Clone)]
struct RoleDrag;

fn role_board(waffle: &mut Waffle) -> &mut Board {
    &mut waffle.role_board
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoleRow {
    pub id: String,
    pub position: i64,
    pub managed: bool,
    // Members can pick it for themselves in onboarding (Discord's IN_PROMPT role flag).
    pub in_prompt: bool,
    pub role: RoleDraft,
}

pub fn parse_role(r: &Value) -> Option<RoleRow> {
    Some(RoleRow { id: r["id"].as_str()?.to_owned(), position: r["position"].as_i64().unwrap_or(0), managed: r["managed"].as_bool().unwrap_or(false), in_prompt: r["flags"].as_u64().unwrap_or(0) & IN_PROMPT != 0, role: RoleDraft::parse(r) })
}

// Highest first, as Discord lists them; ties by id like Discord.
pub fn sorted(mut roles: Vec<RoleRow>) -> Vec<RoleRow> {
    roles.sort_by(|a, b| b.position.cmp(&a.position).then_with(|| a.id.cmp(&b.id)));
    roles
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoleTab {
    Display,
    Permissions,
    Links,
    Members,
}

pub struct RoleEdit {
    pub id: String,
    pub in_prompt: bool,
    pub tab: RoleTab,
    pub saved: RoleDraft,
    pub draft: RoleDraft,
    pub members: Load<Vec<String>>,
    // What the name box was last filled with.
    pub shown: String,
    // Back was pressed with edits and Save Changes chosen: the list shows once Discord has them.
    pub leaving: bool,
}

impl RoleEdit {
    pub fn new(row: &RoleRow) -> Self {
        RoleEdit { id: row.id.clone(), in_prompt: row.in_prompt, tab: RoleTab::Display, saved: row.role.clone(), draft: row.role.clone(), members: Load::Loading, shown: row.role.name.clone(), leaving: false }
    }

    // Discord's newest copy of the role: what was edited since `base` stays edited.
    fn rebase(&mut self, base: &RoleDraft, fresh: RoleDraft) {
        self.draft.rebase(base, &fresh);
        self.saved = fresh;
    }
}

pub struct RolesView {
    pub list: Load<Vec<RoleRow>>,
    pub counts: HashMap<String, u64>,
    pub search: Entity<InputState>,
    pub perm_search: Entity<InputState>,
    pub members_search: Entity<InputState>,
    pub picker: Option<MemberPicker>,
    pub name: Entity<InputState>,
    pub open: Option<RoleEdit>,
    pub links: Option<links::Links>,
    // A role to open: just created, or picked from a role mention. Its editor opens on the next draw after the
    // list loads, which has the window its name field needs.
    pub pending_open: Option<String>,
    carrying: Option<gpui_kit::Subscription>,
}

impl RolesView {
    pub fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let mut input = |placeholder: &'static str| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task): the subscription ends when the input entity it watches is dropped with the settings state
            state
        };
        RolesView { list: Load::Loading, counts: HashMap::new(), search: input("Search roles"), perm_search: input("Search permissions"), members_search: input("Search Members"), picker: None, name: input("Role name"), open: None, links: None, pending_open: None, carrying: None }
    }
}

impl Waffle {
    pub(crate) fn load_roles(&mut self, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        self.settings_call(api::roles(&guild_id), |this, result, _| {
            let Some(view) = &mut this.server_settings else { return };
            let body = match result {
                Ok(body) => body,
                Err(error) => return view.roles.list = Load::Failed(error),
            };
            let list = sorted(body.as_array().into_iter().flatten().filter_map(parse_role).collect());
            if let Some(edit) = &mut view.roles.open {
                match list.iter().find(|r| r.id == edit.id) {
                    Some(row) => edit.rebase(&edit.saved.clone(), row.role.clone()),
                    None => view.roles.open = None,
                }
            }
            view.roles.list = Load::Ready(list);
        }, cx);
        self.settings_call(api::role_member_counts(&guild_id), |this, result, _| {
            let Some(view) = &mut this.server_settings else { return };
            if let Ok(Value::Object(counts)) = result {
                view.roles.counts = counts.into_iter().filter_map(|(id, n)| Some((id, n.as_u64()?))).collect();
            }
        }, cx);
    }

    fn open_role(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let Load::Ready(list) = &view.roles.list else { return };
        let Some(row) = list.iter().find(|r| r.id == id) else { return };
        view.roles.name.update(cx, |s, cx| s.set_value(row.role.name.clone(), window, cx));
        view.roles.open = Some(RoleEdit::new(row));
        self.load_role_members(cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    // Who holds the open role.
    pub(super) fn load_role_members(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let Some(edit) = &mut view.roles.open else { return };
        edit.members = Load::Loading;
        let (guild_id, id) = (view.guild_id.clone(), edit.id.clone());
        self.settings_call(api::role_member_ids(&guild_id, &id), move |this, result, _| {
            let Some(edit) = this.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()).filter(|e| e.id == id) else { return };
            edit.members = match result {
                Ok(body) => Load::Ready(body.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()),
                Err(error) => Load::Failed(error),
            };
        }, cx);
    }

    pub(super) fn role_current(&self, cx: &App) -> Option<(String, RoleDraft, RoleDraft)> {
        let view = self.server_settings.as_ref()?;
        let edit = view.roles.open.as_ref()?;
        let draft = RoleDraft { name: view.roles.name.read(cx).value().to_string(), ..edit.draft.clone() };
        Some((edit.id.clone(), edit.saved.clone(), draft))
    }

    pub(crate) fn role_dirty(&self, cx: &App) -> bool {
        self.role_current(cx).is_some_and(|(_, saved, draft)| !api::role_patch(&saved, &draft).is_empty())
    }

    pub(crate) fn role_save_call(&self, cx: &App) -> Option<api::Call> {
        let (id, saved, draft) = self.role_current(cx)?;
        api::edit_role(&self.server_settings.as_ref()?.guild_id, &id, &saved, &draft)
    }

    // A role Discord took: the server's own copy always follows, the window's only while it is still the one
    // that asked, keeping what was edited after `sent` went out.
    pub(crate) fn role_saved(&mut self, id: &str, sent: &RoleDraft, body: &Value, guild_id: &str, here: bool) {
        let Some(fresh) = parse_role(body).filter(|r| r.id == id) else { return };
        if let Some(role) = self.guilds.iter_mut().find(|g| g.id == guild_id).and_then(|g| g.roles.iter_mut().find(|r| r.id == id)) {
            (role.name, role.color, role.permissions, role.mentionable) = (fresh.role.name.clone(), fresh.role.color, fresh.role.permissions, fresh.role.mentionable);
        }
        let Some(view) = self.server_settings.as_mut().filter(|_| here) else { return };
        if let Load::Ready(list) = &mut view.roles.list
            && let Some(row) = list.iter_mut().find(|r| r.id == id)
        {
            row.role = fresh.role.clone();
        }
        let Some(edit) = view.roles.open.as_mut().filter(|e| e.id == id) else { return };
        edit.shown = sent.name.clone();
        edit.rebase(sent, fresh.role);
        if edit.leaving {
            view.roles.open = None;
        }
    }

    // The name box follows the role wherever it still holds what it was filled with.
    fn follow_role_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let Some(edit) = view.roles.open.as_mut().filter(|e| e.shown != e.saved.name) else { return };
        let was = std::mem::replace(&mut edit.shown, edit.saved.name.clone());
        let now = edit.shown.clone();
        if view.roles.name.read(cx).value() == was.as_str() {
            view.roles.name.update(cx, |s, cx| s.set_value(now, window, cx));
        }
    }

    // Back to the list. With edits it asks first, and saving them comes back here once Discord answers.
    fn leave_role(&mut self, cx: &mut Context<Self>) {
        if !self.role_dirty(cx) {
            return self.close_role(cx);
        }
        self.confirm("Save changes?", "You've made changes. Do you want to save them before leaving this page?", "Save Changes", |this, _, cx| {
            if let Some(edit) = this.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()) {
                edit.leaving = true;
            }
            this.save_server_settings(false, cx);
        }, cx);
        self.set_dialog_plain();
        self.set_dialog_instead("Don't Save", |this, window, cx| {
            this.reset_role_draft(window, cx);
            this.close_role(cx);
        });
    }

    fn close_role(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.server_settings {
            view.roles.open = None;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    // Asks, then deletes the role; the list drops it once Discord has.
    fn ask_delete_role(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        self.confirm_delete("Delete Role", format!("Are you sure you want to delete the {name} role? This action cannot be undone."), "Delete", move |this, _, cx| {
            let (guild_id, id) = (guild_id.clone(), id.clone());
            this.server_call(api::delete_role(&guild_id, &id), move |this, result, cx| match result {
                Ok(_) => this.role_gone(&guild_id, &id),
                Err(error) => this.show_toast(error, cx),
            }, cx);
        }, cx);
    }

    // A role that no longer exists leaves the server's list and any settings open on it.
    pub(crate) fn role_gone(&mut self, guild_id: &str, id: &str) {
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) {
            guild.roles.retain(|r| r.id != id);
            guild.my_roles.retain(|r| r != id);
        }
        let Some(view) = self.server_settings.as_mut().filter(|v| v.guild_id == guild_id) else { return };
        if view.roles.open.as_ref().is_some_and(|e| e.id == id) {
            view.roles.open = None;
        }
        if let Load::Ready(list) = &mut view.roles.list {
            list.retain(|r| r.id != id);
        }
    }

    pub(crate) fn reset_role_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let Some(edit) = &mut view.roles.open else { return };
        edit.draft = edit.saved.clone();
        let name = edit.saved.name.clone();
        view.roles.name.update(cx, |s, cx| s.set_value(name, window, cx));
    }

    fn edit_role_draft(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut RoleDraft)) {
        if let Some(edit) = self.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()) {
            change(&mut edit.draft);
        }
        if let Some(view) = self.server_settings.as_mut().filter(|v| v.save != Save::Saving) {
            view.save = Save::Idle;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(crate) fn ss_roles_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Held until the list arrives: a role can be asked for before it loads (a role mention's menu).
        if let Some(id) = self.server_settings.as_mut().filter(|v| matches!(v.roles.list, Load::Ready(_))).and_then(|v| v.roles.pending_open.take()) {
            self.open_role(id, window, cx);
        }
        self.follow_role_name(window, cx);
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        if view.roles.open.is_some() {
            return self.ss_role_editor(window, cx);
        }
        let list = match &view.roles.list {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(error) => return vec![failed("Couldn't load roles", error, cx)],
            Load::Ready(list) => list.clone(),
        };
        let guild_id = view.guild_id.clone();
        let query = view.roles.search.read(cx).value().to_lowercase();
        let counts = view.roles.counts.clone();
        let dark = cx.theme().is_dark();
        let everyone = list.iter().find(|r| r.id == guild_id).cloned();
        let ranked: Vec<RoleRow> = list.iter().filter(|r| r.id != guild_id).cloned().collect();

        let default = everyone.map(|r| {
            let id = r.id.clone();
            ui::settings_choice(ui::Item::setting("ss-role-everyone", false, cx).child(ui::ItemMedia::icon(Glyph::Users, palette::selected(cx), palette::strong(cx)).flex_none()).child(ui::settings_text("Default permissions", Some("@everyone · applies to all server members"), cx)).child(Icon::new(Glyph::ChevronRight).size(ui::ICON_MD)), cx)
                .on_click(cx.listener(move |this, _, window, cx| this.open_role(id.clone(), window, cx)))
        });
        let create = ui::Button::new("ss-role-create").size(ui::ButtonSize::Lg).child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("Create role").on_click(cx.listener(|this, _, _, cx| this.create_role(cx)));
        let search = ui::InputGroup::search("ss-role-search", &view.roles.search, cx);
        // Drag to reorder while the whole list shows; a filtered list has gaps a drop can't name.
        let sorting = query.is_empty();
        let order: Vec<String> = ranked.iter().map(|r| r.id.clone()).collect();
        let sortable = self.role_board.list(ROLE_LIST, order, window, cx);
        let may_drag = |r: &RoleRow| sorting && self.with_access(&guild_id, |me| access::can_drag_role(me, r.position, false)).unwrap_or(false);
        let movable: std::rc::Rc<[String]> = ranked.iter().filter(|r| may_drag(r)).map(|r| r.id.clone()).collect();
        let rows: Vec<AnyElement> = ranked
            .iter()
            .enumerate()
            .filter(|(_, r)| query.is_empty() || r.role.name.to_lowercase().contains(&query))
            .map(|(i, r)| {
                let lock = self.with_access(&guild_id, |me| access::role_lock(me, r.position, r.managed)).unwrap_or(RoleLock::Above);
                let draggable = may_drag(r);
                let color = if r.role.color == 0 { palette::faint(cx) } else { palette::role_ink(r.role.color, dark) };
                let count = counts.get(&r.id).map(|n| plural(*n, "member", "members"));
                let id = r.id.clone();
                // A grip on the rows that drag; the rest keep its slot so every name lines up.
                let grip = ui::row().items_stretch().w_4().flex_none().justify_center().when(draggable, |g| g.cursor_grab().text_color(palette::faint(cx)).child(Icon::new(Glyph::Grip).size(ui::ICON_MD)));
                let row = ui::Item::setting(SharedString::from(format!("ss-role-{}", r.id)), i > 0 || default_shown(&list, &guild_id), cx)
                    .child(grip)
                    .child(div().p_0p5().flex_none().child(div().size_3().rounded_full().bg(color)))
                    .child(ui::settings_text(r.role.name.clone(), count, cx))
                    .children(lock.reason().filter(|_| lock.locked()).map(|why| lock_mark(&r.id, why, cx)))
                    .child(self.role_menu_button(r, lock, cx))
                    .child(Icon::new(Glyph::ChevronRight).size(ui::ICON_MD));
                let key = format!("ss-role-{}", r.id);
                let carried = self.drag_motion.row(&key) != RowDrag::Rest;
                let row = ui::settings_choice(row, cx)
                    .children(self.drag_motion.spot(&key))
                    .when(carried, |r| r.opacity(0.))
                    .on_mouse_down(gpui_kit::MouseButton::Right, self.role_menu_listener(r, lock, cx))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_role(id.clone(), window, cx)));
                let row = match draggable {
                    true => {
                        let size = self.role_board.slot(&r.id).map_or(gpui_kit::point(px(ROLE_ROW_WIDTH), px(ROLE_ROW_HEIGHT)), |b| gpui_kit::point(b.size.width, b.size.height));
                        let ghost = crate::drag::pick_up(cx.weak_entity(), key.into(), Look::Label { dot: color, text: r.role.name.clone().into() }, size, 1.03, 0., true);
                        let row = row.on_drag(RoleDrag, Board::lift(cx.weak_entity(), role_board, r.id.clone(), ghost));
                        let (role, order) = (r.id.clone(), movable.clone());
                        // Before the row's own Enter and Space, which open the role.
                        let row = row.capture_key_down(cx.listener(move |this, e: &gpui_kit::KeyDownEvent, window, cx| {
                            if this.role_board.on_key(&e.keystroke, ROLE_LIST, &role, &order) {
                                // It goes back once the keyboard leaves the row carrying it.
                                let row = window.focused(cx).filter(|_| this.role_board.held().is_some());
                                let left = row.map(|row| {
                                    cx.on_focus_out(&row, window, |this, _, _, cx| {
                                        this.role_board.put_back();
                                        cx.notify(); // lint-allow(global-notify): the settings window is drawn by the app's root
                                    })
                                });
                                if let Some(settings) = &mut this.server_settings {
                                    settings.roles.carrying = left;
                                }
                                cx.stop_propagation();
                                cx.notify(); // lint-allow(global-notify): the app's root applies the drop (`finish_sorts`) and draws the settings window
                            }
                        }));
                        Board::target(row, role_board, ROLE_LIST, r.id.clone(), |_: &RoleDrag| false, cx)
                    }
                    false => row,
                };
                sortable.item(&r.id, row)
            })
            .collect();
        let empty = rows.is_empty().then(|| ui::settings_caption(if query.is_empty() { "No roles yet. Create one to group members and give them permissions." } else { "No roles match." }, cx));
        vec![
            ui::Card::new(cx).children(default).into_any_element(),
            ui::row().gap_3().child(div().flex_1().child(search)).child(create).into_any_element(),
            ui::settings_group("Roles", cx).child(ui::Card::new(cx).id("ss-roles").children(rows)).children(empty).child(ui::settings_caption("Members use the colour of their highest role. You can only move roles below your own highest role.", cx)).into_any_element(),
        ]
    }

    fn create_role(&mut self, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        self.settings_call(api::create_role(&guild_id), move |this, result, cx| match result {
            Ok(body) => {
                let Some(row) = parse_role(&body) else { return };
                let id = row.id.clone();
                if let Some(view) = &mut this.server_settings {
                    if let Load::Ready(list) = &mut view.roles.list {
                        list.push(row);
                        *list = sorted(std::mem::take(list));
                    }
                    view.roles.pending_open = Some(id);
                }
            }
            Err(error) => this.show_toast(error, cx),
        }, cx);
    }

    // A role dragged in the list, dropped beside another.
    pub(crate) fn finish_role_sort(&mut self, done: Finished, cx: &mut Context<Self>) {
        let Some(hint) = done.hint.filter(|h| h.list == ROLE_LIST) else { return };
        let Some(target) = hint.target else { return };
        self.move_role_beside(&done.dragged, &target, hint.place, cx);
    }

    // Moves the role `id` just above (Before) or below (After) `target`, never under @everyone; Discord's
    // answer sticks, Undo puts it back.
    fn move_role_beside(&mut self, id: &str, target: &str, place: Place, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let guild_id = view.guild_id.clone();
        let Load::Ready(list) = &mut view.roles.list else { return };
        if id == target || target == guild_id {
            return;
        }
        let before: Vec<(String, i64)> = list.iter().map(|r| (r.id.clone(), r.position)).collect();
        let Some(i) = list.iter().position(|r| r.id == id) else { return };
        let moved = list.remove(i);
        let Some(at) = list.iter().position(|r| r.id == target) else {
            list.insert(i, moved);
            return;
        };
        let j = if place == Place::After { at + 1 } else { at };
        list.insert(j, moved);
        if list.iter().map(|r| r.id.as_str()).eq(before.iter().map(|(id, _)| id.as_str())) {
            return;
        }
        let order: Vec<(&str, i64)> = list.iter().map(|r| (r.id.as_str(), r.position)).collect();
        let Some(call) = api::reorder_roles(&guild_id, &order) else { return };
        let bottom = list.len() as i64 - 1;
        for (k, row) in list.iter_mut().enumerate() {
            row.position = bottom - k as i64;
        }
        let now: HashMap<String, i64> = list.iter().map(|r| (r.id.clone(), r.position)).collect();
        let back: Vec<(&str, i64)> = before.iter().map(|(id, _)| (id.as_str(), now[id])).collect();
        let undo = api::reorder_roles(&guild_id, &back);
        let name = list[j].role.name.clone();
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        self.settings_call(call, move |this, result, cx| match result {
            Ok(_) => {
                if let Some(undo) = undo {
                    this.offer_undo(format!("Moved {name}"), undo, cx);
                }
            }
            Err(error) => {
                this.show_toast(error, cx);
                this.load_roles(cx);
            }
        }, cx);
    }

    fn ss_role_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let Some(edit) = view.roles.open.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let is_everyone = edit.id == guild_id;
        let row = match &view.roles.list {
            Load::Ready(list) => list.iter().find(|r| r.id == edit.id).cloned(),
            _ => None,
        };
        let Some(row) = row else { return Vec::new() };
        let lock = self.with_access(&guild_id, |me| access::role_lock(me, row.position, row.managed)).unwrap_or(RoleLock::Above);
        let tab = edit.tab;
        let back = ui::Button::new("ss-role-back").variant(ui::ButtonVariant::Ghost).child(Icon::new(Glyph::ChevronLeft).size(ui::ICON_MD)).child("Roles").on_click(cx.listener(|this, _, _, cx| this.leave_role(cx)));
        let title = ui::line(if is_everyone { "@everyone".to_owned() } else { format!("Edit role · {}", row.role.name) }).text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx));
        let mut tabs = vec![ui::Tab::new("Permissions")];
        if !is_everyone {
            tabs.insert(0, ui::Tab::new("Display"));
            if !row.managed {
                tabs.push(ui::Tab::new("Links"));
            }
            tabs.push(ui::Tab::new("Members"));
        }
        let all = if is_everyone { vec![RoleTab::Permissions] } else { vec![RoleTab::Display, RoleTab::Permissions, RoleTab::Links, RoleTab::Members] };
        let all: Vec<RoleTab> = all.into_iter().filter(|t| *t != RoleTab::Links || !row.managed).collect();
        let tab = if all.contains(&tab) { tab } else { all[0] };
        let selected = all.iter().position(|t| *t == tab).unwrap_or(0);
        let this = cx.entity();
        let strip = ui::Tabs::new("ss-role-tabs").variant(ui::TabsVariant::Line).tabs(&tabs).value(selected).on_value_change(move |i, _, cx| {
            let pick = all[i];
            this.update(cx, |this, cx| {
                if let Some(edit) = this.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()) {
                    edit.tab = pick;
                    if pick == RoleTab::Links {
                        let role = edit.id.clone();
                        this.load_role_links(role, cx);
                    }
                }
                cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
            })
        });
        let view_as = (!is_everyone).then(|| self.view_as_button(&guild_id, &row.id, cx)).flatten();
        let mut out = vec![ui::col().gap_2().child(ui::row().gap_2().child(back).child(div().flex_1().min_w_0().child(title)).children(view_as)).child(strip).into_any_element()];
        if let Some(reason) = lock.reason().filter(|_| lock.locked()) {
            out.push(ui::Alert::new(Notice::Info, Glyph::Shield, "View only", reason, cx).into_any_element());
        }
        let editable = !lock.locked();
        out.extend(match tab {
            RoleTab::Display => self.ss_role_display(&row, editable, lock == RoleLock::Managed, window, cx),
            RoleTab::Permissions => self.ss_role_permissions(editable, cx),
            RoleTab::Links => self.ss_role_links(&row, editable, cx),
            RoleTab::Members => self.ss_role_members(&row, editable && lock != RoleLock::Managed, cx),
        });
        out
    }

}

// Why a role can't be edited, on a lock at the end of its row.
fn lock_mark(id: &str, why: &'static str, cx: &App) -> AnyElement {
    div().id(SharedString::from(format!("ss-role-lock-{id}"))).flex_none().text_color(palette::faint(cx)).child(Icon::new(Glyph::Shield).size(ui::ICON_MD)).tooltip(move |window, cx| ui::Tooltip::new(why).build(window, cx)).into_any_element()
}

fn default_shown(list: &[RoleRow], guild_id: &str) -> bool {
    !list.iter().any(|r| r.id == guild_id)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn roles_sort_highest_first() {
        let roles: Vec<RoleRow> = [("a", 1), ("b", 3), ("g", 0), ("c", 3)].iter().filter_map(|(id, p)| parse_role(&json!({ "id": id, "position": p, "name": id, "permissions": "0" }))).collect();
        assert_eq!(sorted(roles).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["b", "c", "a", "g"]);
    }
}
