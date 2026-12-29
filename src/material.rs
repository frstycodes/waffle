// Window material behind the app's chrome (the sidebar, the headers, the side panel): Mica or Mica Alt on
// Windows 11, AppKit's sidebar glass on macOS 27 ("See-through window"), picked under Appearance. Off, in full screen and on systems
// without either, the chrome is solid.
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
    match (supported(), cfg!(target_os = "windows")) {
        (false, _) => WindowBackgroundAppearance::Opaque,
        (true, true) => WindowBackgroundAppearance::MicaBackdrop,
        (true, false) => WindowBackgroundAppearance::Transparent,
    }
}

// Whether this frame's sidebar is unpainted over the backdrop.
pub fn active() -> bool {
    ACTIVE.get()
}

// Called first thing each frame: decides whether the backdrop shows (supported, picked, not in full screen)
// and keeps the native side in step. `width` is the sidebar's.
pub fn sync_backdrop(window: &mut gpui_kit::Window, width: f32, dark: bool, prefs: &crate::settings::Prefs) {
    if !supported() {
        return;
    }
    // macOS has one material, switched on or off; Windows a choice of backdrop, None among them.
    let picked = match cfg!(target_os = "windows") {
        true => prefs.backdrop,
        false if prefs.native_sidebar => Backdrop::Mica,
        false => Backdrop::None,
    };
    let backdrop = if window.is_fullscreen() { Backdrop::None } else { picked };
    ACTIVE.set(backdrop != Backdrop::None);
    // `width` is in layout units; AppKit's sidebar is sized in window points, which zoom scales.
    apply(window, backdrop, width * window.zoom(), dark);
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

// The main view's frame. Over the backdrop it lets it through as well, darker than the chrome round it in a dark
// theme and lighter in a light one, so the two stay apart.
pub fn frame(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    let share = match (active(), crate::palette::is_dark(cx)) {
        (false, _) => 1.,
        (true, true) => FRAME_DARK,
        (true, false) => FRAME_LIGHT,
    };
    behind_frame(cx).opacity(share)
}

const FRAME_DARK: f32 = 0.5;
const FRAME_LIGHT: f32 = 0.65;

// A card on the frame (the composer): over the backdrop an ink wash, since the frame is itself near white in a light
// theme; else the opaque step it always had.
pub fn on_frame(opaque: gpui_kit::Hsla, cx: &gpui_kit::App) -> gpui_kit::Hsla {
    match active() {
        true => crate::palette::field(cx),
        false => opaque,
    }
}

// The frame's colour laid solid, for a cutout ring on it: a clear ring would leave the mark lost on the picture.
pub fn behind_frame(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    use crate::palette::Level;
    let level = match (active(), crate::palette::is_dark(cx)) {
        (false, _) => Level::Page,
        (true, true) => Level::Rail,
        (true, false) => Level::Raised,
    };
    crate::palette::surface(level, cx)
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

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn supported() -> bool {
    false
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn apply(_: &mut gpui_kit::Window, _: Backdrop, _: f32, _: bool) {}

// The radius of the window's own corner in points, which the system draws and gpui can't read: macOS 26's, matched by
// eye, and Windows 11's. Windows 10's are square, as any Windows window's are while it fills the screen.
#[cfg(not(target_os = "windows"))]
pub fn window_corner(_: &gpui_kit::Window) -> f32 {
    16.
}

#[cfg(target_os = "windows")]
pub fn window_corner(window: &gpui_kit::Window) -> f32 {
    const WINDOWS_11: u32 = 22000;
    let square = build() < WINDOWS_11 || window.is_maximized() || window.is_fullscreen();
    if square { 0. } else { 8. }
}

// DWM's backdrops arrived in build 22621 (Windows 11 22H2), so the setting starts there too.
#[cfg(target_os = "windows")]
pub fn supported() -> bool {
    build() >= 22621
}

// Windows' build number, 0 if it won't say.
#[cfg(target_os = "windows")]
fn build() -> u32 {
    use std::sync::OnceLock;
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let mut version = windows::Win32::System::SystemInformation::OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<windows::Win32::System::SystemInformation::OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: a sized OSVERSIONINFOW for the call to fill.
        let status = unsafe { windows::Wdk::System::SystemServices::RtlGetVersion(&mut version) };
        if status.is_ok() { version.dwBuildNumber } else { 0 }
    })
}

// Sets the backdrop when it changes, and tints it for the app's theme rather than the system's: Mica
// drawn dark under a light theme would put a dark backdrop behind dark ink.
#[cfg(target_os = "windows")]
fn apply(window: &mut gpui_kit::Window, backdrop: Backdrop, _: f32, dark: bool) {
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

// AppKit's sidebar glass arrived in macOS 27; earlier, the sidebar item's background isn't the look.
#[cfg(target_os = "macos")]
pub fn supported() -> bool {
    // An off-screen capture has no desktop behind it, so the glass would draw as clear.
    !cfg!(feature = "shots") && objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 27
}

// AppKit's own sidebar: an NSSplitViewController under GPUI's view whose sidebar item spans the window, so the
// system draws its glass (tinted by the wallpaper and not the windows behind) under the headers and panels too,
// one surface as Mica is on Windows. Its minimum is the rail and channel list's width. Made on first use and taken
// out of the window while off: even hidden, it sends clicks on full screen's traffic lights to the content
// under them. One main window, so one split view.
#[cfg(target_os = "macos")]
fn apply(window: &mut gpui_kit::Window, backdrop: Backdrop, width: f32, _: bool) {
    let on = backdrop != Backdrop::None;
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSRect;
    use raw_window_handle::RawWindowHandle;
    #[derive(Clone, Copy)]
    struct Native {
        sidebar: *mut AnyObject,
        view: *mut AnyObject,
        content: *mut AnyObject,
        width: f32,
        on: bool,
    }
    thread_local! {
        static NATIVE: Cell<Option<Native>> = const { Cell::new(None) };
    }
    if let Some(mut native) = NATIVE.get() {
        if native.width != width {
            pin(native.sidebar, width);
            // Resizing the sidebar item lays out the title bar, which puts the traffic lights back where
            // AppKit keeps them; gpui only moves them again on its next window event, so they jumped
            // while the list was dragged. Lay out now and move them back in the same pass.
            // SAFETY: the split view made below, on the main thread.
            unsafe {
                let ns_window: *mut AnyObject = msg_send![native.content, window];
                let _: () = msg_send![ns_window, layoutIfNeeded];
            }
            window.set_traffic_light_position(crate::layout::traffic_lights(window.zoom()));
        }
        if native.on != on {
            attach(native.view, native.content, on);
        }
        (native.width, native.on) = (width, on);
        NATIVE.set(Some(native));
        return;
    }
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let ns_view = handle.ns_view.as_ptr() as *mut AnyObject;
    let class = |name: &std::ffi::CStr| AnyClass::get(name).expect("AppKit class");
    // SAFETY: AppKit calls on the main thread, where GPUI renders. The controller is never released: it
    // lives as long as the window, and holds its view while that is out of the window.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![ns_view, window];
        // GPUI's transparent background keeps its layer clear over the sidebar; an opaque window with the
        // system window colour behind it keeps other windows from showing through, leaving only the
        // wallpaper tint AppKit gives that colour.
        let backing: *mut AnyObject = msg_send![class(c"NSColor"), windowBackgroundColor];
        let _: () = msg_send![ns_window, setBackgroundColor: backing];
        let _: () = msg_send![ns_window, setOpaque: true];
        let content: *mut AnyObject = msg_send![ns_window, contentView];
        let bounds: NSRect = msg_send![content, bounds];
        let pane = |frame: NSRect| -> *mut AnyObject {
            let controller: *mut AnyObject = msg_send![class(c"NSViewController"), new];
            let view: *mut AnyObject = msg_send![class(c"NSView"), alloc];
            let view: *mut AnyObject = msg_send![view, initWithFrame: frame];
            let _: () = msg_send![controller, setView: view];
            controller
        };
        let split: *mut AnyObject = msg_send![class(c"NSSplitViewController"), new];
        let sidebar: *mut AnyObject = msg_send![class(c"NSSplitViewItem"), sidebarWithViewController: pane(bounds)];
        let _: () = msg_send![sidebar, setCanCollapse: false];
        let rest: *mut AnyObject = msg_send![class(c"NSSplitViewItem"), splitViewItemWithViewController: pane(bounds)];
        let _: () = msg_send![split, addSplitViewItem: sidebar];
        let _: () = msg_send![split, addSplitViewItem: rest];
        // The other pane held at nothing, so the sidebar's glass fills the window.
        let _: () = msg_send![rest, setMaximumThickness: 0f64];
        pin(sidebar, width);
        let view: *mut AnyObject = msg_send![split, view];
        let _: () = msg_send![view, setFrame: bounds];
        // NSViewWidthSizable | NSViewHeightSizable
        let _: () = msg_send![view, setAutoresizingMask: 2usize | 16usize];
        attach(view, content, on);
        NATIVE.set(Some(Native { sidebar, view, content, width, on }));
    }
}

// Puts the split view under GPUI's view, sized to the window, or takes it out. The controller keeps the
// view alive while it's out.
#[cfg(target_os = "macos")]
fn attach(view: *mut objc2::runtime::AnyObject, content: *mut objc2::runtime::AnyObject, on: bool) {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSRect;
    // SAFETY: the split view and the window's content view, on the main thread.
    unsafe {
        if !on {
            let _: () = msg_send![view, removeFromSuperview];
            return;
        }
        let bounds: NSRect = msg_send![content, bounds];
        let _: () = msg_send![view, setFrame: bounds];
        let nil: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![content, addSubview: view, positioned: -1isize, relativeTo: nil];
    }
}

// The sidebar item at least `width` and free to grow across the window; never pinned to the window's width,
// which would stop the window shrinking.
#[cfg(target_os = "macos")]
fn pin(item: *mut objc2::runtime::AnyObject, width: f32) {
    use objc2::msg_send;
    // NSSplitViewItemUnspecifiedDimension.
    const UNSPECIFIED: f64 = -1.;
    // SAFETY: a live NSSplitViewItem, on the main thread.
    unsafe {
        let _: () = msg_send![item, setMinimumThickness: width as f64];
        let _: () = msg_send![item, setMaximumThickness: UNSPECIFIED];
    }
}

// AppKit draws the glass, the traffic lights and the window's rim for the window's appearance, which follows the system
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

#[cfg(not(target_os = "macos"))]
pub fn system_reduces_transparency() -> bool {
    false
}

#[cfg(target_os = "macos")]
pub fn system_reduces_transparency() -> bool {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    // SAFETY: a read-only NSWorkspace property.
    unsafe {
        let class = AnyClass::get(c"NSWorkspace").expect("NSWorkspace");
        let workspace: *mut AnyObject = msg_send![class, sharedWorkspace];
        msg_send![workspace, accessibilityDisplayShouldReduceTransparency]
    }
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
