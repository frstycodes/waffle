// The viewer's picture: a click grows it 2.5× around the point clicked, and dragging or scrolling pans it
// within its edges. Its own view, so a drag redraws the picture and nothing under it.
use std::time::Duration;

use gpui_kit::{Animation, AnimationExt, Context, CursorStyle, IntoElement, MouseButton, Pixels, Point, Render, SharedString, WeakEntity, Window, div, prelude::*, px};

use super::{FOOT, stage_size};
use crate::{
    Waffle,
    discord::{self, Media},
    palette,
    ui::{self, Squircle},
};

const ZOOM: f32 = 2.5;
// A press that moves less than this is a click.
const SLOP: f32 = 4.;
// One line of a wheel that reports lines.
const WHEEL_LINE: f32 = 40.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Drag {
    from: Point<Pixels>,
    pan: (f32, f32),
    moved: bool,
}

pub(crate) struct ZoomStage {
    app: WeakEntity<Waffle>,
    // The picture on the stage; None while the viewer shows a video or a GIF.
    item: Option<Media>,
    // Counts pictures and zooms, to replay the matching animation once each.
    shown: usize,
    turns: usize,
    zoomed: bool,
    pan: (f32, f32),
    drag: Option<Drag>,
}

impl ZoomStage {
    pub(super) fn new(app: WeakEntity<Waffle>) -> Self {
        Self { app, item: None, shown: 0, turns: 0, zoomed: false, pan: (0., 0.), drag: None }
    }

    pub(super) fn show(&mut self, item: Option<Media>, cx: &mut Context<Self>) {
        *self = Self { item, shown: self.shown + 1, ..Self::new(self.app.clone()) };
        cx.notify();
    }

    pub(super) fn zoomed(&self) -> bool {
        self.zoomed
    }

    // Grows the picture around `at` (its middle when none), or puts it back.
    pub(super) fn toggle(&mut self, at: Option<Point<Pixels>>, window: &Window, cx: &mut Context<Self>) {
        let Some(item) = &self.item else { return };
        let view = viewport(window);
        let base = base_rect(stage_size(item, view), view);
        self.zoomed = !self.zoomed;
        self.turns += 1;
        if self.zoomed {
            let at = at.map_or((base.x + base.w / 2., base.y + base.h / 2.), |p| (f32::from(p.x), f32::from(p.y)));
            self.pan = clamp_pan(base, pan_around(base, at), view);
        }
        cx.notify();
        // The strip under the picture steps aside for a zoomed one, and the button's name changes.
        // lint-allow(waffle-notify): the media viewer is drawn by the root, over every column
        self.app.update(cx, |_, cx| cx.notify()).ok();
    }

    fn pan_to(&mut self, pan: (f32, f32), window: &Window, cx: &mut Context<Self>) {
        let Some(item) = &self.item else { return };
        let view = viewport(window);
        let pan = clamp_pan(base_rect(stage_size(item, view), view), pan, view);
        if pan != self.pan {
            self.pan = pan;
            cx.notify();
        }
    }

    fn drag_to(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let zoomed = self.zoomed;
        let Some(drag) = &mut self.drag else { return };
        let (dx, dy) = (f32::from(at.x - drag.from.x), f32::from(at.y - drag.from.y));
        drag.moved |= dx.abs().max(dy.abs()) >= SLOP;
        if zoomed && drag.moved {
            let pan = (drag.pan.0 + dx, drag.pan.1 + dy);
            self.pan_to(pan, window, cx);
        }
    }
}

impl Render for ZoomStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("ZoomStage");
        let root = div().absolute().inset_0();
        let Some(item) = self.item.clone() else { return root };
        let view = viewport(window);
        let base = base_rect(stage_size(&item, view), view);
        let full = zoomed_rect(base, self.pan);
        let sized = |r: Rect| discord::sized_image(&item.url, r.w, r.h, (item.width, item.height));
        let gif = crate::chat::is_gif(&item.url);
        // The sharper copy loads over the one already showing.
        let sharp = Some(sized(full)).filter(|url| !gif && self.zoomed && *url != sized(base));
        let app = self.app.clone();
        let picture = div()
            .id("viewer-picture")
            .absolute()
            .cursor(match (self.zoomed, self.drag.is_some()) {
                (false, _) => CursorStyle::PointingHand,
                (true, false) => CursorStyle::OpenHand,
                (true, true) => CursorStyle::ClosedHand,
            })
            .child(match gif {
                true => div().size_full().squircle(ui::RADIUS_MD).overflow_hidden().child(crate::gif::picture("viewer-picture".into(), &sized(if self.zoomed { full } else { base }), cx)).into_any_element(),
                false => crate::chat::or_broken(crate::chat::animated_image(sized(base)), palette::stage::strong()).size_full().squircle(ui::RADIUS_MD).into_any_element(),
            })
            .children(sharp.map(|url| gpui_kit::img(url).id("sharp").absolute().inset_0().size_full()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.drag = Some(Drag { from: event.position, pan: this.pan, moved: false });
                }),
            )
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                app.update(cx, |this, cx| this.open_viewer_menu(event.position, true, cx)).ok();
            });
        let (shown, turns, zoomed) = (self.shown, self.turns, self.zoomed);
        let picture = match turns {
            0 => place(picture, base).with_animation(SharedString::from(format!("viewer-{shown}")), Animation::new(Duration::from_millis(140)), |el, t| el.opacity(t)).into_any_element(),
            _ => picture
                .with_animation(
                    SharedString::from(format!("viewer-zoom-{shown}-{turns}")),
                    Animation::new(Duration::from_millis(200)).with_easing(|t| crate::motion::ease_move().sample(t)),
                    move |el, t| place(el, between(base, full, if zoomed { t } else { 1. - t })),
                )
                .into_any_element(),
        };
        root.child(picture)
            .on_mouse_move(cx.listener(|this, event: &gpui_kit::MouseMoveEvent, window, cx| match event.pressed_button {
                Some(MouseButton::Left) => this.drag_to(event.position, window, cx),
                // Let go outside the window: the drag is over.
                _ => this.drag = None,
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &gpui_kit::MouseUpEvent, window, cx| {
                    if this.drag.take().is_some_and(|drag| !drag.moved) {
                        this.toggle(Some(event.position), window, cx);
                    }
                }),
            )
            .on_scroll(cx.listener(|this, event: &gpui_kit::ScrollEvent, window, cx| {
                if this.zoomed {
                    cx.stop_propagation();
                    let by = event.delta.pixel_delta(px(WHEEL_LINE));
                    this.pan_to((this.pan.0 + f32::from(by.x), this.pan.1 + f32::from(by.y)), window, cx);
                }
            }))
    }
}

fn viewport(window: &Window) -> (f32, f32) {
    let size = window.viewport_size();
    (f32::from(size.width), f32::from(size.height))
}

fn place(el: gpui_kit::Stateful<gpui_kit::Div>, r: Rect) -> gpui_kit::Stateful<gpui_kit::Div> {
    el.left(px(r.x)).top(px(r.y)).w(px(r.w)).h(px(r.h))
}

// The picture unzoomed: centred over the room the strip leaves.
fn base_rect((w, h): (f32, f32), view: (f32, f32)) -> Rect {
    Rect { x: (view.0 - w) / 2., y: (view.1 - FOOT - h) / 2., w, h }
}

fn zoomed_rect(base: Rect, pan: (f32, f32)) -> Rect {
    let (w, h) = (base.w * ZOOM, base.h * ZOOM);
    Rect { x: base.x + (base.w - w) / 2. + pan.0, y: base.y + (base.h - h) / 2. + pan.1, w, h }
}

fn between(a: Rect, b: Rect, t: f32) -> Rect {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rect { x: mix(a.x, b.x), y: mix(a.y, b.y), w: mix(a.w, b.w), h: mix(a.h, b.h) }
}

// The pan that leaves the point at `at` where it is as the picture grows.
fn pan_around(base: Rect, at: (f32, f32)) -> (f32, f32) {
    let off = (at.0 - (base.x + base.w / 2.), at.1 - (base.y + base.h / 2.));
    (off.0 * (1. - ZOOM), off.1 * (1. - ZOOM))
}

// Kept so no gap opens beside a picture larger than the window; one that fits across sits in its middle.
fn clamp_pan(base: Rect, pan: (f32, f32), view: (f32, f32)) -> (f32, f32) {
    let free = zoomed_rect(base, (0., 0.));
    let axis = |pan: f32, at: f32, len: f32, view: f32| if len > view { pan.clamp(view - len - at, -at) } else { (view - len) / 2. - at };
    (axis(pan.0, free.x, free.w, view.0), axis(pan.1, free.y, free.h, view.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: (f32, f32) = (1000., 860.);

    #[test]
    fn zooming_keeps_the_clicked_point_under_the_pointer() {
        let base = base_rect((800., 600.), VIEW);
        assert_eq!(base, Rect { x: 100., y: 100., w: 800., h: 600. });
        let at = (300., 250.);
        let r = zoomed_rect(base, clamp_pan(base, pan_around(base, at), VIEW));
        let fraction = ((at.0 - r.x) / r.w, (at.1 - r.y) / r.h);
        assert!((fraction.0 - 0.25).abs() < 1e-4 && (fraction.1 - 0.25).abs() < 1e-4, "{fraction:?}");
    }

    #[test]
    fn panning_stops_at_the_pictures_edges() {
        let base = base_rect((800., 600.), VIEW);
        let far = zoomed_rect(base, clamp_pan(base, (9999., -9999.), VIEW));
        assert_eq!(far.x, 0.);
        assert_eq!(far.y + far.h, VIEW.1);
    }

    #[test]
    fn a_picture_still_smaller_than_the_window_stays_centred() {
        let base = base_rect((100., 100.), VIEW);
        let r = zoomed_rect(base, clamp_pan(base, (300., 300.), VIEW));
        assert_eq!((r.x, r.y), (375., 305.));
    }
}
