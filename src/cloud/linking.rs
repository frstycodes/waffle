//! Linking a storage: rclone and the sign-in behind the dialog, then keeping it and trying it out behind a toast.
use std::path::PathBuf;

use futures::StreamExt as _;
use gpui_kit::{Context, Window};

use super::{
    Bucket, Kept, Linked, Provider,
    kept::now,
    rclone::{self, Failed, Why},
    setup::{CloudSetup, Step},
    storage::{Storage, discard_sign_in},
};
use crate::{Waffle, discord};

const NOT_SAVED: &str = "Couldn't save the storage's key on this computer. Unlock your keychain and try again.";

impl CloudSetup {
    // `typed` is a bucket's form; without it the browser signs in.
    pub(super) fn link(&mut self, typed: Option<(Bucket, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.waffle.read_with(cx, |w, _| w.me.as_ref().map(|me| me.id.clone())).ok().flatten() else { return };
        let (provider, again) = (self.provider, self.again.clone());
        let back = if typed.is_some() { Step::Keys } else { Step::Choose };
        self.step = Step::Downloading { done: 0, total: 0 };
        self.task = Some(cx.spawn_in(window, async move |form, cx| {
            let (tell, mut told) = futures::channel::mpsc::unbounded();
            let mut shown = 0;
            let install = discord::runtime().spawn(async move { rclone::install(move |done, total| _ = tell.unbounded_send((done, total))).await });
            while let Some((done, total)) = told.next().await {
                let percent = done * 100 / total.max(1);
                if percent != shown {
                    shown = percent;
                    form.update(cx, |form, cx| form.show(Step::Downloading { done, total }, cx)).ok();
                }
            }
            let linking = async {
                install.await.map_err(|e| e.to_string())??;
                // Typed keys are tried before they're kept: a wrong one goes back to the form.
                match typed {
                    Some((bucket, secret)) => {
                        let storage = Storage::new(account.clone(), Linked::S3(bucket), secret);
                        form.update(cx, |form, cx| form.show(Step::Checking, cx)).ok();
                        storage.check().await?;
                        Ok(storage)
                    }
                    None => {
                        form.update(cx, |form, cx| form.show(Step::Browser, cx)).ok();
                        Storage::sign_in(account.clone(), provider).await
                    }
                }
            };
            let result: Result<Storage, Failed> = linking.await;
            form.update_in(cx, |form, window, cx| match result {
                Ok(storage) => {
                    let waiting = std::mem::take(&mut form.waiting);
                    let linked = |this: &mut Waffle, cx: &mut Context<Waffle>| {
                        this.close_admin_dialog(cx);
                        this.keep_cloud(account, storage, again, waiting, window, cx);
                    };
                    form.waffle.update(cx, linked).ok();
                }
                Err(failed) => {
                    form.needs_rclone = rclone::program().is_none();
                    form.error = Some(failed.said.into());
                    form.show(back, cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Waffle {
    // Keeps a storage that's been signed in to and puts the files that waited for it back in the message, then tries it
    // out with the dialog gone: a toast says it's being verified, and then how that went.
    fn keep_cloud(&mut self, account: String, storage: Storage, again: Option<String>, waiting: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let provider = storage.linked.provider();
        let name = if provider == Provider::S3 { "Your bucket" } else { provider.label() };
        // A bucket's keys were tried in the dialog.
        let tried = provider == Provider::S3;
        if !tried {
            self.show_working(format!("Verifying {name}…"), cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            let (who, space) = if tried { (None, None) } else { futures::join!(storage.who(), async { storage.space().await.ok().flatten() }) };
            let mut kept = Kept::new(storage.linked.clone(), who, space);
            let before = this.read_with(cx, |this, _| this.prefs.cloud.get(&account).and_then(|cloud| cloud.replaces(&kept, again.as_deref())).cloned()).ok().flatten();
            if let Some(before) = &before {
                kept.id = before.id.clone();
                kept.name = kept.name.or_else(|| before.name.clone());
            }
            let id = kept.id.clone();
            let (saved, mut storage) = cx.background_executor().spawn(async move { (storage.save(&id), storage) }).await;
            if saved {
                storage.keep();
                if let Some(before) = before.filter(|before| before.linked != kept.linked) {
                    discard_sign_in(&account, &before.linked);
                }
            }
            let id = kept.id.clone();
            let keep = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                if saved {
                    this.change_cloud(&account, |cloud| cloud.keep(kept), cx);
                }
                if this.me.as_ref().is_some_and(|me| me.id == account) {
                    // Files it still had to delete go now that it's signed in.
                    this.clear_cloud(cx);
                    if !waiting.is_empty() {
                        this.cloud_ready(waiting, window, cx);
                    }
                }
            };
            this.update_in(cx, keep).ok();
            let checked = match (saved, tried) {
                (false, _) => Err(Failed::from(NOT_SAVED)),
                (true, true) => Ok(()),
                (true, false) => storage.check().await,
            };
            this.update(cx, |this, cx| {
                if let (true, Err(failed)) = (saved, &checked) {
                    this.change_cloud(&account, |cloud| cloud.failed(&id, failed, now()), cx);
                }
                if this.me.as_ref().is_none_or(|me| me.id != account) {
                    return;
                }
                match verified(name, checked) {
                    Ok(said) => this.show_done(said, cx),
                    Err(said) => this.show_failure(said, cx),
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one small upload to a storage, then it ends
        .detach();
    }
}

// How it went, in words: a storage that's only busy is linked all the same.
fn verified(name: &str, checked: Result<(), Failed>) -> Result<String, String> {
    let Err(failed) = checked else { return Ok(format!("{name} is ready.")) };
    Err(match failed.why {
        Why::Busy => format!("{name} is linked, but it's busy right now. Give it a few minutes."),
        Why::Unreachable => format!("{name} is linked, but Waffle can't reach it right now."),
        Why::Full | Why::SignedOut | Why::Refused | Why::Missing | Why::Other => failed.said,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_storage_is_still_linked() {
        let went = |why| verified("Google Drive", Err(Failed { why, said: "Sign in again.".into() })).unwrap_err();
        assert_eq!(verified("Google Drive", Ok(())), Ok("Google Drive is ready.".into()));
        assert!(went(Why::Busy).starts_with("Google Drive is linked") && went(Why::Unreachable).starts_with("Google Drive is linked"));
        assert_eq!(went(Why::SignedOut), "Sign in again.");
    }
}
