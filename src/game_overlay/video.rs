// Someone's stream or camera over the game: a widget while the overlay is open, and the bare picture where you left
// it while you play, if it's pinned.
use gpui_kit::{AnyElement, App, Context, ImageSource, IntoElement, ObjectFit, ParentElement, SharedString, Styled, Window, div, prelude::*, px};

use super::{GameOverlay, Widget, widgets::header_text};
use crate::{Waffle, ui::prelude::*};

const EMPTY: &str = "No one is sharing video. Cameras and the streams you watch show up here.";
// The select's trigger, which its list opens under.
const SELECT_HEIGHT: f32 = 40.;

// A picture there is to show: "stream:<id>" or "user:<id>", as the call's tiles are keyed.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Picture {
    pub key: String,
    pub name: SharedString,
}

// The picked picture while it lasts, else the first there is.
fn shown<'a>(pictures: &'a [Picture], picked: Option<&str>) -> Option<&'a Picture> {
    pictures.iter().find(|p| Some(p.key.as_str()) == picked).or(pictures.first())
}

impl Waffle {
    // The streams we watch, then the cameras on, not our own.
    pub(super) fn overlay_pictures(&self, cx: &App) -> Vec<Picture> {
        let Some(call) = &self.call else { return Vec::new() };
        let me = self.my_id();
        let streams = call.watching.iter().filter(|w| w.streamer_id != me && w.frame.is_some()).map(|w| Picture { key: format!("stream:{}", w.streamer_id), name: format!("{}'s stream", self.user_name(&w.streamer_id, cx)).into() });
        let mut cameras: Vec<&String> = call.cameras.keys().filter(|id| *id != me).collect();
        cameras.sort();
        streams.chain(cameras.into_iter().map(|id| Picture { key: format!("user:{id}"), name: self.user_name(id, cx).into() })).collect()
    }

    // A new frame of one picture: the overlay redraws only while it shows that one.
    pub(crate) fn redraw_overlay_video(&self, key: &str, cx: &mut App) {
        if self.games.overlay_video.as_deref() != Some(key) {
            return;
        }
        if let Some(handle) = self.games.overlay {
            // lint-allow(global-notify): notifies the overlay window's own view, for a frame it shows
            _ = handle.update(cx, |_, _, cx| cx.notify());
        }
    }
}

impl GameOverlay {
    // Which picture is on screen now, open or locked.
    fn on_screen(&self) -> Option<&Picture> {
        let on = if self.open { self.show_video } else { self.snap.prefs.pin_video };
        shown(&self.snap.pictures, self.video.as_deref()).filter(|_| on)
    }

    // Tells the app which picture the overlay shows, so its frames keep coming with Waffle's window hidden.
    pub(super) fn publish_video(&self, cx: &mut Context<Self>) {
        let key = self.on_screen().map(|p| p.key.clone());
        let known = self.waffle.upgrade().is_some_and(|w| w.read(cx).games.overlay_video == key);
        if !known {
            self.with_waffle(cx, |w, _| w.games.overlay_video = key);
        }
    }

    fn picture(&self, cx: &App) -> Option<AnyElement> {
        let (kind, id) = self.on_screen()?.key.split_once(':')?;
        let waffle = self.waffle.upgrade()?;
        let call = waffle.read(cx).call.as_ref()?;
        let frame = if kind == "stream" { call.watched(id)?.frame.clone()? } else { call.cameras.get(id)?.clone() };
        Some(ui::media(ImageSource::Render(frame), ui::all(ui::RADIUS_MD)).size_full().object_fit(ObjectFit::Contain).into_any_element())
    }

    pub(super) fn locked_video(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let picture = self.picture(cx)?;
        let [x, y, w, h] = self.rect(Widget::Video, window);
        Some(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).child(picture).into_any_element())
    }

    pub(super) fn video_widget(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let title = self.on_screen().map_or_else(|| "Video".into(), |p| p.name.clone());
        let header = ui::row().flex_1().min_w_0().gap_1().child(header_text(title, None, cx)).child(self.pin(Widget::Video, self.snap.prefs.pin_video, cx)).into_any_element();
        let body = match self.picture(cx) {
            Some(picture) => div().size_full().px_1p5().child(picture).into_any_element(),
            None => ui::col().p_4().text_color(palette::muted(cx)).child(EMPTY).into_any_element(),
        };
        let footer = (self.snap.pictures.len() > 1).then(|| self.picture_select(cx));
        self.widget(Widget::Video, header, body, footer, window, cx)
    }

    fn picture_select(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = shown(&self.snap.pictures, self.video.as_deref()).cloned().unwrap_or(Picture { key: String::new(), name: SharedString::default() });
        let trigger = ui::Select::new("overlay-picture", None, chosen.name, self.choosing_video, cx).on_click(cx.listener(|this, _, _, cx| {
            this.choosing_video = !this.choosing_video;
            cx.notify();
        }));
        let options = self.choosing_video.then(|| {
            let options: Vec<(String, String)> = self.snap.pictures.iter().map(|p| (p.key.clone(), p.name.to_string())).collect();
            let (choose, close) = (cx.weak_entity(), cx.weak_entity());
            let on_choose = move |key: String, _: &mut Window, cx: &mut App| {
                _ = choose.update(cx, |this, cx| {
                    (this.video, this.choosing_video) = (Some(key), false);
                    this.publish_video(cx);
                    cx.notify();
                })
            };
            let on_dismiss = move |_: &mut Window, cx: &mut App| {
                _ = close.update(cx, |this, cx| {
                    this.choosing_video = false;
                    cx.notify();
                })
            };
            ui::Select::options("overlay-picture-list", &options, &chosen.key, SELECT_HEIGHT, on_choose, on_dismiss, cx)
        });
        div().relative().w_full().child(trigger).children(options).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_picture_that_ended_gives_way_to_the_first() {
        let pictures = ["stream:1", "user:2"].map(|key| Picture { key: key.into(), name: key.into() });
        assert_eq!(shown(&pictures, Some("user:2")).unwrap().key, "user:2");
        assert_eq!(shown(&pictures, Some("user:9")).unwrap().key, "stream:1");
        assert_eq!(shown(&[], Some("user:2")), None);
    }
}
