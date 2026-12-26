// The Webhooks group on the Integrations page: each webhook's row, with an inline editor to rename it,
// move it to another channel or change its avatar. The editor saves at once.
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        input::{Input, InputEvent, InputState},
    },
    div, px,
};

use super::{
    access::Page,
    api,
    lists::Hook,
    view::{SELECT_WIDTH, Select, failed, loading_rows, mime_of},
};
use crate::ui::Icon;
use crate::{Waffle, channel_settings::Load, discord::ChannelKind, icons::Glyph, ui};

// The webhook being edited. The avatar holds a data URI once replaced.
pub struct HookEdit {
    pub id: String,
    pub name: Entity<InputState>,
    pub channel_id: String,
    pub avatar: Option<String>,
}

impl Waffle {
    pub(super) fn ss_webhooks_group(&mut self, guild_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = self.server_settings.as_ref() else { return div().into_any_element() };
        let channels = self.text_channels(guild_id, ChannelKind::Text);
        let editing = view.lists.hook_edit.as_ref().map(|e| e.id.clone());
        let hooks: Vec<AnyElement> = match &view.lists.webhooks {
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
            Some(by) => format!("{channel} · made by {by}"),
            None => channel,
        };
        let target = hook.clone();
        let edit = ui::Button::new(SharedString::from(format!("ss-hook-edit-{}", hook.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text(format!("Edit {}", hook.name)).on_click(cx.listener(move |this, _, window, cx| this.toggle_hook_edit(&target, window, cx)));
        let row = ui::Item::setting(SharedString::from(format!("ss-hook-{}", hook.id)), line, cx).child(ui::settings_text(hook.name.clone(), Some(detail), cx)).children(copy).child(edit).child(remove).into_any_element();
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
        let upload = ui::Button::new("ss-hook-avatar").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child(if edit.avatar.is_some() { "Avatar picked" } else { "Change avatar" }).on_click(cx.listener(|this, _, _, cx| this.pick_hook_avatar(cx)));
        let avatar = ui::Item::setting("ss-hook-avatar-row", true, cx).child(ui::settings_text("Avatar", Some("Shown beside the webhook's messages"), cx)).child(ui::row().items_stretch().flex_none().child(upload));
        let cancel = ui::Button::new("ss-hook-cancel").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_hook_edit(cx)));
        let save = ui::Button::new("ss-hook-save").size(ui::ButtonSize::Sm).child("Save").on_click(cx.listener(|this, _, _, cx| this.save_hook_edit(cx)));
        Some(ui::col().p_4().gap_4().child(name).child(ui::Card::new(cx).child(channel).child(avatar)).child(ui::row().items_stretch().justify_end().gap_2().child(cancel).child(save)).into_any_element())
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
            l.hook_edit = Some(HookEdit { id: hook.id.clone(), name, channel_id: hook.channel_id.clone(), avatar: None });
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
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read_path = path.clone();
            let Ok(bytes) = cx.background_spawn(async move { std::fs::read(read_path) }).await else { return };
            let data = api::image_data(mime_of(&path), &bytes);
            this.update(cx, |this, cx| {
                if let Some(edit) = this.lists().and_then(|l| l.hook_edit.as_mut()) {
                    edit.avatar = Some(data);
                }
                cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): holds a WeakEntity and ends when its work finishes or the update fails
    }

    fn save_hook_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.server_settings.as_ref().and_then(|v| v.lists.hook_edit.as_ref()) else { return };
        let name = edit.name.read(cx).value().trim().to_owned();
        if name.is_empty() || edit.channel_id.is_empty() {
            return self.show_toast("A webhook needs a name and a channel.".to_owned(), cx);
        }
        let call = api::edit_webhook(&edit.id, &name, &edit.channel_id, edit.avatar.as_deref());
        if let Some(l) = self.lists() {
            l.hook_edit = None;
        }
        self.act_and_reload(call, Page::Integrations, cx);
    }
}
