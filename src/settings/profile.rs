// My account's editable parts: the display name in place, avatar and banner from a file. Anything
// Discord gates behind Nitro or sells (banners for non-subscribers, animated avatars, decorations, effects,
// nameplates) goes to Discord instead.
use base64::Engine;
use gpui_kit::{AnyElement, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, SharedString, Styled, Window, component::input::{InputEvent, InputState}};
use serde_json::{Value, json};

use crate::{Waffle, ui};

const DISCORD: &str = "https://discord.com/app";
// The largest avatar and profile banner Discord keeps.
pub(crate) const AVATAR_SIZE: (u32, u32) = (1024, 1024);
const BANNER_SIZE: (u32, u32) = (2400, 848);

// The display name being edited in place.
pub(crate) struct ProfileEdit {
    pub input: Entity<InputState>,
    pub saving: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ProfileImage {
    Avatar,
    Banner,
}

impl Waffle {
    pub(super) fn start_profile_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.my_account.global_name.clone().or_else(|| self.me.as_ref().map(|m| m.name.clone())).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_profile_edit(cx);
            }
        })
        // lint-allow(detached-task): the subscription ends with the entity it watches, which the view owns
        .detach();
        input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        if let Some(view) = &mut self.settings {
            view.editing = Some(ProfileEdit { input, saving: false });
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    // Esc puts the field back as it was.
    pub(super) fn cancel_profile_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let editing = self.settings.as_mut().and_then(|v| v.editing.take()).is_some();
        if editing {
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }
        editing
    }

    fn save_profile_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.settings.as_mut().and_then(|v| v.editing.as_mut()) else { return };
        if edit.saving {
            return;
        }
        let value = edit.input.read(cx).value().trim().to_owned();
        let patch = json!({ "global_name": if value.is_empty() { Value::Null } else { Value::from(value) } });
        edit.saving = true;
        self.send_profile_patch(patch, true, cx);
    }

    pub(super) fn pick_profile_image(&mut self, image: ProfileImage, cx: &mut Context<Self>) {
        if image == ProfileImage::Banner && !self.my_account.premium {
            self.show_toast("Banners need Nitro: set yours on Discord", cx);
            return cx.open_url(DISCORD);
        }
        let mask = if image == ProfileImage::Avatar { ui::CropMask::Circle } else { ui::CropMask::Ratio(BANNER_SIZE.0 as f32 / BANNER_SIZE.1 as f32) };
        self.prompt_profile_image(mask, cx, move |this, _, uri, cx| {
            let key = if image == ProfileImage::Avatar { "avatar" } else { "banner" };
            this.send_profile_patch(json!({ key: uri }), false, cx);
        });
    }

    // Pictures dropped on your banner and on your avatar.
    pub(crate) fn drop_profile_banner(&mut self, paths: &gpui_kit::ExternalPaths, cx: &mut Context<Self>) {
        let Some(path) = paths.paths().first().cloned() else { return };
        if !self.my_account.premium {
            return self.show_toast("Banners need Nitro: set yours on Discord", cx);
        }
        let mask = ui::CropMask::Ratio(BANNER_SIZE.0 as f32 / BANNER_SIZE.1 as f32);
        self.take_profile_image(path, mask, |this, _, uri, cx| this.send_profile_patch(json!({ "banner": uri }), false, cx), cx);
    }

    pub(super) fn remove_profile_banner(&mut self, cx: &mut Context<Self>) {
        self.send_profile_patch(json!({ "banner": Value::Null }), false, cx);
    }

    // Asks for a picture, crops it, and hands over what to show and its data URI. Animated ones need Nitro, so those go to Discord.
    pub(crate) fn prompt_profile_image(&mut self, mask: ui::CropMask, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, crate::crop_dialog::Picked, String, &mut Context<Self>) + 'static) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |this, cx| this.take_profile_image(path, mask, then, cx)).ok();
        })
        // lint-allow(detached-task): ends once the file prompt resolves, and holds only a WeakEntity
        .detach();
    }

    // A picture picked or dropped, on its way to the crop.
    pub(crate) fn take_profile_image(&mut self, path: std::path::PathBuf, mask: ui::CropMask, then: impl FnOnce(&mut Self, crate::crop_dialog::Picked, String, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let premium = self.my_account.premium;
        cx.spawn(async move |this, cx| {
            let read = path.clone();
            let result = cx.background_executor().spawn(async move { image_data_uri(&read) }).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((_, animated)) if animated && !premium => {
                    this.show_toast("Animated avatars need Nitro: set yours on Discord", cx);
                    cx.open_url(DISCORD);
                }
                Ok(_) => this.crop_picture(path, mask, if mask == ui::CropMask::Circle { AVATAR_SIZE } else { BANNER_SIZE }, move |this, cut, cx| then(this, cut.picked(), cut.data, cx), cx),
                Err(e) => this.show_toast(e, cx),
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // Saves, then takes Discord's answer as the truth: your name, avatar and banner everywhere.
    // `from_edit`: it came from the field open in place, which closes with it.
    fn send_profile_patch(&mut self, patch: Value, from_edit: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = client.modify_me(patch).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(user) => {
                        this.adopt_me(&user, cx);
                        if let Some(view) = this.settings.as_mut().filter(|_| from_edit) {
                            view.editing = None;
                        }
                    }
                    Err(e) => {
                        if let Some(edit) = this.settings.as_mut().and_then(|v| v.editing.as_mut()).filter(|_| from_edit) {
                            edit.saving = false;
                        }
                        // Two-factor and captcha checks happen on Discord's own pages.
                        let message = if needs_discord(&e) { "Discord needs to confirm it's you: finish on Discord".to_owned() } else { e };
                        this.show_toast(message, cx);
                    }
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // Discord's answer to a change of yours: your name and avatar everywhere.
    pub(super) fn adopt_me(&mut self, user: &Value, cx: &mut Context<Self>) {
        self.my_account = crate::discord::MyAccount::parse(user);
        let updated = crate::discord::parse_user(user);
        if let Some(me) = &mut self.me {
            (me.name, me.avatar) = (updated.name, updated.avatar);
        }
        // lint-allow(global-notify): your name and avatar are drawn in every column and in the settings window
        cx.notify();
    }

    // The display name, or its input while it's being edited.
    pub(super) fn profile_value(&self, label: &'static str, value: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let editing = self.settings.as_ref().and_then(|v| v.editing.as_ref());
        let Some(edit) = editing else {
            return super::field_text(label, value, cx).into_any_element();
        };
        ui::col().min_h_0()
            .flex_1()
            .gap_1p5()
            .child(super::field_label(label, cx))
            .child(ui::Input::new("edit-name", gpui_kit::component::input::Input::new(&edit.input).appearance(false), &edit.input.read(cx).focus_handle(cx)))
            .into_any_element()
    }
}

fn needs_discord(error: &str) -> bool {
    let e = error.to_lowercase();
    e.contains("captcha") || e.contains("two-factor") || e.contains("mfa") || e.contains("verify")
}

// A picked image as Discord's image data (a data URI), and whether it's animated.
pub(crate) fn image_data_uri(path: &std::path::Path) -> Result<(String, bool), String> {
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => return Err("Pick a PNG, JPEG, GIF or WebP image".to_owned()),
    };
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read that file: {e}"))?;
    let uri = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
    Ok((uri, mime == "image/gif"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn images_become_data_uris_and_gifs_count_as_animated() {
        let dir = std::env::temp_dir().join(format!("waffle-profile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("a.PNG");
        std::fs::write(&png, [1u8, 2, 3]).unwrap();
        assert_eq!(super::image_data_uri(&png).unwrap(), ("data:image/png;base64,AQID".to_owned(), false));
        let gif = dir.join("b.gif");
        std::fs::write(&gif, [0u8]).unwrap();
        assert!(super::image_data_uri(&gif).unwrap().1);
        assert!(super::image_data_uri(&dir.join("c.txt")).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
