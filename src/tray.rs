// Windows: closing the window keeps Waffle running in the notification area, like Discord. The
// tray icon brings the window back (click or double-click); its menu offers Discord's items: Open, Mute,
// Deafen, Open Voice & Video Settings and Quit. Calls, Go Live and notifications carry on while the window is hidden.
use std::{
    cell::RefCell,
    path::Path,
    sync::OnceLock,
    time::{Duration, Instant},
};

use gpui_kit::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, IsIconic, IsWindowVisible, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow},
    },
    core::HSTRING,
};

const ICON_PX: u32 = 32;
// Tray and menu events arrive on channels; checked this often on the main thread.
const POLL: Duration = Duration::from_millis(120);

// The running Waffle's activation event, as a raw handle (HANDLE isn't Sync).
static ACTIVATE: OnceLock<usize> = OnceLock::new();
// Set by Setup, before it replaces or removes this copy.
static QUIT: OnceLock<usize> = OnceLock::new();
// How long Setup waits for the running Waffle to quit.
const QUIT_WAIT: Duration = Duration::from_secs(5);

thread_local! {
    // The tray icon lives as long as the app; it must stay on the UI thread that created it.
    static TRAY: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    // Mute and Deafen, ticked to follow the call state (call_controls.rs).
    static VOICE_ITEMS: RefCell<Option<(CheckMenuItem, CheckMenuItem)>> = const { RefCell::new(None) };
}

pub fn install(window: &mut Window, cx: &mut App) {
    let Some(hwnd) = hwnd(window) else { return };
    crate::app_icon::attach_window(hwnd);
    crate::presence::watch(hwnd);
    crate::thumbbar::install(hwnd, cx);
    watch_activation(hwnd, cx);
    // Registered before the tray is built: with no close handler gpui lets Windows destroy the window,
    // and closing the last window quits. The close button, Alt+F4 and the taskbar's Close all ask
    // here; Waffle hides to the tray, or minimizes when there is no tray icon to bring it back from.
    window.on_window_should_close(cx, move |_, _| {
        let to = if TRAY.with(|t| t.borrow().is_some()) { SW_HIDE } else { SW_MINIMIZE };
        // SAFETY: `hwnd` is this window's handle, valid while the window exists (it isn't closed here).
        unsafe {
            let _ = ShowWindow(hwnd, to);
        }
        false
    });

    let open = MenuItem::new("Open Waffle", true, None);
    let mute = CheckMenuItem::new("Mute", true, false, None);
    let deafen = CheckMenuItem::new("Deafen", true, false, None);
    let voice_settings = MenuItem::new("Open Voice & Video Settings", true, None);
    let quit = MenuItem::new("Quit Waffle", true, None);
    let menu = Menu::new();
    let separators = [PredefinedMenuItem::separator(), PredefinedMenuItem::separator(), PredefinedMenuItem::separator()];
    if menu.append_items(&[&open, &separators[0], &mute, &deafen, &separators[1], &voice_settings, &separators[2], &quit]).is_err() {
        return;
    }
    let mut builder = TrayIconBuilder::new().with_tooltip("Waffle").with_menu(Box::new(menu)).with_menu_on_left_click(false);
    if let Some(icon) = icon(crate::settings::Prefs::load().app_icon.bytes()) {
        builder = builder.with_icon(icon);
    }
    let tray = match builder.build() {
        Ok(tray) => tray,
        Err(e) => return eprintln!("tray: {e}"),
    };
    TRAY.with(|t| *t.borrow_mut() = Some(tray));
    // Dropping the icon removes it; left to process exit, a dead icon stays until hovered.
    cx.on_app_quit(|_| {
        TRAY.with(|t| t.borrow_mut().take());
        async {}
    })
    // lint-allow(detached-task): an app-quit subscription, with no view to drop; it lives as long as the process.
    .detach();

    let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
    let (mute_id, deafen_id, voice_settings_id) = (mute.id().clone(), deafen.id().clone(), voice_settings.id().clone());
    VOICE_ITEMS.with(|v| *v.borrow_mut() = Some((mute, deafen)));
    let handle = Window::window_handle(window);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                let activate = matches!(
                    event,
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                );
                if activate {
                    show(hwnd);
                }
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == open_id {
                    show(hwnd);
                } else if event.id == mute_id {
                    cx.update(|cx| crate::call_controls::act(cx, crate::Waffle::toggle_mute));
                } else if event.id == deafen_id {
                    cx.update(|cx| crate::call_controls::act(cx, crate::Waffle::toggle_deafen));
                } else if event.id == voice_settings_id {
                    show(hwnd);
                    cx.update(|cx| open_voice_settings(handle, cx));
                } else if event.id == quit_id {
                    TRAY.with(|t| t.borrow_mut().take());
                    cx.update(|cx| cx.quit());
                    return;
                }
            }
        }
    })
    // lint-allow(detached-task): polls the tray for the life of the process and ends on Quit; there is no view to drop.
    .detach();
}

// One Waffle per executable: a second launch (the taskbar pin while Waffle sits in the tray) signals
// the running one to show its window, then exits. Keyed by the exe path, so a dev build runs beside
// the installed one. Returns false when another Waffle took the hand-off. The event dies with the
// process, and gpui's restart relaunches only after exit, so a restart is never turned away.
pub fn claim_single_instance() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    // SAFETY: plain Win32 calls; the handle is kept for the life of the process.
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, &event_name("Activate", &exe)) else { return true };
        if GetLastError() != ERROR_ALREADY_EXISTS {
            ACTIVATE.get_or_init(|| event.0 as usize);
            if let Ok(quit) = CreateEventW(None, false, false, &event_name("Quit", &exe)) {
                QUIT.get_or_init(|| quit.0 as usize);
            }
            return true;
        }
        // The running Waffle may only take the foreground if the launching process allows it.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetEvent(event);
    }
    false
}

fn event_name(what: &str, exe: &Path) -> HSTRING {
    HSTRING::from(format!("Local\\Waffle.{what}.{}", exe.to_string_lossy().to_lowercase().replace('\\', "/")))
}

// Asks the Waffle running from `exe` to quit and waits for it. False if it is still running, as a version
// from before it could be asked always is.
pub(crate) fn quit_running(exe: &Path) -> bool {
    let open = |what| {
        // SAFETY: opens an existing event by name; each handle is closed below, or it would keep the event alive.
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &event_name(what, exe)) }.ok()
    };
    let running = || open("Activate").is_some_and(|event| unsafe { CloseHandle(event) }.is_ok());
    if !running() {
        return true;
    }
    let Some(quit) = open("Quit") else { return false };
    // SAFETY: the handle opened above, closed once.
    unsafe {
        let _ = SetEvent(quit);
        let _ = CloseHandle(quit);
    }
    let asked = Instant::now();
    while running() {
        if asked.elapsed() > QUIT_WAIT {
            return false;
        }
        std::thread::sleep(POLL);
    }
    true
}

fn watch_activation(hwnd: HWND, cx: &mut App) {
    let Some(&event) = ACTIVATE.get() else { return };
    cx.spawn(async move |cx| {
        // Until the splash brings the main window forward it loads hidden behind it, and showing it
        // early would put a half-loaded window on screen; the splash is already in view then.
        let mut loaded = false;
        loop {
            cx.background_executor().timer(POLL).await;
            // SAFETY: the event handle stays open for the life of the process.
            if QUIT.get().is_some_and(|&quit| unsafe { WaitForSingleObject(HANDLE(quit as *mut _), 0) } == WAIT_OBJECT_0) {
                cx.update(|cx| cx.quit());
                return;
            }
            // SAFETY: our own window, and the event handle stays open for the life of the process.
            unsafe {
                loaded |= IsWindowVisible(hwnd).as_bool();
                if WaitForSingleObject(HANDLE(event as *mut _), 0) == WAIT_OBJECT_0 && loaded {
                    show(hwnd);
                }
            }
        }
    })
    // lint-allow(detached-task): polls for a second launch for the life of the process; there is no view to drop.
    .detach();
}

// Ticks Mute and Deafen to the call state. A check item also flips itself when clicked; the toggle it sends lands on the same value.
pub fn set_call_state(state: crate::call_controls::CallState) {
    VOICE_ITEMS.with(|v| {
        if let Some((mute, deafen)) = v.borrow().as_ref() {
            mute.set_checked(state.muted);
            deafen.set_checked(state.deafened);
        }
    });
}

fn open_voice_settings(handle: gpui_kit::AnyWindowHandle, cx: &mut App) {
    let Some(main) = cx.try_global::<crate::restart::Main>().and_then(|m| m.0.upgrade()) else { return };
    if main.read(cx).me.is_none() {
        return;
    }
    handle
        .update(cx, |_, window, cx| main.update(cx, |this, cx| this.open_settings(crate::settings::Page::VoiceVideo, window, cx)))
        .ok();
}

pub(crate) fn show(hwnd: HWND) {
    // SAFETY: plain Win32 calls on our own top-level window.
    unsafe {
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(crate) fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut std::ffi::c_void)),
        _ => None,
    }
}

// Shows `png` (an app icon, see app_icon.rs) in the tray, when the icon is picked in Settings.
pub fn set_icon(png: &[u8]) {
    let Some(icon) = icon(png) else { return };
    TRAY.with(|t| {
        if let Some(tray) = t.borrow().as_ref() {
            let _ = tray.set_icon(Some(icon));
        }
    });
}

// An app icon's 512px PNG scaled down for the notification area.
fn icon(png: &[u8]) -> Option<Icon> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let small = image::imageops::resize(&image, ICON_PX, ICON_PX, image::imageops::FilterType::Lanczos3);
    Icon::from_rgba(small.into_raw(), ICON_PX, ICON_PX).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_app_icon_makes_a_tray_icon() {
        for (path, png) in crate::app_icon::BRAND_ICONS {
            assert!(super::icon(png).is_some(), "{path}");
        }
    }
}
