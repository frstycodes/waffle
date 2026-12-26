//! `discord://` links from other apps, opened in the Waffle that's running. macOS hands them over as an event (the
//! packaged app's Info.plist claims the scheme); Windows starts Waffle again with the link, and that launch passes it on
//! to the running one through a file (tray.rs). A development build claims nothing.
use std::sync::Mutex;
use std::time::Duration;

use futures::{
    StreamExt,
    channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
};
use gpui_kit::{App, Application};

use crate::{Status, link_preview, restart::Main};

// What Windows' registry entry passes before the link.
#[cfg(any(target_os = "windows", test))]
pub(crate) const URL_ARG: &str = "--url";
// How often a link waits again for the app to be signed in and connected.
const READY_POLL: Duration = Duration::from_millis(500);

static SENDER: Mutex<Option<UnboundedSender<String>>> = Mutex::new(None);
static INBOX: Mutex<Option<UnboundedReceiver<String>>> = Mutex::new(None);

/// Before `run`, or macOS drops the link that launched the app.
pub(crate) fn listening(app: Application) -> Application {
    let (sender, inbox) = unbounded();
    if let Ok(mut slot) = INBOX.lock() {
        *slot = Some(inbox);
    }
    if let Ok(mut slot) = SENDER.lock() {
        *slot = Some(sender);
    }
    app.on_open_urls(|urls| urls.into_iter().for_each(hand_over));
    #[cfg(target_os = "windows")]
    if let Some(link) = link_from(std::env::args()) {
        hand_over(link);
    }
    app
}

// Another app may send anything: only a link to a place in Discord goes further.
fn hand_over(link: String) {
    if link_preview::parse(&link).is_none() {
        return;
    }
    if let Ok(slot) = SENDER.lock()
        && let Some(sender) = slot.as_ref()
    {
        let _ = sender.unbounded_send(link);
    }
}

/// Opens links as they come, once the main window exists.
pub(crate) fn start(cx: &mut App) {
    let Some(mut inbox) = INBOX.lock().ok().and_then(|mut slot| slot.take()) else { return };
    #[cfg(target_os = "windows")]
    if !cfg!(debug_assertions) {
        cx.background_executor().spawn(async { crate::setup::claim_links() }).detach(); // lint-allow(detached-task): a few registry calls, then it ends
    }
    cx.spawn(async move |cx| {
        while let Some(mut link) = inbox.next().await {
            cx.update(|cx| cx.activate(true));
            while !cx.update(|cx| open(&link, cx)) {
                cx.background_executor().timer(READY_POLL).await;
                // Only the newest link opens.
                while let Ok(newer) = inbox.try_recv() {
                    link = newer;
                }
            }
        }
    })
    // lint-allow(detached-task): waits for links for the life of the process; there is no view to drop
    .detach();
}

// False while there's no one signed in and connected to open it.
fn open(link: &str, cx: &mut App) -> bool {
    let Some(main) = cx.try_global::<Main>().and_then(|m| m.0.upgrade()) else { return false };
    let waffle = main.read(cx);
    if waffle.me.is_none() || !matches!(waffle.status, Status::Online) {
        return false;
    }
    let window = waffle.main_window;
    window
        .update(cx, |_, window, cx| {
            window.activate_window();
            main.update(cx, |this, cx| this.open_link(link, window, cx));
        })
        .ok();
    true
}

/// The link a launch was given, as the registry entry writes it: `--url -- "<link>"`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn link_from(args: impl Iterator<Item = String>) -> Option<String> {
    let mut args = args.skip_while(|arg| arg != URL_ARG).skip(1);
    args.next().filter(|arg| arg == "--")?;
    args.next()
}

/// Leaves this launch's link for the Waffle already running, which looks once it's asked forward.
#[cfg(target_os = "windows")]
pub(crate) fn leave_for_running() {
    if let (Some(link), Some(path)) = (link_from(std::env::args()), waiting()) {
        let _ = std::fs::write(path, link);
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn collect() {
    let Some(path) = waiting() else { return };
    if let Ok(link) = std::fs::read_to_string(&path) {
        let _ = std::fs::remove_file(path);
        hand_over(link);
    }
}

#[cfg(target_os = "windows")]
fn waiting() -> Option<std::path::PathBuf> {
    Some(crate::store::data_dir()?.join("open-link"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_carries_one_link() {
        let args = |list: &[&str]| link_from(list.iter().map(|a| a.to_string()).collect::<Vec<_>>().into_iter());
        assert_eq!(args(&["waffle", URL_ARG, "--", "discord://-/channels/@me"]).as_deref(), Some("discord://-/channels/@me"));
        assert_eq!(args(&["waffle", "--minimized"]), None);
        assert_eq!(args(&["waffle", URL_ARG]), None);
        assert_eq!(args(&["waffle", URL_ARG, "discord://-/x"]), None, "nothing but what the registry entry writes");
    }
}
