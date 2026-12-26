// Edit Group: its name and icon.
use gpui_kit::{
    AnyElement, Context, Entity, Focusable, SharedString, Subscription, Window,
    component::input::{Input, InputEvent, InputState as SearchState},
    div, img,
    prelude::*,
    px,
};
use serde_json::{Value, json};

use super::{GroupDialog, NAME_MAX, auto_name, cancel_button, dialog_head};
use crate::{
    Waffle,
    crop_dialog::Picked,
    discord::{Channel, Method},
    icons::Glyph,
    palette,
    ui::{self, Icon},
};

const ICON_MAX_BYTES: u64 = 8 * 1024 * 1024;
const EDIT_ICON: f32 = 80.;

pub(crate) struct EditGroup {
    channel_id: String,
    name: Entity<SearchState>,
    // The custom name as it was; empty when the group shows its members' names.
    was_named: String,
    icon: IconEdit,
    error: Option<SharedString>,
    busy: bool,
    _subscription: Subscription,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum IconEdit {
    Keep,
    Set { picture: Picked, uri: String },
    Remove,
}

impl Waffle {
    // Edit Group: the name (its members' names as the placeholder) and the icon; Save sends only what changed.
    pub(crate) fn open_edit_group(&mut self, channel_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.dms.iter().chain(self.channel.iter()).find(|c| c.id == channel_id) else { return };
        let auto = auto_name(group);
        // GAP: a channel keeps only its shown name, so a custom name spelled exactly like the auto name reads as none.
        let was_named = if group.name == auto { String::new() } else { group.name.clone() };
        let name = cx.new(|cx| SearchState::new(window, cx).placeholder(auto).validate(|text, _| text.chars().count() <= NAME_MAX));
        name.update(cx, |state, cx| {
            state.set_value(was_named.clone(), window, cx);
            state.focus(window, cx);
        });
        let _subscription = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.save_edit_group(cx),
            _ => this.redraw_overlays(cx),
        });
        self.menu = None;
        self.group_dialog = Some(GroupDialog::Edit(Box::new(EditGroup { channel_id, name, was_named, icon: IconEdit::Keep, error: None, busy: false, _subscription })));
        self.redraw_overlays(cx);
    }

    fn edit_mut(&mut self) -> Option<&mut EditGroup> {
        match &mut self.group_dialog {
            Some(GroupDialog::Edit(e)) => Some(e),
            _ => None,
        }
    }

    fn pick_group_icon(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.edit_mut().map(|e| e.name.entity_id()) else { return };
        self.prompt_group_icon(cx, move |this, picked, cx| {
            let Some(edit) = this.edit_mut().filter(|e| e.name.entity_id() == dialog) else { return };
            match picked {
                Ok(cut) => (edit.icon, edit.error) = (IconEdit::Set { picture: cut.picked(), uri: cut.data }, None),
                Err(error) => edit.error = Some(error.into()),
            }
            this.redraw_overlays(cx);
        });
    }

    // Asks for a picture, then for its cut.
    pub(super) fn prompt_group_icon(&mut self, cx: &mut Context<Self>, done: impl FnOnce(&mut Waffle, Result<crate::crop_dialog::Cropped, String>, &mut Context<Waffle>) + 'static) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read = path.clone();
            let picked = cx.background_executor().spawn(async move { icon_data(&read) }).await;
            this.update(cx, |this, cx| match picked {
                Ok(_) => this.crop_picture(path, ui::CropMask::Circle, crate::settings::profile::AVATAR_SIZE, move |this, cut, cx| done(this, Ok(cut), cx), cx),
                Err(error) => done(this, Err(error), cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the file dialog closes, and holds only a WeakEntity.
        .detach();
    }

    fn save_edit_group(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.edit_mut() else { return };
        let Some(patch) = edit_patch(&edit.was_named, edit.name.read(cx).value().trim(), &edit.icon).filter(|_| !edit.busy) else { return };
        edit.busy = true;
        let (id, dialog) = (edit.channel_id.clone(), edit.name.entity_id());
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::PATCH, format!("/channels/{id}"), Some(patch)).await;
            this.update(cx, |this, cx| {
                let open = this.edit_mut().filter(|e| e.name.entity_id() == dialog);
                match (result, open) {
                    (Ok(_), Some(_)) => this.close_group_dialog(cx),
                    (Ok(_), None) => {}
                    (Err(error), Some(edit)) => {
                        (edit.busy, edit.error) = (false, Some(error.into()));
                        this.redraw_overlays(cx);
                    }
                    (Err(error), None) => this.show_failure(error, cx),
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the save, and holds only a WeakEntity.
        .detach();
    }

    pub(super) fn edit_body(&self, edit: &EditGroup, cx: &mut Context<Self>) -> gpui_kit::Div {
        // lint-allow(render-scan): the one group being edited, by id, only while its dialog is open
        let group = self.dms.iter().chain(self.channel.iter()).find(|c| c.id == edit.channel_id);
        let has_icon = match &edit.icon {
            IconEdit::Keep => group.is_some_and(|g| g.icon.is_some()),
            IconEdit::Set { .. } => true,
            IconEdit::Remove => false,
        };
        let surface = palette::surface(palette::Level::Raised, cx);
        let face: AnyElement = match (&edit.icon, group) {
            (IconEdit::Set { picture, .. }, _) => img(picture.clone()).size(px(EDIT_ICON)).rounded_full().into_any_element(),
            (IconEdit::Remove, Some(group)) => ui::dm_face(&Channel { icon: None, ..group.clone() }.face(), EDIT_ICON, surface),
            (IconEdit::Keep, Some(group)) => ui::dm_face(&group.face(), EDIT_ICON, surface),
            (_, None) => div().size(px(EDIT_ICON)).into_any_element(),
        };
        // lint-allow(custom-mark): ui::badged marks a face's corner with a count or a status; this is the Edit pen, a 28px button ringed in the dialog's surface.
        let pen = ui::row()
            .absolute()
            .right_0()
            .bottom_0()
            .size_7()
            .rounded_full()
            .border_2()
            .border_color(surface)
            .bg(palette::surface(palette::Level::Overlay, cx))
            .text_color(palette::strong(cx))
            .justify_center()
            .child(Icon::new(Glyph::Pen).size(ui::ICON_SM));
        let icon = ui::pressable(div().id("group-edit-icon"), 1.)
            .relative()
            .flex_none()
            .cursor_pointer()
            .child(face)
            .child(pen)
            .tooltip(ui::Tooltip::text("Edit Group Icon"))
            .on_click(cx.listener(|this, _, _, cx| this.pick_group_icon(cx)));
        let remove = has_icon.then(|| {
            ui::Button::new("group-edit-remove-icon").variant(ui::ButtonVariant::Ghost).danger().child("Remove Icon").on_click(cx.listener(|this, _, _, cx| {
                if let Some(edit) = this.edit_mut() {
                    edit.icon = IconEdit::Remove;
                }
                this.redraw_overlays(cx);
            }))
        });
        let typed = edit.name.read(cx).value().trim().to_owned();
        let focus = edit.name.read(cx).focus_handle(cx);
        let name = ui::Field::new("Group Name", cx)
            .child(ui::Input::new("group-edit-name", Input::new(&edit.name).appearance(false), &focus))
            .child(ui::FieldDescription::new("", Some(ui::FieldDescription::count(typed.chars().count(), NAME_MAX)), cx));
        let changed = edit_patch(&edit.was_named, &typed, &edit.icon).is_some();
        let save = ui::Button::new("group-edit-save")
            .disabled(!changed)
            .loading(edit.busy.then_some("Saving"))
            .child("Save")
            .on_click(cx.listener(|this, _, _, cx| this.save_edit_group(cx)));
        ui::DialogContent::new()
            .child(dialog_head("Edit Group", None, cx))
            .child(ui::row().gap_4().child(icon).children(remove))
            .child(name)
            .children(edit.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(ui::row().items_stretch().justify_end().gap_2().child(cancel_button("group-edit-cancel", cx)).child(save))
    }
}

fn icon_data(path: &std::path::Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("Couldn't read that file: {e}"))?.len();
    if size > ICON_MAX_BYTES {
        return Err("Icons can be up to 8 MB".into());
    }
    crate::settings::profile::image_data_uri(path).map(|(uri, _)| uri)
}

// The PATCH body for what changed, None when nothing did.
pub(crate) fn edit_patch(was_named: &str, name: &str, icon: &IconEdit) -> Option<Value> {
    let mut patch = serde_json::Map::new();
    if name != was_named {
        // Not verified: that an empty name clears a custom one (Discord's "removed the custom group name").
        patch.insert("name".into(), json!(name));
    }
    match icon {
        IconEdit::Keep => {}
        IconEdit::Set { uri, .. } => _ = patch.insert("icon".into(), json!(uri)),
        IconEdit::Remove => _ = patch.insert("icon".into(), Value::Null),
    }
    (!patch.is_empty()).then_some(Value::Object(patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_sends_only_what_changed() {
        assert_eq!(edit_patch("road trip", "road trip", &IconEdit::Keep), None);
        assert_eq!(edit_patch("", "road trip", &IconEdit::Keep), Some(json!({ "name": "road trip" })));
        assert_eq!(edit_patch("road trip", "road trip", &IconEdit::Remove), Some(json!({ "icon": null })));
        let set = IconEdit::Set { picture: Picked::File("a.png".into()), uri: "data:image/png;base64,AA==".into() };
        assert_eq!(edit_patch("a", "b", &set), Some(json!({ "name": "b", "icon": "data:image/png;base64,AA==" })));
    }
}
