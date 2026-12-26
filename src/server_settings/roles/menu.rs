// A role row's menu, from its dots or a right-click: duplicate, preview, copy its id, delete.
use gpui_kit::{App, ClickEvent, Context, IntoElement, MouseDownEvent, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window};

use super::{RoleRow, access::RoleLock, sorted};
use crate::{
    Waffle,
    channel_settings::Load,
    icons::Glyph,
    menu::{Entry, item},
    server_settings::{api, perms::ADMINISTRATOR, roles::parse_role},
    ui,
};

impl Waffle {
    pub(super) fn role_menu_button(&self, row: &RoleRow, lock: RoleLock, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = row.clone();
        ui::Button::new(SharedString::from(format!("ss-role-more-{}", row.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).flex_none().icon(Glyph::MoreVertical).tooltip_text("More options").on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.open_role_menu(row.clone(), lock, event.position(), cx);
        }))
    }

    pub(super) fn role_menu_listener(&self, row: &RoleRow, lock: RoleLock, cx: &mut Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
        let (row, waffle) = (row.clone(), cx.entity());
        move |event, _, cx| waffle.update(cx, |this, cx| this.open_role_menu(row.clone(), lock, event.position, cx))
    }

    fn open_role_menu(&mut self, row: RoleRow, lock: RoleLock, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.role_menu(&row, lock), cx);
    }

    fn role_menu(&self, row: &RoleRow, lock: RoleLock) -> Vec<Entry> {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return Vec::new() };
        let mut out = Vec::new();
        if lock == RoleLock::Open {
            let (gid, copy) = (guild_id.clone(), row.clone());
            out.push(item("Duplicate Role", move |this, _, cx| this.duplicate_role(&gid, &copy, cx)).icon(Glyph::Copy).entry());
        }
        if self.with_access(&guild_id, |me| me.has(ADMINISTRATOR)).unwrap_or(false) {
            let (gid, id) = (guild_id, row.id.clone());
            out.push(item("View Server As Role", move |this, _, cx| this.start_view_as(&gid, vec![id.clone()], cx)).icon(Glyph::Eye).entry());
        }
        if self.developer_mode {
            let id = row.id.clone();
            out.push(item("Copy Role ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry());
        }
        if lock == RoleLock::Open {
            let (id, name) = (row.id.clone(), row.role.name.clone());
            out.push(item("Delete", move |this, _, cx| this.ask_delete_role(id.clone(), name.clone(), cx)).danger().icon(Glyph::Trash).entry());
        }
        out
    }

    fn duplicate_role(&mut self, guild_id: &str, row: &RoleRow, cx: &mut Context<Self>) {
        self.settings_call(api::duplicate_role(guild_id, &row.role), |this, result, cx| match result {
            Ok(body) => {
                let Some(copy) = parse_role(&body) else { return };
                if let Some(Load::Ready(list)) = this.server_settings.as_mut().map(|v| &mut v.roles.list) {
                    list.retain(|r| r.id != copy.id);
                    list.push(copy);
                    *list = sorted(std::mem::take(list));
                }
            }
            Err(error) => this.show_toast(error, cx),
        }, cx);
    }
}
