// An activity's frame: Discord's embedded app (https://<app>.discordsays.com) in a native webview over its
// tile, and the client's half of the Embedded App SDK's postMessage RPC. The webview loads a host page with an
// opaque origin ("null", which the SDK accepts) that frames the app and relays its messages here.
//
// The webview sits in a gpui-fast composition surface: above the app, below its deferred draws, so tooltips,
// menus, popovers and dialogs draw over the game. Where the window can't compose it covers the window, and hides
// while something else needs its spot.
use std::collections::HashSet;

use futures::{StreamExt, channel::mpsc};
use gpui_kit::{AnyWindowHandle, Bounds, Context, EventEmitter, IntoElement, ParentElement, Pixels, Render, Styled, Task, Window, canvas, div};
use serde_json::{Value, json};

#[cfg(target_os = "windows")]
mod hosted;

// The SDK's opcodes.
const HANDSHAKE: u64 = 0;
const FRAME: u64 = 1;
const CLOSE: u64 = 2;
// RPC close code for a handshake from a frame we didn't open.
const CLOSE_UNSUPPORTED: u64 = 4000;
const ACTIVITY_HOST: &str = "discordsays.com";
// How long the slot must hold its size before the page is laid out at it, when no column drag says when the
// resize ends (the window resized).
#[cfg(target_os = "macos")]
const RESIZE_SETTLE: std::time::Duration = std::time::Duration::from_millis(150);
// Some activities check for a browser they know; WKWebView's own agent names none.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

// What the webview shows.
enum Page {
    Html(String),
    Url(String),
}

// What the webview says back.
enum Told {
    Message(String),
    // The cursor the page wants, where gpui sets it, and whether the pointer is on the page.
    #[cfg(target_os = "windows")]
    Cursor(gpui_kit::CursorStyle),
    #[cfg(target_os = "windows")]
    Over(bool),
}

pub enum FrameEvent {
    // A command for the app to answer (AUTHORIZE, GET_CHANNEL …), answered with `ActivityFrame::reply`.
    Command { nonce: Value, cmd: String, args: Value },
    // The app closed itself (the SDK's close), with its own words.
    Closed { message: String },
}

pub struct ActivityFrame {
    pub app_id: String,
    webview: Option<wry::WebView>,
    frame_id: String,
    // The window its page is in. Two can draw the call's stage for a moment; only this one shows and places it.
    window: AnyWindowHandle,
    shown: bool,
    // Where it was last put, and at how many device pixels to a pixel.
    placed: Option<(Bounds<Pixels>, f32)>,
    // The app's SDK has shaken hands: it loaded.
    pub connected: bool,
    // What you've let the app do, from the sign-in it last proved; empty until it has.
    pub scopes: HashSet<String>,
    // Events the app subscribed to; only those are dispatched to it.
    subscriptions: HashSet<String>,
    #[cfg(target_os = "macos")]
    composed: Option<compose::Composed>,
    // The page drawn in the window's composition; `webview` stands in for it where that fails.
    #[cfg(target_os = "windows")]
    hosted: Option<hosted::Hosted>,
    #[cfg(target_os = "windows")]
    cursor: gpui_kit::CursorStyle,
    #[cfg(target_os = "windows")]
    over: bool,
    #[cfg(target_os = "windows")]
    _moved: gpui_kit::Subscription,
    // The slot is changing size; the page is scaled to it until the resize ends, then laid out once.
    resizing: bool,
    // A column drag is on: the resize ends when it does, not at a pause.
    held: bool,
    _settle: Option<Task<()>>,
    _inbox: Task<()>,
}

impl EventEmitter<FrameEvent> for ActivityFrame {}

impl ActivityFrame {
    // `params` are the instance's query parameters (instance_id, location_id, the proxy ticket …).
    pub fn new(app_id: String, params: Vec<(&'static str, String)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame_id = format!("{:032x}", rand::random::<u128>());
        let base = format!("https://{app_id}.{ACTIVITY_HOST}/");
        let query = params.into_iter().chain([("frame_id", frame_id.clone()), ("platform", "desktop".into())]);
        let url = reqwest::Url::parse_with_params(&base, query).map(String::from).unwrap_or(base);
        Self::open(app_id, frame_id, Page::Html(host_page(&url)), window, cx)
    }

    // A frame on any page, for the demo scenes: nothing on the other end speaks the SDK.
    pub fn demo(url: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::open("demo".into(), String::new(), Page::Url(url.to_owned()), window, cx)
    }

    fn open(app_id: String, frame_id: String, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = mpsc::unbounded::<Told>();
        #[cfg(target_os = "windows")]
        let hosted = hosted::Hosted::open(&page, tx.clone(), window, cx)
            .map_err(|error| eprintln!("activity frame: no composition, the game covers overlays: {error:#}"))
            .ok();
        #[cfg(target_os = "windows")]
        let webview = hosted.is_none().then(|| covering(page, tx, window)).flatten();
        #[cfg(not(target_os = "windows"))]
        let webview = covering(page, tx, window);
        #[cfg(target_os = "macos")]
        let composed = webview.as_ref().and_then(|webview| compose::attach(webview, window, cx));
        let inbox = cx.spawn(async move |this, cx| {
            while let Some(told) = rx.next().await {
                if this.update(cx, |frame, cx| frame.hear(told, cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            app_id,
            webview,
            frame_id,
            window: window.window_handle(),
            connected: false,
            scopes: HashSet::new(),
            shown: false,
            placed: None,
            subscriptions: HashSet::new(),
            #[cfg(target_os = "macos")]
            composed,
            #[cfg(target_os = "windows")]
            hosted,
            #[cfg(target_os = "windows")]
            cursor: gpui_kit::CursorStyle::Arrow,
            #[cfg(target_os = "windows")]
            over: false,
            #[cfg(target_os = "windows")]
            _moved: Self::follow(window, cx),
            resizing: false,
            held: false,
            _settle: None,
            _inbox: inbox,
        }
    }

    pub fn window(&self) -> AnyWindowHandle {
        self.window
    }

    pub fn failed(&self) -> bool {
        #[cfg(target_os = "windows")]
        if self.hosted.is_some() {
            return false;
        }
        self.webview.is_none()
    }

    // Whether gpui draws its overlays over the game; without it the webview covers them, and must hide.
    pub fn composed(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.composed.is_some();
        #[cfg(target_os = "windows")]
        return self.hosted.is_some();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        false
    }

    #[cfg(target_os = "windows")]
    fn follow(window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::Subscription {
        cx.observe_window_bounds(window, |frame, _, _| {
            if let Some(hosted) = &frame.hosted {
                hosted.window_moved();
            }
        })
    }

    fn hear(&mut self, told: Told, cx: &mut Context<Self>) {
        match told {
            Told::Message(text) => self.receive(&text, cx),
            #[cfg(target_os = "windows")]
            Told::Cursor(cursor) => {
                if self.cursor != cursor {
                    self.cursor = cursor;
                    cx.notify();
                }
            }
            #[cfg(target_os = "windows")]
            Told::Over(over) => {
                if self.over != over {
                    self.over = over;
                    cx.notify();
                }
            }
        }
    }

    pub fn set_shown(&mut self, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            self.apply_visibility();
        }
    }

    pub fn reply(&self, nonce: Value, cmd: &str, result: Result<Value, (u32, String)>) {
        let payload = match result {
            Ok(data) => json!({ "cmd": cmd, "evt": null, "nonce": nonce, "data": data }),
            Err((code, message)) => json!({ "cmd": cmd, "evt": "ERROR", "nonce": nonce, "data": { "code": code, "message": message } }),
        };
        self.send(json!([FRAME, payload]));
    }

    pub fn dispatch(&self, evt: &str, data: Value) {
        if self.subscriptions.contains(evt) {
            self.send(json!([FRAME, { "cmd": "DISPATCH", "evt": evt, "nonce": null, "data": data }]));
        }
    }

    fn receive(&mut self, text: &str, cx: &mut Context<Self>) {
        let Ok(Value::Array(message)) = serde_json::from_str::<Value>(text) else { return };
        let (Some(op), Some(payload)) = (message.first().and_then(Value::as_u64), message.get(1)) else { return };
        match op {
            HANDSHAKE => self.handshake(payload),
            FRAME => self.command(payload, cx),
            CLOSE => cx.emit(FrameEvent::Closed { message: payload["message"].as_str().unwrap_or_default().to_owned() }),
            _ => {}
        }
    }

    // What gpui's own hitboxes can't do for the page, its surface being in front of them: shows its cursor, and
    // gives the window its keyboard back on a press the page didn't get.
    #[cfg(target_os = "windows")]
    fn pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, cursor) = (cx.weak_entity(), self.over.then_some(self.cursor));
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if let Some(cursor) = cursor {
                    window.set_window_cursor_style(cursor);
                }
                window.on_mouse_event(move |_: &gpui_kit::MouseDownEvent, phase, _, cx| {
                    if phase != gpui_kit::DispatchPhase::Capture {
                        return;
                    }
                    // Settled once the press has been delivered: the page hears of its own after this.
                    _ = this.update(cx, |frame, _| frame.hosted.as_ref().map(hosted::Hosted::press_begins));
                    let this = this.clone();
                    cx.defer(move |cx| _ = this.update(cx, |frame, _| frame.hosted.as_ref().map(hosted::Hosted::press_ends)));
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn handshake(&mut self, payload: &Value) {
        if payload["frame_id"].as_str() != Some(self.frame_id.as_str()) || payload["client_id"].as_str() != Some(self.app_id.as_str()) {
            return self.send(json!([CLOSE, { "code": CLOSE_UNSUPPORTED, "message": "Unrecognized frame" }]));
        }
        self.connected = true;
        let config = json!({ "cdn_host": "cdn.discordapp.com", "api_endpoint": "//discord.com/api", "environment": "production" });
        self.send(json!([FRAME, { "cmd": "DISPATCH", "evt": "READY", "nonce": null, "data": { "v": 1, "config": config } }]));
    }

    fn command(&mut self, payload: &Value, cx: &mut Context<Self>) {
        if !self.connected {
            return;
        }
        let cmd = payload["cmd"].as_str().unwrap_or_default().to_owned();
        let nonce = payload["nonce"].clone();
        let evt = payload["evt"].as_str().map(str::to_owned);
        match (cmd.as_str(), evt) {
            ("SUBSCRIBE", Some(evt)) => {
                self.subscriptions.insert(evt.clone());
                self.reply(nonce, &cmd, Ok(json!({ "evt": evt })));
            }
            ("UNSUBSCRIBE", Some(evt)) => {
                self.subscriptions.remove(&evt);
                self.reply(nonce, &cmd, Ok(json!({ "evt": evt })));
            }
            _ => cx.emit(FrameEvent::Command { nonce, cmd, args: payload["args"].clone() }),
        }
    }

    // The message is JSON, which is also a JavaScript literal.
    fn send(&self, message: Value) {
        #[cfg(target_os = "windows")]
        if let Some(hosted) = &self.hosted {
            return hosted.run(&format!("window.__waffle({message})"));
        }
        if let Some(webview) = &self.webview {
            _ = webview.evaluate_script(&format!("window.__waffle({message})"));
        }
    }

    // Moves the webview into another window (a pop-out, and back); it places itself again on that window's next paint.
    pub fn move_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.placed = None;
        self.window = window.window_handle();
        cx.notify();
        #[cfg(target_os = "windows")]
        if let Some(hosted) = &mut self.hosted {
            if let Err(error) = hosted.move_to(window) {
                eprintln!("activity frame: {error:#}");
            }
            self._moved = Self::follow(window, cx);
            self.over = false;
            return;
        }
        let Some(webview) = &self.webview else { return };
        #[cfg(target_os = "macos")]
        if let Some(composed) = self.composed.take() {
            composed.release();
        }
        move_webview(webview, window);
        #[cfg(target_os = "macos")]
        {
            self.composed = compose::attach(webview, window, cx);
        }
    }

    fn place(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        if self.placed == Some((bounds, scale)) {
            return;
        }
        self.placed = Some((bounds, scale));
        #[cfg(target_os = "windows")]
        if let Some(hosted) = &self.hosted {
            hosted.place(bounds, scale);
            return self.apply_visibility();
        }
        let Some(webview) = &self.webview else { return };
        #[cfg(target_os = "macos")]
        if let Some(composed) = &self.composed {
            // While its slot changes size, the page keeps its size and is scaled to fit; it's laid out once
            // the resize ends.
            if composed.place(webview, bounds, scale) {
                self.resizing = true;
                if !self.held {
                    self._settle = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(RESIZE_SETTLE).await;
                        _ = this.update(cx, |frame, _| frame.settle());
                    }));
                }
            }
            return self.apply_visibility();
        }
        let _ = (scale, cx);
        let (origin, size) = (bounds.origin, bounds.size);
        _ = webview.set_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(f32::from(origin.x) as f64, f32::from(origin.y) as f64).into(),
            size: wry::dpi::LogicalSize::new(f32::from(size.width) as f64, f32::from(size.height) as f64).into(),
        });
        self.apply_visibility();
    }

    // A column drag holds a resize open until it ends.
    pub fn set_held(&mut self, held: bool) {
        if self.held == held {
            return;
        }
        self.held = held;
        if !held && self.resizing {
            self.settle();
        }
    }

    // The resize is over: the page is laid out at the slot's size and shows again.
    fn settle(&mut self) {
        if self.held {
            return;
        }
        self.resizing = false;
        self._settle = None;
        #[cfg(target_os = "macos")]
        if let (Some(composed), Some(webview), Some((bounds, _))) = (&self.composed, &self.webview, self.placed) {
            composed.resize(webview, bounds.size);
        }
    }

    fn apply_visibility(&self) {
        let visible = self.shown && self.placed.is_some();
        #[cfg(target_os = "windows")]
        if let Some(hosted) = &self.hosted {
            return hosted.set_visible(visible);
        }
        let Some(webview) = &self.webview else { return };
        #[cfg(target_os = "macos")]
        if let Some(composed) = &self.composed {
            composed.set_visible(visible);
        }
        _ = webview.set_visible(visible);
    }
}

#[cfg(target_os = "macos")]
impl Drop for ActivityFrame {
    // The webview goes with the frame; its surface is taken out of the window's composition after it.
    fn drop(&mut self) {
        self.webview = None;
        if let Some(composed) = self.composed.take() {
            composed.release();
        }
    }
}

// The frame takes the bounds its slot prepaints at; the webview follows them. Placed at prepaint, as
// gpui-webview does: a native surface positioned then stacks with the view that hosts it.
impl Render for ActivityFrame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ActivityFrame");
        if window.window_handle() != self.window {
            return div().size_full();
        }
        let this = cx.weak_entity();
        let slot = canvas(
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                _ = this.update(cx, |frame, cx| frame.place(bounds, scale, cx));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full();
        let frame = div().relative().size_full().child(slot);
        #[cfg(target_os = "windows")]
        let frame = frame.child(self.pointer(cx));
        frame
    }
}

// A webview of its own over the window.
fn covering(page: Page, told: mpsc::UnboundedSender<Told>, window: &Window) -> Option<wry::WebView> {
    let builder = match page {
        Page::Html(html) => wry::WebViewBuilder::new().with_html(html),
        Page::Url(url) => wry::WebViewBuilder::new().with_url(url),
    };
    builder
        .with_user_agent(USER_AGENT)
        .with_background_color((0, 0, 0, 255))
        .with_visible(false)
        .with_ipc_handler(move |req| _ = told.unbounded_send(Told::Message(req.into_body())))
        .build_as_child(window)
        .map_err(|e| eprintln!("activity frame: {e}"))
        .ok()
}

// Takes a surface out of its window's composition on the next turn of the main thread, which draws again so the
// pointer reaches what was under it. Never synchronously: a pop-out moves the frame from a click in the window it
// leaves, and updating a window mid-update fails, leaving an empty surface there that swallows the pointer.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn take_out(id: gpui_kit::CompositionSurfaceId, window: gpui_kit::AnyWindowHandle, cx: &gpui_kit::AsyncApp) {
    use anyhow::Context as _;
    cx.spawn(async move |cx| {
        _ = window.update(cx, |_, window, _| {
            let removed = window.enable_window_composition().and_then(|c| c.remove_surface(id)).context("removing the activity's surface");
            if let Err(error) = removed {
                eprintln!("activity frame: {error:#}");
            }
            window.refresh();
        });
    })
    .detach(); // lint-allow(detached-task): a one-shot turn of the main thread that ends when it runs, holding no entity
}

// The page the webview loads: the activity in a sandboxed iframe (no top navigation, no popups), and a relay
// between its postMessages and the host. Only this page can reach `window.ipc`; the frame is cross-origin.
fn host_page(url: &str) -> String {
    let src = Value::String(url.to_owned());
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>html,body{{margin:0;height:100%;overflow:hidden;background:#000}}iframe{{display:block;border:0;width:100%;height:100%}}</style></head><body>
<iframe id="f" allow="autoplay; encrypted-media; fullscreen; clipboard-write" sandbox="allow-scripts allow-same-origin allow-forms allow-pointer-lock allow-modals"></iframe>
<script>
const f = document.getElementById('f');
window.__waffle = (m) => f.contentWindow.postMessage(m, '*');
addEventListener('message', (e) => {{ if (e.source === f.contentWindow) window.ipc.postMessage(JSON.stringify(e.data)); }});
f.src = {src};
</script></body></html>"#
    )
}

#[cfg(target_os = "macos")]
fn move_webview(webview: &wry::WebView, window: &Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use wry::WebViewExtMacOS;
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let view = handle.ns_view.as_ptr() as *mut AnyObject;
    // SAFETY: gpui's live content view on the main thread; its window outlives this call.
    let ns_window: *mut AnyObject = unsafe { msg_send![view, window] };
    if !ns_window.is_null() {
        _ = webview.reparent(ns_window.cast());
    }
}

#[cfg(target_os = "windows")]
fn move_webview(webview: &wry::WebView, window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use wry::WebViewExtWindows;
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    if let Err(error) = webview.reparent(handle.hwnd.get()) {
        eprintln!("activity frame: {error}");
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn move_webview(_: &wry::WebView, _: &Window) {}

#[cfg(target_os = "macos")]
mod compose {
    use anyhow::{anyhow, ensure};
    use std::cell::Cell;

    use gpui_kit::{AnyWindowHandle, App, AsyncApp, Bounds, Pixels, Size, Window, WindowCompositionSurface};
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use wry::WebViewExtMacOS;

    pub(super) struct Composed {
        surface: WindowCompositionSurface,
        // The surface's NSView, holding the WKWebView.
        container: usize,
        // The size the page is laid out at; the container scales it to the slot until they match.
        laid_out: Cell<Option<Size<Pixels>>>,
        window: AnyWindowHandle,
        cx: AsyncApp,
    }

    // Moves the WKWebView into a native surface of `window`'s composition. None (logged) where the window
    // can't compose: the webview stays on the window, over everything.
    pub(super) fn attach(webview: &wry::WebView, window: &Window, cx: &App) -> Option<Composed> {
        let attached = (|| {
            let composition = window.enable_window_composition()?;
            let surface = composition.create_native_surface()?;
            let added = (|| {
                let handle = surface.platform_surface()?.platform_handle()?;
                let parent = *handle.downcast::<usize>().map_err(|_| anyhow!("the surface is not an AppKit view"))?;
                ensure!(parent != 0, "the surface has no AppKit view");
                let view = webview.webview();
                // SAFETY: the surface's NSView and Wry's WKWebView are live, on the main thread.
                unsafe {
                    let _: () = msg_send![parent as *mut AnyObject, addSubview: &*view];
                    // Wry makes the webview follow its parent's size, which would lay the page out again on
                    // every frame of a resize; it takes its size from `resize` alone.
                    let _: () = msg_send![&*view, setAutoresizingMask: 0usize];
                    let _: () = msg_send![parent as *mut AnyObject, setAutoresizesSubviews: false];
                }
                Ok(parent)
            })();
            match added {
                Ok(container) => anyhow::Ok((surface, container)),
                Err(error) => {
                    composition.remove_surface(surface.id())?;
                    Err(error)
                }
            }
        })();
        match attached {
            Ok((surface, container)) => Some(Composed { surface, container, laid_out: Cell::new(None), window: window.window_handle(), cx: cx.to_async() }),
            Err(error) => {
                eprintln!("activity frame: no composition, the game covers overlays: {error:#}");
                None
            }
        }
    }

    impl Composed {
        // The surface takes the slot's window bounds. The first time, the page is laid out at its size; after
        // that a new size only scales the page, and true when it did: `resize` lays it out once it settles.
        pub(super) fn place(&self, webview: &wry::WebView, bounds: Bounds<Pixels>, scale: f32) -> bool {
            let Ok(surface) = self.surface.platform_surface() else { return false };
            _ = surface.set_bounds(bounds.to_device_pixels(scale));
            match self.laid_out.get() {
                None => {
                    self.resize(webview, bounds.size);
                    false
                }
                Some(laid_out) => {
                    // The container's frame is the slot; its bounds the page's size, which AppKit scales to it.
                    self.set_container_bounds(laid_out);
                    laid_out != bounds.size
                }
            }
        }

        pub(super) fn resize(&self, webview: &wry::WebView, size: Size<Pixels>) {
            self.laid_out.set(Some(size));
            let view = webview.webview();
            // SAFETY: Wry's live WKWebView, on the main thread; its frame is local to the surface's view.
            unsafe {
                let _: () = msg_send![&*view, setFrame: NSRect::new(NSPoint::new(0., 0.), ns_size(size))];
            }
            self.set_container_bounds(size);
        }

        fn set_container_bounds(&self, size: Size<Pixels>) {
            // SAFETY: the surface's live NSView, on the main thread.
            unsafe {
                let _: () = msg_send![self.container as *mut AnyObject, setBoundsSize: ns_size(size)];
            }
        }

        pub(super) fn set_visible(&self, visible: bool) {
            if let Ok(surface) = self.surface.platform_surface() {
                _ = surface.set_visible(visible);
            }
        }

        pub(super) fn release(self) {
            super::take_out(self.surface.id(), self.window, &self.cx);
        }
    }

    fn ns_size(size: Size<Pixels>) -> NSSize {
        NSSize::new(f32::from(size.width) as f64, f32::from(size.height) as f64)
    }
}
