// Minimize, maximize and close for Windows: 46 wide and the header line's full height, flush right, so
// their glyphs centre on the header and the window's top right corner is Close when maximized.
// The title bar is drawn by the app (`appears_transparent`), and unlike macOS, Windows then shows no
// caption buttons of its own. Each button is tagged with its WindowControlArea, so Windows does the
// hit-testing: clicks, Snap Layouts on maximize hover, and the close button all behave like native
// ones. Nothing is drawn on other platforms.
use std::cell::Cell;

use gpui_kit::{component::Icon, AnyElement, App, Hsla, Window, WindowControlArea, prelude::*, px};

use crate::{icons::Glyph, layout::HEADER_HEIGHT, palette, ui};

// Windows' own caption glyphs, which stay as Windows draws them.
const MINIMIZE: &[u8] = include_bytes!("../assets/icons/window/minimize.svg");
const MAXIMIZE: &[u8] = include_bytes!("../assets/icons/window/maximize.svg");
const RESTORE: &[u8] = include_bytes!("../assets/icons/window/restore.svg");
const BUTTON_WIDTH: f32 = 46.;
/// Room the controls take at the right of the header line.
pub const WIDTH: f32 = width(cfg!(target_os = "windows"));

const fn width(windows: bool) -> f32 {
    if windows { BUTTON_WIDTH * 3. } else { 0. }
}

pub fn render(window: &Window, cx: &App) -> Option<AnyElement> {
    if !cfg!(target_os = "windows") || HELD.get() {
        return None;
    }
    let (muted, strong, hover) = (palette::muted(cx), palette::strong(cx), palette::hover(cx));
    let button = |id: &'static str, icon: Icon, area: WindowControlArea, hover_bg: Hsla, hover_fg: Hsla| {
        ui::row()
            .id(id)
            .w(px(BUTTON_WIDTH))
            .h_full()
            .justify_center()
            .text_color(muted)
            .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
            .active(move |s| s.bg(hover_bg.opacity(0.85)).text_color(hover_fg))
            // gpui answers Windows' hit test with the first registered control area under the
            // cursor, and the title bar's Drag area (the whole window on the login screen) is
            // registered first. Blocking the mouse hides those from the hit test under the button.
            .occlude()
            .window_control_area(area)
            .child(icon.size(ui::ICON_MD))
    };
    let maximize = if window.is_maximized() { RESTORE } else { MAXIMIZE };
    Some(
        ui::row().items_stretch()
            .absolute()
            .top_0()
            .right_0()
            .h(px(HEADER_HEIGHT))
            .child(button("window-minimize", Icon::default().data(MINIMIZE), WindowControlArea::Min, hover, strong))
            .child(button("window-maximize", Icon::default().data(maximize), WindowControlArea::Max, hover, strong))
            .child(button("window-close", Icon::new(Glyph::X), WindowControlArea::Close, palette::window_close_hover(), gpui_kit::white()))
            .into_any_element(),
    )
}

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
}

/// Holds the window while the first launch's intro plays, which is staged for one size: no traffic lights or caption
/// buttons, no resizing, zooming or full screen. They come back with the first page. Told every frame, so it only speaks
/// to the system when the answer changes. The window still moves, and ⌘Q or Alt+F4 still closes it.
pub fn hold(window: &Window, held: bool) {
    if HELD.replace(held) != held {
        set_held(window, held);
    }
}

#[cfg(target_os = "macos")]
fn set_held(window: &Window, held: bool) {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSSize;
    // NSWindowStyleMaskResizable; NSWindowCloseButton, NSWindowMiniaturizeButton and NSWindowZoomButton.
    const RESIZABLE: usize = 1 << 3;
    const LIGHTS: std::ops::RangeInclusive<usize> = 0..=2;
    // AppKit's own largest window, which is what one starts with.
    const NO_LIMIT: f64 = f32::MAX as f64;
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else { return };
    let raw_window_handle::RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let ns_view = handle.ns_view.as_ptr() as *mut AnyObject;
    let size = window.viewport_size();
    // A double click on the window's drag area zooms it whatever its style says, so its size has a ceiling too.
    let ceiling = if held { NSSize::new(f64::from(size.width) * f64::from(window.zoom()), f64::from(size.height) * f64::from(window.zoom())) } else { NSSize::new(NO_LIMIT, NO_LIMIT) };
    // SAFETY: AppKit calls on the main thread, where GPUI renders; messages to a nil window or button do nothing.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![ns_view, window];
        let style: usize = msg_send![ns_window, styleMask];
        let _: () = msg_send![ns_window, setStyleMask: if held { style & !RESIZABLE } else { style | RESIZABLE }];
        let _: () = msg_send![ns_window, setContentMaxSize: ceiling];
        for light in LIGHTS {
            let button: *mut AnyObject = msg_send![ns_window, standardWindowButton: light];
            let _: () = msg_send![button, setHidden: held];
            if held {
                let _: () = msg_send![button, setAlphaValue: 0f64];
            } else {
                let animator: *mut AnyObject = msg_send![button, animator];
                let _: () = msg_send![animator, setAlphaValue: 1f64];
            }
        }
    }
    window.set_traffic_light_position(crate::layout::traffic_lights(window.zoom()));
}

#[cfg(target_os = "windows")]
fn set_held(window: &Window, held: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_MAXIMIZEBOX, WS_THICKFRAME,
    };
    let Some(hwnd) = crate::tray::hwnd(window) else { return };
    let sizing = (WS_THICKFRAME | WS_MAXIMIZEBOX).0 as isize;
    // SAFETY: plain Win32 calls on our own top-level window, on the thread that owns it.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, if held { style & !sizing } else { style | sizing });
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn set_held(_: &Window, _: bool) {}

#[cfg(test)]
mod tests {
    #[test]
    fn caption_room_is_three_buttons_on_windows_only() {
        assert_eq!(super::width(true), 138.);
        assert_eq!(super::width(false), 0.);
    }
}
