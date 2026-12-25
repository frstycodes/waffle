// Notifications through the freedesktop service.

use std::{path::PathBuf, process::Command, sync::Mutex};

use super::{Click, Note, clicked};

// The notifications posted this run, by their link, with the service's id for each, oldest first.
static POSTED: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());
const POSTED_KEPT: usize = 100;

// Nothing to set up: each notification listens for its own click.
pub fn install() {}

// The sender's picture is the notification's icon.
pub fn picture_of(note: &Note) -> Option<&str> {
    note.avatar.as_deref()
}

pub fn image_of(_: &Note) -> Option<&str> {
    None
}

// notify-rust closes only through the handle, which its click thread holds, so the service is asked directly.
pub fn forget(gone: impl Fn(&str) -> bool) {
    let Ok(mut posted) = POSTED.lock() else { return };
    let gone: Vec<u32> = posted.extract_if(.., |(link, _)| gone(link)).map(|(_, id)| id).collect();
    drop(posted);
    if gone.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for id in gone {
            let bus = ["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications", "--method", "org.freedesktop.Notifications.CloseNotification"];
            _ = Command::new("gdbus").args(bus).arg(id.to_string()).output();
        }
    });
}

pub fn post(note: &Note, picture: Option<PathBuf>, _: Option<PathBuf>) {
    let (title, body, link) = (note.title.clone(), note.body.clone(), note.link.clone());
    // Each notification waits for its click on its own thread, which ends once it's clicked or dismissed.
    std::thread::spawn(move || {
        let mut notification = notify_rust::Notification::new();
        notification.summary(&title).body(&body).action("default", "Open");
        if let Some(path) = picture.as_deref().and_then(|p| p.to_str()) {
            notification.icon(path);
        }
        let Ok(handle) = notification.show() else { return };
        if let Ok(mut posted) = POSTED.lock() {
            if posted.len() >= POSTED_KEPT {
                posted.remove(0);
            }
            posted.push((link.clone(), handle.id()));
        }
        handle.wait_for_action(|action| {
            if action == "default" {
                clicked(Click::Open(link));
            }
        });
    });
}
