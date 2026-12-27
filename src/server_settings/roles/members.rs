// A role's Members tab: who holds it (with a filter and Remove), and Add Members, a searchable multi-select
// dialog that gives the role to the picks in one call.
use std::time::Duration;

use chrono::Utc;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, component::input::{InputEvent, InputState}, div, px,
};
use serde_json::{Value, json};

use super::RoleRow;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::Method,
    icons::Glyph,
    palette,
    server_settings::{
        api::{self, Call, MemberSearch},
        members::{Member, parse_result, search_terms},
        view::{failed, loading_rows, plural},
    },
    ui::{self, Check},
};

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(250);
const PICKER_WIDTH: f32 = 460.;
const PICKER_LIST_HEIGHT: f32 = 320.;
// Discord adds at most this many members to a role per request.
const ADD_LIMIT: usize = 100;

// PATCH /guilds/{id}/roles/{id}/members, the call Discord's own Add Members makes: user client.
pub fn add_role_members(guild_id: &str, role_id: &str, member_ids: &[String]) -> Call {
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/roles/{role_id}/members"), Some(json!({ "member_ids": member_ids })))
}

pub struct MemberPicker {
    pub search: Entity<InputState>,
    results: Load<Vec<Member>>,
    picked: Vec<String>,
    adding: bool,
    // Bumped by every search, so a slow answer to an old one is dropped.
    generation: u64,
    _subscription: Subscription,
}

impl Waffle {
    pub(super) fn ss_role_members(&mut self, row: &RoleRow, editable: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let Some(edit) = view.roles.open.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let ids = match &edit.members {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(error) => return vec![failed("Couldn't load this role's members", error, cx)],
            Load::Ready(ids) => ids.clone(),
        };
        let query = view.roles.members_search.read(cx).value().trim().to_lowercase();
        let known = self.members.read(cx).by_guild.get(&guild_id).cloned().unwrap_or_default();
        let named: Vec<(String, String)> = ids.iter().map(|id| (id.clone(), known.get(id).map(|u| u.name.clone()).unwrap_or_else(|| format!("Member {id}")))).filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query)).collect();
        let search = ui::InputGroup::search("ss-role-members-search", &view.roles.members_search, cx);
        let add = editable.then(|| ui::Button::new("ss-role-members-add").child("Add Members").on_click(cx.listener(|this, _, window, cx| this.open_member_picker(window, cx))));
        let managed = row.managed.then(|| ui::settings_caption("Members cannot be manually added or removed from this role", cx));
        let toolbar = ui::col().gap_2().child(ui::row().gap_3().child(div().flex_1().min_w_0().child(search)).children(add)).children(managed).into_any_element();
        if named.is_empty() {
            let text = if ids.is_empty() { "Nobody has this role yet." } else { "No members match." };
            return vec![toolbar, ui::settings_caption(text, cx).into_any_element()];
        }
        let rows: Vec<AnyElement> = named
            .iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let avatar: AnyElement = match known.get(id).map(|u| u.avatar.clone()).filter(|a| !a.is_empty()) {
                    Some(url) => ui::Avatar::new(url, 28.).flex_none().into_any_element(),
                    None => ui::AvatarFallback::new(name, 28.).flex_none().into_any_element(),
                };
                let (user_id, role_id, role_name, name_for, guild_id) = (id.clone(), row.id.clone(), row.role.name.clone(), name.clone(), guild_id.clone());
                let remove = editable.then(|| {
                    ui::Button::new(SharedString::from(format!("ss-role-member-x-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text(format!("Remove {name} from {}", row.role.name)).on_click(cx.listener(move |this, _, _, cx| {
                        let (gid, uid, rid) = (guild_id.clone(), user_id.clone(), role_id.clone());
                        let label = format!("Removed {name_for} from {role_name}");
                        this.settings_call(api::remove_member_role(&gid, &uid, &rid), move |this, result, cx| match result {
                            Ok(_) => {
                                if let Some(Load::Ready(ids)) = this.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()).filter(|e| e.id == rid).map(|e| &mut e.members) {
                                    ids.retain(|i| *i != uid);
                                }
                                if let Some(count) = this.server_settings.as_mut().and_then(|v| v.roles.counts.get_mut(&rid)) {
                                    *count = count.saturating_sub(1);
                                }
                                this.offer_undo(label, api::add_member_role(&gid, &uid, &rid), cx);
                            }
                            Err(error) => this.show_failure(error, cx),
                        }, cx);
                    }))
                });
                ui::Item::setting(SharedString::from(format!("ss-role-member-{id}")), i > 0, cx).child(avatar).child(ui::settings_text(name.clone(), None::<&str>, cx)).children(remove).into_any_element()
            })
            .collect();
        vec![toolbar, ui::settings_group(plural(ids.len() as u64, "member", "members"), cx).child(ui::Card::new(cx).children(rows)).into_any_element()]
    }

    fn open_member_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search Members"));
        let subscription = cx.subscribe_in(&search, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.debounce_picker_search(cx);
            }
        });
        search.update(cx, |state, cx| state.focus(window, cx));
        let Some(view) = &mut self.server_settings else { return };
        view.roles.picker = Some(MemberPicker { search, results: Load::Loading, picked: Vec::new(), adding: false, generation: 0, _subscription: subscription });
        self.search_picker(cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    // The picker open on made-up search results, for the demo scenes.
    #[cfg(debug_assertions)]
    pub(super) fn demo_member_picker(&mut self, found: Vec<Member>, picked: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_member_picker(window, cx);
        if let Some(picker) = self.server_settings.as_mut().and_then(|v| v.roles.picker.as_mut()) {
            (picker.results, picker.picked) = (Load::Ready(found), picked);
        }
    }

    pub(crate) fn close_member_picker(&mut self, cx: &mut Context<Self>) -> bool {
        if self.server_settings.as_mut().and_then(|v| v.roles.picker.take()).is_none() {
            return false;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        true
    }

    fn debounce_picker_search(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.server_settings.as_mut().and_then(|v| v.roles.picker.as_mut()) else { return };
        picker.generation += 1;
        let generation = picker.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.server_settings.as_ref().and_then(|v| v.roles.picker.as_ref()).is_some_and(|p| p.generation == generation) {
                    this.search_picker(cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): holds a WeakEntity and ends when its work finishes or the update fails
    }

    // Recent members for an empty box, else the people whose username matches, as the members table asks.
    fn search_picker(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.server_settings else { return };
        let Some(picker) = &view.roles.picker else { return };
        let (usernames, user_ids) = search_terms(&picker.search.read(cx).value());
        let generation = picker.generation;
        let call = api::members_search(&view.guild_id, &MemberSearch { usernames, user_ids, ..Default::default() }, ADD_LIMIT, None, Utc::now().timestamp_millis());
        self.settings_call(call, move |this, result, _| {
            let Some(picker) = this.server_settings.as_mut().and_then(|v| v.roles.picker.as_mut()).filter(|p| p.generation == generation) else { return };
            picker.results = match result {
                Ok(body) => answer(&body),
                Err(error) => Load::Failed(error),
            };
        }, cx);
    }

    fn toggle_picked(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(picker) = self.server_settings.as_mut().and_then(|v| v.roles.picker.as_mut()) else { return };
        match picker.picked.iter().position(|p| p == id) {
            Some(at) => _ = picker.picked.remove(at),
            None if picker.picked.len() < ADD_LIMIT => picker.picked.push(id.to_owned()),
            None => {}
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn add_picked(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let (Some(edit), Some(picker)) = (view.roles.open.as_ref(), view.roles.picker.as_mut()) else { return };
        if picker.adding || picker.picked.is_empty() {
            return;
        }
        picker.adding = true;
        let (guild_id, role_id, picked) = (view.guild_id.clone(), edit.id.clone(), picker.picked.clone());
        self.settings_call(add_role_members(&guild_id, &role_id, &picked), move |this, result, cx| {
            let Some(view) = &mut this.server_settings else { return };
            match result {
                Ok(_) => {
                    view.roles.picker = None;
                    let added = picked.len() as u64;
                    if let Some(Load::Ready(ids)) = view.roles.open.as_mut().filter(|e| e.id == role_id).map(|e| &mut e.members) {
                        let fresh: Vec<String> = picked.into_iter().filter(|id| !ids.contains(id)).collect();
                        ids.extend(fresh);
                    }
                    if let Some(count) = view.roles.counts.get_mut(&role_id) {
                        *count += added;
                    }
                }
                Err(error) => {
                    if let Some(picker) = &mut view.roles.picker {
                        picker.adding = false;
                    }
                    this.show_toast(error, cx);
                }
            }
        }, cx);
    }

    // The Add Members dialog, over the settings window.
    pub(crate) fn role_member_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.server_settings.as_ref()?;
        let (picker, edit) = (view.roles.picker.as_ref()?, view.roles.open.as_ref()?);
        let role_name = edit.saved.name.clone();
        let holders: Vec<String> = match &edit.members {
            Load::Ready(ids) => ids.clone(),
            _ => Vec::new(),
        };
        let (picked, adding) = (picker.picked.clone(), picker.adding);
        let list: AnyElement = match &picker.results {
            Load::Loading => loading_rows(),
            Load::Failed(error) => failed("Couldn't search members", error, cx),
            Load::Ready(found) => {
                let rows: Vec<AnyElement> = found.iter().filter(|m| !holders.contains(&m.id) && !m.roles.contains(&edit.id)).map(|m| candidate_row(m, picked.contains(&m.id), cx)).collect();
                match rows.is_empty() {
                    true => div().py_4().text_center().text_color(palette::muted(cx)).child("No members were found.").into_any_element(),
                    // lint-allow(unvirtualized-list): one search answer, at most 100 members
                    false => ui::col().id("ss-role-picker-list").gap_0p5().max_h(px(PICKER_LIST_HEIGHT)).overflow_y_scroll().scroll_fade(ui::SCROLL_FADE).children(rows).into_any_element(),
                }
            }
        };
        let label = if picked.is_empty() { "Add".to_owned() } else { format!("Add ({})", picked.len()) };
        let actions = ui::row()
            .items_stretch()
            .justify_end()
            .gap_2()
            .child(ui::Button::new("ss-role-picker-cancel").variant(ui::ButtonVariant::Ghost).child("Cancel").on_click(cx.listener(|this, _, _, cx| _ = this.close_member_picker(cx))))
            .child(ui::Button::new("ss-role-picker-add").disabled(picked.is_empty()).loading(adding.then_some("Adding")).child(label).on_click(cx.listener(|this, _, _, cx| this.add_picked(cx))));
        let body = ui::DialogContent::new()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.close_member_picker(cx);
                    cx.stop_propagation();
                }
            }))
            .child(ui::dialog_header("ss-role-picker-head", "Add Members").subtitle(role_name).on_close(cx.listener(|this, _, _, cx| _ = this.close_member_picker(cx))))
            .child(ui::InputGroup::search("ss-role-picker-search", &picker.search, cx))
            .child(list)
            .child(actions);
        let backdrop = div().id("ss-role-picker-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| _ = this.close_member_picker(cx)));
        Some(ui::Dialog::modal(backdrop, div().id("ss-role-picker").occlude().child(ui::Dialog::new("ss-role-picker-card", PICKER_WIDTH, body, window, cx)), cx))
    }
}

fn answer(body: &Value) -> Load<Vec<Member>> {
    if body.get("members").is_none() && body.get("retry_after").is_some() {
        return Load::Failed("Discord is still indexing this server. Try again in a minute.".into());
    }
    Load::Ready(body["members"].as_array().into_iter().flatten().filter_map(parse_result).collect())
}

fn candidate_row(member: &Member, on: bool, cx: &mut Context<Waffle>) -> AnyElement {
    let (id, name) = (member.id.clone(), member.name.clone());
    let avatar: AnyElement = match member.avatar.is_empty() {
        true => ui::AvatarFallback::new(&name, 32.).flex_none().into_any_element(),
        false => ui::Avatar::new(member.avatar.clone(), 32.).flex_none().into_any_element(),
    };
    let text = ui::col().min_h_0().flex_1().child(ui::line(name).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx))).child(ui::line(member.username.clone()).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
    ui::DropdownMenuItem::new(SharedString::from(format!("ss-role-picker-{id}")), cx)
        .child(ui::Checkbox::new(SharedString::from(format!("ss-role-picker-check-{id}"))).checked(if on { Check::On } else { Check::Off }))
        .child(avatar)
        .child(text)
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_picked(&id, cx)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_members_in_one_patch() {
        let call = add_role_members("1", "2", &["3".into(), "4".into()]);
        assert_eq!((call.method, call.path.as_str()), (Method::PATCH, "/guilds/1/roles/2/members"));
        assert_eq!(call.body, Some(json!({ "member_ids": ["3", "4"] })));
    }

    #[test]
    fn indexing_answer_is_not_an_empty_list() {
        assert!(matches!(answer(&json!({ "retry_after": 2 })), Load::Failed(_)));
        assert!(matches!(answer(&json!({ "members": [] })), Load::Ready(m) if m.is_empty()));
    }
}
