// The media viewer: every image and video in the open channel over the whole window, the current one
// on the stage (videos play there) and a strip of thumbnails along the foot to jump between them.
// Thumbnails come small from Discord's media proxy and only for the strip's visible stretch; loads that
// scroll out of it are dropped. Full-size loads are the current item and its two neighbours.
use std::{cell::Cell, ops::Range, rc::Rc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, Context, Entity, Keystroke, MouseButton, ObjectFit, ScrollHandle, SharedString, Window, div, img, point, prelude::*, px,
};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{self, Media, MediaKind, Message},
    icons::Glyph,
    ui::{self, Squircle},
};

mod bar;
mod zoom;
pub(crate) use zoom::ZoomStage;

// The previous and next buttons' diameter.
const NAV_SIZE: f32 = 48.;

const THUMB: f32 = 56.;
const GAP: f32 = 8.;
const STRIDE: f32 = THUMB + GAP;
// Room around the thumbnails for the selection ring, which sits RING_OUT outside the current one.
const PAD: f32 = 4.;
const RING_OUT: f32 = 3.;
// Thumbnails loaded either side of the visible stretch, so a short scroll finds them ready.
const MARGIN: usize = 4;
// Space the stage leaves for the top buttons and for the strip below it.
const STAGE_INSET: (f32, f32) = (200., 220.);
// What the strip takes from the foot: the stage centres in the rest.
const FOOT: f32 = STAGE_INSET.1 / 2. - 50.;

pub(crate) struct Viewer {
    pub(crate) items: Vec<Media>,
    pub(crate) index: usize,
    // Where the selection ring slides from.
    from: usize,
    strip: ScrollHandle,
    // Scroll the current thumbnail into view on the next frame the strip has a size.
    reveal: Cell<bool>,
    // Thumbnails asked for last frame, so the ones scrolled away can be dropped.
    loaded: Cell<Range<usize>>,
    // The feed it pages, empty when it shows one message's own items.
    pub(crate) channel_id: String,
    // The message the items came from, when it isn't in that feed.
    source: Option<Rc<Message>>,
    // The message that carries the current item.
    posted: Option<Rc<Message>>,
    zoom: Entity<ZoomStage>,
}

impl Waffle {
    // At `url`, among the pictures and videos of the channel `message` is in (the open one when none), or of
    // `message` alone when that channel's feed doesn't hold it (a search result, a pin).
    pub(crate) fn open_viewer(&mut self, url: &str, message: Option<&Message>, window: &mut Window, cx: &mut Context<Self>) {
        let channel_id = message.map(|m| m.channel_id.clone()).or_else(|| self.channel.as_ref().map(|c| c.id.clone())).unwrap_or_default();
        let paged = self.feeds.get(&channel_id).map(|feed| self.feed_media(&feed.messages, url)).unwrap_or_default();
        if let Some(index) = paged.iter().position(|m| m.url == url) {
            return self.open_viewer_on(paged, index, channel_id, None, window, cx);
        }
        let Some(message) = message else { return };
        let own = self.feed_media(std::slice::from_ref(message), url);
        let Some(index) = own.iter().position(|m| m.url == url) else { return };
        self.open_viewer_on(own, index, String::new(), Some(message.clone()), window, cx);
    }

    // The viewer at `items[index]`, paging through `items` alone. One message's own items pass no
    // `channel_id`, so the channel's history never replaces them.
    pub(crate) fn open_viewer_on(&mut self, items: Vec<Media>, index: usize, channel_id: String, source: Option<Message>, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.weak_entity();
        let zoom = cx.new(|_| ZoomStage::new(app));
        self.viewer = Some(Viewer { items, index, from: index, strip: ScrollHandle::new(), reveal: Cell::new(true), loaded: Cell::new(0..0), channel_id, source: source.map(Rc::new), posted: None, zoom });
        self.settle_viewer(cx);
        window.focus(&self.focus, cx);
        cx.notify(); // lint-allow(global-notify): the media viewer is drawn by the root, over every column
    }

    // The current item changed: finds its message and puts it on the stage.
    fn settle_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        let Some(item) = viewer.items.get(viewer.index).cloned() else { return };
        viewer.posted = match &viewer.source {
            Some(message) => Some(message.clone()),
            None => self.feeds.get(&viewer.channel_id).and_then(|feed| feed.messages.iter().find(|m| holds(m, &item.url))).cloned().map(Rc::new),
        };
        let picture = matches!(item.kind, MediaKind::Image).then_some(item);
        viewer.zoom.update(cx, |zoom, cx| zoom.show(picture, cx));
    }

    // What a feed lends the viewer, oldest first: covered and blocked items stay out, except the one asked for.
    fn feed_media(&self, messages: &[Message], url: &str) -> Vec<Media> {
        messages.iter().flat_map(|m| message_media(m).filter(|media| media.url == url || !self.hides_media(m, media))).cloned().collect()
    }

    // The open channel's history grew: the viewer takes in what was added, keeping its place.
    pub(crate) fn refresh_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        let Some(feed) = self.feeds.get(&viewer.channel_id) else { return };
        let Some(current) = viewer.items.get(viewer.index).map(|m| m.url.clone()) else { return };
        let messages = feed.messages.clone();
        let items = self.feed_media(&messages, &current);
        let Some(viewer) = &mut self.viewer else { return };
        let Some(index) = items.iter().position(|m| m.url == current) else { return };
        viewer.from = viewer.from + index - viewer.index.min(index);
        viewer.index = index;
        viewer.items = items;
        viewer.reveal.set(true);
        cx.notify(); // lint-allow(global-notify): the media viewer is drawn by the root, over every column
    }

    pub(crate) fn close_viewer(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.viewer.as_ref().and_then(Viewer::video_key) {
            crate::video::pause(&key, cx);
        }
        self.viewer = None;
        cx.notify(); // lint-allow(global-notify): the media viewer is drawn by the root, over every column
    }

    pub(crate) fn step_viewer(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else { return };
        // Nearing the oldest loaded, older history loads so stepping back carries on.
        if delta < 0 && viewer.index as isize + delta <= MARGIN as isize {
            let channel_id = viewer.channel_id.clone();
            self.load_older_in(channel_id, cx);
        }
        let Some(viewer) = &self.viewer else { return };
        let last = viewer.items.len() as isize - 1;
        self.show_in_viewer((viewer.index as isize + delta).clamp(0, last) as usize, cx);
    }

    fn show_in_viewer(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if index == viewer.index {
            return;
        }
        let leaving = viewer.video_key();
        viewer.from = viewer.index;
        viewer.index = index;
        viewer.reveal.set(true);
        if let Some(key) = leaving {
            crate::video::pause(&key, cx);
        }
        self.settle_viewer(cx);
        cx.notify(); // lint-allow(global-notify): the media viewer is drawn by the root, over every column
    }

    // ←/→ step, Space plays or pauses a video, Shift+←/→ skip it 5s, 0-9 jump through it, M mutes it, Esc closes. True if handled.
    pub(crate) fn on_viewer_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(viewer) = &self.viewer else { return false };
        let video = viewer.video_key();
        match (keystroke.key.as_str(), keystroke.modifiers.shift, video) {
            ("left" | "right", true, Some(key)) => crate::video::skip(&key, keystroke.key == "right", cx),
            ("left", _, _) => self.step_viewer(-1, cx),
            ("right", _, _) => self.step_viewer(1, cx),
            ("space", _, Some(key)) => crate::video::toggle(&key, cx),
            ("m", _, Some(key)) => crate::video::toggle_mute(&key, cx),
            (digit, _, Some(key)) if crate::video::tenth(digit).is_some() && !keystroke.modifiers.modified() => crate::video::jump(&key, digit, cx),
            ("escape", _, _) => self.close_viewer(cx),
            _ => return false,
        }
        true
    }

    pub(crate) fn viewer_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let viewer = self.viewer.as_ref()?;
        let item = viewer.items.get(viewer.index)?.clone();
        let (index, count) = (viewer.index, viewer.items.len());
        let viewport = window.viewport_size();
        let viewport = (f32::from(viewport.width), f32::from(viewport.height));
        let (w, h) = stage_size(&item, viewport);
        let stage = match &item.kind {
            // Drawn by `zoom`, over the window rather than in this row; its place here is kept clear.
            MediaKind::Image => div().w(px(w)).h(px(h)).into_any_element(),
            MediaKind::Gif { poster } => div().w(px(w)).h(px(h)).squircle(ui::RADIUS_MD).overflow_hidden().child(crate::gif::top_tile(format!("viewer-{}", item.url), &item.url, poster, gpui_kit::size(px(w), px(h)), cx)).into_any_element(),
            MediaKind::Video { poster } => div().w(px(w)).h(px(h)).child(crate::video::tile(video_key(&item), &item.url, poster, cx)).into_any_element(),
        };
        let picture = matches!(item.kind, MediaKind::Image);
        let zoomed = viewer.zoom.read(cx).zoomed();
        let stage = div()
            .id("viewer-stage")
            .relative()
            .when(!picture, |stage| {
                stage.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_viewer_menu(event.position, true, cx);
                    }),
                )
            })
            .child(stage)
            .children(neighbours(viewer, viewport))
            .with_animation(SharedString::from(format!("viewer-{index}")), Animation::new(Duration::from_millis(140)), |el, t| el.opacity(t));
        // A zoomed picture runs under the strip, which steps aside for it.
        let strip = (!zoomed).then(|| self.strip(viewer, viewport.0 - 96., window, cx));
        let nav = |id: &'static str, glyph: Glyph, tip: &'static str, enabled: bool, delta: isize| {
            ui::round_button(id, glyph, tip, NAV_SIZE)
                .clear_glass(cx)
                .disabled(!enabled)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| this.step_viewer(delta, cx)))
        };
        let foot = ui::col()
            .absolute()
            .bottom_4()
            .left_0()
            .right_0()
            .items_center()
            .children(strip);
        Some(
            ui::row()
                .id("viewer")
                .absolute()
                .occlude()
                .inset_0()
                .bg(gpui_kit::black().opacity(0.88))
                .justify_between()
                .px_6()
                .pb(px(FOOT))
                // Keys reach here first while the video has focus (it takes focus when clicked).
                .capture_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                    if this.on_viewer_key(&event.keystroke, cx) {
                        cx.stop_propagation();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_viewer(cx)))
                .child(viewer.zoom.clone())
                .child(nav("viewer-prev", Glyph::ChevronLeft, "Previous", index > 0, -1))
                .child(stage)
                .child(nav("viewer-next", Glyph::ChevronRight, "Next", index + 1 < count, 1))
                .children(self.viewer_top(viewer, cx))
                .child(foot)
                .with_animation("viewer-open", Animation::new(Duration::from_millis(160)), |el, t| el.opacity(t))
                .into_any_element(),
        )
    }

    // Every item as a thumbnail in a quiet row, scrolling sideways, the current one ringed. Only the
    // visible stretch (plus MARGIN either side) loads its picture; the rest are blank tiles.
    fn strip(&self, viewer: &Viewer, max_width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let count = viewer.items.len();
        let content = content_width(count);
        let width = content.min(max_width);
        let bounds = viewer.strip.bounds();
        let view = f32::from(bounds.size.width);
        if viewer.reveal.get() && view > 0. {
            viewer.reveal.set(false);
            let scroll = -f32::from(viewer.strip.offset().x);
            if let Some(to) = reveal_offset(viewer.index, scroll, view, content) {
                viewer.strip.set_offset(point(px(-to), gpui_kit::Pixels::ZERO));
            }
        }
        let scroll = -f32::from(viewer.strip.offset().x);
        let range = visible_range(scroll, view, count, viewer.index);
        let side = THUMB * window.scale_factor();
        let gone = viewer.loaded.replace(range.clone());
        let dropped: Vec<String> = gone.filter(|i| !range.contains(i)).filter_map(|i| viewer.items.get(i)).map(|m| discord::thumb_url(m, side)).collect();
        if !dropped.is_empty() {
            crate::images::cache(cx).update(cx, |images, _| dropped.iter().for_each(|url| images.cancel(url)));
        }
        let thumbs = viewer.items.iter().enumerate().map(|(i, item)| {
            let current = i == viewer.index;
            let picture = range.contains(&i).then(|| img(discord::thumb_url(item, side)).absolute().inset_0().size(px(THUMB)).object_fit(ObjectFit::Cover).squircle(ui::RADIUS_XS));
            let is_video = matches!(item.kind, MediaKind::Video { .. });
            // lint-allow(custom-button): ui::Button takes a glyph and fills on hover; a thumbnail is a picture that dims and brightens
            div()
                .id(("viewer-thumb", i))
                .relative()
                .size(px(THUMB))
                .flex_none()
                .overflow_hidden()
                .squircle(ui::RADIUS_XS)
                .bg(gpui_kit::white().opacity(0.06))
                .cursor_pointer()
                .opacity(if current { 1. } else { 0.55 })
                .when(!current, |t| t.hover(|s| s.opacity(0.85)))
                .children(picture)
                .when(is_video, |t| t.child(play_mark()))
                .on_click(cx.listener(move |this, _, _, cx| this.show_in_viewer(i, cx)))
        });
        let (from, to) = (thumb_x(viewer.from), thumb_x(viewer.index));
        // lint-allow(custom-mark): ui::badged marks a face's corner; this is the selection ring sliding along the strip
        let ring = div()
            .absolute()
            .top(px(PAD - RING_OUT))
            .left(px(to - RING_OUT))
            .size(px(THUMB + 2. * RING_OUT))
            .squircle(ui::RADIUS_XS + RING_OUT)
            .border_2()
            .border_color(gpui_kit::white())
            .with_animation(
                SharedString::from(format!("viewer-ring-{}-{}", viewer.from, viewer.index)),
                Animation::new(Duration::from_millis(200)).with_easing(|t| crate::motion::ease_move().sample(t)),
                move |ring, t| ring.left(px(from + (to - from) * t - RING_OUT)),
            );
        div()
            .id("viewer-strip")
            .w(px(width))
            .h(px(THUMB + 2. * PAD))
            .overflow_x_scroll()
            .track_scroll(&viewer.strip)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::row().items_stretch().relative().w(px(content)).h_full().p(px(PAD)).gap(px(GAP)).children(thumbs).child(ring))
            .into_any_element()
    }
}

impl Viewer {
    // The player for the current item when it's a video.
    fn video_key(&self) -> Option<String> {
        self.items.get(self.index).filter(|m| matches!(m.kind, MediaKind::Video { .. })).map(video_key)
    }
}

// Its own player, apart from the one in the chat, so the two never draw one entity twice.
fn video_key(item: &Media) -> String {
    format!("viewer-{}", item.url)
}

// Fit within the window less the room for the controls, at most 2x the original.
fn stage_size(item: &Media, viewport: (f32, f32)) -> (f32, f32) {
    let (max_w, max_h) = (viewport.0 - STAGE_INSET.0, viewport.1 - STAGE_INSET.1);
    let scale = (max_w / item.width.max(1.)).min(max_h / item.height.max(1.)).min(2.);
    (item.width * scale, item.height * scale)
}

// The items either side of the current one, loaded unseen at their stage size so stepping shows them at once.
fn neighbours(viewer: &Viewer, viewport: (f32, f32)) -> Vec<AnyElement> {
    let around = [viewer.index.checked_sub(1), viewer.index.checked_add(1)];
    around
        .into_iter()
        .flatten()
        .filter_map(|i| viewer.items.get(i))
        .map(|item| {
            let (w, h) = stage_size(item, viewport);
            let url = match &item.kind {
                MediaKind::Image => discord::sized_image(&item.url, w, h, (item.width, item.height)),
                MediaKind::Video { poster } | MediaKind::Gif { poster } => poster.clone(),
            };
            img(url).absolute().size_px().opacity(0.).into_any_element()
        })
        .collect()
}

fn play_mark() -> impl IntoElement {
    ui::row().absolute().inset_0().justify_center().child(
        ui::row().size_6().rounded_full().bg(gpui_kit::black().opacity(0.6)).justify_center().text_color(gpui_kit::white()).child(Icon::new(Glyph::Play).size(ui::ICON_SM)),
    )
}

fn content_width(count: usize) -> f32 {
    count as f32 * STRIDE - GAP + 2. * PAD
}

fn thumb_x(index: usize) -> f32 {
    PAD + index as f32 * STRIDE
}

// The thumbnails to load: those within the visible stretch, MARGIN more either side. Before the strip
// has been laid out (`view` 0) it's the ones around `current`.
fn visible_range(scroll: f32, view: f32, count: usize, current: usize) -> Range<usize> {
    let (first, last) = if view > 0. {
        (((scroll - PAD) / STRIDE).floor().max(0.) as usize, ((scroll + view - PAD) / STRIDE).ceil().max(0.) as usize)
    } else {
        (current, current + 1)
    };
    first.saturating_sub(MARGIN).min(count)..(last + MARGIN).min(count)
}

// Where to scroll so thumbnail `index` shows whole: None when it already does, else centred, kept
// within the strip's ends.
fn reveal_offset(index: usize, scroll: f32, view: f32, content: f32) -> Option<f32> {
    let (start, end) = (thumb_x(index) - RING_OUT, thumb_x(index) + THUMB + RING_OUT);
    if start >= scroll && end <= scroll + view {
        return None;
    }
    let centred = thumb_x(index) + THUMB / 2. - view / 2.;
    Some(centred.clamp(0., (content - view).max(0.)))
}

// A message's images and videos: attachments, a forwarded message's, and embed images.
fn message_media(message: &Message) -> impl Iterator<Item = &Media> {
    std::iter::once(message).chain(message.forward.as_deref()).flat_map(|m| m.media.iter().chain(m.embeds.iter().filter(|e| !e.video).flat_map(|e| &e.images)))
}

fn holds(message: &Message, url: &str) -> bool {
    message_media(message).any(|m| m.url == url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_the_visible_stretch_and_a_margin() {
        // 400px shows thumbnails 0..=6 (the 7th starts at 388); MARGIN more after, none before 0.
        assert_eq!(visible_range(0., 400., 100, 0), 0..11);
        // Scrolled 640px: the first visible is 9 (starts at 580, ends 636 + gap), minus MARGIN.
        assert_eq!(visible_range(640., 400., 100, 0), 5..21);
        assert_eq!(visible_range(5000., 400., 20, 0), 20..20, "past the end loads nothing");
        assert_eq!(visible_range(0., 0., 20, 10), 6..15, "before layout: MARGIN either side of the current one");
        assert_eq!(visible_range(0., 0., 3, 1), 0..3);
    }

    #[test]
    fn reveals_only_what_is_out_of_view() {
        let content = content_width(20);
        assert_eq!(reveal_offset(2, 0., 400., content), None, "already whole on screen");
        assert_eq!(reveal_offset(10, 0., 400., content), Some(thumb_x(10) + THUMB / 2. - 200.), "centred");
        assert_eq!(reveal_offset(19, 0., 400., content), Some(content - 400.), "kept within the end");
        assert_eq!(reveal_offset(0, 300., 400., content), Some(0.), "kept within the start");
        assert_eq!(reveal_offset(6, 0., 400., content), Some(thumb_x(6) + THUMB / 2. - 200.), "a cut-off one counts as out of view");
    }

    #[test]
    fn an_items_message_is_the_one_that_carries_it() {
        let media = |url: &str| Media { url: url.into(), ..Default::default() };
        let forwarded = Message { forward: Some(Box::new(Message { media: vec![media("f")], ..Default::default() })), ..Default::default() };
        let embed = Message { embeds: vec![discord::Embed { images: vec![media("e")], ..Default::default() }], ..Default::default() };
        assert!(holds(&forwarded, "f") && holds(&embed, "e"));
        assert!(!holds(&embed, "f"));
    }

    #[test]
    fn stage_fits_the_window_without_passing_2x() {
        let media = |w, h| Media { url: String::new(), width: w, height: h, kind: MediaKind::Image, ..Default::default() };
        assert_eq!(stage_size(&media(4000., 2000.), (1400., 900.)), (1200., 600.));
        assert_eq!(stage_size(&media(100., 100.), (1400., 900.)), (200., 200.));
    }
}
