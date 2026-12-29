// WebView2 hosted without a window of its own: it draws into a native surface of the window's composition, below
// gpui's deferred draws, and takes the pointer gpui forwards. wry only knows the windowed kind, which covers
// everything gpui draws.
use std::{cell::Cell, rc::Rc, sync::mpsc};

use anyhow::{Context as _, Result, anyhow};
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Bounds, CursorStyle, DevicePixels, DispatchEventResult, Modifiers, MouseButton, NavigationDirection, Pixels, PlatformInput, Point, ScrollDelta, Window,
    WindowCompositionSurface,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{E_POINTER, E_UNEXPECTED, HWND, POINT, RECT},
        Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES, MAX_LOCALE_NAME},
        UI::{
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::{
                IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_NO, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_ACTION,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
            },
        },
    },
    core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR},
};

use super::{Page, Told, USER_AGENT};

// wry's own options: every web view sharing its data folder must be made with the same ones.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";
const IPC: &str = "Object.defineProperty(window, 'ipc', { value: Object.freeze({ postMessage: s => window.chrome.webview.postMessage(s) }) });";
// One notch of a wheel, in the units its messages carry, and the pixels a page scrolls for it.
const WHEEL_NOTCH: f32 = 120.;
const NOTCH_PIXELS: f32 = 100.;

pub(super) struct Hosted {
    page: ICoreWebView2,
    controller: ICoreWebView2Controller,
    composition: ICoreWebView2CompositionController,
    surface: WindowCompositionSurface,
    parent: HWND,
    // Device pixels to a pixel, for the pointer.
    scale: Rc<Cell<f32>>,
    told: UnboundedSender<Told>,
    // The press being delivered went to the page.
    pressed: Rc<Cell<bool>>,
    // The page has the keyboard.
    focused: Rc<Cell<bool>>,
    window: AnyWindowHandle,
    cx: AsyncApp,
}

impl Hosted {
    pub(super) fn open(page: &Page, told: UnboundedSender<Told>, window: &Window, cx: &App) -> Result<Self> {
        let parent = hwnd(window)?;
        // First, so a window that can't compose costs no browser.
        let surface = window.enable_window_composition()?.create_native_surface()?;
        let made = (|| {
            let composition = controller(&environment()?, parent)?;
            let controller: ICoreWebView2Controller = composition.cast()?;
            // SAFETY: a live controller, on the thread that made it.
            anyhow::Ok((unsafe { controller.CoreWebView2()? }, controller, composition))
        })();
        let (web, controller, composition) = made.inspect_err(|_| super::take_out(surface.id(), window.window_handle(), &cx.to_async()))?;
        let hosted = Self {
            page: web,
            controller,
            composition,
            surface,
            parent,
            scale: Rc::new(Cell::new(window.scale_factor())),
            told,
            pressed: Rc::default(),
            focused: Rc::default(),
            window: window.window_handle(),
            cx: cx.to_async(),
        };
        hosted.set_up()?;
        hosted.attach(window)?;
        hosted.load(page)?;
        Ok(hosted)
    }

    fn set_up(&self) -> Result<()> {
        let mut token = 0;
        // SAFETY: live WebView2 objects on their own thread; each handler lives as long as the web view.
        unsafe {
            self.controller.SetIsVisible(false)?;
            self.controller.cast::<ICoreWebView2Controller2>()?.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 0, G: 0, B: 0 })?;
            let settings = self.page.Settings()?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
            settings.cast::<ICoreWebView2Settings2>()?.SetUserAgent(&HSTRING::from(USER_AGENT))?;
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings5>() {
                settings.SetIsPinchZoomEnabled(false)?;
            }
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings6>() {
                settings.SetIsSwipeNavigationEnabled(false)?;
            }

            // A page opens no windows of its own, as with wry.
            self.page.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| match args {
                    Some(args) => args.SetHandled(true),
                    None => Ok(()),
                })),
                &mut token,
            )?;
            let (messages, told) = (self.told.clone(), self.told.clone());
            self.page.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut text = PWSTR::null();
                    args.TryGetWebMessageAsString(&mut text)?;
                    _ = messages.unbounded_send(Told::Message(take_pwstr(text)));
                    Ok(())
                })),
                &mut token,
            )?;
            self.composition.add_CursorChanged(
                &CursorChangedEventHandler::create(Box::new(move |composition, _| {
                    let Some(composition) = composition else { return Ok(()) };
                    let mut id = 0;
                    composition.cast::<ICoreWebView2CompositionController>()?.SystemCursorId(&mut id)?;
                    _ = told.unbounded_send(Told::Cursor(cursor(id)));
                    Ok(())
                })),
                &mut token,
            )?;
            let focused = self.focused.clone();
            self.controller.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    focused.set(true);
                    Ok(())
                })),
                &mut token,
            )?;
            let focused = self.focused.clone();
            self.controller.add_LostFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    focused.set(false);
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }

    // The page starts once its relay is in place: scripts are added in order with what's loaded after them.
    fn load(&self, page: &Page) -> Result<()> {
        let start = self.page.clone();
        let (html, text) = match page {
            Page::Html(html) => (true, HSTRING::from(html.as_str())),
            Page::Url(url) => (false, HSTRING::from(url.as_str())),
        };
        let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, _| {
            result?;
            // SAFETY: a live web view, on its own thread, as is the call below.
            unsafe { if html { start.NavigateToString(&text) } else { start.Navigate(&text) } }
        }));
        unsafe { self.page.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(IPC), &added)? };
        Ok(())
    }

    // Draws the page into its surface and has the surface's pointer events sent to it.
    fn attach(&self, window: &Window) -> Result<()> {
        let surface = self.surface.platform_surface()?;
        draw_into(&self.composition, surface.platform_handle()?)?;
        // A lost graphics device takes the surface's visual with it.
        let composition = self.composition.clone();
        surface.set_compositor_recreated_callback(Rc::new(move |visual| {
            // An error here would fail the window's own recovery: the page is lost, not the window.
            if let Err(error) = draw_into(&composition, visual) {
                eprintln!("activity frame: {error:#}");
            }
            Ok(())
        }))?;

        let (surface, controller, composition, scale) = (self.surface.clone(), self.controller.clone(), self.composition.clone(), self.scale.clone());
        let (told, pressed) = (self.told.clone(), self.pressed.clone());
        let mut held = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE;
        let mut over = false;
        window.enable_window_composition()?.on_input(self.surface.id(), move |event| {
            let on_page = !matches!(event, PlatformInput::MouseExited(_));
            if over != on_page {
                over = on_page;
                _ = told.unbounded_send(Told::Over(over));
            }
            if let Ok(place) = surface.platform_surface().map(|surface| surface.bounds()) {
                // SAFETY: live WebView2 objects on their own thread, as in every call below.
                unsafe {
                    if matches!(event, PlatformInput::MouseDown(_)) {
                        pressed.set(true);
                        _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                    }
                    if let Some(sent) = translate(event, place.origin, scale.get(), &mut held) {
                        _ = composition.SendMouseInput(sent.kind, sent.keys, sent.data as u32, sent.at);
                    }
                }
            }
            DispatchEventResult { propagate: true, default_prevented: false }
        })
    }

    pub(super) fn run(&self, script: &str) {
        let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        _ = unsafe { self.page.ExecuteScript(&HSTRING::from(script), &done) };
    }

    // The surface and the page both take the slot's place in the window: the page's own popups (a list, a
    // tooltip) are placed from its bounds.
    pub(super) fn place(&self, bounds: Bounds<Pixels>, scale: f32) {
        self.scale.set(scale);
        let bounds = bounds.to_device_pixels(scale);
        if let Ok(surface) = self.surface.platform_surface() {
            _ = surface.set_bounds(bounds);
        }
        let (left, top) = (bounds.origin.x.0, bounds.origin.y.0);
        let rect = RECT { left, top, right: left + bounds.size.width.0, bottom: top + bounds.size.height.0 };
        _ = unsafe { self.controller.SetBounds(rect) };
    }

    pub(super) fn set_visible(&self, visible: bool) {
        if !visible {
            self.blur();
        }
        if let Ok(surface) = self.surface.platform_surface() {
            _ = surface.set_visible(visible);
        }
        _ = unsafe { self.controller.SetIsVisible(visible) };
    }

    pub(super) fn press_begins(&self) {
        self.pressed.set(false);
    }

    pub(super) fn press_ends(&self) {
        if !self.pressed.get() {
            self.blur();
        }
    }

    // Gives the keyboard back to the window: a click elsewhere in it doesn't, the page being a child of it.
    pub(super) fn blur(&self) {
        if self.focused.get() {
            _ = unsafe { SetFocus(Some(self.parent)) };
        }
    }

    // The window moved on the screen, and what the page pops up moves with it.
    pub(super) fn window_moved(&self) {
        _ = unsafe { self.controller.NotifyParentWindowPositionChanged() };
    }

    pub(super) fn move_to(&mut self, window: &Window) -> Result<()> {
        let parent = hwnd(window)?;
        let surface = window.enable_window_composition()?.create_native_surface()?;
        self.blur();
        let left = std::mem::replace(&mut self.surface, surface);
        super::take_out(left.id(), self.window, &self.cx);
        self.window = window.window_handle();
        self.parent = parent;
        unsafe { self.controller.SetParentWindow(parent)? };
        self.attach(window)
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.blur();
        _ = unsafe { self.controller.Close() };
        super::take_out(self.surface.id(), self.window, &self.cx);
    }
}

fn hwnd(window: &Window) -> Result<HWND> {
    match HasWindowHandle::window_handle(window)?.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(HWND(handle.hwnd.get() as _)),
        _ => Err(anyhow!("not a Win32 window")),
    }
}

fn environment() -> Result<ICoreWebView2Environment> {
    let options = CoreWebView2EnvironmentOptions::default();
    let mut language = [0; MAX_LOCALE_NAME as usize];
    let (tx, rx) = mpsc::channel();
    let made = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, environment| {
        let made = result.and_then(|()| environment.ok_or_else(|| E_POINTER.into()));
        tx.send(made).map_err(|_| E_UNEXPECTED.into())
    }));
    // SAFETY: plain setters on options only this thread holds; WebView2 answers on this thread.
    unsafe {
        options.set_additional_browser_arguments(BROWSER_ARGS.into());
        options.set_are_browser_extensions_enabled(false);
        LCIDToLocaleName(GetUserDefaultUILanguage().into(), Some(&mut language), LOCALE_ALLOW_NEUTRAL_NAMES);
        options.set_language(String::from_utf16_lossy(&language));
        options.set_scroll_bar_style(COREWEBVIEW2_SCROLLBAR_STYLE_DEFAULT);
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), PCWSTR::null(), &ICoreWebView2EnvironmentOptions::from(options), &made)?;
    }
    wait_with_pump(rx)?.context("creating the WebView2 environment")
}

fn controller(environment: &ICoreWebView2Environment, parent: HWND) -> Result<ICoreWebView2CompositionController> {
    let (tx, rx) = mpsc::channel();
    let made = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, controller| {
        let made = result.and_then(|()| controller.ok_or_else(|| E_POINTER.into()));
        tx.send(made).map_err(|_| E_UNEXPECTED.into())
    }));
    // SAFETY: a live environment and window, on the thread that made both.
    unsafe { environment.cast::<ICoreWebView2Environment3>()?.CreateCoreWebView2CompositionController(parent, &made)? };
    wait_with_pump(rx)?.context("creating the WebView2 composition controller")
}

fn draw_into(composition: &ICoreWebView2CompositionController, visual: Box<dyn std::any::Any>) -> Result<()> {
    let visual = visual.downcast::<IUnknown>().map_err(|_| anyhow!("the surface is not a DirectComposition visual"))?;
    // SAFETY: a live controller and visual, on their own thread.
    unsafe { composition.SetRootVisualTarget(&*visual)? };
    Ok(())
}

struct Sent {
    kind: COREWEBVIEW2_MOUSE_EVENT_KIND,
    keys: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
    // A wheel's turn, or which side button.
    data: i32,
    at: POINT,
}

// A gpui pointer event as the window message it came from, placed in the page. `held` is the buttons down so far.
fn translate(event: &PlatformInput, origin: Point<DevicePixels>, scale: f32, held: &mut COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS) -> Option<Sent> {
    let at = |position: Point<Pixels>| POINT {
        x: (f32::from(position.x) * scale).round() as i32 - origin.x.0,
        y: (f32::from(position.y) * scale).round() as i32 - origin.y.0,
    };
    Some(match event {
        PlatformInput::MouseMove(e) => {
            // The release of a button let go outside the window, or while the game was hidden, never came.
            if e.pressed_button.is_none() {
                *held = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE;
            }
            Sent { kind: COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, keys: keys(*held, e.modifiers), data: 0, at: at(e.position) }
        }
        PlatformInput::MouseExited(_) => Sent { kind: COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE, keys: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE, data: 0, at: POINT::default() },
        PlatformInput::MouseDown(e) => {
            let button = button(e.button);
            held.0 |= button.key.0;
            // Windows sends the second press of a double click as one of its own.
            let kind = if e.click_count == 2 { button.double } else { button.down };
            Sent { kind, keys: keys(*held, e.modifiers), data: button.side, at: at(e.position) }
        }
        PlatformInput::MouseUp(e) => {
            let button = button(e.button);
            held.0 &= !button.key.0;
            Sent { kind: button.up, keys: keys(*held, e.modifiers), data: button.side, at: at(e.position) }
        }
        PlatformInput::Scroll(e) => {
            let (x, y) = notches(e.delta);
            // gpui turns a wheel with Shift held sideways, and so would the page: it's given the turn as it was.
            let sideways = y == 0. && !e.modifiers.shift;
            let (kind, turned) = match sideways {
                true => (COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL, -x),
                false => (COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL, if y == 0. { x } else { y }),
            };
            Sent { kind, keys: keys(*held, e.modifiers), data: (turned * WHEEL_NOTCH).round() as i32, at: at(e.position) }
        }
        _ => return None,
    })
}

fn keys(held: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS, modifiers: Modifiers) -> COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS {
    let mut keys = held;
    if modifiers.shift {
        keys.0 |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT.0;
    }
    if modifiers.control {
        keys.0 |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL.0;
    }
    keys
}

struct Button {
    key: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
    down: COREWEBVIEW2_MOUSE_EVENT_KIND,
    double: COREWEBVIEW2_MOUSE_EVENT_KIND,
    up: COREWEBVIEW2_MOUSE_EVENT_KIND,
    side: i32,
}

fn button(button: MouseButton) -> Button {
    let side = |key, side| Button {
        key,
        down: COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOWN,
        double: COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOUBLE_CLICK,
        up: COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_UP,
        side,
    };
    match button {
        MouseButton::Left => Button {
            key: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
            down: COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
            double: COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK,
            up: COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
            side: 0,
        },
        MouseButton::Right => Button {
            key: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_RIGHT_BUTTON,
            down: COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOWN,
            double: COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOUBLE_CLICK,
            up: COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_UP,
            side: 0,
        },
        MouseButton::Middle => Button {
            key: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_MIDDLE_BUTTON,
            down: COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOWN,
            double: COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOUBLE_CLICK,
            up: COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_UP,
            side: 0,
        },
        MouseButton::Navigate(NavigationDirection::Back) => side(COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_X_BUTTON1, 1),
        MouseButton::Navigate(NavigationDirection::Forward) => side(COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_X_BUTTON2, 2),
    }
}

// How many notches the wheel turned, undoing the lines per notch gpui multiplied in.
fn notches(delta: ScrollDelta) -> (f32, f32) {
    match delta {
        ScrollDelta::Lines(lines) => (lines.x / per_notch(SPI_GETWHEELSCROLLCHARS), lines.y / per_notch(SPI_GETWHEELSCROLLLINES)),
        ScrollDelta::Pages(pages) => (pages.x, pages.y),
        ScrollDelta::Pixels(pixels) => (f32::from(pixels.x) / NOTCH_PIXELS, f32::from(pixels.y) / NOTCH_PIXELS),
    }
}

fn per_notch(setting: SYSTEM_PARAMETERS_INFO_ACTION) -> f32 {
    let mut lines = 3u32;
    // SAFETY: the setting fills one u32.
    _ = unsafe { SystemParametersInfoW(setting, 0, Some((&raw mut lines).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    lines.max(1) as f32
}

// The page's cursor by its system id; one of its own drawing, or none, shows as the arrow.
fn cursor(id: u32) -> CursorStyle {
    let is = |cursor: PCWSTR| cursor.0 as usize == id as usize;
    match () {
        () if is(IDC_HAND) => CursorStyle::PointingHand,
        () if is(IDC_IBEAM) => CursorStyle::IBeam,
        () if is(IDC_CROSS) => CursorStyle::Crosshair,
        () if is(IDC_NO) => CursorStyle::OperationNotAllowed,
        () if is(IDC_SIZEWE) => CursorStyle::ResizeLeftRight,
        () if is(IDC_SIZENS) => CursorStyle::ResizeUpDown,
        () if is(IDC_SIZENWSE) => CursorStyle::ResizeUpLeftDownRight,
        () if is(IDC_SIZENESW) => CursorStyle::ResizeUpRightDownLeft,
        () => CursorStyle::Arrow,
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{MouseDownEvent, MouseUpEvent, point};

    use super::*;

    #[test]
    fn a_press_lands_in_the_page_and_holds_its_button() {
        let mut held = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE;
        let origin = point(DevicePixels(30), DevicePixels(60));
        let position = point(DevicePixels(40), DevicePixels(50)).map(|at| gpui_kit::px(at.0 as f32));
        let down = PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() });
        let sent = translate(&down, origin, 1.5, &mut held).unwrap();
        assert_eq!((sent.at.x, sent.at.y, sent.kind, sent.keys), (30, 15, COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON));
        let up = PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, ..Default::default() });
        assert_eq!(translate(&up, origin, 1.5, &mut held).unwrap().keys, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE);
    }
}
