// What a drag without files brings into a chat: words and links go in the message box, a browser's picture is
// fetched and attached.
use std::{path::PathBuf, time::Duration};

use base64::Engine as _;
use gpui_kit::{Context, ExternalText, Window};

use crate::{Waffle, attachments, link_preview::is_web};

const FETCH_LIMIT: Duration = Duration::from_secs(30);
// Held in memory while it's fetched; far over what a picture on a page weighs.
const LARGEST: usize = 100 * 1024 * 1024;

#[derive(Debug, PartialEq)]
enum Brought {
    Words(String),
    // Where the page has it. None for a bare picture, which only the pasteboard holds.
    Picture(Option<String>),
}

fn brought(drag: &ExternalText) -> Brought {
    // An address only its own app can open (`file:`, `cid:`) is worth less than the picture itself.
    let opens = |source: &String| drag.picture.is_none() || is_web(source) || source.starts_with("data:");
    if let Some(source) = drag.html.as_deref().and_then(lone_picture).filter(opens) {
        return Brought::Picture(Some(source));
    }
    match drag.text.trim().is_empty() {
        true => Brought::Picture(None),
        false => Brought::Words(drag.text.clone()),
    }
}

// The address of the one picture `html` is, or None when it holds words or several.
fn lone_picture(html: &str) -> Option<String> {
    // Windows wraps the fragment in a page of its own, under a header of byte offsets.
    let html = html.split_once("<!--StartFragment-->").map_or(html, |(_, rest)| rest);
    let html = html.split_once("<!--EndFragment-->").map_or(html, |(inside, _)| inside);
    let mut found = None;
    let mut rest = html;
    while let Some((words, after)) = rest.split_once('<') {
        if !words.trim().is_empty() {
            return None;
        }
        let end = tag_end(after)?;
        let tag = &after[..end];
        if tag.get(..4).is_some_and(|name| name.eq_ignore_ascii_case("img ")) && found.replace(attribute(tag, "src")?).is_some() {
            return None;
        }
        rest = &after[end + 1..];
    }
    found.filter(|_| rest.trim().is_empty())
}

// Where a tag closes, past any `>` inside a quoted value.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    tag.char_indices().find_map(|(at, c)| {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(at),
            _ => {}
        }
        None
    })
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some((before, after)) = rest.split_once('=') {
        let key = before.rsplit(char::is_whitespace).next()?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (value, left) = match quote {
            Some(quote) => after[1..].split_once(quote)?,
            None => after.split_once(char::is_whitespace).unwrap_or((after, "")),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(value.replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&"));
        }
        rest = left;
    }
    None
}

impl Waffle {
    /// Takes a drag of words, a link or a picture let go over the chat whose composer is in use.
    pub(crate) fn take_dragged(&mut self, drag: &ExternalText, window: &mut Window, cx: &mut Context<Self>) {
        if self.composer_guard().is_some() {
            return;
        }
        match brought(drag) {
            Brought::Words(words) => self.write_dragged(words, window, cx),
            Brought::Picture(_) if !self.can_attach_here() => self.write_dragged(drag.text.clone(), window, cx),
            Brought::Picture(Some(source)) => self.attach_from(source, drag.text.clone(), window, cx),
            Brought::Picture(None) => {
                let saved = dragged_picture(drag).map(|image| attachments::save_pasted_image(&image));
                match saved {
                    Some(Ok(path)) => self.attach_dragged(path, window.modifiers().shift, window, cx),
                    _ => self.dragged_failed(cx),
                }
            }
        }
    }

    // At the caret, over what's selected, as a paste would go; as message.txt when it's as long as one.
    fn write_dragged(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        if words.trim().is_empty() {
            return;
        }
        if attachments::is_long(&words) && self.can_attach_here() {
            return match attachments::save_message_text(&words) {
                Ok(path) => self.attach_dragged(path, false, window, cx),
                Err(_) => self.dragged_failed(cx),
            };
        }
        let input = self.composer.clone();
        let cleaned = self.without_trackers(&words);
        let shown = cleaned.as_ref().map_or(&words, |(clean, _)| clean).clone();
        input.update(cx, |state, cx| {
            state.replace(shown, window, cx);
            state.focus(window, cx);
        });
        if let Some((clean, links)) = cleaned {
            self.tell_cleaned(&input, clean, words, links, cx);
        }
    }

    fn attach_from(&mut self, source: String, words: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.compose_channel().map(|c| c.id.clone()) else { return };
        let at_once = window.modifiers().shift;
        let fetched = crate::discord::runtime().spawn(async move { fetch(&source).await });
        cx.spawn_in(window, async move |this, cx| {
            let path = fetched.await.ok().flatten();
            this.update_in(cx, |this, window, cx| {
                // Another chat opened meanwhile: the picture wasn't meant for it.
                if this.compose_channel().is_none_or(|c| c.id != channel) {
                    if let Some(path) = path {
                        attachments::discard(&path);
                    }
                    return;
                }
                match path {
                    Some(path) => this.attach_dragged(path, at_once, window, cx),
                    None if is_web(&words) => this.write_dragged(words, window, cx),
                    None => this.dragged_failed(cx),
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one picture's download, bounded by its timeout, then it ends
        .detach();
    }

    fn attach_dragged(&mut self, path: PathBuf, at_once: bool, window: &mut Window, cx: &mut Context<Self>) {
        match at_once {
            true => self.send_at_once(vec![path], window, cx),
            false => self.add_files(vec![path], window, cx),
        }
    }

    fn dragged_failed(&mut self, cx: &mut Context<Self>) {
        self.send_error = Some("Couldn't attach that picture.".into());
        self.redraw_main(cx);
    }
}

async fn fetch(source: &str) -> Option<PathBuf> {
    let (kind, bytes, name) = match source.strip_prefix("data:") {
        Some(data) => {
            let (head, body) = data.split_once(',')?;
            let kind = head.strip_suffix(";base64")?;
            (kind.to_owned(), base64::engine::general_purpose::STANDARD.decode(body.trim()).ok()?, "image".to_owned())
        }
        None if is_web(source) => {
            let client = reqwest::Client::builder().timeout(FETCH_LIMIT).build().ok()?;
            let mut response = client.get(source).send().await.ok()?.error_for_status().ok()?;
            let kind = response.headers().get(reqwest::header::CONTENT_TYPE)?.to_str().ok()?.to_owned();
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.ok()? {
                if bytes.len() + chunk.len() > LARGEST {
                    return None;
                }
                bytes.extend_from_slice(&chunk);
            }
            (kind, bytes, crate::drag_out::safe_name(source))
        }
        None => return None,
    };
    attachments::save_made(&named(&name, extension(&kind)?), &bytes).ok()
}

// A page's own answer for a picture that is gone or guarded is often HTML: only pictures count.
fn extension(kind: &str) -> Option<&'static str> {
    match kind.split(';').next()?.trim().to_ascii_lowercase().as_str() {
        "image/png" | "image/apng" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/avif" => Some("avif"),
        "image/svg+xml" => Some("svg"),
        "image/bmp" => Some("bmp"),
        "image/tiff" => Some("tiff"),
        _ => None,
    }
}

// The address's own name, ending in what the picture really is.
fn named(name: &str, extension: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && end.len() <= 4 => stem,
        _ => name,
    };
    // File names stop at 255 bytes on every system.
    let stem: String = stem.chars().take(60).collect();
    format!("{stem}.{extension}")
}

// The drag's own pasteboard still holds what was let go.
#[cfg(target_os = "macos")]
fn dragged_picture(_: &ExternalText) -> Option<gpui_kit::Image> {
    use gpui_kit::{Image, ImageFormat};
    use objc2_app_kit::{NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypePNG, NSPasteboardTypeTIFF};
    // SAFETY: AppKit's own constants, set for as long as the process runs.
    let (name, png, tiff) = unsafe { (NSPasteboardNameDrag, NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    let board = NSPasteboard::pasteboardWithName(name);
    [(png, ImageFormat::Png), (tiff, ImageFormat::Tiff)].into_iter().find_map(|(kind, format)| Some(Image::from_bytes(format, board.dataForType(kind)?.to_vec())))
}

// Elsewhere the drag is gone by then, so it brings its picture along.
#[cfg(not(target_os = "macos"))]
fn dragged_picture(drag: &ExternalText) -> Option<gpui_kit::Image> {
    drag.picture.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(text: &str, html: Option<&str>) -> ExternalText {
        ExternalText { text: text.into(), html: html.map(str::to_owned), picture: None }
    }

    #[test]
    fn a_page_picture_is_told_from_words_and_links() {
        let picture = |source: &str| Brought::Picture(Some(source.into()));
        assert_eq!(brought(&drag("https://a.example/cat", Some(r#"<meta charset='utf-8'><img alt="a > b" src="https://a.example/cat.png?w=1&amp;h=2"/>"#))), picture("https://a.example/cat.png?w=1&h=2"));
        assert_eq!(brought(&drag("https://a.example", Some(r#"<a href="https://a.example"><img src='https://a.example/cat.png'></a>"#))), picture("https://a.example/cat.png"), "a picture that is a link");
        let windows = "Version:0.9\r\nStartHTML:0105\r\n<html><body>\r\n<!--StartFragment--><IMG SRC=\"https://a.example/c.gif\"><!--EndFragment-->\r\n</body></html>";
        assert_eq!(brought(&drag("", Some(windows))), picture("https://a.example/c.gif"));
        assert_eq!(brought(&drag("", None)), Brought::Picture(None));
        let local = ExternalText { picture: Some(gpui_kit::Image::empty()), ..drag("", Some(r#"<img src="file:///C:/cat.png">"#)) };
        assert_eq!(brought(&local), Brought::Picture(None), "the picture came along");

        let words = |text: &str| Brought::Words(text.into());
        assert_eq!(brought(&drag("https://a.example", Some(r#"<a href="https://a.example">a</a>"#))), words("https://a.example"));
        assert_eq!(brought(&drag("look", Some(r#"look <img src="https://a.example/cat.png">"#))), words("look"), "words with a picture in them");
        assert_eq!(brought(&drag("two", Some(r#"<img src="a"><img src="b">"#))), words("two"));
        assert_eq!(brought(&drag("a < b", Some("a &lt; b"))), words("a < b"));
        assert_eq!(brought(&drag("cut", Some("<img src=\"https://a.example"))), words("cut"), "broken HTML");
    }

    #[test]
    fn a_fetched_picture_ends_in_what_it_is() {
        assert_eq!(extension("image/png; charset=x"), Some("png"));
        assert_eq!(extension("text/html"), None, "a sign-in page is no picture");
        assert_eq!(named("cat.jpg", "webp"), "cat.webp");
        assert_eq!(named("download", "png"), "download.png");
        assert_eq!(named("v1.photo-of-a-cat", "png"), "v1.photo-of-a-cat.png");
        assert!(named(&"é".repeat(400), "png").len() < 255);
    }

    #[test]
    fn a_picture_written_into_the_page_needs_no_fetch() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime builds");
        let path = runtime.block_on(fetch("data:image/gif;base64,R0lGODlhAQABAAAAACw=")).expect("the data decodes");
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("image.gif"));
        assert!(std::fs::read(&path).is_ok_and(|b| b.starts_with(b"GIF89a")));
        attachments::discard(&path);
        assert!(!path.exists());
        assert_eq!(runtime.block_on(fetch("file:///etc/hosts")), None, "only the web is fetched");
    }
}
