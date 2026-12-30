// Windows toasts under Waffle's own AppUserModelID: the sender's picture in the round slot, the message's own
// under the words, and each tagged by what it opens so it can be taken back out of the notification center.
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::Mutex,
};

use ::windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue, TypedEventHandler},
    UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager},
    core::{HSTRING, IInspectable, Interface},
};

use super::{APP_ID, Click, Note, REPLY, clicked, toast_xml};

const GROUP: &str = "waffle";

// The toasts posted this run, by their link, oldest first. Holding one keeps its click handler alive.
static POSTED: Mutex<Vec<(String, ToastNotification)>> = Mutex::new(Vec::new());
const POSTED_KEPT: usize = 100;

pub fn install() {}

pub fn picture_of(note: &Note) -> Option<&str> {
    note.avatar.as_deref()
}

pub fn image_of(note: &Note) -> Option<&str> {
    note.image.as_deref()
}

pub fn post(note: &Note, picture: Option<PathBuf>, image: Option<PathBuf>) {
    let xml = toast_xml(note, picture.as_deref(), image.as_deref());
    let link = note.link.clone();
    // The system answers over COM, which may take a moment: not on the main thread.
    std::thread::spawn(move || {
        if let Err(error) = show(&xml, link) {
            eprintln!("notification: {error}");
        }
    });
}

fn show(xml: &str, link: String) -> ::windows::core::Result<()> {
    aumid::register();
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    toast.SetTag(&HSTRING::from(tag(&link)))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    let opens = link.clone();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, how| {
        let link = opens.clone();
        clicked(match how.as_ref().and_then(typed) {
            Some(text) => Click::Reply { link, text },
            None => Click::Open(link),
        });
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
    if let Ok(mut posted) = POSTED.lock() {
        posted.retain(|(l, _)| *l != link);
        if posted.len() >= POSTED_KEPT {
            posted.remove(0);
        }
        posted.push((link, toast));
    }
    Ok(())
}

// What was typed into the toast, when it was its Send button that was pressed.
fn typed(how: &IInspectable) -> Option<String> {
    let how = how.cast::<ToastActivatedEventArgs>().ok()?;
    if how.Arguments().ok()? != REPLY {
        return None;
    }
    let text = how.UserInput().ok()?.Lookup(&HSTRING::from(REPLY)).ok()?;
    Some(text.cast::<IPropertyValue>().ok()?.GetString().ok()?.to_string())
}

// Takes the toasts whose link passes `gone` off the screen and out of the notification center.
pub fn forget(gone: impl Fn(&str) -> bool) {
    let Ok(mut posted) = POSTED.lock() else { return };
    let gone: Vec<String> = posted.extract_if(.., |(link, _)| gone(link)).map(|(link, _)| tag(&link)).collect();
    drop(posted);
    if gone.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let Ok(history) = ToastNotificationManager::History() else { return };
        for tag in gone {
            // Refused when it was already dismissed by hand.
            _ = history.RemoveGroupedTagWithId(&HSTRING::from(tag), &HSTRING::from(GROUP), &HSTRING::from(APP_ID));
        }
    });
}

// A tag holds 64 characters, fewer than a link may have.
fn tag(link: &str) -> String {
    let mut hasher = DefaultHasher::new();
    link.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

mod aumid {
    use std::sync::Once;

    use ::windows::{
        Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegSetValueExW},
        core::{HSTRING, PCWSTR},
    };

    // Toasts from an unpackaged app show the name and icon registered under its AppUserModelID; without
    // one, Windows drops them, which is why notify-rust's default borrows PowerShell's.
    pub fn register() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let icon = crate::store::data_dir().map(|dir| dir.join("notification-icon.png"));
            let icon = icon.filter(|path| std::fs::create_dir_all(path.parent().unwrap_or(path)).is_ok() && std::fs::write(path, crate::settings::Prefs::load().app_icon.bytes()).is_ok());
            let key = format!(r"Software\Classes\AppUserModelId\{}", super::super::APP_ID);
            let mut values = vec![("DisplayName", "Waffle".to_owned())];
            values.extend(icon.map(|path| ("IconUri", path.to_string_lossy().into_owned())));
            // SAFETY: plain registry calls on our own key, closed below.
            unsafe {
                let mut handle = HKEY::default();
                if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut handle, None).is_err() {
                    return;
                }
                for (name, value) in values {
                    let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                    let _ = RegSetValueExW(handle, &HSTRING::from(name), None, REG_SZ, Some(&wide));
                }
                let _ = RegCloseKey(handle);
            }
        });
    }
}
