// The Emoji, Stickers and Soundboard pages: uploads, deletes, and a name that edits in place (click, type,
// Enter or leave the field to save).
use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AppContext, Context, Entity, ExternalPaths, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{
        input::{Input, InputEvent, InputState},
    },
    div, prelude::FluentBuilder as _, px,
};
use serde_json::json;

use super::Expression;

pub(crate) mod dialog;
mod clone;
mod emoji_form;
mod trim;
mod upload;

use crate::ui::Icon;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::{Method, SoundboardSound},
    icons::Glyph,
    palette,
    server_settings::{
        access::{self, Page},
        api::{self, Call},
        perms,
        view::{failed, loading_rows},
    },
    ui::{self, OnPress as _, InputSize},
};

// A Lottie sticker's picture in its row.
const MARK_SIZE: f32 = 32.;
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
    // lint-allow(unbounded-growth): one per uploaded item (250 of each kind at most), dropped with the settings window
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
        let (items, noun) = match page {
            Page::Emoji => (&view.lists.emojis, "emoji"),
            Page::Stickers => (&view.lists.stickers, "sticker"),
            _ => (&view.lists.sounds, "sound"),
        };
        let items = match items {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(error) => return vec![failed("Couldn't load these", error, cx)],
            Load::Ready(items) => items.clone(),
        };
        let (tier, features) = self.guilds.iter().find(|g| g.id == guild_id).map(|g| (g.premium_tier, g.features.clone())).unwrap_or_default();
        let cap = upload::slots(page, tier, &features);
        let can_upload = self.with_access(&guild_id, |me| me.has(perms::MANAGE_GUILD_EXPRESSIONS | perms::CREATE_GUILD_EXPRESSIONS)).unwrap_or(false);
        let button = ui::Button::new(SharedString::from(format!("ss-{noun}-upload"))).size(ui::ButtonSize::Sm).disabled(!can_upload).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child(format!("Upload {noun}")).on_click(cx.listener(move |this, _, window, cx| match page {
            Page::Emoji => this.pick_emoji_files(window, cx),
            Page::Stickers => this.pick_asset(dialog::Kind::Sticker, window, cx),
            _ => this.pick_asset(dialog::Kind::Sound, window, cx),
        }));
        let (title, detail, row_id) = match page {
            Page::Emoji => ("Upload Requirements", "PNG, JPEG, GIF, WEBP or AVIF up to 256 KB; bigger still pictures are made smaller. 128 × 128 is best. Drop files anywhere on this page to add several.", "ss-emoji"),
            Page::Stickers => ("Upload Requirements", "PNG, APNG, JPG or GIF up to 512 KB. Still pictures are fitted to 320 × 320.", "ss-stickers"),
            _ => ("Upload Requirements", "MP3 or OGG. A sound longer than 5.2 seconds is trimmed as you add it.", "ss-sounds"),
        };
        let head = ui::Item::setting(row_id, false, cx).child(ui::settings_text(title, Some(detail), cx)).child(button);
        let sections: Vec<(&str, Vec<Expression>)> = match page {
            Page::Emoji => {
                let (moving, still) = items.into_iter().partition(|i| i.animated);
                vec![("Emoji", still), ("Animated Emoji", moving)]
            }
            Page::Stickers => vec![("Stickers", items)],
            _ => vec![("Sounds", items)],
        };
        let mut out = vec![ui::Card::new(cx).child(head).into_any_element()];
        if sections.iter().all(|(_, items)| items.is_empty()) && page == Page::Emoji {
            out.push(ui::settings_caption("No Emoji. Get the party started by uploading an emoji.", cx).into_any_element());
        }
        for (label, items) in sections {
            let free = cap.saturating_sub(items.len());
            let label = format!("{label}: {free} of {cap} slots available");
            let rows: Vec<AnyElement> = items.iter().enumerate().map(|(i, item)| self.expression_row(page, &guild_id, item, i > 0, window, cx)).collect();
            let empty = rows.is_empty().then(|| ui::settings_caption(format!("No {noun}s yet."), cx)).filter(|_| page != Page::Emoji);
            out.push(ui::settings_group(label, cx).when(!rows.is_empty(), |g| g.child(ui::Card::new(cx).children(rows))).children(empty).into_any_element());
        }
        if page != Page::Emoji || !can_upload {
            return out;
        }
        let drop = ui::col().id("ss-emoji-drop").gap_6().children(out).drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(palette::hover(cx))).on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.add_emoji_files(paths.paths().to_vec(), false, window.window_handle(), cx)));
        vec![drop.into_any_element()]
    }

    fn expression_row(&mut self, page: Page, guild_id: &str, item: &Expression, line: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let editable = self.with_access(guild_id, |me| access::can_edit_expression(me, item.by_id.as_deref())).unwrap_or(false);
        let plays = self.media_prefs().stickers.plays(false);
        let mark: AnyElement = match (&item.url, &item.emoji) {
            (Some(url), _) if url.ends_with(".json") => crate::lottie::Lottie::new(url.clone(), MARK_SIZE, |_| ui::row().size_full().justify_center().child(Icon::new(Glyph::Sticker).size(ui::ICON_XL)).into_any_element()).moving(plays).into_any_element(),
            (Some(url), _) => gpui_kit::img(url.clone()).size_8().flex_none().into_any_element(),
            (None, Some(emoji)) if emoji.id.is_none() => div().flex_none().text_size(ui::TEXT_LG).child(emoji.name.clone()).into_any_element(),
            (None, _) => div().flex_none().text_color(palette::muted(cx)).child(Icon::new(Glyph::Soundboard).size(ui::ICON_XL)).into_any_element(),
        };
        let label = if page == Page::Emoji { format!(":{}:", item.name) } else { item.name.clone() };
        let ask_id = format!("x-{}", item.id);
        let delete = editable.then(|| {
            let call = match page {
                Page::Emoji => api::delete_emoji(guild_id, &item.id),
                Page::Stickers => api::delete_sticker(guild_id, &item.id),
                _ => api::delete_sound(guild_id, &item.id),
            };
            self.ss_delete_control(&ask_id, &label, call, page, cx)
        });
        let edit = (editable && page != Page::Emoji).then(|| {
            let (target, kind) = (item.clone(), if page == Page::Stickers { dialog::Kind::Sticker } else { dialog::Kind::Sound });
            ui::Button::new(SharedString::from(format!("ss-expr-edit-{}", item.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text(format!("Edit {}", item.name)).on_click(cx.listener(move |this, _, window, cx| this.edit_asset(kind, &target, window, cx)))
        });
        let copy = (page == Page::Emoji).then(|| {
            let (target, from) = (item.clone(), guild_id.to_owned());
            ui::Button::new(SharedString::from(format!("ss-expr-clone-{}", item.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Copy).tooltip_text("Copy to another server").on_press(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| this.open_clone_menu(&from, &target, event.position(), cx)))
        });
        let play = (page == Page::Soundboard).then(|| {
            let sound = SoundboardSound { id: item.id.clone(), name: item.name.clone(), guild_id: guild_id.to_owned(), volume: item.volume, emoji: None, available: true };
            ui::Button::new(SharedString::from(format!("ss-expr-play-{}", item.id))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Play).tooltip_text(format!("Play {}", item.name)).on_click(cx.listener(move |this, _, _, cx| this.preview_sound(&sound, cx)))
        });
        let name = self.name_field(page, item, editable, window, cx);
        let by = ui::row()
            .flex_1()
            .gap_2()
            .children(item.by_avatar.clone().filter(|_| item.by.is_some()).map(|face| ui::Avatar::new(face, ui::AVATAR_XS).flex_none()))
            .child(ui::line(item.by.clone().unwrap_or_default()).text_size(ui::TEXT_SM).text_color(palette::muted(cx)));
        ui::Item::setting(SharedString::from(format!("ss-expr-{}", item.id)), line, cx).child(mark).child(div().w(px(NAME_WIDTH)).flex_none().child(name)).child(by).children(copy).children(play).children(edit).children(delete).into_any_element()
    }

    // The item's name as a field: plain text for someone who may not edit it, else saved on Enter or blur.
    fn name_field(&mut self, page: Page, item: &Expression, editable: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = item.id.clone();
        let Some(lists) = self.server_settings.as_mut().map(|v| &mut v.lists) else { return div().into_any_element() };
        if !lists.names.fields.contains_key(&id) {
            // lint-allow(render-work): made once per item, the first time its row draws, a few hundred at most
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
        let field = ui::Input::new(SharedString::from(format!("ss-name-{id}")), Input::new(&input).appearance(false).disabled(!editable), &focus).quiet(true).size(InputSize::Sm).disabled(!editable);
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
        self.settings_call(call, move |this, result, cx| match result {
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
                this.show_failure(error, cx);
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
