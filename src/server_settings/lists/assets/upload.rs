// Getting a picked emoji file to Discord: how many a server holds, the file made small enough, one request
// per file, and Discord's words for what it refuses.
use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, Context, Window};
use image::{ImageFormat, imageops::FilterType};

use crate::{
    Waffle,
    discord::ApiError,
    server_settings::{
        access::Page,
        api::{self, image_data},
        view::mime_of,
    },
    ui::{self, CropMask},
};

pub const EMOJI_MAX: usize = 256 * 1024;
const EMOJI_SIDE: u32 = 128;
pub(super) const NAME_MAX: usize = 32;
// The feature that gives a server 200 emoji slots of each kind whatever its level.
const MORE_EMOJI: &str = "MORE_EMOJI";

// How many of `page`'s things a server holds at a boost level. Emoji count twice: still ones and moving ones.
pub fn slots(page: Page, tier: u8, features: &[String]) -> usize {
    let tier = usize::from(tier.min(3));
    match page {
        Page::Emoji if features.iter().any(|f| f == MORE_EMOJI) => [200, 200, 200, 250][tier],
        Page::Emoji => [50, 100, 150, 250][tier],
        Page::Stickers => [5, 15, 30, 60][tier],
        _ => [8, 24, 36, 48][tier],
    }
}

// Discord's words for a refused emoji, and whether the rest of the pick would be refused the same way.
// Not verified: that these codes are all the upload answers with.
pub fn refusal(error: &ApiError) -> (String, bool) {
    match (error.code, error.status) {
        (Some(30008), _) => ("You are out of emoji slots.".into(), true),
        (Some(30018), _) => ("You are out of animated emoji slots.".into(), false),
        (Some(50045), _) | (_, 413) => (TOO_BIG.into(), false),
        (_, 429) => ("You are being rate limited.".into(), true),
        _ => (error.text.clone(), false),
    }
}

const TOO_BIG: &str = "That emoji was too big! Emoji must be under 256 KB.";

// A file's name as an emoji's: letters, numbers and underscores, 2 to 32 of them.
pub fn emoji_name(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let name: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(NAME_MAX).collect();
    if name.len() < super::MIN_NAME { format!("emoji_{name}") } else { name }
}

// The image as sent. A still one over the limit is made smaller; a moving one can't be without losing frames.
fn emoji_image(path: &Path, bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.len() <= EMOJI_MAX {
        return Ok(image_data(mime_of(path), bytes));
    }
    if ui::is_animated(bytes) {
        return Err(TOO_BIG);
    }
    let small = image::load_from_memory(bytes).map_err(|_| TOO_BIG)?.resize(EMOJI_SIDE, EMOJI_SIDE, FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    small.write_to(&mut out, ImageFormat::Png).map_err(|_| TOO_BIG)?;
    Ok(image_data("image/png", out.get_ref()))
}

impl Waffle {
    pub(super) fn pick_emoji_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(session) = self.settings_session() else { return };
        let window = window.window_handle();
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            this.update(cx, |this, cx| {
                if this.settings_session() == Some(session) {
                    this.add_emoji_files(paths, true, window, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends once the file prompt resolves, and holds only a weak handle
    }

    // One picked file can be cropped first, then named; several, or files dropped on the page, go as they are.
    pub(super) fn add_emoji_files(&mut self, paths: Vec<PathBuf>, crop: bool, window: AnyWindowHandle, cx: &mut Context<Self>) {
        let Some((guild_id, session)) = self.server_settings.as_ref().map(|v| (v.guild_id.clone(), v.session)) else { return };
        if let [path] = paths.as_slice()
            && crop
        {
            let done = move |this: &mut Waffle, cut: crate::crop_dialog::Cropped, cx: &mut Context<Waffle>| {
                if this.settings_session() == Some(session) {
                    // The crop's own click still holds the window here.
                    let waffle = cx.weak_entity();
                    cx.defer(move |cx| {
                        window.update(cx, |_, window, cx| waffle.update(cx, |this, cx| this.name_emoji(guild_id, session, cut, window, cx)).ok()).ok();
                    });
                }
            };
            return self.crop_picture(path.clone(), CropMask::Ratio(1.), (EMOJI_SIDE, EMOJI_SIDE), done, cx);
        }
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move {
                paths.iter().map(|path| (emoji_name(path), std::fs::read(path).map_err(|_| "Couldn't read that file.").and_then(|bytes| emoji_image(path, &bytes)))).collect::<Vec<_>>()
            });
            let files = read.await;
            this.update(cx, |this, cx| this.send_emoji(guild_id, files, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): ends once the files are read, and holds only a weak handle
    }

    // One request after another; the page reloads once at the end and the first refusal is said.
    fn send_emoji(&mut self, guild_id: String, files: Vec<(String, Result<String, &'static str>)>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let session = self.settings_session();
        cx.spawn(async move |this, cx| {
            let mut said: Option<String> = None;
            for (name, image) in files {
                let (text, stop) = match image {
                    Err(text) => (text.to_owned(), false),
                    Ok(image) => match api::create_emoji(&guild_id, &name, image).send_coded(&client).await {
                        Ok(_) => continue,
                        Err(error) => refusal(&error),
                    },
                };
                said.get_or_insert(text);
                if stop {
                    break;
                }
            }
            this.update(cx, |this, cx| {
                if this.settings_session() == session {
                    this.reload_server_page(Page::Emoji, cx);
                }
                if let Some(text) = said {
                    this.alert("Oh no! Something went wrong.", text, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends after the last file's request, and holds only a weak handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_grow_with_the_boost_level() {
        assert_eq!([0, 1, 2, 3].map(|t| slots(Page::Emoji, t, &[])), [50, 100, 150, 250]);
        assert_eq!([0, 1, 2, 3].map(|t| slots(Page::Stickers, t, &[])), [5, 15, 30, 60]);
        assert_eq!([0, 1, 2, 3].map(|t| slots(Page::Soundboard, t, &[])), [8, 24, 36, 48]);
        assert_eq!([0, 3].map(|t| slots(Page::Emoji, t, &[MORE_EMOJI.into()])), [200, 250]);
    }

    #[test]
    fn a_full_server_stops_the_rest_of_the_pick() {
        let error = |status, code| ApiError { status, code, text: "Raw".into() };
        assert_eq!(refusal(&error(400, Some(30008))), ("You are out of emoji slots.".into(), true));
        assert!(!refusal(&error(400, Some(30018))).1);
        assert_eq!(refusal(&error(413, None)).0, TOO_BIG);
        assert_eq!(refusal(&error(500, None)).0, "Raw");
    }

    #[test]
    fn names_come_from_the_file() {
        assert_eq!(emoji_name(Path::new("/a/party waffle.png")), "party_waffle");
        assert_eq!(emoji_name(Path::new("/a/w.png")), "emoji_w");
    }

    #[test]
    fn a_large_still_picture_is_made_smaller() {
        let noise = image::RgbaImage::from_fn(600, 600, |x, y| image::Rgba([(x * 7 % 251) as u8, (y * 13 % 241) as u8, (x * y % 239) as u8, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(noise).write_to(&mut bytes, ImageFormat::Png).unwrap();
        let bytes = bytes.into_inner();
        assert!(bytes.len() > EMOJI_MAX);
        let sent = emoji_image(Path::new("a.png"), &bytes).unwrap();
        assert!(sent.len() < EMOJI_MAX * 4 / 3);
        assert_eq!(emoji_image(Path::new("a.gif"), &[b"GIF8".as_slice(), &vec![0; EMOJI_MAX]].concat()), Err(TOO_BIG));
    }
}
