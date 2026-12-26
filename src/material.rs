// Window material behind the app's chrome (the sidebar, the headers, the side panel): Mica or Mica Alt on
// Windows 11, picked under Appearance. Off, in full screen and on every other system, the chrome is solid.
use std::cell::Cell;

use gpui_kit::WindowBackgroundAppearance;

use serde::{Deserialize, Serialize};

// Windows 11's backdrops, as its own apps name them: Mica tints with the wallpaper, Mica Alt more strongly
// (the tabbed windows' look), None keeps the chrome solid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backdrop {
    // A "Glass" saved by a development build that had Waffle's own glass reads back as Mica.
    #[default]
    #[serde(alias = "Glass")]
    Mica,
    MicaAlt,
    None,
}

impl Backdrop {
    pub const ALL: [Backdrop; 3] = [Backdrop::Mica, Backdrop::MicaAlt, Backdrop::None];

    pub fn label(self) -> &'static str {
        match self {
            Backdrop::Mica => "Mica",
            Backdrop::MicaAlt => "Mica Alt",
            Backdrop::None => "None",
        }
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn appearance(self) -> WindowBackgroundAppearance {
        match self {
            Backdrop::Mica => WindowBackgroundAppearance::MicaBackdrop,
            Backdrop::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
            Backdrop::None => WindowBackgroundAppearance::Opaque,
        }
    }
}

thread_local! {
    // Whether this frame draws over the backdrop; set by `sync_backdrop` at the top of each frame, before
    // anything reads it.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

pub fn window_background() -> WindowBackgroundAppearance {
    match supported() {
        true => WindowBackgroundAppearance::MicaBackdrop,
        false => WindowBackgroundAppearance::Opaque,
    }
}

// Whether this frame's sidebar is unpainted over the backdrop.
pub fn active() -> bool {
    ACTIVE.get() && !crate::ui::inside_dark()
}

// Called first thing each frame: decides whether the backdrop shows (supported, picked, not in full screen)
// and keeps the native side in step.
pub fn sync_backdrop(window: &gpui_kit::Window, dark: bool, picked: Backdrop) {
    if !supported() {
        return;
    }
    let backdrop = if window.is_fullscreen() { Backdrop::None } else { picked };
    ACTIVE.set(backdrop != Backdrop::None);
    apply(window, backdrop, dark);
}

// The window's own ground under the chrome: `solid` without the backdrop. Over it, clear across the sidebar and
// rising to the solid chrome colour toward the right, so the headers and panels read calmer than the sidebar.
pub fn window_ground(sidebar_width: f32, window_width: f32, solid: gpui_kit::Hsla, cx: &gpui_kit::App) -> gpui_kit::Background {
    use gpui_kit::{linear_color_stop, linear_gradient};
    if !active() {
        return solid.into();
    }
    let chrome = crate::palette::surface(crate::palette::Level::Sidebar, cx);
    let start = (sidebar_width / window_width.max(1.)).clamp(0., 1.);
    linear_gradient(90., linear_color_stop(chrome.opacity(0.), start), linear_color_stop(chrome.opacity(RIGHT_WASH), 1.))
}

// How much of the solid chrome colour lies over the backdrop at the window's right edge.
const RIGHT_WASH: f32 = 0.6;

pub fn sidebar_fill(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    behind_sidebar(crate::palette::surface(crate::palette::Level::Sidebar, cx))
}

// A colour that stands in for the surface behind something on the sidebar (a cutout ring, an edge wash):
// over the backdrop, nothing.
pub fn behind_sidebar(opaque: gpui_kit::Hsla) -> gpui_kit::Hsla {
    match active() {
        true => gpui_kit::transparent_black(),
        false => opaque,
    }
}

// A fill lifted off the sidebar (server tiles): over the backdrop, the card wash; on the solid sidebar, the
// opaque step it always had.
pub fn lifted(opaque: gpui_kit::Hsla, cx: &gpui_kit::App) -> gpui_kit::Hsla {
    match active() {
        true => card(cx),
        false => opaque,
    }
}

// The sidebar's cards (the user and voice panel, the search button): a white wash in both modes, so the
// surface under them carries through and they read lighter in both themes.
pub fn card(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    gpui_kit::white().opacity(if crate::palette::is_dark(cx) { 0.08 } else { 0.55 })
}

#[cfg(not(target_os = "windows"))]
pub fn supported() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
fn apply(_: &gpui_kit::Window, _: Backdrop, _: bool) {}

// DWM's backdrops arrived in build 22621 (Windows 11 22H2), so the setting starts there too.
#[cfg(target_os = "windows")]
pub fn supported() -> bool {
    use std::sync::OnceLock;
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let mut version = windows::Win32::System::SystemInformation::OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<windows::Win32::System::SystemInformation::OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: a sized OSVERSIONINFOW for the call to fill.
        let status = unsafe { windows::Wdk::System::SystemServices::RtlGetVersion(&mut version) };
        status.is_ok() && version.dwBuildNumber >= 22621
    })
}

// Sets the backdrop when it changes, and tints it for the app's theme rather than the system's: Mica
// drawn dark under a light theme would put a dark backdrop behind dark ink.
#[cfg(target_os = "windows")]
fn apply(window: &gpui_kit::Window, backdrop: Backdrop, dark: bool) {
    thread_local! {
        static SHOWN: Cell<Option<(Backdrop, bool)>> = const { Cell::new(None) };
    }
    if SHOWN.get() == Some((backdrop, dark)) {
        return;
    }
    SHOWN.set(Some((backdrop, dark)));
    window.set_background_appearance(backdrop.appearance());
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else { return };
    let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut _);
    let dark = windows::core::BOOL::from(dark);
    // SAFETY: the window's own handle, and a BOOL read for its size.
    let _ = unsafe {
        windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, std::mem::size_of_val(&dark) as u32)
    };
}

// AppKit draws the traffic lights and the window's rim for the window's appearance, which follows the system
// unless set. Sync with OS leaves it to the system: pinned, AppKit stops reporting the system's changes.
#[cfg(target_os = "macos")]
pub fn sync_appearance(window: &gpui_kit::Window, dark: bool, theme: crate::settings::ThemePref) {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSString;
    use raw_window_handle::RawWindowHandle;
    thread_local! {
        static PINNED: Cell<Option<bool>> = const { Cell::new(None) };
    }
    let follows_os = theme == crate::settings::ThemePref::System && crate::palette::theme_override().is_none();
    let pinned = (!follows_os).then_some(dark);
    if PINNED.replace(pinned) == pinned {
        return;
    }
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let ns_view = handle.ns_view.as_ptr() as *mut AnyObject;
    // SAFETY: AppKit calls on the main thread, where GPUI renders; a nil appearance follows the system.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![ns_view, window];
        let appearance: *mut AnyObject = match pinned {
            Some(dark) => {
                let name = NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" });
                let class = AnyClass::get(c"NSAppearance").expect("NSAppearance");
                msg_send![class, appearanceNamed: &*name]
            }
            None => std::ptr::null_mut(),
        };
        let _: () = msg_send![ns_window, setAppearance: appearance];
    }
}

#[cfg(not(target_os = "macos"))]
pub fn sync_appearance(_: &gpui_kit::Window, _: bool, _: crate::settings::ThemePref) {}

#[cfg(not(target_os = "macos"))]
pub fn system_reduce_motion() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn system_high_contrast() -> bool {
    false
}

#[cfg(target_os = "macos")]
pub fn system_reduce_motion() -> bool {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    // SAFETY: a read-only NSWorkspace property.
    unsafe {
        let class = AnyClass::get(c"NSWorkspace").expect("NSWorkspace");
        let workspace: *mut AnyObject = msg_send![class, sharedWorkspace];
        msg_send![workspace, accessibilityDisplayShouldReduceMotion]
    }
}

#[cfg(target_os = "macos")]
pub fn system_high_contrast() -> bool {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    // SAFETY: a read-only NSWorkspace property.
    unsafe {
        let class = AnyClass::get(c"NSWorkspace").expect("NSWorkspace");
        let workspace: *mut AnyObject = msg_send![class, sharedWorkspace];
        msg_send![workspace, accessibilityDisplayShouldIncreaseContrast]
    }
}


// Shows a window under every other app's windows without making it key: `orderFront:` from an app that
// was never activated leaves the window off screen, and a quiet launch must not come to the front.
#[cfg(target_os = "macos")]
pub fn show_behind(window: &gpui_kit::Window) {
    use objc2::{msg_send, runtime::AnyObject};
    const BELOW_NORMAL: isize = -1;
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else { return };
    let raw_window_handle::RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let ns_view = handle.ns_view.as_ptr() as *mut AnyObject;
    // SAFETY: AppKit calls on the main thread, where GPUI opens windows; the view belongs to a live window.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![ns_view, window];
        let _: () = msg_send![ns_window, setLevel: BELOW_NORMAL];
        let _: () = msg_send![ns_window, orderFrontRegardless];
    }
}

#[cfg(not(target_os = "macos"))]
pub fn show_behind(_: &gpui_kit::Window) {}
