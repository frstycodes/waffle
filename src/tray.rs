// Windows: closing the window keeps Waffle running in the notification area, like Discord. The
// tray icon brings the window back (click or double-click); its menu offers Discord's items: Open, Mute,
// Deafen, Open Voice & Video Settings and Quit. Calls, Go Live and notifications carry on while the window is hidden.
use std::{
    cell::{Cell, RefCell},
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
const MARK_PX: u32 = 18;
// How much of its disc a mark's glyph fills.
const MARK_GLYPH: f32 = 0.7;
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
    // The picked app icon and the call's mark on it.
    static PNG: Cell<Option<&'static [u8]>> = const { Cell::new(None) };
    static MARK: Cell<Mark> = const { Cell::new(Mark::None) };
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
    window.on_window_should_close(cx, move |_, cx| {
        let stays = cx.try_global::<crate::restart::Main>().and_then(|m| m.0.upgrade()).is_none_or(|main| main.read(cx).prefs.close_to_tray);
        if !stays {
            TRAY.with(|t| t.borrow_mut().take());
            cx.quit();
            return true;
        }
        let to = if TRAY.with(|t| t.borrow().is_some()) { SW_HIDE } else { SW_MINIMIZE };
        if to == SW_HIDE {
            tell_once(cx);
        }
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
    let updates = MenuItem::new("Check for Updates…", true, None);
    let quit = MenuItem::new("Quit Waffle", true, None);
    let menu = Menu::new();
    let separators = [PredefinedMenuItem::separator(), PredefinedMenuItem::separator(), PredefinedMenuItem::separator()];
    if menu.append_items(&[&open, &separators[0], &mute, &deafen, &separators[1], &voice_settings, &updates, &separators[2], &quit]).is_err() {
        return;
    }
    let mut builder = TrayIconBuilder::new().with_tooltip("Waffle").with_menu(Box::new(menu)).with_menu_on_left_click(false);
    if let Some(icon) = icon(crate::settings::Prefs::load().app_icon.bytes(), Mark::None) {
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
    let updates_id = updates.id().clone();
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
                } else if event.id == updates_id {
                    show(hwnd);
                    cx.update(|cx| crate::app_keys::update_main(cx, crate::Waffle::check_for_updates));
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

// The first time closing the window leaves Waffle in the tray, it says so.
fn tell_once(cx: &mut App) {
    let Some(main) = cx.try_global::<crate::restart::Main>().and_then(|m| m.0.upgrade()) else { return };
    main.update(cx, |this, cx| {
        if !this.prefs.extras.tray_told {
            this.update_prefs(cx, |p| p.extras.tray_told = true);
            crate::notify::post("Waffle", "Waffle is still running, click to change settings", crate::notify::TRAY_SETTINGS.to_owned());
        }
    });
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
        crate::startup::deep_links::leave_for_running();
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
            let asked = unsafe {
                loaded |= IsWindowVisible(hwnd).as_bool();
                WaitForSingleObject(HANDLE(event as *mut _), 0) == WAIT_OBJECT_0
            };
            if asked {
                cx.background_executor().spawn(async { crate::startup::deep_links::collect() }).await;
                if loaded {
                    show(hwnd);
                }
            }
        }
    })
    // lint-allow(detached-task): polls for a second launch for the life of the process; there is no view to drop.
    .detach();
}

// Ticks and names Mute and Deafen by the call state, and marks the icon with it. A check item also flips itself when clicked; the toggle it sends lands on the same value.
pub fn set_call_state(state: crate::call_controls::CallState) {
    VOICE_ITEMS.with(|v| {
        if let Some((mute, deafen)) = v.borrow().as_ref() {
            mute.set_checked(state.muted);
            mute.set_text(state.mic_held.unwrap_or("Mute"));
            mute.set_enabled(state.mic_held.is_none());
            deafen.set_checked(state.deafened);
            deafen.set_text(crate::call_controls::deafen_label(state));
            deafen.set_enabled(!state.ears_held);
        }
    });
    let mark = Mark::of(state);
    if MARK.replace(mark) != mark {
        redraw_icon();
    }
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
pub fn set_icon(png: &'static [u8]) {
    PNG.set(Some(png));
    redraw_icon();
}

fn redraw_icon() {
    let png = PNG.get().unwrap_or_else(|| crate::settings::Prefs::load().app_icon.bytes());
    let Some(icon) = icon(png, MARK.get()) else { return };
    TRAY.with(|t| {
        if let Some(tray) = t.borrow().as_ref() {
            let _ = tray.set_icon(Some(icon));
        }
    });
}

// What the call puts on the icon's corner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mark {
    None,
    InCall,
    Muted,
    Deafened,
}

impl Mark {
    fn of(state: crate::call_controls::CallState) -> Self {
        match (state.in_call, state.deafened || state.ears_held, state.muted || state.mic_held.is_some()) {
            (false, ..) => Mark::None,
            (true, true, _) => Mark::Deafened,
            (true, false, true) => Mark::Muted,
            (true, false, false) => Mark::InCall,
        }
    }

    // The disc's colour and the glyph on it.
    fn look(self) -> Option<([u8; 3], crate::icons::Glyph)> {
        use crate::icons::Glyph;
        match self {
            Mark::None => None,
            Mark::InCall => Some((ONLINE, Glyph::Mic)),
            Mark::Muted => Some((OFF, Glyph::MicOff)),
            Mark::Deafened => Some((OFF, Glyph::HeadphonesOff)),
        }
    }
}

// lint-allow(raw-color): a Win32 icon is drawn outside gpui, so the palette's online green and danger red are RGB bytes
const ONLINE: [u8; 3] = [0x3e, 0xc8, 0x7d];
const OFF: [u8; 3] = [0xc2, 0x1f, 0x3a]; // lint-allow(raw-color): a Win32 icon is drawn outside gpui, so the palette's danger red is RGB bytes

// A white glyph on a disc over the picture's bottom right corner.
fn stamp(picture: &mut image::RgbaImage, mark: Mark) -> Option<()> {
    use resvg::tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
    let (rgb, glyph) = mark.look()?;
    let svg = glyph.svg().replace("currentColor", "white");
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut disc = Pixmap::new(MARK_PX, MARK_PX)?;
    let (middle, side) = (MARK_PX as f32 / 2., MARK_PX as f32 * MARK_GLYPH);
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(Color::from_rgba8(rgb[0], rgb[1], rgb[2], u8::MAX));
    disc.fill_path(&PathBuilder::from_circle(middle, middle, middle)?, &paint, FillRule::Winding, Transform::identity(), None);
    let (scale, inset) = (side / tree.size().width(), middle - side / 2.);
    resvg::render(&tree, Transform::from_translate(inset, inset).pre_scale(scale, scale), &mut disc.as_mut());
    let pixels = disc.pixels().iter().flat_map(|px| { let c = px.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    let at = i64::from(ICON_PX - MARK_PX);
    image::imageops::overlay(picture, &image::RgbaImage::from_raw(MARK_PX, MARK_PX, pixels)?, at, at);
    Some(())
}

// An app icon's 512px PNG scaled down for the notification area, with the call's mark on its corner.
fn icon(png: &[u8], mark: Mark) -> Option<Icon> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let mut small = image::imageops::resize(&image, ICON_PX, ICON_PX, image::imageops::FilterType::Lanczos3);
    let _ = stamp(&mut small, mark);
    Icon::from_rgba(small.into_raw(), ICON_PX, ICON_PX).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_app_icon_makes_a_tray_icon() {
        for (path, png) in crate::app_icon::BRAND_ICONS {
            assert!(super::icon(png, super::Mark::None).is_some(), "{path}");
        }
    }

    #[test]
    fn a_call_marks_the_icon() {
        let of = |muted, deafened| super::Mark::of(crate::call_controls::CallState { in_call: true, muted, deafened, ..Default::default() });
        assert_eq!([of(false, false), of(true, false), of(true, true)], [super::Mark::InCall, super::Mark::Muted, super::Mark::Deafened]);
        let mut picture = image::RgbaImage::new(super::ICON_PX, super::ICON_PX);
        assert!(super::stamp(&mut picture, super::Mark::Muted).is_some());
        assert_eq!(picture.get_pixel(0, 0).0[3], 0, "only the corner");
        assert!(picture.pixels().any(|p| p.0[3] == u8::MAX));
    }
}
