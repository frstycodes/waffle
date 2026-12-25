// WAFFLE_DEMO scenes for the server settings window's dialogs and warnings.
use gpui_kit::{Context, Window};

use super::{access::Page, demo};
use crate::{Waffle, server_settings::roles::RoleTab};

// Over the size at which Discord changes what a server does by default.
const LARGE: u32 = 6_200;

pub fn open(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "server-settings-refused" => {
            demo::open(waffle, "server-settings-dirty", window, cx);
            waffle.refuse_server_leave(cx);
        }
        "server-settings-role-templates" => {
            demo::open(waffle, "server-settings-role-perms", window, cx);
            if let Some(edit) = waffle.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()) {
                (edit.tab, edit.in_prompt) = (RoleTab::Permissions, true);
            }
            waffle.open_role_templates(cx);
        }
        "server-settings-role-open-to-all" => {
            demo::open(waffle, "server-settings-role-perms", window, cx);
            if let Some(edit) = waffle.server_settings.as_mut().and_then(|v| v.roles.open.as_mut()) {
                edit.in_prompt = true;
            }
        }
        "server-settings-ban-card" => {
            demo::open(waffle, "server-settings-bans", window, cx);
            waffle.demo_ban_card(cx);
        }
        "server-settings-engagement-large" => {
            demo::open(waffle, "server-settings-engagement", window, cx);
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.member_count = LARGE;
            }
        }
        _ => {
            demo::open(waffle, "server-settings", window, cx);
            let page = match scene {
                "server-settings-emoji-name" => Page::Emoji,
                "server-settings-sticker-upload" => Page::Stickers,
                _ => Page::Soundboard,
            };
            if let Some(view) = waffle.server_settings.as_mut() {
                view.page = page;
            }
            waffle.demo_asset_form(page, window, cx);
        }
    }
}
