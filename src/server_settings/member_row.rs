// A members table row: what a click opens, its More menu (the user menu everywhere else has), and its roles.
use gpui_kit::{AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, component::ActiveTheme, div};

use super::members::Member;
use crate::{
    Waffle,
    discord::{Role, User, perm},
    icons::Glyph,
    menu, palette, profile,
    ui::{self, OnPress as _, Icon},
    user_menu::Surface,
};

// What the user menu opens under the settings window, so settings close first.
const LEAVES: [&str; 9] = ["Profile", "Mention", "Message", "Start a Call", "Add Note", "Edit Note", "Watch Stream", "Edit Per-server Profile", "Open in Mod View"];

fn person(member: &Member) -> User {
    User { id: member.id.clone(), name: member.name.clone(), username: member.username.clone(), avatar: member.avatar.clone(), bot: member.bot, ..Default::default() }
}

// The roles they hold, highest first.
fn held<'a>(roles: &'a [Role], theirs: &[String]) -> Vec<&'a Role> {
    let mut held: Vec<&Role> = roles.iter().filter(|r| theirs.contains(&r.id)).collect();
    held.sort_by_key(|r| std::cmp::Reverse(r.position));
    held
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>;

fn opens_roles(id: &str, cx: &mut Context<Waffle>) -> OnClick {
    let id = id.to_owned();
    Box::new(cx.listener(move |this, event: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.open_member_roles(id.clone(), event.position(), cx);
    }))
}

impl Waffle {
    // False while unsaved changes hold the window open.
    fn leave_settings(&mut self, cx: &mut Context<Self>) -> bool {
        self.close_server_settings(false, cx);
        self.server_settings.is_none()
    }

    pub(super) fn open_member_row(&mut self, member: &Member, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        if !self.leave_settings(cx) {
            return;
        }
        match self.can_mod_view(&guild_id) {
            true => self.open_mod_view(guild_id, member.id.clone(), window, cx),
            false => self.open_full_profile(person(member), profile::FullTab::Activity, cx),
        }
    }

    // Someone met only in this table has no roles in the store yet, and the menus read them there.
    fn know_member(&self, guild_id: &str, id: &str, cx: &Context<Self>) {
        if let Some(client) = &self.client
            && !self.members.read(cx).roles.get(guild_id).is_some_and(|r| r.contains_key(id))
        {
            client.request_members(guild_id, vec![id.to_owned()]);
        }
    }

    pub(super) fn open_member_menu(&mut self, member: &Member, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        let user = person(member);
        self.know_member(&guild_id, &user.id, cx);
        self.open_live_menu(at, move |this, cx| menu::gated(this.user_menu(&user, Some(&guild_id), Surface::ServerChat, cx), &LEAVES, |this, cx| this.leave_settings(cx)), cx);
    }

    fn open_member_roles(&mut self, id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        self.know_member(&guild_id, &id, cx);
        self.open_live_menu(at, move |this, cx| this.guilds.iter().find(|g| g.id == guild_id).map(|g| this.role_entries(g, &id, cx)).unwrap_or_default(), cx);
    }

    // Mod View (or the profile, without its powers), then More.
    pub(super) fn member_actions(&self, member: &Member, moderator: bool, cx: &mut Context<Self>) -> AnyElement {
        let button = |key: &str, glyph: Glyph, tip: &'static str| ui::Button::new(SharedString::from(format!("ss-member-{key}-{}", member.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(glyph).tooltip_text(tip);
        let (glyph, tip) = if moderator { (Glyph::Shield, "Open Mod View") } else { (Glyph::UserCircle, "View Profile") };
        let (who, target) = (member.clone(), member.clone());
        let open = button("open", glyph, tip).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_member_row(&who, window, cx);
        }));
        let more = button("more", Glyph::MoreVertical, "More Options").on_press(cx.listener(move |this, event: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.open_member_menu(&target, event.position(), cx);
        }));
        ui::row().gap_1().child(open).child(more).into_any_element()
    }

    // The highest role as a pill, "+N" for the rest, and "+" to give more.
    pub(super) fn member_roles_cell(&self, guild_id: &str, member: &Member, cx: &mut Context<Self>) -> AnyElement {
        // lint-allow(render-scan): one lookup of the open server per visible row, only while its settings page is open
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return div().into_any_element() };
        // A role given from here shows in the store first; the search's answer is older.
        let known = self.members.read(cx).roles.get(guild_id).and_then(|r| r.get(&member.id));
        let roles = held(&guild.roles, known.unwrap_or(&member.roles));
        let names: SharedString = roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ").into();
        let pill = match roles.first() {
            Some(top) => {
                let color = if top.color == 0 { palette::faint(cx) } else { palette::role_ink(top.color, cx.theme().is_dark()) };
                ui::role_chip(top.name.clone(), color, cx).flex_shrink(1.).min_w_0().overflow_hidden().into_any_element()
            }
            None => div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("None").into_any_element(),
        };
        let rest = (roles.len() > 1).then(|| {
            let button = ui::Button::new(SharedString::from(format!("ss-roles-all-{}", member.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(format!("+{}", roles.len() - 1));
            button.on_click(opens_roles(&member.id, cx))
        });
        let add = guild.can(self.my_id(), perm::MANAGE_ROLES).then(|| {
            ui::Button::new(SharedString::from(format!("ss-roles-add-{}", member.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).child(Icon::new(Glyph::Plus).size(ui::ICON_XS)).tooltip_text("Add Roles").on_click(opens_roles(&member.id, cx))
        });
        let shown = ui::row().id(SharedString::from(format!("ss-roles-{}", member.id))).gap_1().child(pill).children(rest);
        let shown = if names.is_empty() { shown } else { shown.tooltip(move |window, cx| ui::Tooltip::new(names.clone()).build(window, cx)) };
        ui::row().gap_1().child(shown).children(add.map(|b| div().flex_none().child(b))).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_show_highest_first_and_only_theirs() {
        let role = |id: &str, position: i64| Role { id: id.into(), position, ..Default::default() };
        let roles = [role("a", 1), role("b", 9), role("c", 4)];
        let ids: Vec<&str> = held(&roles, &["a".into(), "c".into(), "gone".into()]).iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["c", "a"]);
    }
}
