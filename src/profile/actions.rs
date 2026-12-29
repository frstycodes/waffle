// What a profile lets you do in place, as Discord's does: remove and add roles, act on the friendship,
// message them from the card, and set your own status from its bubble.
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, div, prelude::*, px,
};
use crate::ui::Icon;
use crate::discord::Method;

use super::{BUBBLE_GROUP, Ink, ProfileCard, parts::{LONE_EMOJI, lone_emoji}};
use crate::{
    Waffle,
    discord::{Profile, Relation, Role, User, perm},
    icons::Glyph,
    menu::{Entry, item},
    palette,
    ui::{self, OnPress as _, RADIUS_XS, Squircle},
};

// Discord folds the popout's roles to two rows of its 268px column, "+N" opening the rest in place. Chips
// are measured here from their names: 12px type at about 6.5px a character, plus the dot, padding and gap.
const ROLE_ROWS: usize = 2;
const ROLE_COLUMN: f32 = 268.;
const ROLE_CHAR: f32 = 6.5;
const ROLE_CHROME: f32 = 34.;
// Room the "+N" chip and the add button keep on the last row.
const ROLE_TAIL: f32 = 64.;

impl Waffle {
    // Their roles, each with a remove ✕ for roles you can take away, then Add Role. `fold` keeps the
    // popout's two rows behind "+N".
    pub(super) fn roles_row(&self, card: &ProfileCard, profile: &Profile, fold: bool, ink: Ink, cx: &mut Context<Self>) -> Option<Div> {
        let guild = card.guild_id.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id))?;
        let me = self.me.as_ref()?;
        let held = self.held_roles(&guild.id, &card.user.id, profile, cx);
        let mut roles: Vec<&Role> = guild.roles.iter().filter(|r| held.contains(&r.id)).collect();
        // lint-allow(render-work): one member's roles in this server, a few dozen at most.
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        let can_manage = guild.can(&me.id, perm::MANAGE_ROLES);
        if roles.is_empty() && !can_manage {
            return None;
        }
        let top = guild.top_position(&me.id);
        let shown = match fold && !card.all_roles {
            true => roles_fitting(&roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()),
            false => roles.len(),
        };
        let hidden = roles.len() - shown;
        let chips = roles.iter().take(shown).map(|role| {
            let removable = can_manage && role.position < top && !role.managed;
            self.role_chip(card, &guild.id, role, removable, ink, cx)
        }).collect::<Vec<_>>();
        let more = (hidden > 0).then(|| {
            ui::Button::new("profile-roles-more").variant(ui::ButtonVariant::Ghost)
                .scope(ui::ButtonScope::Themed { rest: ink.tile, hover: ink.strong.opacity(0.16), ink: ink.text, ink_hover: ink.strong })
                .h_6()
                .px_2()
                .squircle(RADIUS_XS)
                .text_size(ui::TEXT_XS)
                .child(format!("+{hidden}"))
                .tooltip(ui::Tooltip::text("View All Roles"))
                .on_click(cx.listener(|this, _, _, cx| this.show_all_roles(true, cx)))
        });
        let add = can_manage.then(|| {
            ui::Button::new("profile-add-role").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: ink.tile, ink: ink.muted, ink_hover: ink.strong }).icon(Glyph::Plus).tooltip_text("Add role")
                .on_press(cx.listener(move |this, event: &ClickEvent, window, cx| this.open_role_picker(event.position(), window, cx)))
        });
        Some(ui::row().flex_wrap().gap_1().children(chips).children(more).children(add))
    }

    // One role: its colour and name, a small ✕ when you can remove it, Copy Role ID on right-click
    // with Developer Mode on.
    fn role_chip(&self, card: &ProfileCard, guild_id: &str, role: &Role, removable: bool, ink: Ink, cx: &mut Context<Self>) -> AnyElement {
        let color = if role.color == 0 { palette::status_in(crate::discord::Status::Offline, cx) } else { palette::data_color(role.color) };
        let group = SharedString::from(format!("profile-role-{}", role.id));
        let remove = removable.then(|| {
            let (guild, user, role_id) = (guild_id.to_owned(), card.user.id.clone(), role.id.clone());
            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| this.remove_profile_role(&guild, &user, &role_id, cx));
            ui::chip_remove(SharedString::from(format!("profile-role-remove-{}", role.id)), ink.muted, ink.strong, ui::REMOVE_GLYPH_SM, remove).tooltip(ui::Tooltip::text("Remove Role"))
        });
        let mine = self.my_id() == card.user.id;
        let leave = (remove.is_none() && role.linked && mine).then(|| {
            let (guild, linked) = (guild_id.to_owned(), role.clone());
            let leave = cx.listener(move |this, _: &ClickEvent, _, cx| this.leave_linked_role(&guild, &linked, cx));
            ui::chip_remove(SharedString::from(format!("profile-role-leave-{}", role.id)), ink.muted, ink.strong, ui::REMOVE_GLYPH_SM, leave).tooltip(ui::Tooltip::text("Leave Linked Role"))
        });
        let mark = match role.linked {
            true => Icon::new(Glyph::Link).size(ui::ICON_XS).flex_none().text_color(color).into_any_element(),
            false => {
                let end = role.third_color.or(role.second_color).map_or(color, palette::data_color);
                crate::chat::role_dot(&[color, end]).into_any_element()
            }
        };
        let icon = match (&role.icon, &role.unicode_emoji) {
            (Some(url), _) => Some(gpui_kit::img(url.clone()).size(ui::ICON_SM).flex_none().into_any_element()),
            (None, Some(emoji)) => Some(crate::menu::emoji_face(&crate::discord::Emoji::unicode(emoji), f32::from(ui::ICON_SM))),
            (None, None) => None,
        };
        let copy = self.developer_mode.then(|| role.id.clone());
        let name = ui::truncating(format!("profile-role-name-{}", role.id), role.name.clone());
        let chip = ui::pill(cx).max_w_full().bg(ink.tile).text_color(ink.text).child(mark).children(icon).child(name).children(remove).children(leave).id(group);
        match copy {
            Some(role_id) => chip
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let role_id = role_id.clone();
                        this.open_live_menu(event.position, move |_, _| vec![item("Copy Role ID", { let id = role_id.clone(); move |this, _, cx| this.copy_text(id.clone(), cx) }).icon(Glyph::Copy).entry()], cx);
                    }),
                )
                .into_any_element(),
            None => chip.into_any_element(),
        }
    }

    // The roles they hold: the member list's copy once loaded (role changes land there), else the profile's.
    fn held_roles(&self, guild_id: &str, user_id: &str, profile: &Profile, cx: &gpui_kit::App) -> Vec<String> {
        self.members.read(cx).roles.get(guild_id).and_then(|m| m.get(user_id)).cloned().unwrap_or_else(|| profile.roles.clone())
    }

    // Before a change from the card, the member's role list starts from what the card shows, so toggling one
    // role never drops the others.
    pub(super) fn seed_member_roles(&mut self, guild_id: &str, user_id: &str, cx: &mut Context<Self>) {
        let Some(roles) = self.profile_card.as_ref().and_then(|c| c.profile.as_ref()).map(|p| p.roles.clone()) else { return };
        self.members.update(cx, |m, _| {
            m.roles.entry(guild_id.to_owned()).or_default().entry(user_id.to_owned()).or_insert(roles);
        });
    }

    // Takes the role away now, puts it back if Discord refuses.
    fn remove_profile_role(&mut self, guild_id: &str, user_id: &str, role_id: &str, cx: &mut Context<Self>) {
        self.seed_member_roles(guild_id, user_id, cx);
        let (g1, u1, r1, g2, u2, r2) = (guild_id.to_owned(), user_id.to_owned(), role_id.to_owned(), guild_id.to_owned(), user_id.to_owned(), role_id.to_owned());
        self.rest_optimistic(Method::DELETE, format!("/guilds/{guild_id}/members/{user_id}/roles/{role_id}"), None, move |this, cx| this.set_role(&g1, &u1, &r1, false, cx), move |this, cx| this.set_role(&g2, &u2, &r2, true, cx), cx);
        self.redraw_overlays(cx);
    }

    // Giving up a role you earned by linking an account.
    pub(crate) fn leave_linked_role(&mut self, guild_id: &str, role: &Role, cx: &mut Context<Self>) {
        let me = self.my_id().to_owned();
        self.seed_member_roles(guild_id, &me, cx);
        let (g1, u1, r1, g2, u2, r2) = (guild_id.to_owned(), me.clone(), role.id.clone(), guild_id.to_owned(), me, role.id.clone());
        self.rest_optimistic(Method::POST, format!("/guilds/{guild_id}/roles/{}/connections/unassign", role.id), None, move |this, cx| this.set_role(&g1, &u1, &r1, false, cx), move |this, cx| this.set_role(&g2, &u2, &r2, true, cx), cx);
        self.redraw_overlays(cx);
    }

    fn show_all_roles(&mut self, all: bool, cx: &mut Context<Self>) {
        if let Some(card) = self.profile_card.as_mut() {
            card.all_roles = all;
        }
        self.redraw_overlays(cx);
    }
}

impl Waffle {
    // The friend button: Add Friend and Accept act at once; a friend or a pending request opens Discord's
    // Friend Actions menu (Remove Friend, Cancel Request, Ignore).
    pub(super) fn friend_click(&mut self, user: User, at: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        match self.relation(&user.id) {
            None => self.befriend(user, cx),
            Some(Relation::Blocked) => {}
            Some(_) => self.open_live_menu(at, move |this, _| this.friend_entries(&user), cx),
        }
    }

    fn friend_entries(&self, user: &User) -> Vec<Entry> {
        match self.relation(&user.id) {
            Some(Relation::Friend) => {
                let remove = user.clone();
                let remove = item("Remove Friend", move |this, _, cx| this.ask_remove_friend(&remove, cx)).icon(Glyph::UserMinus).danger().entry();
                std::iter::once(remove).chain(self.keep_away_entries(user)).collect()
            }
            Some(Relation::Outgoing) => std::iter::once(self.drop_request_item("Cancel Friend Request", user)).chain(self.keep_away_entries(user)).collect(),
            Some(Relation::Incoming) => {
                let friend = user.clone();
                vec![item("Accept", move |this, _, cx| this.befriend(friend.clone(), cx)).icon(Glyph::GroupPlus).entry(), self.drop_request_item("Ignore", user)]
            }
            None | Some(Relation::Blocked) => Vec::new(),
        }
    }

    fn keep_away_entries(&self, user: &User) -> Vec<Entry> {
        let (ignore, block) = (user.clone(), user.clone());
        let ignore = (!self.ignored.contains(&user.id)).then(|| item("Ignore", move |this, _, cx| this.ask_ignore(ignore.clone(), cx)).entry());
        ignore.into_iter().chain([item("Block", move |this, _, cx| this.ask_block(block.clone(), cx)).danger().entry()]).collect()
    }

    fn drop_request_item(&self, label: &'static str, user: &User) -> Entry {
        let id = user.id.clone();
        item(label, move |this, _, cx| this.drop_relation(&id, cx)).icon(Glyph::UserMinus).danger().entry()
    }

    // Your own bubble: your status opens the editor; without one, "Add Status" in its place, as Discord's.
    pub(super) fn own_status_bubble(&self, ink: Ink, cx: &mut Context<Self>) -> Div {
        let emoji = self.status_emoji();
        let text = self.custom_status.as_ref().map(|_| self.status_line()).filter(|s| !s.is_empty());
        let lone = lone_emoji(emoji.as_ref(), text.as_deref().unwrap_or_default());
        let empty = text.is_none() && emoji.is_none();
        let words = div()
            .min_w_0()
            .line_clamp(2)
            .text_color(if empty { ink.muted } else { ink.text })
            .font_weight(if empty { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .child(text.unwrap_or_else(|| "Add Status".into()));
        let content = match lone {
            Some(emoji) => crate::menu::emoji_face(&emoji, LONE_EMOJI),
            None => ui::row().items_start().gap_1().children(emoji.map(|e| div().flex_none().child(crate::menu::emoji_face(&e, f32::from(ui::ICON_MD))))).child(words).into_any_element(),
        };
        let toolbar = (!empty).then(|| self.own_status_toolbar(ink, cx).absolute().top_neg_4().right_neg_2());
        let fill = if ink.border.is_some() { ui::mix(ink.top, ink.strong, 0.08) } else { palette::surface(palette::Level::Raised, cx) };
        let bubble = ui::thought_bubble("profile-own-status", content, fill, palette::line(cx))
                .max_w(px(OWN_BUBBLE_MAX))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.profile_card = None;
                    this.open_status_editor(window, cx);
                }));
        ui::row().items_start().child(div().relative().min_w_0().group(BUBBLE_GROUP).child(bubble).children(toolbar))
    }

    // Edit and Clear, over your own status while it is hovered.
    fn own_status_toolbar(&self, ink: Ink, cx: &mut Context<Self>) -> Div {
        let rest = ui::mix(ink.top, ink.strong, 0.06);
        let button = |id: &'static str, glyph, tip: &'static str| {
            ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).scope(ui::ButtonScope::Themed { rest, hover: ink.tile, ink: ink.muted, ink_hover: ink.strong }).icon(glyph).tooltip_text(tip)
        };
        let edit = button("profile-status-edit", Glyph::Pen, "Edit").on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.profile_card = None;
            this.open_status_editor(window, cx);
        }));
        let clear = button("profile-status-clear", Glyph::Trash, "Clear").on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.set_custom_status(None, cx);
        }));
        ui::PopoverContent::scoped(rest, ink.tile, cx).flex_row().items_center().gap_0p5().opacity(0.).group_hover(BUBBLE_GROUP, |s| s.opacity(1.)).child(edit).child(clear)
    }
}

// Discord's bubble caps at 181px.
const OWN_BUBBLE_MAX: f32 = 181.;

// How many of these role names fit the popout's two rows, leaving the last row room for "+N" and Add Role.
fn roles_fitting(names: &[&str]) -> usize {
    let (mut row, mut used) = (0, 0.);
    for (i, name) in names.iter().enumerate() {
        let width = (name.chars().count() as f32 * ROLE_CHAR + ROLE_CHROME).min(ROLE_COLUMN);
        let room = if row + 1 == ROLE_ROWS { ROLE_COLUMN - ROLE_TAIL } else { ROLE_COLUMN };
        if used + width > room {
            row += 1;
            used = 0.;
            if row == ROLE_ROWS {
                return i;
            }
        }
        used += width;
    }
    names.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_fold_to_two_rows() {
        assert_eq!(roles_fitting(&["Rustacean"]), 1);
        assert_eq!(roles_fitting(&[]), 0);
        let long = ["very long role name number"; 14];
        let fits = roles_fitting(&long);
        assert!((1..14).contains(&fits), "{fits}");
    }
}
