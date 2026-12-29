// View Server As Role: from a role's editor, the server is drawn with only that role's permissions (the
// permission checks in `discord::Guild` answer for it), under a banner that exits the preview.
use gpui_kit::{ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};

use crate::server_settings::{access::Page, perms::ADMINISTRATOR};
use crate::{Waffle, icons::Glyph, menu::{Entry, item}, palette, ui::{self, OnPress as _}};

// Discord's own line when the role sheet says what the preview will and won't show.
pub const VIEW_AS_NOTE: &str = "This will let you test what actions this role can take and what channels it can see. Only available to Server Owners and Admins.";

const VOICE_NOTE: &str = "View as Role does not reflect a role's voice restrictions, including priority speaker and suppression.";

fn flip_role(roles: &mut Vec<String>, id: &str) {
    if roles.iter().any(|r| r == id) {
        roles.retain(|r| r != id);
    } else {
        roles.push(id.to_owned());
    }
}

impl Waffle {
    // The role editor's button: only owners and administrators may preview a role.
    pub(super) fn view_as_button(&self, guild_id: &str, role_id: &str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let allowed = self.with_access(guild_id, |me| me.has(ADMINISTRATOR)).unwrap_or(false);
        let (guild_id, role_id) = (guild_id.to_owned(), role_id.to_owned());
        allowed.then(|| {
            ui::Button::new("ss-role-view-as").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(crate::ui::Icon::new(Glyph::Eye).size(ui::ICON_MD)).child("View Server As Role").tooltip_text(VIEW_AS_NOTE).on_click(cx.listener(move |this, _, _, cx| this.start_view_as(&guild_id, vec![role_id.clone()], cx)))
        })
    }

    // No roles previews the server as someone who just joined.
    pub(in crate::server_settings) fn start_view_as(&mut self, guild_id: &str, roles: Vec<String>, cx: &mut Context<Self>) {
        if self.server_dirty(cx) {
            return self.show_toast("Save or reset your changes before viewing the server as a role.".to_owned(), cx);
        }
        let Some(guild) = self.guilds.iter_mut().find(|g| g.id == guild_id) else { return };
        guild.viewing_as = Some(roles);
        self.server_settings = None;
        cx.notify(); // lint-allow(global-notify): a role's permissions change what every column lists
    }

    // Every role to preview with, highest first, the ones in use ticked.
    fn view_as_entries(&self) -> Vec<Entry> {
        let Some(guild) = self.guild() else { return Vec::new() };
        let Some(viewing) = guild.viewing_as.as_ref() else { return Vec::new() };
        let mut roles: Vec<_> = guild.roles.iter().filter(|r| r.id != guild.id).collect();
        roles.sort_by_key(|r| -r.position);
        roles.into_iter().map(|r| {
            let id = r.id.clone();
            item(r.name.clone(), move |this, _, cx| this.toggle_view_as(&id, cx)).checked(viewing.contains(&r.id)).entry()
        }).collect()
    }

    fn toggle_view_as(&mut self, role_id: &str, cx: &mut Context<Self>) {
        let Some(id) = self.guild_id.clone() else { return };
        if let Some(roles) = self.guilds.iter_mut().find(|g| g.id == id).and_then(|g| g.viewing_as.as_mut()) {
            flip_role(roles, role_id);
        }
        cx.notify(); // lint-allow(global-notify): a role's permissions change what every column lists
    }

    fn stop_view_as(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.guild_id.clone() else { return };
        if let Some(guild) = self.guilds.iter_mut().find(|g| g.id == id) {
            guild.viewing_as = None;
        }
        cx.notify(); // lint-allow(global-notify): a role's permissions change what every column lists
    }

    // Back to where the preview began: the role's editor, or Onboarding for a new member's.
    fn back_to_role_settings(&mut self, role_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.guild_id.clone() else { return };
        self.stop_view_as(cx);
        self.open_server_settings(id, window, cx);
        self.open_server_page(if role_id.is_some() { Page::Roles } else { Page::Onboarding }, cx);
        if let Some(view) = &mut self.server_settings {
            view.roles.pending_open = role_id;
        }
    }

    // Discord's banner under the channel header while a server is previewed as a role.
    pub(crate) fn view_as_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let guild = self.guild()?;
        let roles = guild.viewing_as.as_ref()?;
        let named: Vec<&str> = guild.roles.iter().filter(|r| roles.contains(&r.id)).map(|r| r.name.as_str()).collect();
        let who = match named.len() {
            0 => "a new member".to_owned(),
            1 | 2 => named.join(" and "),
            n => format!("{n} roles"),
        };
        let role_id = roles.first().cloned();
        let back_to = if role_id.is_some() { "Back to Roles Settings" } else { "Back to Onboarding" };
        let (fill, ink) = (palette::accent(), palette::on_accent());
        let as_role = role_id.is_some();
        let button = |id: &'static str, label: &'static str| {
            ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).h_6().px_2p5().border_1().border_color(ink.opacity(0.6)).text_size(ui::TEXT_SM).text_color(ink).font_weight(FontWeight::SEMIBOLD).hover(move |s| s.bg(ink.opacity(0.12))).child(label)
        };
        let back = button("view-as-back", back_to).on_click(cx.listener(move |this, _, window, cx| this.back_to_role_settings(role_id.clone(), window, cx)));
        let pick = button("view-as-roles", "View All Roles").on_press(cx.listener(|this, event: &ClickEvent, _, cx| this.open_live_menu(event.position(), |this, _| this.view_as_entries(), cx))).tooltip_text(VOICE_NOTE);
        let exit = button("view-as-exit", "Exit").on_click(cx.listener(|this, _, _, cx| this.stop_view_as(cx)));
        Some(
            ui::col()
                .flex_none()
                .items_center()
                .px_4()
                .py_1p5()
                .gap_1()
                .bg(fill)
                .text_color(ink)
                .text_size(ui::TEXT_SM)
                .child(ui::row().gap_3().child(ui::line(format!("You are viewing this server as {who}."))).child(pick).child(back).child(exit))
                .children(as_role.then(|| ui::line(VOICE_NOTE).text_size(ui::TEXT_XS))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_picked_twice_leaves_the_preview() {
        let mut roles = vec!["a".to_owned()];
        flip_role(&mut roles, "b");
        assert_eq!(roles, ["a", "b"]);
        flip_role(&mut roles, "a");
        assert_eq!(roles, ["b"]);
    }
}
