// The Emoji, Stickers and Soundboard pages: uploads, deletes, and a name that edits in place (click, type,
// Enter or leave the field to save).
use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{
        input::{Input, InputEvent, InputState},
    },
    div, px,
};
use serde_json::json;

use super::Expression;
use crate::ui::Icon;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::Method,
    icons::Glyph,
    palette,
    server_settings::{
        access::{self, Page},
        api::{self, Call},
        perms,
        view::{failed, loading_rows, mime_of},
    },
    ui::{self, InputSize},
};

// The name field's width; the uploader's line takes the rest of the row.
const NAME_WIDTH: f32 = 240.;
const MIN_NAME: usize = 2;

pub fn rename_emoji(guild_id: &str, emoji_id: &str, name: &str) -> Call {
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/emojis/{emoji_id}"), Some(json!({ "name": name })))
}

pub fn rename_sticker(guild_id: &str, sticker_id: &str, name: &str) -> Call {
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/stickers/{sticker_id}"), Some(json!({ "name": name })))
}

pub fn rename_sound(guild_id: &str, sound_id: &str, name: &str) -> Call {
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/soundboard-sounds/{sound_id}"), Some(json!({ "name": name })))
}

// Emoji names are letters, numbers and underscores; the other two take any text.
pub fn clean_name(page: Page, typed: &str) -> String {
    let typed = typed.trim();
    match page {
        Page::Emoji => typed.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect(),
        _ => typed.to_owned(),
    }
}

// One name field per uploaded item, made when its row first draws.
#[derive(Default)]
pub struct Names {
    // lint-allow(unbounded-growth): one per uploaded item (50 emoji at most), dropped with the settings window
    fields: HashMap<String, Field>,
    // Fields whose save failed: their text goes back to the saved name on the next draw.
    revert: Vec<String>,
}

struct Field {
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl Waffle {
    pub(super) fn ss_expressions_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let (items, noun, cap, row_id) = match page {
            Page::Emoji => (&view.lists.emojis, "emoji", 50, "ss-emoji"),
            Page::Stickers => (&view.lists.stickers, "sticker", 5, "ss-stickers"),
            _ => (&view.lists.sounds, "sound", 8, "ss-sounds"),
        };
        let items = match items {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(error) => return vec![failed("Couldn't load these", error, cx)],
            Load::Ready(items) => items.clone(),
        };
        let can_upload = self.with_access(&guild_id, |me| me.has(perms::MANAGE_GUILD_EXPRESSIONS | perms::CREATE_GUILD_EXPRESSIONS)).unwrap_or(false);
        let upload = ui::Button::new(SharedString::from(format!("{row_id}-upload"))).size(ui::ButtonSize::Sm).disabled(!can_upload).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child(format!("Upload {noun}")).on_click(cx.listener(move |this, _, _, cx| this.upload_expression(page, cx)));
        let head = ui::Item::setting(row_id, false, cx).child(ui::settings_text(format!("{} of {cap} slots used", items.len()), Some(match page {
            Page::Emoji => "PNG, JPG or GIF up to 256 KB. Names are letters, numbers and underscores.",
            Page::Stickers => "PNG, APNG or GIF, 320 × 320, up to 512 KB.",
            _ => "MP3 or OGG up to 512 KB and 5 seconds.",
        }), cx)).child(upload);
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let editable = self.with_access(&guild_id, |me| access::can_edit_expression(me, item.by_id.as_deref())).unwrap_or(false);
                let mark: AnyElement = match &item.url {
                    Some(url) => gpui_kit::img(url.clone()).size_8().flex_none().into_any_element(),
                    None => div().text_color(palette::muted(cx)).child(Icon::new(Glyph::Soundboard).size(ui::ICON_XL)).into_any_element(),
                };
                let label = if page == Page::Emoji { format!(":{}:", item.name) } else { item.name.clone() };
                let ask_id = format!("x-{}", item.id);
                let delete = editable.then(|| self.ss_delete_control(&ask_id, &label, match page {
                    Page::Emoji => api::delete_emoji(&guild_id, &item.id),
                    Page::Stickers => api::delete_sticker(&guild_id, &item.id),
                    _ => api::delete_sound(&guild_id, &item.id),
                }, page, cx));
                let name = self.name_field(page, item, editable, window, cx);
                let by = ui::line(item.by.as_ref().map(|b| format!("Uploaded by {b}")).unwrap_or_default()).text_size(ui::TEXT_SM).text_color(palette::muted(cx));
                ui::Item::setting(SharedString::from(format!("ss-expr-{}", item.id)), i > 0, cx).child(mark).child(div().w(px(NAME_WIDTH)).flex_none().child(name)).child(ui::row().flex_1().min_w_0().child(by)).children(delete).into_any_element()
            })
            .collect();
        let empty = rows.is_empty().then(|| ui::settings_caption(format!("No {noun}s yet."), cx));
        vec![ui::Card::new(cx).child(head).into_any_element(), ui::settings_group("Uploaded", cx).child(ui::Card::new(cx).children(rows)).children(empty).into_any_element()]
    }

    // The item's name as a field: plain text for someone who may not edit it, else saved on Enter or blur.
    fn name_field(&mut self, page: Page, item: &Expression, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = item.id.clone();
        let Some(lists) = self.server_settings.as_mut().map(|v| &mut v.lists) else { return div().into_any_element() };
        if !lists.names.fields.contains_key(&id) {
            // lint-allow(render-work): made once per item, the first time its row draws, 50 at most
            let input = cx.new(|cx| InputState::new(window, cx).default_value(item.name.clone()));
            let key = id.clone();
            // lint-allow(render-work): with its field, once
            let subscription = cx.subscribe_in(&input, window, move |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.rename_expression(page, &key, cx);
                }
            });
            let Some(lists) = self.server_settings.as_mut().map(|v| &mut v.lists) else { return div().into_any_element() };
            lists.names.fields.insert(id.clone(), Field { input, _subscription: subscription });
        }
        let Some(lists) = self.server_settings.as_mut().map(|v| &mut v.lists) else { return div().into_any_element() };
        let Some(field) = lists.names.fields.get(&id) else { return div().into_any_element() };
        let input = field.input.clone();
        if let Some(at) = lists.names.revert.iter().position(|r| *r == id) {
            lists.names.revert.swap_remove(at);
            input.update(cx, |state, cx| state.set_value(item.name.clone(), window, cx));
        }
        let focus = gpui_kit::Focusable::focus_handle(&input, cx);
        let field = ui::Input::new(SharedString::from(format!("ss-name-{id}")), Input::new(&input).appearance(false), &focus).quiet(true).size(InputSize::Sm).disabled(!editable);
        match page {
            Page::Emoji => field.leading(":").trailing(":"),
            _ => field,
        }
        .into_any_element()
    }

    // Saves the field's text as the item's name when it changed; an unusable name or a refusal puts the old one back.
    fn rename_expression(&mut self, page: Page, id: &str, cx: &mut Context<Self>) {
        let Some(view) = self.server_settings.as_ref() else { return };
        let Some(field) = view.lists.names.fields.get(id) else { return };
        let typed = clean_name(page, &field.input.read(cx).value());
        let items = match page {
            Page::Emoji => &view.lists.emojis,
            Page::Stickers => &view.lists.stickers,
            _ => &view.lists.sounds,
        };
        let Load::Ready(items) = items else { return };
        let Some(item) = items.iter().find(|i| i.id == id) else { return };
        if typed == item.name {
            return;
        }
        let guild_id = view.guild_id.clone();
        if typed.chars().count() < MIN_NAME {
            self.show_toast(format!("Names are at least {MIN_NAME} characters."), cx);
            return self.revert_name(id, cx);
        }
        let call = match page {
            Page::Emoji => rename_emoji(&guild_id, id, &typed),
            Page::Stickers => rename_sticker(&guild_id, id, &typed),
            _ => rename_sound(&guild_id, id, &typed),
        };
        let id = id.to_owned();
        self.server_call(call, move |this, result, cx| match result {
            Ok(_) => {
                let Some(lists) = this.server_settings.as_mut().map(|v| &mut v.lists) else { return };
                let items = match page {
                    Page::Emoji => &mut lists.emojis,
                    Page::Stickers => &mut lists.stickers,
                    _ => &mut lists.sounds,
                };
                if let Load::Ready(items) = items
                    && let Some(item) = items.iter_mut().find(|i| i.id == id)
                {
                    item.name = typed;
                }
            }
            Err(error) => {
                this.show_toast(error, cx);
                this.revert_name(&id, cx);
            }
        }, cx);
    }

    fn revert_name(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.server_settings {
            view.lists.names.revert.push(id.to_owned());
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn upload_expression(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        let client = self.client.clone();
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read_path = path.clone();
            let Ok(bytes) = cx.background_spawn(async move { std::fs::read(read_path) }).await else { return };
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("upload");
            let name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(32).collect();
            let result = match page {
                Page::Emoji => Some(api::create_emoji(&guild_id, &name, api::image_data(mime_of(&path), &bytes))),
                Page::Soundboard => Some(api::create_sound(&guild_id, &name, api::image_data(mime_of(&path), &bytes), 1., None)),
                _ => None,
            };
            let outcome = match (result, &client) {
                (Some(call), Some(client)) => call.send(client).await,
                (None, Some(client)) => {
                    let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("sticker.png").to_owned();
                    api::create_sticker(client, &guild_id, &name, "", &name, file, bytes).await
                }
                _ => Err("Not connected to Discord.".into()),
            };
            this.update(cx, |this, cx| match outcome {
                Ok(_) => this.reload_server_page(page, cx),
                Err(error) => this.show_toast(error, cx),
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): holds a WeakEntity and ends when its work finishes or the update fails
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_patch_the_name_alone() {
        let call = rename_emoji("1", "2", "wave");
        assert_eq!((call.method, call.path.as_str(), call.body), (Method::PATCH, "/guilds/1/emojis/2", Some(json!({ "name": "wave" }))));
        assert_eq!(rename_sticker("1", "2", "Hi").path, "/guilds/1/stickers/2");
        assert_eq!(rename_sound("1", "2", "Hi").path, "/guilds/1/soundboard-sounds/2");
    }

    #[test]
    fn emoji_names_keep_letters_numbers_and_underscores() {
        assert_eq!(clean_name(Page::Emoji, " party waffle! "), "party_waffle_");
        assert_eq!(clean_name(Page::Soundboard, " air horn "), "air horn");
    }
}
