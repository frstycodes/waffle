// Discord's captcha, shown in Waffle: its page in a web view inside a dialog, over whatever asked for it. The dialog is
// as tall as the checkbox until a picture challenge opens. Closing it gives the captcha up, and what asked is told so.
use futures::{
    StreamExt,
    channel::mpsc::{UnboundedSender, unbounded},
};
use gpui_kit::{AnyElement, Bounds, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, Pixels, Render, Rgba, SharedString, Task, Window, canvas, div, prelude::*, px};
use serde_json::{Value, json};

use super::Page;
use crate::{Waffle, icons::Glyph, palette, ui};

// hCaptcha's own sizes: its checkbox, and the picture challenge that opens over it.
const CHECKBOX: f32 = 78.;
const CHALLENGE: (f32, f32) = (420., 600.);
const PADDING: f32 = 24.;
// The dialog around the web view: its header, footer, padding and gaps.
const AROUND: f32 = 176.;
// The engine on macOS is Safari's, but WKWebView's own agent leaves its name out and hCaptcha looks for it.
#[cfg(target_os = "macos")]
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Loading,
    Checkbox,
    Challenge,
}

pub struct Closed;

pub struct CaptchaDialog {
    url: SharedString,
    // Held while the dialog is up: dropping it is how the captcha is given up.
    _page: tokio::sync::oneshot::Sender<()>,
    // None where the system has no web view to give; the browser shows the page instead.
    webview: Option<wry::WebView>,
    placed: Option<Bounds<Pixels>>,
    stage: Stage,
    trouble: Option<SharedString>,
    focus: FocusHandle,
    // What had the keyboard before.
    before: Option<FocusHandle>,
    _inbox: Task<()>,
    _over: Task<()>,
}

impl EventEmitter<Closed> for CaptchaDialog {}

impl CaptchaDialog {
    fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Page { url, over, _shown } = page;
        let (tx, mut rx) = unbounded::<String>();
        let links = tx.clone();
        let ground = Rgba::from(palette::surface(palette::Level::Raised, cx));
        let [r, g, b] = [ground.r, ground.g, ground.b].map(|c| (c * 255.).round() as u8);
        let app = json!({ "dark": dark(cx), "ground": format!("rgb({r} {g} {b})") });
        let builder = wry::WebViewBuilder::new()
            .with_url(&url)
            .with_background_color((r, g, b, 255))
            .with_visible(false)
            .with_incognito(true)
            .with_initialization_script_for_main_only(format!("window.waffleApp = {app};"), true)
            .with_ipc_handler(move |req| _ = tx.unbounded_send(req.into_body()))
            // hCaptcha's privacy and terms links.
            .with_new_window_req_handler(move |url, _| {
                _ = links.unbounded_send(json!({ "at": "link", "text": url }).to_string());
                wry::NewWindowResponse::Deny
            });
        #[cfg(target_os = "macos")]
        let builder = builder.with_user_agent(USER_AGENT);
        let webview = builder.build_as_child(window).map_err(|e| eprintln!("captcha: no web view: {e}")).ok();
        let inbox = cx.spawn(async move |this, cx| {
            while let Some(text) = rx.next().await {
                if this.update(cx, |this, cx| this.told(&text, cx)).is_err() {
                    return;
                }
            }
        });
        let over = cx.spawn(async move |this, cx| {
            // Its other end is dropped, never sent on, when the captcha is solved or runs out of time.
            _ = over.await;
            this.update(cx, |_, cx| cx.emit(Closed)).ok();
        });
        let (focus, before) = (cx.focus_handle(), window.focused(cx));
        focus.focus(window, cx);
        Self { url: url.into(), _page: _shown, webview, placed: None, stage: Stage::Loading, trouble: None, focus, before, _inbox: inbox, _over: over }
    }

    fn told(&mut self, text: &str, cx: &mut Context<Self>) {
        let Ok(message) = serde_json::from_str::<Value>(text) else { return };
        match message["at"].as_str() {
            Some("ready" | "closed") => self.stage = Stage::Checkbox,
            Some("open") => (self.stage, self.trouble) = (Stage::Challenge, None),
            Some("link") => return message["text"].as_str().filter(|url| url.starts_with("https://")).into_iter().for_each(|url| cx.open_url(url)),
            Some("bad") => self.trouble = message["text"].as_str().map(|text| text.to_owned().into()),
            _ => return,
        }
        cx.notify();
    }

    // The web view covers its slot, cut to what the dialog shows of it while the dialog grows.
    fn place(&mut self, bounds: Bounds<Pixels>) {
        let Some(webview) = &self.webview else { return };
        if self.stage == Stage::Loading || self.placed == Some(bounds) {
            return;
        }
        let (origin, size) = (bounds.origin, bounds.size);
        _ = webview.set_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(f64::from(origin.x), f64::from(origin.y)).into(),
            size: wry::dpi::LogicalSize::new(f64::from(size.width), f64::from(size.height)).into(),
        });
        if self.placed.replace(bounds).is_none() {
            _ = webview.set_visible(true);
        }
    }

    fn slot(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.webview.is_none() {
            return self.browser("Open in browser", ui::ButtonVariant::Default).into_any_element();
        }
        let room = f32::from(window.viewport_size().height) - AROUND;
        let height = if self.stage == Stage::Challenge { CHALLENGE.1.min(room).max(CHECKBOX) } else { CHECKBOX };
        let this = cx.weak_entity();
        let page = canvas(
            move |bounds, window, cx| {
                let seen = bounds.intersect(&window.content_mask().bounds);
                this.update(cx, |this, _| this.place(seen)).ok();
            },
            |_, _, _, _| {},
        );
        div()
            .relative()
            .w_full()
            .h(px(height))
            .when(self.stage == Stage::Loading, |d| d.child(ui::row().size_full().justify_center().child(ui::Skeleton::new("captcha-loading").w(px(CHECKBOX_WIDTH)).h_full())))
            .child(page.absolute().inset_0().size_full())
            .into_any_element()
    }

    fn browser(&self, label: &'static str, variant: ui::ButtonVariant) -> ui::Button {
        let url = self.url.clone();
        ui::Button::new("captcha-browser").variant(variant).icon(Glyph::Open).child(label).on_click(move |_, _, cx| cx.open_url(&url))
    }
}

const CHECKBOX_WIDTH: f32 = 304.;

impl Drop for CaptchaDialog {
    fn drop(&mut self) {
        // The keyboard goes back to the window with the web view, or typing would reach nothing.
        if let Some(webview) = &self.webview {
            _ = webview.focus_parent();
        }
    }
}

impl Render for CaptchaDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CaptchaDialog");
        let header = ui::dialog_header("captcha", "One quick check").subtitle("Discord wants to be sure you're not a robot.").on_close(cx.listener(|_, _, _, cx| cx.emit(Closed)));
        let trouble = self.trouble.clone().map(|text| ui::FieldError::new(text, cx));
        let elsewhere = self.webview.is_some().then(|| ui::DialogFooter::new().child(self.browser("Use browser instead", ui::ButtonVariant::Secondary)));
        let body = ui::DialogContent::new().child(header).child(self.slot(window, cx)).children(trouble).children(elsewhere);
        let card = ui::Dialog::new("captcha-dialog", CHALLENGE.0 + 2. * PADDING, body, window, cx);
        let backdrop = div()
            .id("captcha-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(Closed);
                }
            }));
        // lint-allow(raw-floating): ui::Popover::floating places a card; this is ui::Dialog's own scrim, lifted over a dialog that may have asked
        gpui_kit::deferred(ui::Dialog::modal(backdrop, card, cx)).with_priority(ABOVE_DIALOGS)
    }
}

const ABOVE_DIALOGS: usize = 4;

fn dark(cx: &gpui_kit::App) -> bool {
    use gpui_kit::component::ActiveTheme;
    cx.theme().is_dark()
}

impl Waffle {
    // Where a request sends the captchas Discord asks it for; each is shown here in turn.
    pub(crate) fn captcha_opener(&self, cx: &mut Context<Self>) -> UnboundedSender<Page> {
        let (tx, mut pages) = unbounded::<Page>();
        let window = self.main_window;
        cx.spawn(async move |this, cx| {
            while let Some(page) = pages.next().await {
                _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.show_captcha(page, window, cx)));
            }
        })
        .detach(); // lint-allow(detached-task): ends when the request that holds the sender does
        tx
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_captcha(&self, cx: &mut Context<Self>) {
        let captchas = self.captcha_opener(cx);
        let challenge = super::Challenge { sitekey: "10000000-ffff-ffff-ffff-000000000001".into(), rqdata: None, rqtoken: None, session_id: None };
        crate::discord::runtime().spawn(async move {
            if let Ok((page, pending)) = super::serve(&challenge).await {
                eprintln!("captcha demo: {}", page.url);
                _ = captchas.unbounded_send(page);
                eprintln!("captcha demo: {:?}", pending.solved().await);
            }
        });
    }

    pub(crate) fn show_captcha(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.new(|cx| CaptchaDialog::new(page, window, cx));
        cx.subscribe_in(&dialog, window, |this, dialog: &Entity<CaptchaDialog>, _: &Closed, window, cx| {
            if this.captcha.as_ref() != Some(dialog) {
                return;
            }
            if let Some(before) = &dialog.read(cx).before {
                before.clone().focus(window, cx);
            }
            this.captcha = None;
            // lint-allow(global-notify): the dialog is drawn over the whole window, sign-in screen included
            cx.notify();
        })
        // lint-allow(detached-task): the subscription ends with the dialog
        .detach();
        self.captcha = Some(dialog);
        // lint-allow(global-notify): the dialog is drawn over the whole window, sign-in screen included
        cx.notify();
    }
}
