//! The storages an account has linked and the files in them: asking for room, new links, deleting, unlinking.
use std::time::{Duration, Instant};

use gpui_kit::{AsyncApp, Context, Window};

use super::{
    Cloud, Kept,
    kept::Sent,
    rclone::{self, Failed, Why},
    storage::{self, Storage},
};
use crate::Waffle;

// Room changes slowly, and every upload already takes its own off.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(60);
// Between tries at deleting a file, doubling up to the longest.
const DELETE_AGAIN_AFTER: Duration = Duration::from_secs(30);
const DELETE_AGAIN_AT_LEAST: Duration = Duration::from_secs(10 * 60);

/// A linked storage ready to use, with rclone fetched if it isn't here any more.
pub(super) async fn opened(account: &str, kept: &Kept, cx: &AsyncApp) -> Result<Storage, Failed> {
    crate::discord::runtime().spawn(rclone::install(|_, _| {})).await.map_err(|e| e.to_string())??;
    let (account, id, linked) = (account.to_owned(), kept.id.clone(), kept.linked.clone());
    cx.background_executor().spawn(async move { Storage::open(account, &id, linked) }).await
}

impl Waffle {
    /// The storages linked to the account in use; None when there are none.
    pub(crate) fn cloud(&self) -> Option<&Cloud> {
        self.prefs.cloud.get(&self.me.as_ref()?.id).filter(|cloud| !cloud.storages.is_empty())
    }

    pub(super) fn change_cloud<R>(&mut self, account: &str, change: impl FnOnce(&mut Cloud) -> R, cx: &mut Context<Self>) -> R {
        let result = change(self.prefs.cloud.entry(account.to_owned()).or_default());
        self.prefs.save();
        if self.settings.is_some() {
            cx.notify(); // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column
        } else {
            self.redraw_main(cx);
        }
        result
    }

    pub(crate) fn change_my_cloud(&mut self, change: impl FnOnce(&mut Cloud), cx: &mut Context<Self>) {
        if let Some(account) = self.me.as_ref().map(|me| me.id.clone()) {
            self.change_cloud(&account, change, cx);
        }
    }

    // Where a file was sent, in words: "#general, Night Shift", or who the direct message is with.
    pub(super) fn cloud_place(&self, channel_id: &str) -> String {
        let Some((guild_id, channel)) = self.place_of(None, channel_id) else { return "a conversation".into() };
        match guild_id.and_then(|id| self.guilds.iter().find(|g| g.id == id)) {
            Some(guild) => format!("#{}, {}", channel.name, guild.name),
            None => channel.name,
        }
    }

    /// Asks each storage how much room it has, unless that was a moment ago.
    pub(crate) fn refresh_cloud(&mut self, cx: &mut Context<Self>) {
        // Signed out, and in a demo, there's nothing behind them.
        if self.client.is_none() || self.desk.cloud_asked.is_some_and(|at| at.elapsed() < ASK_AGAIN_AFTER) {
            return;
        }
        let (Some(account), Some(cloud)) = (self.me.as_ref().map(|me| me.id.clone()), self.cloud()) else { return };
        let kept: Vec<Kept> = cloud.storages.iter().filter(|s| s.provider() != super::Provider::S3).cloned().collect();
        self.desk.cloud_asked = Some(Instant::now());
        self.clear_cloud(cx);
        for kept in kept {
            let account = account.clone();
            cx.spawn(async move |this, cx| {
                let asked = async {
                    let storage = opened(&account, &kept, cx).await?;
                    let space = storage.space().await?;
                    let name = match &kept.name {
                        Some(name) => Some(name.clone()),
                        None => storage.who().await,
                    };
                    Ok::<_, Failed>((space, name))
                };
                let asked = asked.await;
                this.update(cx, |this, cx| {
                    let answer = |cloud: &mut Cloud| match (asked, cloud.get_mut(&kept.id)) {
                        (Ok((space, name)), Some(kept)) => (kept.space, kept.name, kept.trouble) = (space, name, None),
                        // Out of reach while asking says little about the next upload; a lost sign-in says it all.
                        (Err(failed), Some(_)) if failed.why == Why::SignedOut => cloud.failed(&kept.id, &failed, super::kept::now()),
                        _ => {}
                    };
                    this.change_cloud(&account, answer, cx)
                })
                .ok();
            })
            // lint-allow(detached-task): one question to a storage, then it ends
            .detach();
        }
    }

    /// Shows Waffle's folder there in the browser.
    pub(crate) fn open_cloud_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((account, kept)) = self.my_storage(id) else { return };
        cx.spawn(async move |this, cx| {
            let folder = match opened(&account, &kept, cx).await {
                Ok(storage) => storage.folder().await.ok_or_else(|| Failed::from("This storage has no page to open.")),
                Err(failed) => Err(failed),
            };
            this.update(cx, |this, cx| match folder {
                Ok(url) => cx.open_url(&url),
                Err(failed) => this.show_failure(failed.said, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): one question to a storage, then it ends
        .detach();
    }

    fn my_storage(&self, id: &str) -> Option<(String, Kept)> {
        Some((self.me.as_ref()?.id.clone(), self.cloud()?.get(id)?.clone()))
    }

    /// Unlinks a storage once asked; what's in it stays.
    pub(crate) fn unlink_cloud(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((account, kept)) = self.my_storage(id) else { return };
        let name = self.cloud().map_or_else(String::new, |cloud| cloud.called(&kept));
        let body = "Waffle forgets how to reach it and which files it sent there. The files stay, and their links keep working as they do now.";
        self.confirm(
            format!("Unlink {name}?"),
            body,
            "Unlink storage",
            move |this, _, cx| {
                storage::forget(&account, &kept.id, &kept.linked);
                this.change_cloud(&account, |cloud| cloud.drop(&kept.id), cx);
            },
            cx,
        );
    }

    /// Makes a fresh link to a file whose old one ended, and copies it.
    pub(crate) fn relink_cloud_file(&mut self, file: Sent, cx: &mut Context<Self>) {
        let Some((account, kept)) = self.my_storage(&file.storage) else { return };
        cx.spawn(async move |this, cx| {
            let made = match opened(&account, &kept, cx).await {
                Ok(storage) => storage.link(&file.path).await,
                Err(failed) => Err(failed),
            };
            this.update(cx, |this, cx| match made {
                Ok(shared) => {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(shared.url.clone()));
                    let fresh = |cloud: &mut Cloud| {
                        if let Some(sent) = cloud.sent.iter_mut().find(|sent| sent.path == file.path) {
                            (sent.url, sent.until) = (shared.url, shared.until);
                        }
                    };
                    this.change_cloud(&account, fresh, cx);
                    this.show_toast("New link copied. The old message still has the one that ended.", cx);
                }
                Err(failed) if failed.why == Why::Missing => this.show_failure(format!("{} isn't in your storage any more.", file.name), cx),
                Err(failed) => this.show_failure(failed.said, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): one link, then it ends
        .detach();
    }

    pub(crate) fn ask_delete_cloud_file(&mut self, file: Sent, cx: &mut Context<Self>) {
        let title = format!("Delete {}?", file.name);
        self.confirm(title, "It goes from your storage for good, and its link stops working for everyone. The message stays.", "Delete file", move |this, _, cx| this.delete_cloud_files(vec![file.clone()], cx), cx);
    }

    fn delete_cloud_files(&mut self, files: Vec<Sent>, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        self.change_my_cloud(|cloud| files.iter().for_each(|file| cloud.delete_later(&file.path)), cx);
        // Starts over, so what was just asked doesn't sit out a wait for something else.
        self.desk.cloud_clearing = None;
        self.clear_cloud(cx);
    }

    /// Deletes what's still to delete, quietly, trying again until each storage has done it.
    pub(crate) fn clear_cloud(&mut self, cx: &mut Context<Self>) {
        let waiting = self.cloud().is_some_and(|cloud| !cloud.to_delete().is_empty());
        if !waiting || self.client.is_none() || self.desk.cloud_clearing.is_some() {
            return;
        }
        let Some(account) = self.me.as_ref().map(|me| me.id.clone()) else { return };
        self.desk.cloud_clearing = Some(cx.spawn(async move |this, cx| {
            let mut wait = DELETE_AGAIN_AFTER;
            loop {
                let Ok(files) = this.update(cx, |this, _| this.prefs.cloud.get(&account).map(Cloud::to_delete).unwrap_or_default()) else { return };
                let mut later = false;
                for file in files {
                    let kept = this.update(cx, |this, _| this.prefs.cloud.get(&account).and_then(|cloud| cloud.get(&file.storage)).cloned());
                    let Ok(Some(kept)) = kept else { continue };
                    let deleted = match opened(&account, &kept, cx).await {
                        Ok(storage) => storage.delete(&file.path).await,
                        Err(failed) => Err(failed),
                    };
                    later |= this.update(cx, |this, cx| this.change_cloud(&account, |cloud| cloud.delete_tried(&file, deleted, super::kept::now()), cx)).unwrap_or(false);
                }
                if !later {
                    break;
                }
                cx.background_executor().timer(wait).await;
                wait = (wait * 2).min(DELETE_AGAIN_AT_LEAST);
            }
            this.update(cx, |this, _| this.desk.cloud_clearing = None).ok();
        }));
    }

    /// The message carrying these files was posted.
    pub(crate) fn cloud_posted(&mut self, paths: &[String], message_id: &str, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let posted = |cloud: &mut Cloud| {
            for sent in cloud.sent.iter_mut().filter(|sent| paths.contains(&sent.path)) {
                sent.message_id = Some(message_id.to_owned());
            }
        };
        self.change_my_cloud(posted, cx);
    }

    /// A message is gone: its files go too when that's switched on, and otherwise just have no message to go to.
    pub(crate) fn cloud_message_deleted(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let Some(cloud) = self.cloud() else { return };
        let theirs = |sent: &&Sent| sent.message_id.as_deref() == Some(message_id);
        let files: Vec<Sent> = cloud.sent.iter().filter(theirs).cloned().collect();
        if files.is_empty() {
            return;
        }
        let delete = cloud.delete_with_message;
        self.change_my_cloud(|cloud| cloud.sent.iter_mut().filter(|sent| sent.message_id.as_deref() == Some(message_id)).for_each(|sent| sent.message_id = None), cx);
        if delete {
            self.delete_cloud_files(files, cx);
        }
    }

    /// A message was given up before it was posted: nobody has the links, so what already went up for it goes.
    pub(crate) fn take_back_cloud(&mut self, nonce: &str, cx: &mut Context<Self>) {
        let files = self.uploads.get(nonce).into_iter().flat_map(|job| &job.cloud).filter_map(|file| file.placed.clone()).collect();
        self.delete_cloud_files(files, cx);
    }

    /// Shows the message a file went out with.
    pub(crate) fn go_to_cloud_message(&mut self, file: &Sent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message_id) = file.message_id.clone() else { return };
        self.close_settings(cx);
        if self.settings.is_none() {
            self.open_message(None, &file.channel_id, message_id, window, cx);
        }
    }
}
