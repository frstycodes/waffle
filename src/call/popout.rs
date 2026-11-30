// A tile's picture in a window of its own (a tile's Pop Out): someone's camera or a stream we watch, kept fitted
// to the window; closing the window ends it.
use gpui_kit::{Entity, Subscription, WeakEntity, WindowBounds, WindowOptions};

use super::*;
use crate::ui;

// The window opens at 16:9, as wide as a popped-out game's.
const POPOUT_WIDTH: f32 = 960.;

impl Waffle {
    // Pops `key`'s picture ("stream:<id>" or "user:<id>") out, or brings its window forward if it's already out.
    pub(super) fn pop_out_feed(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some((_, handle)) = self.stage_ui.popouts.iter().find(|(k, _)| k == key) {
            let handle = *handle;
            _ = handle.update(cx, |_, window, _| window.activate_window());
            return;
        }
        let Some((kind, user_id)) = key.split_once(':') else { return };
        let stream = kind == "stream";
        let title = match stream {
            true => format!("{}'s stream", self.user_name(user_id)),
            false => self.user_name(user_id),
        };
        let (waffle, entity, owned, feed) = (cx.weak_entity(), cx.entity(), key.to_owned(), (stream, user_id.to_owned()));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(None, gpui_kit::size(px(POPOUT_WIDTH), px(POPOUT_WIDTH * 9. / 16.)), cx))),
            titlebar: Some(gpui_kit::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
            focus: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            let gone = owned.clone();
            window.on_window_should_close(cx, move |_, cx| {
                _ = waffle.update(cx, |this, _| this.stage_ui.popouts.retain(|(k, _)| *k != gone));
                true
            });
            cx.new(|cx| FeedPopout { feed, _changes: redraw_with(&entity, cx), waffle: entity.downgrade() })
        });
        if let Ok(handle) = opened {
            self.stage_ui.popouts.push((owned, handle.into()));
        }
    }

    // The picture a popped-out window shows now: the stream's latest frame, or their camera's.
    fn feed_frame(&self, stream: bool, user_id: &str) -> Option<Arc<gpui_kit::RenderImage>> {
        let call = self.call.as_ref()?;
        match stream {
            true => call.watched(user_id)?.frame.clone(),
            false => call.cameras.get(user_id).cloned(),
        }
    }
}

// A popped-out picture. It redraws whenever the app does, which is when a frame arrives.
struct FeedPopout {
    // Whether it's a stream (or a camera), and whose.
    feed: (bool, String),
    waffle: WeakEntity<Waffle>,
    _changes: Subscription,
}

// Redraws `view` whenever `source` notifies: the popped-out picture follows the app, whose voice events (a new
// frame among them) notify it.
fn redraw_with<V: 'static, S: 'static>(source: &Entity<S>, cx: &mut Context<V>) -> Subscription {
    cx.observe(source, |_, _, cx| cx.notify())
}

impl gpui_kit::Render for FeedPopout {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("FeedPopout");
        let (stream, user_id) = &self.feed;
        let frame = self.waffle.upgrade().and_then(|w| w.read(cx).feed_frame(*stream, user_id));
        let base = ui::row().size_full().justify_center().bg(gpui_kit::black()).text_size(ui::TEXT_SM).text_color(stage::muted());
        match frame {
            Some(frame) => base.child(ui::media(ImageSource::Render(frame), ui::all(0.)).size_full().object_fit(gpui_kit::ObjectFit::Contain)),
            None => base.child("Waiting for the picture…"),
        }
    }
}
