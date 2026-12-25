// WAFFLE_DEMO scenes for the role and expression pages: Add Members open on made-up members, named emoji,
// stickers and sounds, and the server viewed as a role.
use gpui_kit::{Context, Window};
use serde_json::json;

use crate::{
    part::Column,
    Waffle,
    channel_settings::Load,
    server_settings::{
        access::Page,
        demo as settings_demo,
        lists::Expression,
        members::{Member, parse_member},
    },
};

pub fn demo(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "server-settings-role-members" => role_members(waffle, window, cx),
        "server-settings-role-links" | "server-settings-role-link-add" => {
            settings_demo::open(waffle, "server-settings-role", window, cx);
            super::links::demo(waffle, scene == "server-settings-role-link-add", window, cx);
        }
        "server-settings-expressions" => expressions(waffle, window, cx),
        _ => view_as(waffle, cx),
    }
}

fn member(id: &str, name: &str) -> Option<Member> {
    parse_member(&json!({ "user": { "id": id, "username": name.to_lowercase(), "global_name": name }, "roles": [] }), None)
}

fn role_members(waffle: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>) {
    settings_demo::open(waffle, "server-settings-role", window, cx);
    if let Some(edit) = waffle.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()) {
        edit.tab = super::RoleTab::Members;
    }
    let found = [("21", "Dev"), ("22", "Noor"), ("23", "Theo")].iter().filter_map(|(id, name)| member(id, name)).collect();
    waffle.demo_member_picker(found, vec!["21".into(), "23".into()], window, cx);
}

fn expressions(waffle: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>) {
    settings_demo::open(waffle, "server-settings", window, cx);
    let item = |id: &str, name: &str, by: &str| Expression { id: id.into(), name: name.into(), url: None, by_id: Some("0".into()), by: Some(by.into()), ..Default::default() };
    if let Some(view) = waffle.server_settings.as_mut() {
        view.lists.emojis = Load::Ready(vec![item("e1", "party_waffle", "Pat"), item("e2", "honey_drip", "Mika"), item("e3", "syrup", "Ana")]);
        view.page = Page::Emoji;
    }
}

fn view_as(waffle: &mut Waffle, cx: &mut Context<Waffle>) {
    if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
        guild.viewing_as = Some(vec!["r2".into()]);
    }
    waffle.redraw(Column::Nav, cx);
    waffle.redraw(Column::Main, cx);
}
