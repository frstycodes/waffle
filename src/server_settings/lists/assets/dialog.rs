// Upload Sticker and Upload Sound, and the same forms for changing one later. The file is picked first and can't
// be changed after; the rest of the form can.
use std::path::PathBuf;

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
};
use image::{ImageFormat, imageops::FilterType};
use serde_json::json;

use super::{Expression, emoji_form::on_both_surfaces, trim::Trim};
use crate::{
    EmojiTarget, Waffle, admin_dialog,
    discord::{Emoji, Method, SoundboardSound},
    icons::Glyph,
    palette,
    server_settings::{
        access::Page,
        api::{self, Call, image_data},
        view::mime_of,
    },
    ui::{self, Icon},
};

const FILE_MAX: usize = 512 * 1024;
const STICKER_SIDE: u32 = 320;
const DESCRIPTION_MAX: usize = 100;
pub(super) const SOUND_SECONDS: f32 = 5.2;
// The largest file decoded to be trimmed.
const IMPORT_MAX: usize = 10 * 1024 * 1024;
// The sticker's picture in the form.
const PREVIEW: f32 = 112.;
const DIALOG: f32 = 440.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sticker,
    Sound,
}

impl Kind {
    fn page(self) -> Page {
        match self {
            Kind::Sticker => Page::Stickers,
            Kind::Sound => Page::Soundboard,
        }
    }

    fn name_max(self) -> usize {
        match self {
            Kind::Sticker => 30,
            Kind::Sound => 32,
        }
    }
}

// What the form is about: a file on its way up, or something the server already has.
enum Subject {
    New { path: PathBuf, bytes: Vec<u8>, picture: Option<std::sync::Arc<gpui_kit::Image>> },
    Existing { id: String, url: Option<String> },
}

pub struct AssetForm {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    session: Option<u64>,
    kind: Kind,
    subject: Subject,
    name: Entity<InputState>,
    description: Entity<InputState>,
    // The emoji the sticker or sound stands for.
    emoji: Option<Emoji>,
    // A sticker's tag as Discord keeps it, until another emoji is picked.
    tag: String,
    pub(super) volume: f32,
    // The part of a new sound that goes up.
    pub(super) trim: Option<Trim>,
    busy: bool,
    error: Option<SharedString>,
}

// What a sticker's file must be before Discord takes it: a still picture is fitted to 320 pixels, a moving one
// goes as it is. The error is what the dialog says.
fn sticker_file(bytes: Vec<u8>, name: &str) -> Result<(Vec<u8>, String), &'static str> {
    let png = bytes.starts_with(b"\x89PNG");
    if !png && !bytes.starts_with(b"GIF8") && !bytes.starts_with(&[0xff, 0xd8]) {
        return Err("Invalid sticker file");
    }
    if ui::is_animated(&bytes) || bytes.starts_with(b"GIF8") {
        return if bytes.len() > FILE_MAX { Err(STICKER_TOO_BIG) } else { Ok((bytes, name.to_owned())) };
    }
    let picture = image::load_from_memory(&bytes).map_err(|_| "Invalid sticker file")?;
    let fitted = picture.resize(STICKER_SIDE, STICKER_SIDE, FilterType::Lanczos3).to_rgba8();
    let mut square = image::RgbaImage::new(STICKER_SIDE, STICKER_SIDE);
    let (x, y) = ((STICKER_SIDE - fitted.width()) / 2, (STICKER_SIDE - fitted.height()) / 2);
    image::imageops::overlay(&mut square, &fitted, x.into(), y.into());
    let mut out = std::io::Cursor::new(Vec::new());
    square.write_to(&mut out, ImageFormat::Png).map_err(|_| "Invalid sticker file")?;
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let bytes = out.into_inner();
    if bytes.len() > FILE_MAX { Err(STICKER_TOO_BIG) } else { Ok((bytes, format!("{stem}.png"))) }
}

const STICKER_TOO_BIG: &str = "That sticker was too big! Stickers must be under 512 KB.";

// Blocking. A picked sound, ready to trim.
fn sound_file(bytes: &[u8]) -> Result<Trim, &'static str> {
    if bytes.len() > IMPORT_MAX {
        return Err("That sound is too big to trim here. Pick one under 10 MB.");
    }
    Trim::read(bytes).ok_or("That file isn't an MP3 or OGG sound.")
}

// How Discord keeps a sticker's related emoji: a server emoji's id, else the emoji's name without colons.
fn emoji_tag(emoji: &Emoji) -> String {
    emoji.id.clone().unwrap_or_else(|| crate::message_menu::shortcode(emoji).trim_matches(':').to_owned())
}

pub fn edit_sticker(guild_id: &str, id: &str, name: &str, description: &str, tag: &str) -> Call {
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/stickers/{id}"), Some(json!({ "name": name, "description": description, "tags": tag })))
}

pub fn edit_sound(guild_id: &str, id: &str, name: &str, volume: f32, emoji: Option<&Emoji>) -> Call {
    let (emoji_id, emoji_name) = sound_emoji(emoji);
    Call::new(Method::PATCH, format!("/guilds/{guild_id}/soundboard-sounds/{id}"), Some(json!({ "name": name, "volume": volume, "emoji_id": emoji_id, "emoji_name": emoji_name })))
}

fn new_sound(guild_id: &str, name: &str, sound: String, volume: f32, emoji: Option<&Emoji>) -> Call {
    let (emoji_id, emoji_name) = sound_emoji(emoji);
    Call::new(Method::POST, format!("/guilds/{guild_id}/soundboard-sounds"), Some(json!({ "name": name, "sound": sound, "volume": volume, "emoji_id": emoji_id, "emoji_name": emoji_name })))
}

// A server emoji goes by id alone, a built-in one by its character.
fn sound_emoji(emoji: Option<&Emoji>) -> (Option<&str>, Option<&str>) {
    match emoji {
        Some(Emoji { id: Some(id), .. }) => (Some(id), None),
        Some(emoji) => (None, Some(&emoji.name)),
        None => (None, None),
    }
}

impl AssetForm {
    #[allow(clippy::too_many_arguments)]
    fn new(waffle: WeakEntity<Waffle>, guild_id: String, session: Option<u64>, kind: Kind, subject: Subject, name: &str, description: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |hint: &'static str, text: &str| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text.to_owned()));
            cx.subscribe(&state, Self::field_changed).detach(); // lint-allow(detached-task): the subscription ends when the field drops with its dialog
            state
        };
        let (name, description) = match kind {
            Kind::Sticker => (field("ex: cat hug", name), field("ex: A cat with heart shaped eyes", description)),
            Kind::Sound => (field("Sound name", name), field("", "")),
        };
        Self { waffle, guild_id, session, kind, subject, name, description, emoji: None, tag: String::new(), volume: 1., trim: None, busy: false, error: None }
    }

    fn field_changed<T>(&mut self, _: Entity<T>, _: &InputEvent, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn set_emoji(&mut self, emoji: Emoji, cx: &mut Context<Self>) {
        self.tag = emoji_tag(&emoji);
        self.emoji = Some(emoji);
        cx.notify();
    }

    fn typed(&self, cx: &App) -> (String, String) {
        (self.name.read(cx).value().trim().to_owned(), self.description.read(cx).value().trim().to_owned())
    }

    // Why the form can't go yet; nothing while it can.
    fn problem(&self, cx: &App) -> Option<String> {
        let (name, description) = self.typed(cx);
        let max = self.kind.name_max();
        let length = name.chars().count();
        if length > max {
            return Some(format!("Names are at most {max} characters."));
        }
        (description.chars().count() > DESCRIPTION_MAX).then(|| format!("Descriptions are at most {DESCRIPTION_MAX} characters."))
    }

    fn ready(&self, cx: &App) -> bool {
        self.problem(cx).is_none() && self.typed(cx).0.chars().count() >= super::MIN_NAME && (self.kind == Kind::Sound || !self.tag.is_empty())
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.waffle.read_with(cx, |w, _| w.client.clone()).ok().flatten() else { return };
        let (name, description) = self.typed(cx);
        let (guild, tag, volume, emoji) = (self.guild_id.clone(), self.tag.clone(), self.volume, self.emoji.clone());
        (self.busy, self.error) = (true, None);
        let sent = match &self.subject {
            Subject::Existing { id, .. } => {
                let call = match self.kind {
                    Kind::Sticker => edit_sticker(&guild, id, &name, &description, &tag),
                    Kind::Sound => edit_sound(&guild, id, &name, volume, emoji.as_ref()),
                };
                cx.background_executor().spawn(async move { call.send(&client).await })
            }
            Subject::New { path, bytes, .. } => {
                let (path, bytes, kind) = (path.clone(), bytes.clone(), self.kind);
                // A sound short and small enough goes as it was picked.
                let cut = self.trim.as_ref().filter(|t| !t.whole() || bytes.len() > FILE_MAX).map(Trim::cut);
                cx.background_spawn(async move {
                    match kind {
                        Kind::Sticker => {
                            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("sticker.png").to_owned();
                            let (bytes, file) = sticker_file(bytes, &file)?;
                            api::create_sticker(&client, &guild, &name, &description, &tag, file, bytes).await
                        }
                        Kind::Sound => {
                            let sound = match cut {
                                Some(cut) => image_data("audio/ogg", &cut()?),
                                None => image_data(mime_of(&path), &bytes),
                            };
                            new_sound(&guild, &name, sound, volume, emoji.as_ref()).send(&client).await
                        }
                    }
                })
            }
        };
        let (waffle, session, page) = (self.waffle.clone(), self.session, self.kind.page());
        cx.spawn(async move |view, cx| {
            let result = sent.await;
            waffle
                .update(cx, |this, cx| match result {
                    Ok(_) => {
                        if this.settings_session() == session {
                            this.reload_server_page(page, cx);
                        }
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                    }
                    Err(error) => admin_dialog::refused(&view, error, |form, said| (form.busy, form.error) = (false, Some(said)), this, cx),
                })
                .ok();
        })
        .detach(); // lint-allow(detached-task): one request that ends when its reply lands, holding only weak handles
        cx.notify();
    }

    fn preview(&self) -> Option<AnyElement> {
        let picture: gpui_kit::ImageSource = match &self.subject {
            _ if self.kind == Kind::Sound => return None,
            Subject::New { picture: Some(picture), .. } => picture.clone().into(),
            Subject::Existing { url: Some(url), .. } if !url.ends_with(".json") => url.clone().into(),
            _ => return None,
        };
        Some(on_both_surfaces(picture, PREVIEW))
    }

    fn related(&self) -> AnyElement {
        let waffle = self.waffle.clone();
        let shown = match (&self.emoji, self.tag.as_str()) {
            (Some(emoji), _) => crate::message_menu::shortcode(emoji),
            (None, "") => "Pick an emoji".into(),
            // A server emoji is kept by its id, which says nothing to a person.
            (None, tag) if tag.bytes().all(|b| b.is_ascii_digit()) => "A server emoji".into(),
            (None, tag) => format!(":{tag}:"),
        };
        let face = match &self.emoji {
            Some(emoji) => crate::menu::emoji_face(emoji, f32::from(ui::ICON_MD)),
            None => Icon::new(Glyph::Emoji).size(ui::ICON_MD).into_any_element(),
        };
        ui::Button::new("asset-emoji")
            .variant(ui::ButtonVariant::Secondary)
            .child(face)
            .child(shown)
            .on_click(move |_, window, cx| {
                waffle.update(cx, |this, cx| this.open_emoji_picker(EmojiTarget::ServerAsset, window, cx)).ok();
            })
            .into_any_element()
    }
}

impl Render for AssetForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("AssetForm");
        let new = matches!(self.subject, Subject::New { .. });
        let (title, hint) = match (self.kind, new) {
            (Kind::Sticker, true) => ("Upload Sticker", "File should be APNG, JPG, PNG, or GIF (512KB max)"),
            (Kind::Sticker, false) => ("Edit Sticker", "The file can't be changed."),
            (Kind::Sound, true) => ("Upload Sound", "MP3 or OGG, up to 5.2 seconds."),
            (Kind::Sound, false) => ("Edit Sound", "The file can't be changed."),
        };
        let file = match &self.subject {
            Subject::New { path, .. } => path.file_name().map(|n| n.to_string_lossy().into_owned()),
            Subject::Existing { .. } => None,
        };
        let input = |id: &'static str, state: &Entity<InputState>, cx: &App| {
            let focus = state.focus_handle(cx);
            ui::Input::new(id, Input::new(state).appearance(false), &focus)
        };
        let name = ui::Field::marked(if self.kind == Kind::Sticker { "Sticker Name" } else { "Sound Name" }, true, cx).child(input("asset-name", &self.name, cx));
        let emoji = ui::Field::marked("Related Emoji", self.kind == Kind::Sticker, cx).child(ui::row().child(self.related()));
        let extra: AnyElement = match self.kind {
            Kind::Sticker => ui::Field::new("Description", cx).child(input("asset-description", &self.description, cx)).into_any_element(),
            Kind::Sound => {
                let form = cx.weak_entity();
                let slider = ui::Slider::new("asset-volume").value(self.volume).on_value_change(move |value, _, cx| {
                    form.update(cx, |form, cx| {
                        if form.volume != value {
                            form.volume = value;
                            cx.notify();
                        }
                    })
                    .ok();
                });
                ui::Field::new("Sound Volume", cx).child(slider).into_any_element()
            }
        };
        let problem = self.problem(cx).map(SharedString::from).or(self.error.clone());
        let (label, busy) = if new { ("Upload", self.busy.then_some("Uploading")) } else { ("Save", self.busy.then_some("Saving")) };
        ui::col()
            .gap_4()
            .child(admin_dialog::head(title, hint, cx))
            .children(self.preview())
            .children(self.trimmer(cx))
            .children(file.map(|f| ui::Field::new("File", cx).child(ui::line(f).text_color(palette::muted(cx)))))
            .child(name)
            .child(emoji)
            .child(extra)
            .children(problem.map(|p| ui::FieldError::new(p, cx)))
            .child(admin_dialog::actions(&self.waffle, label, ui::ButtonVariant::Default, self.ready(cx), busy, |this: &mut Self, _, cx| this.submit(cx), cx))
    }
}

impl Waffle {
    // Asks for the file, then opens the form on it.
    pub(super) fn pick_asset(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.settings_session() else { return };
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read = path.clone();
            let checked = cx.background_spawn(async move {
                let bytes = std::fs::read(read).map_err(|_| "Couldn't read that file.")?;
                match kind {
                    Kind::Sticker => sticker_file(bytes.clone(), "").map(|_| (bytes, None)),
                    Kind::Sound => sound_file(&bytes).map(|trim| (bytes, Some(trim))),
                }
            });
            let checked = checked.await;
            this.update_in(cx, |this, window, cx| {
                if this.settings_session() != Some(session) {
                    return;
                }
                match checked {
                    Ok((bytes, trim)) => this.open_new_asset(kind, path, bytes, trim, window, cx),
                    Err(why) => this.alert("Oh no! Something went wrong.", why, cx),
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends once the prompt resolves and the file is read, holding only weak handles
    }

    pub(super) fn open_new_asset(&mut self, kind: Kind, path: PathBuf, bytes: Vec<u8>, trim: Option<Trim>, window: &mut Window, cx: &mut Context<Self>) {
        let format = match bytes.get(..4) {
            Some(b"\x89PNG") => Some(gpui_kit::ImageFormat::Png),
            Some(b"GIF8") => Some(gpui_kit::ImageFormat::Gif),
            Some([0xff, 0xd8, ..]) => Some(gpui_kit::ImageFormat::Jpeg),
            _ => None,
        };
        let picture = format.filter(|_| kind == Kind::Sticker).map(|f| std::sync::Arc::new(gpui_kit::Image::from_bytes(f, bytes.clone())));
        let name: String = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().chars().take(kind.name_max()).collect();
        self.open_asset(kind, Subject::New { path, bytes, picture }, &name, "", |form| form.trim = trim, None, window, cx);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_asset_form(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        const PICTURE: &[u8] = include_bytes!("../../../../assets/demo/frame-top.png");
        const SOUND: &[u8] = include_bytes!("../../../../assets/sounds/call_ringing.mp3");
        match page {
            Page::Emoji => {
                let image = std::sync::Arc::new(gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, PICTURE.to_vec()));
                let cut = crate::crop_dialog::Cropped { data: String::new(), path: "party waffle.png".into(), image: Some(image) };
                self.name_emoji("1".into(), 0, cut, window, cx);
            }
            Page::Stickers => self.open_new_asset(Kind::Sticker, "waving waffle.png".into(), PICTURE.to_vec(), None, window, cx),
            _ => self.open_new_asset(Kind::Sound, "ringing.mp3".into(), SOUND.to_vec(), Trim::read(SOUND), window, cx),
        }
    }

    pub(super) fn edit_asset(&mut self, kind: Kind, item: &Expression, window: &mut Window, cx: &mut Context<Self>) {
        let (tag, emoji, volume) = (item.tag.clone(), item.emoji.clone(), item.volume);
        let subject = Subject::Existing { id: item.id.clone(), url: item.url.clone() };
        self.open_asset(kind, subject, &item.name, &item.description, move |form| (form.tag, form.emoji, form.volume) = (tag, emoji, volume), None, window, cx);
    }

    // Edit Sound from the soundboard, with no server settings open.
    pub(crate) fn edit_soundboard_sound(&mut self, sound: &SoundboardSound, window: &mut Window, cx: &mut Context<Self>) {
        let (emoji, volume) = (sound.emoji.clone(), sound.volume);
        let subject = Subject::Existing { id: sound.id.clone(), url: None };
        self.open_asset(Kind::Sound, subject, &sound.name, "", move |form| (form.emoji, form.volume) = (emoji, volume), Some(sound.guild_id.clone()), window, cx);
    }

    // `guild` names the server when its settings aren't what opened the form.
    #[allow(clippy::too_many_arguments)]
    fn open_asset(&mut self, kind: Kind, subject: Subject, name: &str, description: &str, fill: impl FnOnce(&mut AssetForm), guild: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.server_settings.as_ref().map(|v| (v.guild_id.clone(), Some(v.session)));
        let Some((guild_id, session)) = guild.map(|id| (id, None)).or(open) else { return };
        let waffle = cx.weak_entity();
        let form = cx.new(|cx| {
            let mut form = AssetForm::new(waffle, guild_id, session, kind, subject, name, description, window, cx);
            fill(&mut form);
            form
        });
        self.open_admin_dialog(form, DIALOG, cx);
    }

    // The related emoji picked for the open form.
    pub(crate) fn set_asset_emoji(&mut self, emoji: Emoji, cx: &mut Context<Self>) {
        if let Some(form) = self.admin_form::<AssetForm>() {
            form.update(cx, |form, cx| form.set_emoji(emoji, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(side: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(side, side / 2).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_still_sticker_is_fitted_to_a_320_square() {
        let (bytes, name) = sticker_file(png(800), "cat.jpg").unwrap();
        let made = image::load_from_memory(&bytes).unwrap();
        assert_eq!((made.width(), made.height(), name.as_str()), (320, 320, "cat.png"));
        assert_eq!(sticker_file(b"hello".to_vec(), "a.txt"), Err("Invalid sticker file"));
        assert_eq!(sticker_file([b"GIF8".as_slice(), &vec![0; FILE_MAX]].concat(), "a.gif"), Err(STICKER_TOO_BIG));
    }

    #[test]
    fn only_a_sound_can_be_trimmed() {
        assert!(sound_file(b"hello").is_err());
        assert!(sound_file(&vec![0; IMPORT_MAX + 1]).is_err());
    }

    #[test]
    fn a_server_emoji_goes_by_id_and_a_built_in_one_by_name() {
        let own = Emoji { id: Some("9".into()), name: "waffle".into(), animated: false };
        let plain = Emoji { id: None, name: "🧇".into(), animated: false };
        assert_eq!((emoji_tag(&own).as_str(), emoji_tag(&plain).as_str()), ("9", "waffle"));
        assert_eq!(edit_sound("1", "2", "Hi", 0.5, Some(&own)).body, Some(json!({ "name": "Hi", "volume": 0.5, "emoji_id": "9", "emoji_name": null })));
        assert_eq!(edit_sound("1", "2", "Hi", 0.5, Some(&plain)).body, Some(json!({ "name": "Hi", "volume": 0.5, "emoji_id": null, "emoji_name": "🧇" })));
    }
}
