// A role's icon: an image shown beside the role's name in chat and the member list.
use gpui_kit::{AnyElement, AppContext, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled};

use super::RoleRow;
use crate::ui::Icon;
use crate::{
    Waffle, icons::Glyph,
    server_settings::{api, view::mime_of},
    ui::{self, Squircle as _},
};

// Discord's limit for a role icon.
const MAX_BYTES: usize = 256 * 1024;

impl Waffle {
    pub(super) fn ss_role_icon(&mut self, row: &RoleRow, icon: Option<&str>, emoji: Option<&str>, editable: bool, cx: &mut Context<Self>) -> AnyElement {
        let pending = icon.is_some_and(|i| i.starts_with("data:"));
        let mark: AnyElement = match icon {
            Some(hash) if !pending => gpui_kit::img(format!("https://cdn.discordapp.com/role-icons/{}/{hash}.png?size=64", row.id)).size_10().flex_none().squircle(ui::RADIUS_SM).into_any_element(),
            _ if emoji.is_some() => ui::row().size_10().flex_none().justify_center().text_size(ui::TEXT_XL).children(emoji.map(str::to_owned)).into_any_element(),
            _ => ui::row().size_10().flex_none().justify_center().child(Icon::new(Glyph::Image).size(ui::ICON_XL)).into_any_element(),
        };
        let detail = if pending { "New icon, shown after you save." } else { "Upload an image under 256 KB. We recommend at least 64x64 pixels. Members will see the icon for their highest role if they have multiple roles." };
        let choose = ui::Button::new("ss-role-icon-upload").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).disabled(!editable).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child("Choose Image").on_click(cx.listener(|this, _, _, cx| this.pick_role_icon(cx)));
        let remove = (editable && (icon.is_some() || emoji.is_some())).then(|| ui::Button::new("ss-role-icon-remove").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Remove").on_click(cx.listener(|this, _, _, cx| this.edit_role_draft(cx, |d| (d.icon, d.unicode_emoji) = (None, None)))));
        let pick = ui::Button::new("ss-role-icon-emoji").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Emoji).tooltip_text("Choose an emoji").disabled(!editable).on_click(cx.listener(|this, _, window, cx| this.open_emoji_picker(crate::EmojiTarget::RoleIcon, window, cx)));
        let item = ui::Item::setting(SharedString::from("ss-role-icon"), false, cx).child(mark).child(ui::settings_text("Role icon", Some(detail), cx)).child(ui::row().items_stretch().gap_2().flex_none().child(pick).child(choose).children(remove));
        ui::settings_group("Role icon", cx).child(ui::Card::new(cx).child(item)).into_any_element()
    }

    // A standard emoji is kept as itself; a server's own becomes the picture Discord stores for the role.
    pub(crate) fn set_role_emoji(&mut self, emoji: crate::discord::Emoji, cx: &mut Context<Self>) {
        let Some(id) = emoji.id else { return self.edit_role_draft(cx, |d| (d.icon, d.unicode_emoji) = (None, Some(emoji.name))) };
        let Some(role) = self.server_settings.as_ref().and_then(|v| v.roles.open.as_ref()).map(|r| r.id.clone()) else { return };
        // A role's icon never moves, so an animated one gives its first frame.
        let (url, mime) = (format!("https://cdn.discordapp.com/emojis/{id}.png?size=128"), "image/png");
        cx.spawn(async move |this, cx| {
            let fetch = crate::discord::runtime().spawn(async move { reqwest::get(url).await?.error_for_status()?.bytes().await });
            let bytes = fetch.await.ok().and_then(Result::ok);
            this.update(cx, |this, cx| {
                let Some(bytes) = bytes else { return this.show_failure("Couldn't get that emoji's picture.".to_owned(), cx) };
                if this.server_settings.as_ref().and_then(|v| v.roles.open.as_ref()).is_some_and(|r| r.id == role) {
                    let data = api::image_data(mime, &bytes);
                    this.edit_role_draft(cx, |d| (d.icon, d.unicode_emoji) = (Some(data), None));
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one fetch, then a WeakEntity update
    }

    // Pick an image and hold it in the draft as a data URI until the save goes out.
    fn pick_role_icon(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read_path = path.clone();
            let Ok(bytes) = cx.background_spawn(async move { std::fs::read(read_path) }).await else { return };
            this.update(cx, |this, cx| {
                if bytes.len() > MAX_BYTES {
                    return this.show_failure("Oh no! File is too big. Please select a .png or .jpg 256 KB or smaller.".to_owned(), cx);
                }
                let data = api::image_data(mime_of(&path), &bytes);
                this.edit_role_draft(cx, |d| (d.icon, d.unicode_emoji) = (Some(data), None));
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): holds a WeakEntity and ends when its work finishes or the update fails
    }
}
