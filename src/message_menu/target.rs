// What was under the pointer when the message menu opened: Discord adds its image and link items for it.
use gpui_kit::{ClipboardItem, Context, Image, ImageFormat};

use crate::{
    Waffle,
    discord::{Media, MediaKind, Message, runtime},
    icons::Glyph,
    menu::{Entry, Item, item},
};

// What sets a Components V2 gallery's stand-in message's id apart from the real one's.
pub(crate) const GALLERY: &str = "-gallery-";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuTarget {
    Image(String),
    Video(String),
    Link(String),
}

impl MenuTarget {
    pub fn media_url(&self) -> Option<&str> {
        match self {
            Self::Image(url) | Self::Video(url) => Some(url),
            Self::Link(_) => None,
        }
    }
}

// What the menu offers for the image, video or link under the pointer.
#[derive(Clone, Default)]
pub(super) struct TargetParts {
    // The obvious thing to copy: the picture itself, else the link.
    pub copy: Option<Item>,
    pub save: Option<Entry>,
    pub open_link: Option<Entry>,
    pub rest: Vec<Entry>,
}

impl Waffle {
    // The image or link under the pointer, on `message`.
    pub(super) fn target_parts(&self, message: &Message, target: &MenuTarget) -> TargetParts {
        let (url, label) = match target {
            MenuTarget::Image(url) | MenuTarget::Video(url) => (url.clone(), "Media Link"),
            MenuTarget::Link(url) => (url.clone(), "Link"),
        };
        if !matches!(target, MenuTarget::Link(_)) && !self.can_save_media(&message.channel_id) {
            return TargetParts::default();
        }
        let mut out = TargetParts::default();
        if matches!(target, MenuTarget::Image(_)) {
            let copy = url.clone();
            out.copy = Some(item("Copy Image", move |this, _, cx| this.copy_image(copy.clone(), cx)).icon(Glyph::Copy));
        }
        if !matches!(target, MenuTarget::Link(_)) {
            let part = parts(message).find(|m| m.url == url).cloned();
            let media = part.unwrap_or_else(|| Media { url: url.clone(), kind: if matches!(target, MenuTarget::Video(_)) { MediaKind::Video { poster: String::new() } } else { MediaKind::Image }, ..Default::default() });
            let name = media.id.as_ref().and_then(|id| message.media_files.iter().find(|f| f.id == *id)).map(|f| f.name.clone());
            let save = if matches!(target, MenuTarget::Video(_)) { "Save Video" } else { "Save Image" };
            let shown = media.clone();
            out.save = Some(item(save, move |this, _, cx| this.save_media(&shown, name.clone(), cx)).icon(Glyph::Download).entry());
            out.rest.extend(self.not_sensitive_entry(message, &media));
        }
        let (copy, open) = (url.clone(), url);
        let copy_link = item(format!("Copy {label}"), move |this, _, cx| {
            this.copy_text(copy.clone(), cx);
            this.show_toast("Link Copied!", cx);
        })
        .icon(Glyph::Link);
        match &out.copy {
            Some(_) => out.rest.push(copy_link.entry()),
            None => out.copy = Some(copy_link),
        }
        let open = item(format!("Open {label}"), move |_, _, cx| crate::link_preview::open_web(&open, cx)).icon(Glyph::Open).entry();
        match target {
            MenuTarget::Link(_) => out.open_link = Some(open),
            MenuTarget::Image(_) | MenuTarget::Video(_) => out.rest.push(open),
        }
        out
    }

    // For a flagged upload of yours, or one in your DMs: tells Discord its scan got it wrong.
    fn not_sensitive_entry(&self, message: &Message, media: &Media) -> Option<Entry> {
        let id = media.id.clone().filter(|_| media.sensitive != 0)?;
        if message.author.id != self.my_id() && !self.dms.iter().any(|d| d.id == message.channel_id) {
            return None;
        }
        let (channel_id, message_id) = (message.channel_id.clone(), message.id.clone());
        let mark = item("Mark As Not Sensitive", move |this, _, cx| {
            let body = serde_json::json!({ "channel_id": channel_id, "message_id": message_id, "attachment_ids": [id], "embed_ids": [] });
            let (channel_id, message_id, id) = (channel_id.clone(), message_id.clone(), id.clone());
            this.rest(crate::discord::Method::POST, "/attachments/report-false-positive".into(), Some(body), move |this, cx| {
                let found = this.message_mut(&channel_id, &message_id).and_then(|m| m.media.iter_mut().find(|m| m.id.as_deref() == Some(&id)));
                if let Some(media) = found {
                    media.sensitive = 0;
                }
                this.redraw_main(cx);
            }, cx);
        });
        Some(mark.icon(Glyph::Eye).entry())
    }

    // A gallery's tile is drawn from a stand-in message named after the real one; the menu acts on the real one.
    pub(crate) fn menu_message(&mut self, message: &Message) -> Message {
        let real = message.id.split_once(GALLERY).and_then(|(id, _)| self.message_mut(&message.channel_id, id).cloned());
        real.unwrap_or_else(|| message.clone())
    }

    pub(crate) fn save_media(&mut self, media: &Media, name: Option<String>, cx: &mut Context<Self>) {
        let name = name.unwrap_or_else(|| file_name(&media.url));
        let (saved, failed) = if matches!(media.kind, MediaKind::Image) { ("Image Saved", "Unable to save image") } else { ("Video Saved", "Unable to save video") };
        self.download(media.url.clone(), move |_| name.clone(), Some((saved, failed)), cx);
    }

    pub(crate) fn copy_image(&mut self, url: String, cx: &mut Context<Self>) {
        let task = runtime().spawn(fetch(url));
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            this.update(cx, |this, cx| match result {
                Ok((bytes, format)) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(format, bytes)));
                    this.show_toast("Image Copied!", cx);
                }
                Err(error) => this.show_failure(format!("Couldn't copy the image: {error}"), cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the one fetch returns, holding only a WeakEntity
        .detach();
    }

    // Downloads `url`, then asks where to save it under the name `name` gives for its MIME type.
    pub(crate) fn save_download(&mut self, url: String, name: impl Fn(&str) -> String + 'static, cx: &mut Context<Self>) {
        self.download(url, name, None, cx);
    }

    // `words` are the toasts for a saved file and a failed one; without them the file is shown in its folder.
    fn download(&mut self, url: String, name: impl Fn(&str) -> String + 'static, words: Option<(&'static str, &'static str)>, cx: &mut Context<Self>) {
        let task = runtime().spawn(fetch_raw(url));
        cx.spawn(async move |this, cx| {
            let fetched = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let (bytes, mime) = match fetched {
                Ok(got) => got,
                Err(error) => return this.update(cx, |this, cx| this.show_failure(words.map_or_else(|| format!("Couldn't download it: {error}"), |(_, failed)| failed.to_owned()), cx)).unwrap_or(()),
            };
            // Windows sets USERPROFILE, not HOME.
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
            let downloads = home.map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_default();
            let target = cx.update(|cx| cx.prompt_for_new_path(&downloads, Some(&name(&mime))));
            let Ok(Ok(Some(to))) = target.await else { return };
            let dest = to.clone();
            let result = cx.background_executor().spawn(async move { std::fs::write(&dest, bytes).map_err(|e| e.to_string()) }).await;
            this.update(cx, |this, cx| match result {
                Ok(()) => match words {
                    Some((saved, _)) => this.show_toast(saved, cx),
                    None => cx.reveal_path(&to),
                },
                Err(error) => this.show_failure(format!("Couldn't save it: {error}"), cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends after one fetch, the save dialog's answer and one write, holding only a WeakEntity
        .detach();
    }
}

// The message's own pictures and videos, and its embeds'.
fn parts(message: &Message) -> impl Iterator<Item = &Media> {
    std::iter::once(message).chain(message.forward.as_deref()).flat_map(|m| m.media.iter().chain(m.embeds.iter().flat_map(|e| &e.images)))
}

async fn fetch_raw(url: String) -> Result<(Vec<u8>, String), String> {
    let res = reqwest::get(&url).await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let mime = res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    Ok((bytes.to_vec(), mime))
}

async fn fetch(url: String) -> Result<(Vec<u8>, ImageFormat), String> {
    let (bytes, mime) = fetch_raw(url).await?;
    Ok((bytes, ImageFormat::from_mime_type(&mime).unwrap_or(ImageFormat::Png)))
}

// The file name in the URL's path, without its query.
pub(crate) fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("download").to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_name_drops_the_query() {
        assert_eq!(super::file_name("https://cdn.discordapp.com/attachments/1/2/cat.png?ex=1&is=2"), "cat.png");
        assert_eq!(super::file_name("https://x/"), "download");
    }
}
