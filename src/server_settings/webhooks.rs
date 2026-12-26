// The Webhooks group on the Integrations page: each webhook's row, with an inline editor to rename it,
// move it to another channel or change its avatar. The editor saves at once.
use std::sync::Arc;

use gpui_kit::{
    AnyElement, AppContext, Context, Entity, Focusable, Image, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        input::{Input, InputEvent, InputState},
    },
    div, img, px,
};

use super::{
    access::Page,
    api::{self, HookAvatar},
    lists::Hook,
    view::{SELECT_WIDTH, Select, failed, loading_rows, snowflake_ms},
};
use crate::ui::Icon;
use crate::{Waffle, channel_settings::Load, discord::ChannelKind, icons::Glyph, ui};

const AVATAR_SIDE: u32 = 256;
const NAME_MAX: usize = 80;

// The webhook being edited.
pub struct HookEdit {
    pub id: String,
    pub name: Entity<InputState>,
    pub channel_id: String,
    pub avatar: HookAvatar,
    // The new picture itself, to show before it's saved.
    image: Option<Arc<Image>>,
}

impl Waffle {
    pub(super) fn ss_webhooks_group(&mut self, guild_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = self.server_settings.as_ref() else { return div().into_any_element() };
        let channels = self.text_channels(guild_id, ChannelKind::Text);
        let editing = view.lists.hook_edit.as_ref().map(|e| e.id.clone());
        let hooks: Vec<AnyElement> = match &view.lists.webhooks {
            Load::Ready(hooks) if hooks.is_empty() => vec![ui::settings_caption("You have no webhooks!", cx).p_4().into_any_element()],
            Load::Loading => vec![loading_rows()],
            Load::Failed(e) => vec![failed("Couldn't load webhooks", e, cx)],
            Load::Ready(hooks) => {
                let hooks = hooks.clone();
                hooks.iter().enumerate().flat_map(|(i, hook)| self.ss_hook_rows(hook, i > 0, editing.as_deref() == Some(hook.id.as_str()), &channels, cx)).collect()
            }
        };
        let first = channels.first().map(|(id, _)| id.clone());
        let create = first.map(|channel| {
            ui::Button::new("ss-hook-new").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(Icon::new(Glyph::Plus).size(ui::ICON_MD)).child("New webhook").on_click(cx.listener(move |this, _, _, cx| this.act_and_reload(api::create_webhook(&channel, "Captain Hook"), Page::Integrations, cx)))
        });
        ui::settings_group("Webhooks", cx).child(ui::Card::new(cx).id("ss-webhooks").children(hooks)).child(ui::row().items_stretch().justify_end().children(create)).into_any_element()
    }

    fn ss_hook_rows(&mut self, hook: &Hook, line: bool, editing: bool, channels: &[(String, String)], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let channel = channels.iter().find(|(id, _)| *id == hook.channel_id).map(|(_, n)| n.clone()).unwrap_or_default();
        let copy = hook.url.clone().map(|url| ui::Button::new(SharedString::from(format!("ss-hook-copy-{}", hook.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Copy URL").on_click(cx.listener(move |this, _, _, cx| this.copy_text(url.clone(), cx))));
        let remove = self.ss_delete_control(&format!("hook-{}", hook.id), &hook.name, api::delete_webhook(&hook.id), Page::Integrations, cx);
        let detail = match &hook.by {
            Some(by) => format!("{channel} · Created on {} by {by}", created_on(&hook.id)),
            None => format!("{channel} · Created on {}", created_on(&hook.id)),
        };
        let face: AnyElement = match hook.avatar.clone() {
            Some(url) => ui::Avatar::new(url, ui::AVATAR_LG).flex_none().into_any_element(),
            None => ui::AvatarFallback::new(&hook.name, ui::AVATAR_LG).flex_none().into_any_element(),
        };
        let target = hook.clone();
        let edit = ui::Button::new(SharedString::from(format!("ss-hook-edit-{}", hook.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text(format!("Edit {}", hook.name)).on_click(cx.listener(move |this, _, window, cx| this.toggle_hook_edit(&target, window, cx)));
        let row = ui::Item::setting(SharedString::from(format!("ss-hook-{}", hook.id)), line, cx).child(face).child(ui::settings_text(hook.name.clone(), Some(detail), cx)).children(copy).child(edit).child(remove).into_any_element();
        let mut out = vec![row];
        if editing {
            out.extend(self.ss_hook_editor(channels, cx));
        }
        out
    }

    fn ss_hook_editor(&self, channels: &[(String, String)], cx: &mut Context<Self>) -> Option<AnyElement> {
        let edit = self.server_settings.as_ref()?.lists.hook_edit.as_ref()?;
        let focus = edit.name.read(cx).focus_handle(cx);
        let name = ui::Field::new("Name", cx).child(ui::Input::new("ss-hook-name", Input::new(&edit.name).appearance(false), &focus));
        let channel = ui::Item::setting("ss-hook-channel", false, cx).child(ui::settings_text("Channel", Some("Where this webhook posts"), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(self.ss_select(Select::HookChannel, channels, &edit.channel_id, cx)));
        let shown = self.server_settings.as_ref().and_then(|v| if let Load::Ready(hooks) = &v.lists.webhooks { hooks.iter().find(|h| h.id == edit.id).and_then(|h| h.avatar.clone()) } else { None });
        let has = matches!(edit.avatar, HookAvatar::Replaced(_)) || (edit.avatar == HookAvatar::Kept && shown.is_some());
        let face: AnyElement = match (&edit.image, &edit.avatar) {
            (Some(image), _) => img(image.clone()).size(px(ui::AVATAR_XL)).rounded_full().into_any_element(),
            (None, HookAvatar::Kept) if shown.is_some() => ui::Avatar::new(shown.unwrap_or_default(), ui::AVATAR_XL).into_any_element(),
            _ => ui::AvatarFallback::new(&edit.name.read(cx).value(), ui::AVATAR_XL).into_any_element(),
        };
        let upload = ui::Button::new("ss-hook-avatar").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Change avatar").on_click(cx.listener(|this, _, _, cx| this.pick_hook_avatar(cx)));
        let id = edit.id.clone();
        let remove = has.then(|| ui::Button::new("ss-hook-avatar-remove").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Remove").on_click(cx.listener(move |this, _, _, cx| this.set_hook_avatar(&id, HookAvatar::Removed, None, cx))));
        let avatar = ui::Item::setting("ss-hook-avatar-row", true, cx).child(face).child(ui::settings_text("Avatar", Some("Shown beside the webhook's messages"), cx)).child(ui::row().gap_2().flex_none().children(remove).child(upload));
        let cancel = ui::Button::new("ss-hook-cancel").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_hook_edit(cx)));
        let save = ui::Button::new("ss-hook-save").size(ui::ButtonSize::Sm).child("Save").on_click(cx.listener(|this, _, _, cx| this.save_hook_edit(cx)));
        Some(ui::col().p_4().gap_4().child(name).child(ui::Card::new(cx).child(channel).child(avatar)).child(ui::row().items_stretch().justify_end().gap_2().child(cancel).child(save)).into_any_element())
    }

    pub(super) fn edit_hook(&mut self, hook: &Hook, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.server_settings.as_ref().and_then(|v| v.lists.hook_edit.as_ref()).is_some_and(|e| e.id == hook.id);
        if !open {
            self.toggle_hook_edit(hook, window, cx);
        }
    }

    fn toggle_hook_edit(&mut self, hook: &Hook, window: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.server_settings.as_ref().and_then(|v| v.lists.hook_edit.as_ref()).is_some_and(|e| e.id == hook.id);
        if was_open {
            return self.close_hook_edit(cx);
        }
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Webhook name"));
        name.update(cx, |s, cx| s.set_value(hook.name.clone(), window, cx));
        cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(global-notify, detached-task): the server settings window is built by the root render over the columns, so every column's draw reads it; the subscription ends when the input entity it watches is dropped with the editor
        if let Some(l) = self.lists() {
            l.hook_edit = Some(HookEdit { id: hook.id.clone(), name, channel_id: hook.channel_id.clone(), avatar: HookAvatar::Kept, image: None });
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn close_hook_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(l) = self.lists() {
            l.hook_edit = None;
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn pick_hook_channel(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.server_settings {
            view.select = None;
            if let Some(edit) = &mut view.lists.hook_edit {
                edit.channel_id = id.to_owned();
            }
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn pick_hook_avatar(&mut self, cx: &mut Context<Self>) {
        let Some((session, hook)) = self.server_settings.as_ref().and_then(|v| Some((v.session, v.lists.hook_edit.as_ref()?.id.clone()))) else { return };
        let done = move |this: &mut Waffle, cut: crate::crop_dialog::Cropped, cx: &mut Context<Waffle>| {
            if this.settings_session() == Some(session) {
                this.set_hook_avatar(&hook, HookAvatar::Replaced(cut.data), cut.image, cx);
            }
        };
        self.pick_cropped(ui::CropMask::Circle, (AVATAR_SIDE, AVATAR_SIDE), done, cx);
    }

    // Only while the webhook it was picked for is still the one being edited.
    fn set_hook_avatar(&mut self, hook: &str, avatar: HookAvatar, image: Option<Arc<Image>>, cx: &mut Context<Self>) {
        let Some(edit) = self.lists().and_then(|l| l.hook_edit.as_mut()).filter(|e| e.id == hook) else { return };
        (edit.avatar, edit.image) = (avatar, image);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn save_hook_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.server_settings.as_ref().and_then(|v| v.lists.hook_edit.as_ref()) else { return };
        let name = edit.name.read(cx).value().trim().to_owned();
        if name.is_empty() || edit.channel_id.is_empty() {
            return self.show_toast("A webhook needs a name and a channel.".to_owned(), cx);
        }
        if name.chars().count() > NAME_MAX {
            return self.show_toast(format!("Webhook names are at most {NAME_MAX} characters."), cx);
        }
        let call = api::edit_webhook(&edit.id, &name, &edit.channel_id, &edit.avatar);
        if let Some(l) = self.lists() {
            l.hook_edit = None;
        }
        self.act_and_reload(call, Page::Integrations, cx);
    }
}

fn created_on(id: &str) -> String {
    chrono::DateTime::from_timestamp_millis(snowflake_ms(id)).map(|t| t.with_timezone(&chrono::Local).format("%-d %b %Y").to_string()).unwrap_or_default()
}
