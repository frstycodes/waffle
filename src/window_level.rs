//! Keeps one of Waffle's windows above every app, or lets it sit among them again (Discord's "Stay On Top").
use gpui_kit::Window;

#[cfg(target_os = "macos")]
pub fn set_on_top(window: &Window, on: bool) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // NSNormalWindowLevel and NSFloatingWindowLevel.
    let level: isize = if on { 3 } else { 0 };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let view = handle.ns_view.as_ptr() as *mut AnyObject;
    // SAFETY: gpui's live content view, on the main thread; its window outlives this call.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if !ns_window.is_null() {
            let _: () = msg_send![ns_window, setLevel: level];
        }
    }
}

// Not verified: written against the Win32 docs, not run on Windows.
#[cfg(target_os = "windows")]
pub fn set_on_top(window: &Window, on: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos},
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: the window's own handle, on the thread that owns it.
    let _ = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn set_on_top(_: &Window, _: bool) {}
