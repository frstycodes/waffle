// The overlay window lets the pointer through to the game while it's locked, and takes it while open.
use gpui_kit::Window;

#[cfg(target_os = "macos")]
pub fn pass_pointer(window: &Window, through: bool) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let view = handle.ns_view.as_ptr() as *mut AnyObject;
    // SAFETY: gpui's live content view, on the main thread; its window outlives this call.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if !ns_window.is_null() {
            let _: () = msg_send![ns_window, setIgnoresMouseEvents: through];
        }
    }
}

// Not verified: WS_EX_TRANSPARENT needs WS_EX_LAYERED to pass clicks through, and whether gpui's composited
// swap chain still draws on a layered window wasn't run on Windows.
#[cfg(target_os = "windows")]
pub fn pass_pointer(window: &Window, through: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_TRANSPARENT},
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    let flags = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
    // SAFETY: the window's own handle, on the thread that owns it.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if through { style | flags } else { style & !flags };
        if next != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn pass_pointer(_: &Window, _: bool) {}

// Hands the keyboard back to the game. The overlay is a non-activating panel, so the game stays the active app;
// ordering the panel out and back in drops its key status without raising Waffle.
#[cfg(target_os = "macos")]
pub fn release_keyboard(window: &Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let view = handle.ns_view.as_ptr() as *mut AnyObject;
    // SAFETY: gpui's live content view, on the main thread; its window outlives this call.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if !ns_window.is_null() {
            let _: () = msg_send![ns_window, orderOut: std::ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![ns_window, orderFrontRegardless];
        }
    }
}

// The window that had the keyboard when the overlay took it.
#[cfg(target_os = "windows")]
static HAD_KEYBOARD: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Call before the overlay takes the keyboard: notes whose it was, for `release_keyboard`.
#[cfg(target_os = "windows")]
pub fn note_keyboard() {
    // SAFETY: a plain query.
    let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    HAD_KEYBOARD.store(front.0 as isize, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(not(target_os = "windows"))]
pub fn note_keyboard() {}

#[cfg(target_os = "windows")]
pub fn release_keyboard(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let had = HAD_KEYBOARD.swap(0, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: a window that has closed since is refused. Asked only while the overlay is in front, so clicking
    // another app to leave it isn't undone.
    unsafe {
        if had != 0 && GetForegroundWindow().0 as isize == handle.hwnd.get() {
            _ = SetForegroundWindow(HWND(had as *mut _));
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn release_keyboard(_: &Window) {}

// Puts the overlay back above a borderless game that took the top of the stack when it was focused, without
// taking focus itself.
#[cfg(target_os = "windows")]
pub fn raise(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos},
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    // SAFETY: the window's own handle, on the thread that owns it.
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

#[cfg(not(target_os = "windows"))]
pub fn raise(_: &Window) {}

// A game in exclusive full screen owns the display: no window, this one included, draws over it. Windows says
// so as the "running Direct3D full screen" notification state.
#[cfg(target_os = "windows")]
pub fn exclusive_fullscreen() -> bool {
    use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    // SAFETY: a plain query with no arguments.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

#[cfg(not(target_os = "windows"))]
pub fn exclusive_fullscreen() -> bool {
    false
}
