//! What reaches the tray, or skips it: whether files can be sent here, files dropped with Shift held, and a draft
//! turned into a file.
use std::path::PathBuf;

use gpui_kit::{ClipboardEntry, Context, Window};

use crate::{
    Waffle, attachments,
    completion::wire_text,
    discord::{Channel, ChannelKind, perm},
};

/// The one fenced block with a language in `text`, and the text without it. None when there is none, or more.
fn lone_block(text: &str) -> Option<(String, String, String)> {
    let mut parts = text.split("```");
    let (before, block, after) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (lang, code) = block.split_once('\n')?;
    let named = !lang.is_empty() && lang.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '#'));
    named.then(|| (lang.to_lowercase(), code.trim_end().to_owned(), format!("{}{}", before, after.trim_start()).trim().to_owned()))
}

/// One web address and nothing else.
fn lone_link(text: &str) -> Option<&str> {
    let text = text.trim();
    let web = text.starts_with("https://") || text.starts_with("http://");
    (web && text.len() > 8 && !text.contains(char::is_whitespace)).then_some(text)
}

impl Waffle {
    /// Says why a file was left out, in a dialog of its own as Discord does.
    pub(crate) fn tell_refused(&mut self, refused: Option<attachments::Refused>, cx: &mut Context<Self>) {
        if let Some((title, body)) = refused.map(|why| why.dialog()) {
            self.notice(title, body, "Okay", cx);
        }
    }

    /// Whether files can go to `channel`: always in a DM.
    pub(crate) fn can_attach(&self, channel: &Channel) -> bool {
        channel.kind == ChannelKind::Dm || (self.can_write_in(channel) && self.can_in(&channel.id, perm::ATTACH_FILES))
    }

    pub(crate) fn can_attach_here(&self) -> bool {
        self.compose_channel().is_some_and(|c| self.can_attach(c))
    }

    /// Files dropped with Shift held go out on their own, leaving the draft, its files and its reply. One that has
    /// to be made smaller first, or goes to your cloud storage, waits in the tray like any other.
    pub(crate) fn send_at_once(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing_post() {
            return self.add_files(paths, window, cx);
        }
        if self.composing_unmade() {
            return self.start_thread_with(paths, window, cx);
        }
        let waiting = std::mem::take(&mut self.pending_files);
        self.add_files(paths, window, cx);
        let ready = self.pending_files.iter().all(|f| f.fit == attachments::Fit::Original);
        if ready && !self.pending_files.is_empty() && self.composer_guard().is_none() && !self.counting_down() {
            let reply = self.replying.take();
            self.send_files(String::new(), Default::default(), cx);
            self.replying = reply;
            self.pending_files = waiting;
        } else {
            let dropped = std::mem::replace(&mut self.pending_files, waiting);
            let limit = self.upload_limit();
            let before = self.pending_files.len();
            let cloud = self.cloud().is_some();
            let refused = attachments::admit(&mut self.pending_files, dropped, limit, cloud);
            self.tell_refused(refused, cx);
            self.fit_pending(before, limit, cx);
        }
        self.has_draft = !self.pending_files.is_empty() || !self.composer.read(cx).value().trim().is_empty();
        self.redraw_main(cx);
    }

    /// The + menu's "Upload your message as a file": the draft becomes `message.txt`, or its one named code block
    /// becomes `message.rs` and the rest stays.
    pub(crate) fn draft_to_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = wire_text(&self.composer.read(cx).content());
        if text.trim().is_empty() {
            return;
        }
        let (name, body, rest) = match lone_block(&text) {
            Some((lang, code, rest)) => (format!("message.{lang}"), code, rest),
            None => ("message.txt".to_owned(), text, String::new()),
        };
        match attachments::save_text(&name, &body) {
            Ok(path) => {
                let rest = self.editable(&rest, cx);
                self.composer.update(cx, |state, cx| state.set_value(rest, window, cx));
                self.add_files(vec![path], window, cx);
                self.stash_draft(cx);
            }
            Err(error) => {
                self.send_error = Some(format!("Couldn't attach that text: {error}").into());
                self.redraw_main(cx);
            }
        }
    }

    /// Esc with nothing else to close: every file waiting goes.
    pub(crate) fn clear_files(&mut self, cx: &mut Context<Self>) {
        for index in (0..self.pending_files.len()).rev() {
            self.remove_file(index, cx);
        }
    }

    /// A link pasted over selected words makes them the link; over a link it just replaces it.
    pub(crate) fn paste_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return false };
        let Some(link) = lone_link(&text).map(str::to_owned) else { return false };
        let picked = self.composer.read(cx).selected_text().to_string();
        if picked.trim().is_empty() || picked.contains(['\n', '[', ']']) || lone_link(&picked).is_some() {
            return false;
        }
        let cleaned = self.without_trackers(&link);
        let shown = cleaned.as_ref().map_or(&link, |(clean, _)| clean);
        self.composer.update(cx, |state, cx| state.replace(format!("[{picked}]({shown})"), window, cx));
        if let Some((clean, links)) = cleaned {
            let input = self.composer.clone();
            self.tell_cleaned(&input, clean, link, links, cx);
        }
        true
    }

    /// Whether the clipboard holds words beside a picture or files, which a plain paste would attach.
    pub(crate) fn plain_paste_differs(&self, cx: &gpui_kit::App) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        let words = item.text().is_some_and(|t| !t.trim().is_empty());
        words && item.entries().iter().any(|e| !matches!(e, ClipboardEntry::String(_)))
    }

    pub(crate) fn paste_plain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        self.composer.update(cx, |state, cx| {
            state.replace(text, window, cx);
            state.focus(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_named_block_becomes_its_own_file() {
        let (lang, code, rest) = lone_block("look:\n```rs\nfn a() {}\n```\nthanks").unwrap();
        assert_eq!((lang.as_str(), code.as_str(), rest.as_str()), ("rs", "fn a() {}", "look:\nthanks"));
        assert_eq!(lone_block("```\nplain\n```"), None);
        assert_eq!(lone_block("```rs\na\n``` ```js\nb\n```"), None);
        assert_eq!(lone_block("words"), None);
    }

    #[test]
    fn only_a_bare_address_is_a_link() {
        assert_eq!(lone_link(" https://a.example/x "), Some("https://a.example/x"));
        assert_eq!(lone_link("see https://a.example"), None);
        assert_eq!(lone_link("https://"), None);
    }
}
