// Permissions › Add members or roles: the server's roles and the members Waffle knows (Discord is asked for more as
// you type) in one list, for letting them into a private channel or giving them permissions of their own.
use std::time::Duration;

use gpui_kit::InteractiveElement;

use super::*;
use crate::ui::Icon;
use crate::discord::{Guild, Role, User, VIEW_CHANNEL};

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);
// How long after asking Discord its answer is given to land before the list is drawn again.
const ANSWER_WAIT: Duration = Duration::from_millis(700);
const SHOWN: usize = 8;
const ASK: u32 = 25;
const AVATAR: f32 = 24.;
// The button the list hangs under.
const TRIGGER: f32 = 32.;
const WIDTH: f32 = 320.;
const LIST: f32 = 320.;

pub struct MemberPicker {
    open: Option<Adds>,
    search: Entity<InputState>,
    // Bumped by every keystroke, so only the last one asks Discord.
    typed: u64,
}

impl MemberPicker {
    pub fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Moderators, @wumpus"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.debounce_overwrite_member_search(cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
        MemberPicker { open: None, search, typed: 0 }
    }
}

// Members matching `query`, by name, leaving out `skip`.
fn matches<'a>(users: impl Iterator<Item = &'a User>, query: &str, skip: impl Fn(&str) -> bool) -> Vec<&'a User> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<&User> = users.filter(|u| !u.bot && !skip(&u.id) && (query.is_empty() || u.name.to_lowercase().contains(&query))).collect();
    found.sort_by_cached_key(|u| u.name.to_lowercase());
    found.truncate(SHOWN);
    found
}

// Roles matching `query`, highest first, leaving out `skip`; "@mods" finds "mods".
fn matching_roles<'a>(guild: &'a Guild, query: &str, skip: impl Fn(&Role) -> bool) -> Vec<&'a Role> {
    let query = query.trim().trim_start_matches('@').to_lowercase();
    let mut found: Vec<&Role> = guild.roles.iter().filter(|r| r.id != guild.id && !skip(r) && r.name.to_lowercase().contains(&query)).collect();
    found.sort_by_key(|r| -r.position);
    found
}

// What picking someone does: a way into a private channel, or an empty set of permissions to fill in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Adds {
    Access,
    Overwrite,
}

impl Waffle {
    // The button, and under it roles and members in one searched list.
    pub(super) fn target_adder(&self, id: &'static str, label: &'static str, guild: &Guild, overwrites: &[Overwrite], adds: Adds, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = self.channel_settings.as_ref().map(|v| &v.members) else { return div().into_any_element() };
        let toggle = ui::Button::new(id)
            .variant(ui::ButtonVariant::Secondary)
            .child(Icon::new(Glyph::Plus).size(ui::ICON_MD))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| this.toggle_target_adder(adds, window, cx)));
        let menu = (picker.open == Some(adds)).then(|| {
            let query = picker.search.read(cx).value().to_string();
            let taken = |id: &str| match adds {
                Adds::Access => tri(overwrites, id, VIEW_CHANNEL) == ui::Tri::Allow,
                Adds::Overwrite => overwrites.iter().any(|o| o.id == id),
            };
            let roles = matching_roles(guild, &query, |r| taken(&r.id) || (adds == Adds::Access && r.permissions & perm::ADMINISTRATOR != 0));
            let store = self.members.read(cx);
            let users = store.by_guild.get(&guild.id).into_iter().flat_map(|m| m.values());
            let found = matches(users, query.trim().trim_start_matches('@'), |id| taken(id) || (adds == Adds::Access && guild.owner_id.as_deref() == Some(id)));
            let dark = cx.theme().is_dark();
            let row = |id: &str, member: bool, mark: AnyElement, name: String| {
                let picked = id.to_owned();
                ui::DropdownMenuItem::new(SharedString::from(format!("cs-add-{id}")), cx)
                    .child(mark)
                    .child(ui::line(name).flex_1())
                    .on_click(cx.listener(move |this, _, _, cx| this.add_target(picked.clone(), member, adds, cx)))
                    .into_any_element()
            };
            let roles: Vec<AnyElement> = roles
                .into_iter()
                .map(|r| {
                    let ink = if r.color == 0 { palette::faint(cx) } else { palette::role_ink(r.color, dark) };
                    row(&r.id, false, div().flex_none().text_color(ink).child(Icon::new(Glyph::Shield).size(ui::ICON_MD)).into_any_element(), r.name.clone())
                })
                .collect();
            let members: Vec<AnyElement> = found.into_iter().map(|u| row(&u.id, true, ui::Avatar::new(u.avatar.clone(), AVATAR).flex_none().into_any_element(), u.name.clone())).collect();
            let none = (roles.is_empty() && members.is_empty()).then(|| div().p_2().text_color(palette::muted(cx)).child("No members or roles match."));
            let section = |title: &'static str, rows: &[AnyElement], cx: &App| (!rows.is_empty()).then(|| div().px_2().pt_1().child(ui::section_label(title, ui::Heading::Muted, cx)));
            let (role_head, member_head) = (section("Roles", &roles, cx), section("Members", &members, cx));
            // lint-allow(unvirtualized-list): a server's roles, 250 at most, and eight members, only while the picker is open
            let list = ui::col().max_h(px(LIST)).gap_0p5().children(role_head).children(roles).children(member_head).children(members).children(none);
            let this = cx.entity();
            let card = ui::PopoverContent::new(cx)
                .id("cs-add-menu")
                .occlude()
                .w(px(WIDTH))
                .p_2()
                .gap_2()
                .child(ui::InputGroup::search("cs-add-search", &picker.search, cx))
                .child(ui::ScrollArea::fading("cs-add-list", list, ui::theme::popover(cx)));
            ui::DropdownMenu::panel("cs-add-drop", card, TRIGGER, move |_, cx| this.update(cx, |this, cx| this.close_target_adder(cx)))
        });
        div().relative().flex_none().child(toggle).children(menu).into_any_element()
    }

    /// A private channel's "Add members or roles": its Permissions with the picker open.
    pub(crate) fn open_channel_members(&mut self, channel: Channel, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let allowed = self.channel_setting_pages(&guild_id, &channel).contains(&super::Page::Permissions);
        self.open_channel_settings(channel, guild_id, window, cx);
        let Some(view) = self.channel_settings.as_mut().filter(|_| allowed) else { return };
        view.page = super::Page::Permissions;
        let adds = if private(&view.draft.overwrites, &view.guild_id) { Adds::Access } else { Adds::Overwrite };
        view.advanced = adds == Adds::Overwrite;
        self.toggle_target_adder(adds, window, cx);
    }

    fn toggle_target_adder(&mut self, adds: Adds, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        view.members.open = (view.members.open != Some(adds)).then_some(adds);
        if view.members.open.is_some() {
            view.members.search.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    fn close_target_adder(&mut self, cx: &mut Context<Self>) {
        if self.channel_settings.as_mut().is_some_and(|v| v.members.open.take().is_some()) {
            cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }
    }

    pub(super) fn add_target(&mut self, id: String, member: bool, adds: Adds, cx: &mut Context<Self>) {
        match (adds, self.private_channel_type()) {
            (Adds::Access, Some(raw_type)) => self.set_channel_access(&id, member, raw_type, true, cx),
            _ => self.edit_draft(cx, |d| {
                if !d.overwrites.iter().any(|o| o.id == id) {
                    d.overwrites.push(Overwrite { id: id.clone(), member, ..Default::default() });
                }
            }),
        }
        let Some(view) = &mut self.channel_settings else { return };
        view.target = Some(id);
        view.members.open = None;
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    // The members Waffle hasn't seen come from Discord, a moment after the typing stops.
    fn debounce_overwrite_member_search(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        view.members.typed += 1;
        let typed = view.members.typed;
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| this.ask_for_overwrite_members(typed, cx)).ok();
            cx.background_executor().timer(ANSWER_WAIT).await;
            this.update(cx, |_, cx| cx.notify()).ok(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        })
        .detach(); // lint-allow(detached-task): two timers that end on their own, holding only a WeakEntity
    }

    fn ask_for_overwrite_members(&self, typed: u64, cx: &App) {
        let (Some(client), Some(view)) = (&self.client, &self.channel_settings) else { return };
        let query = view.members.search.read(cx).value().trim().to_owned();
        if view.members.typed == typed && !query.is_empty() {
            client.search_members(&view.guild_id, &query, ASK);
        }
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    // Demo scene: the picker open on the Permissions page.
    pub(crate) fn demo_channel_member_adder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_target_adder(Adds::Overwrite, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str, name: &str, bot: bool) -> User {
        User { id: id.into(), name: name.into(), bot, ..Default::default() }
    }

    #[test]
    fn matches_by_name_and_skips_taken() {
        let users = [user("1", "Wren", false), user("2", "Bran", false), user("3", "Cron bot", true), user("4", "wrenna", false)];
        let ids = |q: &str, skip: &str| matches(users.iter(), q, |id| id == skip).into_iter().map(|u| u.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("wren", ""), ["1", "4"]);
        assert_eq!(ids("wren", "1"), ["4"]);
        assert_eq!(ids("", ""), ["2", "1", "4"], "empty query lists members by name, without apps");
    }

    #[test]
    fn roles_are_found_by_name_or_mention_highest_first() {
        let role = |id: &str, name: &str, position| Role { id: id.into(), name: name.into(), position, ..Default::default() };
        let guild = Guild { id: "g".into(), roles: vec![role("g", "@everyone", 0), role("1", "Moderators", 1), role("2", "Head moderators", 3), role("3", "Artists", 2)], ..Default::default() };
        let ids = |q: &str| matching_roles(&guild, q, |r| r.id == "3").into_iter().map(|r| r.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("@mod"), ["2", "1"]);
        assert_eq!(ids(""), ["2", "1"], "without the ones already there");
    }
}
