// One tile's picture in a small window of its own that stays above every app (a tile's Pop Out): someone's
// camera (their avatar while it's off) or a stream we watch, fitted to the window. Closing the window, or leaving the call, ends it.
use gpui_kit::{Render, Subscription, WeakEntity, WindowBounds, WindowKind, WindowOptions};

use super::{overlay::bare_button, *};
use crate::ui;

// Opens at 16:9, small enough to sit over whatever else is open.
const FEED_WINDOW_WIDTH: f32 = 480.;
// Their avatar, in place of a camera that's off.
const PORTRAIT: f32 = 96.;
// The name's chip over the picture.
const NAME_FILL: f32 = 0.56;

// Whose picture a feed window shows, and whether it's their stream or their camera.
#[derive(Clone)]
struct Feed {
    stream: bool,
    user_id: String,
}

impl Waffle {
    // Pops `key`'s picture ("stream:<id>" or "user:<id>") out, or brings its window forward if it's already out.
    // The window opens after the click, as the stage's does: its first frame reads the app.
    pub(super) fn pop_out_feed(&mut self, key: String, cx: &mut Context<Self>) {
        if let Some((_, handle)) = self.stage_ui.feed_popouts.iter().find(|(k, _)| *k == key) {
            _ = handle.update(cx, |_, window, _| window.activate_window());
            return;
        }
        let Some((kind, user_id)) = key.split_once(':') else { return };
        let feed = Feed { stream: kind == "stream", user_id: user_id.to_owned() };
        let name = self.user_name(user_id, cx);
        let title: SharedString = if feed.stream { format!("{name}'s stream") } else { name }.into();
        let waffle = cx.entity();
        cx.defer(move |cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(None, gpui_kit::size(px(FEED_WINDOW_WIDTH), px(FEED_WINDOW_WIDTH * 9. / 16.)), cx))),
                titlebar: Some(gpui_kit::TitlebarOptions { title: Some(title.clone()), appears_transparent: true, ..Default::default() }),
                kind: WindowKind::PopUp,
                is_minimizable: false,
                // It's never the window in front, and a video shouldn't drop to the inactive 30fps.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let gone = key.clone();
            let (view_key, view_waffle) = (key.clone(), waffle.clone());
            let opened = cx.open_window(options, move |window, cx| {
                let back = view_waffle.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    _ = back.update(cx, |this, _| this.stage_ui.feed_popouts.retain(|(k, _)| *k != gone));
                    true
                });
                cx.new(|cx| FeedPopout { key: view_key, feed, title, waffle: view_waffle.downgrade(), _changes: super::popout::redraw_with(&view_waffle, cx) })
            });
            cx.spawn(async move |cx| {
                let Ok(handle) = opened.await else { return };
                waffle.update(cx, |this, cx| {
                    this.stage_ui.feed_popouts.push((key, handle.into()));
                    // The picture can have ended while its window opened.
                    this.drop_ended_feeds(cx);
                });
            })
            // lint-allow(detached-task): ends once the window is open
            .detach();
        });
    }

    // "Pop Out Video" on someone else in our call, or "Pop Out User" while they have no camera on.
    pub(crate) fn pop_out_entry(&self, user_id: &str) -> Option<Entry> {
        let call = self.call.as_ref().filter(|_| user_id != self.my_id())?;
        self.participants().iter().find(|p| p.user_id == user_id)?;
        let label = if call.cameras.contains_key(user_id) { "Pop Out Video" } else { "Pop Out User" };
        let key = format!("user:{user_id}");
        Some(item(label, move |this, _, cx| this.pop_out_feed(key.clone(), cx)).icon(Glyph::Open).entry())
    }

    // Redraws the popped-out pictures alone, for a new frame.
    pub(crate) fn redraw_feed_popouts(&self, cx: &mut App) {
        for (_, handle) in &self.stage_ui.feed_popouts {
            _ = handle.update(cx, |view, _, cx| cx.notify(view.entity_id()));
        }
    }

    // Closes every popped-out picture, as the call ends.
    pub(crate) fn close_feed_popouts(&mut self, cx: &mut Context<Self>) {
        for (_, handle) in std::mem::take(&mut self.stage_ui.feed_popouts) {
            cx.defer(move |cx| {
                _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    // Closes the windows of pictures that ended: a stream we no longer watch, a person who left.
    pub(crate) fn drop_ended_feeds(&mut self, cx: &mut Context<Self>) {
        if self.stage_ui.feed_popouts.is_empty() {
            return;
        }
        let Some(call) = &self.call else { return self.close_feed_popouts(cx) };
        let people = self.participants();
        let live = |key: &str| match key.split_once(':') {
            Some(("stream", id)) => call.watched(id).is_some(),
            Some((_, id)) => people.iter().any(|p| p.user_id == id),
            None => false,
        };
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.stage_ui.feed_popouts).into_iter().partition(|(key, _)| live(key));
        self.stage_ui.feed_popouts = kept;
        for (_, handle) in gone {
            cx.defer(move |cx| _ = handle.update(cx, |_, window, _| window.remove_window()));
        }
    }

    // The picture a feed window shows now: the stream's latest frame, or their camera's.
    fn feed_frame(&self, feed: &Feed) -> Option<Arc<gpui_kit::RenderImage>> {
        let call = self.call.as_ref()?;
        match feed.stream {
            true => call.watched(&feed.user_id)?.frame.clone(),
            false => call.cameras.get(&feed.user_id).cloned(),
        }
    }
}

struct FeedPopout {
    key: String,
    feed: Feed,
    title: SharedString,
    waffle: WeakEntity<Waffle>,
    _changes: Subscription,
}

impl Render for FeedPopout {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("FeedPopout");
        let frame = self.waffle.upgrade().and_then(|w| w.read(cx).feed_frame(&self.feed));
        let fills = self.feed.stream && self.waffle.upgrade().is_some_and(|w| w.read(cx).prefs.fill_streams);
        let fit = if fills { gpui_kit::ObjectFit::Cover } else { gpui_kit::ObjectFit::Contain };
        let picture = match frame {
            Some(frame) => ui::media(ImageSource::Render(frame), ui::all(0.)).size_full().object_fit(fit).into_any_element(),
            None if self.feed.stream => div().child("Waiting for the picture…").into_any_element(),
            None => {
                let face = self.waffle.upgrade().map(|w| w.read(cx).user_avatar(&self.feed.user_id, cx)).unwrap_or_default();
                ui::Avatar::new(face, PORTRAIT).into_any_element()
            }
        };
        let name = ui::Badge::new(self.title.clone()).colors(gpui_kit::black().opacity(NAME_FILL), stage::text());
        let foot = ui::row().absolute().left_2().bottom_2().right_2().opacity(0.).group_hover("feed-popout", |s| s.opacity(1.)).child(name);
        ui::row()
            .id("feed-popout")
            .group("feed-popout")
            .relative()
            .size_full()
            .justify_center()
            .bg(stage::bg())
            .text_size(ui::TEXT_SM)
            .text_color(stage::muted())
            // lint-allow(titlebar-clearance): the whole picture drags this small window; its one control, Windows' close, occludes it, and macOS's traffic lights float over the picture by design
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .child(picture)
            .child(foot)
            .children(self.close_button(cx))
    }
}

impl FeedPopout {
    // Windows draws the window with no frame, so it carries its own close; macOS has its traffic lights.
    // lint-allow(custom-component): built on ui::Button through the stage's bare_button, the tile's own control
    fn close_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        if cfg!(target_os = "macos") {
            return None;
        }
        let (waffle, key) = (self.waffle.clone(), self.key.clone());
        let close = bare_button("feed-popout-close".into(), Glyph::X, "Close").occlude().on_click(cx.listener(move |_, _, window, cx| {
            _ = waffle.update(cx, |this, _| this.stage_ui.feed_popouts.retain(|(k, _)| *k != key));
            window.remove_window();
        }));
        Some(ui::row().absolute().top_1().right_1().opacity(0.).group_hover("feed-popout", |s| s.opacity(1.)).child(close))
    }
}
