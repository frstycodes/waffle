// Streamer Mode: hides your personal details while others watch your screen, and quiets Waffle. Turned on by
// hand, or by itself while broadcasting software runs (games.rs looks for it). Any view asks `hides`.
use std::{
    borrow::Cow,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    time::Duration,
};

use gpui_kit::{App, Context, Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled};
use serde::{Deserialize, Serialize};

use crate::{Waffle, palette, ui};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hide {
    // Email, phone, connected accounts, devices, notes and usernames.
    Personal,
    // Invite codes and links.
    Invites,
    Sounds,
    Notifications,
    // Waffle's own windows, from screen capture.
    Window,
    // The voice roster and toasts over a game.
    Overlay,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamerPrefs {
    pub enabled: bool,
    pub auto: bool,
    pub personal: bool,
    pub invites: bool,
    pub sounds: bool,
    pub notifications: bool,
    pub window: bool,
    pub overlay: bool,
}

impl Default for StreamerPrefs {
    fn default() -> Self {
        Self { enabled: false, auto: true, personal: true, invites: true, sounds: true, notifications: true, window: false, overlay: false }
    }
}

// A switch on the settings page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Enabled,
    Auto,
    Personal,
    Invites,
    Sounds,
    Notifications,
    Window,
    Overlay,
}

impl Part {
    pub fn of(self, prefs: &mut StreamerPrefs) -> &mut bool {
        match self {
            Part::Enabled => &mut prefs.enabled,
            Part::Auto => &mut prefs.auto,
            Part::Personal => &mut prefs.personal,
            Part::Invites => &mut prefs.invites,
            Part::Sounds => &mut prefs.sounds,
            Part::Notifications => &mut prefs.notifications,
            Part::Window => &mut prefs.window,
            Part::Overlay => &mut prefs.overlay,
        }
    }
}

// What's hidden now, a bit per `Hide`: read from render code and from threads that hold no Waffle.
static HIDDEN: AtomicU8 = AtomicU8::new(0);

/// Whether Streamer Mode is on and set to hide `what`.
pub(crate) fn hides(what: Hide) -> bool {
    HIDDEN.load(Ordering::Relaxed) & (1 << what as u8) != 0
}

fn hidden(prefs: &StreamerPrefs) -> u8 {
    if !prefs.enabled {
        return 0;
    }
    [
        (Hide::Personal, prefs.personal),
        (Hide::Invites, prefs.invites),
        (Hide::Sounds, prefs.sounds),
        (Hide::Notifications, prefs.notifications),
        (Hide::Window, prefs.window),
        (Hide::Overlay, prefs.overlay),
    ]
    .into_iter()
    .filter(|(_, on)| *on)
    .fold(0, |bits, (what, _)| bits | 1 << what as u8)
}

pub(crate) fn set(prefs: &StreamerPrefs) {
    HIDDEN.store(hidden(prefs), Ordering::Relaxed);
}

/// A username as it may be shown: whole, or its first letter while personal details are hidden.
pub(crate) fn username(name: &str) -> Cow<'_, str> {
    if hides(Hide::Personal) { Cow::Owned(cut(name)) } else { Cow::Borrowed(name) }
}

/// A display name as it may be shown: cut like a username where it's the username itself, as most people's is.
pub(crate) fn display_name<'a>(name: &'a str, username: &str) -> Cow<'a, str> {
    if hides(Hide::Personal) && gives_away(name, username) { Cow::Owned(cut(name)) } else { Cow::Borrowed(name) }
}

/// A DM's name as it may be shown; anything else's is its own.
pub(crate) fn dm_name(channel: &crate::discord::Channel) -> String {
    channel.recipient.as_ref().map_or_else(|| channel.name.clone(), |user| display_name(&channel.name, &user.username).into_owned())
}

fn gives_away(name: &str, username: &str) -> bool {
    !username.is_empty() && name.to_lowercase() == username.to_lowercase()
}

/// What stands where a link or code would: Discord's words for it.
pub(crate) const INVITES_HIDDEN: &str = "Streamer mode is active, invite codes are hidden";

/// An invite's code as it may be shown in a list or a sentence.
pub(crate) fn invite_code(code: &str) -> &str {
    if hides(Hide::Invites) { "Hidden" } else { code }
}

fn cut(name: &str) -> String {
    name.chars().next().map(|c| format!("{c}\u{2026}")).unwrap_or_default()
}

// Broadcasting software, by the end of its executable's path; a macOS app by its bundle's folder.
const BROADCASTERS: [&str; 9] =
    ["obs/obs.exe", "obs32.exe", "obs64.exe", "xsplit.gamecaster.exe", "xsplit.core.exe", "gamecaster.exe", "bebo.exe", "streamlabs obs.exe", "streamlabs desktop.exe"];
const BROADCASTER_APPS: [&str; 2] = ["/obs.app/", "/streamlabs desktop.app/"];

pub(crate) fn broadcasts(path: &str) -> bool {
    let path = path.to_lowercase().replace('\\', "/");
    BROADCASTERS.iter().any(|name| path.strip_suffix(name).is_some_and(|before| before.is_empty() || before.ends_with('/'))) || BROADCASTER_APPS.iter().any(|app| path.contains(app))
}

// A window opened while they're hidden (a popped-out call) is hidden within this long.
const REHIDE_EVERY: Duration = Duration::from_secs(1);
// The task that keeps them hidden is running.
static HIDING: AtomicBool = AtomicBool::new(false);

impl Waffle {
    // Broadcasting software started or quit: the mode follows it, as Discord's does.
    pub(crate) fn broadcasting_changed(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.prefs.streamer_mode.auto && self.prefs.streamer_mode.enabled != on {
            self.update_prefs(cx, |p| p.streamer_mode.enabled = on);
        }
    }

    // Keeps every window of ours out of screen captures while asked to. Call when the prefs change.
    pub(crate) fn sync_capture_hiding(&self, cx: &mut Context<Self>) {
        if !hides(Hide::Window) || HIDING.swap(true, Ordering::Relaxed) {
            return;
        }
        cx.spawn(async move |_, cx| {
            while hides(Hide::Window) {
                keep_from_capture(true);
                cx.background_executor().timer(REHIDE_EVERY).await;
            }
            keep_from_capture(false);
            HIDING.store(false, Ordering::Relaxed);
        })
        // lint-allow(detached-task): ends when the option or the mode is turned off
        .detach();
    }

    /// Discord's notice while the mode is on, with the way out of it.
    pub(crate) fn streamer_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.prefs.streamer_mode.enabled.then(|| bar().child(off_button(cx)))
    }
}

fn bar() -> Div {
    ui::row()
        .flex_none()
        .h_9()
        .px_4()
        .gap_3()
        .justify_center()
        .bg(palette::presence(crate::discord::Mark::Streaming))
        .text_color(gpui_kit::white())
        .text_size(ui::TEXT_SM)
        .child(ui::line("Streamer Mode is enabled."))
}

fn off_button(cx: &mut Context<Waffle>) -> ui::Button {
    let ink = gpui_kit::white();
    ui::Button::new("streamer-mode-off")
        .variant(ui::ButtonVariant::Ghost)
        .size(ui::ButtonSize::Sm)
        .text_color(ink)
        .font_weight(FontWeight::SEMIBOLD)
        .child("Disable")
        .on_click(cx.listener(|this, _, _, cx| this.update_prefs(cx, |p| p.streamer_mode.enabled = false)))
}

/// What a page of personal details shows instead of them.
pub(crate) fn hidden_page(cx: &App) -> Div {
    ui::Empty::new("streamer-mode-hidden", crate::mascot::Mood::Idle, "Streamer Mode Enabled", "Streamer Mode hides your personal info so others watching your stream can\u{2019}t see it.", cx)
}

#[cfg(target_os = "macos")]
fn keep_from_capture(hide: bool) {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    // NSWindowSharingNone and NSWindowSharingReadOnly, the default.
    let sharing: usize = if hide { 0 } else { 1 };
    // SAFETY: plain AppKit messages on the main thread, where gpui's foreground tasks run; nil checks below.
    unsafe {
        let Some(class) = AnyClass::get(c"NSApplication") else { return };
        let app: *mut AnyObject = msg_send![class, sharedApplication];
        if app.is_null() {
            return;
        }
        let windows: *mut AnyObject = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        for i in 0..count {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            let _: () = msg_send![window, setSharingType: sharing];
        }
    }
}

// Not verified on Windows.
#[cfg(target_os = "windows")]
fn keep_from_capture(hide: bool) {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM},
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::{EnumThreadWindows, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
        },
        core::BOOL,
    };
    unsafe extern "system" fn each(hwnd: HWND, hide: LPARAM) -> BOOL {
        // SAFETY: a window of this thread, handed over by the enumeration.
        let _ = unsafe { SetWindowDisplayAffinity(hwnd, if hide.0 != 0 { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
        true.into()
    }
    // SAFETY: the callback only touches the windows it is given.
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(isize::from(hide)));
    }
}

// Linux has no such request to make of the compositor.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn keep_from_capture(_: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_hides_while_the_mode_is_off() {
        assert_eq!(hidden(&StreamerPrefs::default()), 0);
        let on = hidden(&StreamerPrefs { enabled: true, sounds: false, ..Default::default() });
        assert_ne!(on & (1 << Hide::Personal as u8), 0);
        assert_eq!(on & (1 << Hide::Sounds as u8), 0);
        assert_eq!(on & (1 << Hide::Window as u8), 0, "off until chosen");
    }

    #[test]
    fn a_username_keeps_its_first_letter() {
        assert_eq!(cut("waffle"), "w\u{2026}");
        assert_eq!(cut("éclair"), "é\u{2026}");
        assert_eq!(cut(""), "");
        assert!(gives_away("Waffle", "waffle"));
        assert!(!gives_away("Waffle!", "waffle") && !gives_away("", ""));
    }

    #[test]
    fn broadcasting_software_is_told_from_its_path() {
        assert!(broadcasts(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"));
        assert!(broadcasts("/Applications/OBS.app/Contents/MacOS/OBS"));
        assert!(broadcasts(r"C:\Users\a\Streamlabs Desktop.exe"));
        assert!(!broadcasts(r"C:\games\notobs64.exe"));
        assert!(!broadcasts("/Applications/Jobs.app/Contents/MacOS/Jobs"));
    }
}
