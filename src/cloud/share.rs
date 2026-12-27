//! Files over the upload limit on their way to your own storage: the way out the tray offers, the upload with its
//! next try when a storage doesn't take it, and the message that carries the links.
use std::path::{Path, PathBuf};

use gpui_kit::{AsyncApp, Context, WeakEntity, Window};

use super::{
    Cloud, Kept, Provider,
    choice::{Pick, Tried},
    kept::{Sent, now},
    links::opened,
    note::Stuck,
    rclone::{Failed, Why},
};
use crate::{Waffle, attachments::Fit, chat::format_size, discord::Upload};

/// A file going to your storage with a message.
#[derive(Clone)]
pub struct CloudFile {
    pub upload: Upload,
    pub pick: Pick,
    // The storage it's going up to now, by name, and the first one that didn't take it.
    pub now: Option<(Provider, String)>,
    pub instead_of: Option<(String, Why)>,
    // Where it arrived, kept so sending the message again doesn't upload it again.
    pub placed: Option<Sent>,
}

impl CloudFile {
    pub fn new(upload: Upload, pick: Pick) -> Self {
        Self { upload, pick, now: None, instead_of: None, placed: None }
    }
}

/// One message's text, and the files whose links are in it, by their place in the storage.
#[derive(Debug, Default, PartialEq)]
pub struct Part {
    pub text: String,
    // lint-allow(unbounded-growth): one per file in one message, ten at most
    pub paths: Vec<String>,
}

// "**ep4.mov** (8.6 GB) [Download](https://…) until <t:1798329600:D>"
pub(super) fn line(sent: &Sent) -> String {
    // A name is shown as it is: no formatting, no mention, no link of its own.
    let name: String = sent.name.chars().flat_map(|c| if "\\*_~`|[]<>:#".contains(c) { vec!['\\', c] } else if c == '@' { vec!['@', '\u{200b}'] } else { vec![c] }).collect();
    let url = sent.url.replace('(', "%28").replace(')', "%29");
    let until = sent.until.map(|at| format!(" until <t:{at}:D>")).unwrap_or_default();
    format!("**{name}** ({}) [Download]({url}){until}", format_size(sent.size))
}

// `content` with a line per file under it, split where a message would pass `limit` characters: signed links are long.
fn parts(content: &str, sent: &[Sent], limit: usize) -> Vec<Part> {
    let mut parts = vec![Part { text: content.to_owned(), paths: Vec::new() }];
    for file in sent {
        let line = line(file);
        let Some(last) = parts.last_mut() else { break };
        let path = file.path.clone();
        if last.text.is_empty() {
            (last.text, last.paths) = (line, vec![path]);
        } else if last.text.chars().count() + 1 + line.chars().count() <= limit {
            last.text.push('\n');
            last.text.push_str(&line);
            last.paths.push(path);
        } else {
            parts.push(Part { text: line, paths: vec![path] });
        }
    }
    parts
}

/// Uploads what the message under `nonce` sends to your storages, and gives back the message's text with the links in
/// it; past the first, each is a message of its own. Dropping it stops the upload.
pub async fn contents(this: &WeakEntity<Waffle>, nonce: &str, channel_id: &str, content: &str, files: Vec<CloudFile>, cx: &mut AsyncApp) -> Result<Vec<Part>, Stuck> {
    let mut sent = Vec::new();
    for (i, file) in files.into_iter().enumerate() {
        sent.push(match file.placed.clone() {
            Some(placed) => placed,
            None => carry(this, nonce, channel_id, i, &file, cx).await?,
        });
    }
    let limit = this.update(cx, |this, _| crate::discord::message_limit(this.my_account.premium_type)).unwrap_or(usize::MAX);
    Ok(parts(content, &sent, limit))
}

// Takes one file to the storage it's meant for, or the next one that will have it.
async fn carry(this: &WeakEntity<Waffle>, nonce: &str, channel_id: &str, i: usize, file: &CloudFile, cx: &mut AsyncApp) -> Result<Sent, Stuck> {
    let (name, size) = (&file.upload.name, file.upload.size);
    let (mut tried, mut instead_of, mut last) = (Tried::default(), None, None::<(Kept, Failed)>);
    loop {
        // One that's gone from this computer fails everywhere, and is no storage's fault.
        let path = file.upload.path.clone();
        if !cx.background_executor().spawn(async move { path.is_file() }).await {
            return Err(Stuck::gone(name));
        }
        let next = this.update(cx, |this, cx| {
            let none = Cloud::default();
            let cloud = this.cloud().unwrap_or(&none);
            let Some(kept) = cloud.next(&file.pick, size, &tried, now()).cloned() else { return Err(Stuck::new(cloud, &file.pick, name, last.take())) };
            let called = cloud.called(&kept);
            if let Some(going) = this.uploads.get_mut(nonce).and_then(|job| job.cloud.get_mut(i)) {
                (going.now, going.instead_of) = (Some((kept.provider(), called.clone())), instead_of.clone());
            }
            this.redraw_main(cx);
            let account = this.me.as_ref().map(|me| me.id.clone()).unwrap_or_default();
            Ok((account, kept, called))
        });
        let (account, kept, called) = next.unwrap_or_else(|_| Err(Stuck::gone(name)))?;
        file.upload.sent.store(0, std::sync::atomic::Ordering::Relaxed);
        let result = match opened(&account, &kept, cx).await {
            Ok(storage) => storage.send(&file.upload).await,
            Err(failed) => Err(failed),
        };
        match result {
            Ok(placed) => {
                let sent = this.update(cx, |this, cx| {
                    let sent = Sent {
                        storage: kept.id.clone(),
                        path: placed.path,
                        name: name.clone(),
                        size,
                        url: placed.shared.url,
                        until: placed.shared.until,
                        at: now(),
                        channel_id: channel_id.to_owned(),
                        place: this.cloud_place(channel_id),
                        message_id: None,
                        instead_of,
                        deleting: false,
                    };
                    if let Some(going) = this.uploads.get_mut(nonce).and_then(|job| job.cloud.get_mut(i)) {
                        going.placed = Some(sent.clone());
                    }
                    this.change_cloud(&account, |cloud| cloud.record(sent.clone()), cx);
                    sent
                });
                return sent.map_err(|_| Stuck::gone(name));
            }
            Err(failed) => {
                tried.add(&kept, failed.why);
                instead_of.get_or_insert((called, failed.why));
                this.update(cx, |this, cx| this.change_cloud(&account, |cloud| cloud.failed(&kept.id, &failed, now()), cx)).ok();
                last = Some((kept, failed));
            }
        }
    }
}

impl Waffle {
    /// A file too big to upload, with nothing linked: Discord's dialog for it, whose button sets a storage up and
    /// attaches the files after.
    pub(crate) fn offer_cloud(&mut self, name: &str, limit: u64, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let body = format!("{name} is over your {} upload limit. Link your own cloud storage, and Waffle uploads big files there and sends a link.", format_size(limit));
        self.confirm("Your files are too powerful", body, "Set up cloud storage", move |this, window, cx| this.open_cloud_setup(files.clone(), window, cx), cx);
        self.set_dialog_plain();
        self.set_dialog_cancel("Not now");
    }

    /// Sends the waiting file made from `source` as it was added, through your storage; links one first if there's none.
    pub(crate) fn send_with_cloud(&mut self, source: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.cloud().is_none() {
            return self.open_cloud_setup(vec![source.to_owned()], window, cx);
        }
        if let Some(i) = self.pending_files.iter().position(|f| f.source == source) {
            self.send_original(i, Fit::Cloud, cx);
            self.refresh_cloud(cx);
        }
    }

    /// A storage was just linked: the files that were too big wait in the composer again.
    pub(super) fn cloud_ready(&mut self, waiting: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let (tray, new): (Vec<PathBuf>, Vec<PathBuf>) = waiting.into_iter().partition(|path| self.pending_files.iter().any(|f| f.source == *path));
        for path in tray {
            self.send_with_cloud(&path, window, cx);
        }
        self.add_files(new, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::kept::tests::sent;

    #[test]
    fn a_name_cannot_format_or_ping() {
        let file = |name: &str| Sent { name: name.into(), url: "https://f.example/a(1).zip".into(), until: Some(1_798_329_600), ..sent("1", "p", 3 << 30) };
        assert_eq!(line(&file("a*b*[c].zip")), "**a\\*b\\*\\[c\\].zip** (3.00 GB) [Download](https://f.example/a%281%29.zip) until <t:1798329600:D>");
        assert!(!line(&file("@everyone.zip")).contains("@everyone"));
    }

    #[test]
    fn links_go_under_the_text_and_spill_into_more_messages() {
        let files = [sent("1", "a", 1), sent("1", "b", 1)];
        let (a, b) = (line(&files[0]), line(&files[1]));
        let part = |text: String, paths: &[&str]| Part { text, paths: paths.iter().map(|p| (*p).to_owned()).collect() };
        assert_eq!(parts("hi", &files, 2000), [part(format!("hi\n{a}\n{b}"), &["a", "b"])]);
        assert_eq!(parts("", &files[..1], 2000), [part(a.clone(), &["a"])]);
        assert_eq!(parts("hi", &files, a.len() + 3), [part(format!("hi\n{a}"), &["a"]), part(b, &["b"])]);
        assert_eq!(parts("hi", &[], 2000), [part("hi".into(), &[])]);
    }
}
