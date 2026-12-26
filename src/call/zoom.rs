// Zoom and pan inside a stream tile: scroll to zoom toward the pointer, drag to pan, and a small bar that
// names the level (100% to 400%) and resets it. The state lives on the stream being watched, so it ends with it.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{Bounds, CursorStyle, MouseMoveEvent, ScrollEvent};

use super::*;

pub(crate) const MAX_ZOOM: f32 = 4.;
// What the bar's buttons move the level by.
const BUTTON_STEP: f32 = 0.25;
// Zoom per pixel of scrolling, and the pixels a notched wheel's line counts for.
const WHEEL_RATE: f32 = 0.0025;
const WHEEL_LINE: f32 = 20.;
// A press that moves less than this is a click, not a pan.
const DRAG_SLOP: f32 = 4.;
// The bar's rest and hover looks, over whatever the stream shows.
const BAR_FILL: f32 = 0.66;
const BAR_HOVER: f32 = 0.14;
// How far the bar sits above the tile's foot: a card has its name line there, a focused stream nothing.
const BAR_ABOVE_FOOT: f32 = 40.;
const BAR_BOTTOM: f32 = 16.;

#[derive(Clone, Default)]
pub(crate) struct Zoom {
    level: f32,
    // The picture's offset from centred, in tile widths and heights.
    pan: (f32, f32),
    // Where a press began, and whether it has moved far enough to be a drag (which then isn't a click).
    press: Option<(f32, f32)>,
    dragged: bool,
    // Where the tile was last painted, so a pointer position says which part of the picture it's over.
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Zoom {
    fn level(&self) -> f32 {
        self.level.max(1.)
    }

    pub(crate) fn is_zoomed(&self) -> bool {
        self.level() > 1.
    }

    // Moves to `level` keeping the picture point under `anchor` (tile fractions from its centre) where it is.
    fn zoom_to(&mut self, level: f32, anchor: (f32, f32)) -> bool {
        let (before, now) = (self.level(), level.clamp(1., MAX_ZOOM));
        let point = |pan: f32, anchor: f32| anchor - now * (anchor - pan) / before;
        let next = Self { level: now, pan: (point(self.pan.0, anchor.0), point(self.pan.1, anchor.1)), ..self.clone() };
        self.apply(next)
    }

    fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        let next = Self { pan: (self.pan.0 + dx, self.pan.1 + dy), ..self.clone() };
        self.apply(next)
    }

    // The picture always covers the tile: it can move by half of what the zoom adds.
    fn apply(&mut self, mut next: Self) -> bool {
        let reach = (next.level() - 1.) / 2.;
        next.pan = (next.pan.0.clamp(-reach, reach), next.pan.1.clamp(-reach, reach));
        let changed = (next.level(), next.pan) != (self.level(), self.pan);
        (self.level, self.pan) = (next.level, next.pan);
        changed
    }

    // The tile's painted size, else the one it was laid out at.
    fn size(&self, fallback: (f32, f32)) -> (f32, f32) {
        let b = self.bounds.get();
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        if w > 0. && h > 0. { (w, h) } else { fallback }
    }

    // A window position as a fraction of the tile from its centre; the centre itself before it has painted.
    fn anchor(&self, at: gpui_kit::Point<Pixels>, fallback: (f32, f32)) -> (f32, f32) {
        let b = self.bounds.get();
        let (w, h) = self.size(fallback);
        if f32::from(b.size.width) <= 0. {
            return (0., 0.);
        }
        ((f32::from(at.x - b.origin.x) - w / 2.) / w, (f32::from(at.y - b.origin.y) - h / 2.) / h)
    }
}

impl Waffle {
    // The stream's picture, scaled and moved as its zoom says. The tile clips what leaves it.
    pub(super) fn zoomed_picture(&self, picture: AnyElement, zoom: &Zoom, size: TileSize) -> AnyElement {
        if !zoom.is_zoomed() {
            return picture;
        }
        let (w, h) = zoom.size(tiles::effect_area(size));
        div().absolute().inset_0().scale(zoom.level()).translate(gpui_kit::point(px(zoom.pan.0 * w), px(zoom.pan.1 * h))).child(picture).into_any_element()
    }

    // Records where the tile is painted, for the pointer maths.
    pub(super) fn zoom_probe(&self, zoom: &Zoom) -> impl IntoElement {
        let bounds = zoom.bounds.clone();
        gpui_kit::canvas(move |at, _, _| bounds.set(at), |_, _, _, _| {}).absolute().size_full()
    }

    fn change_zoom(&mut self, streamer: &str, change: impl FnOnce(&mut Zoom) -> bool, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        let Some(watching) = call.watching.iter_mut().find(|w| w.streamer_id == streamer) else { return };
        if change(&mut watching.zoom) {
            self.redraw(Column::Main, cx);
        }
    }

    pub(super) fn zoom_wheel(&mut self, streamer: &str, e: &ScrollEvent, size: TileSize, cx: &mut Context<Self>) {
        let scrolled = f32::from(e.delta.pixel_delta(px(WHEEL_LINE)).y);
        let fallback = tiles::effect_area(size);
        // Scrolling out of an unzoomed picture is the stage's to scroll.
        if scrolled > 0. || self.stream_zoom(streamer) > 1. {
            cx.stop_propagation();
        }
        self.change_zoom(streamer, |z| z.zoom_to(z.level() * (scrolled * WHEEL_RATE).exp(), z.anchor(e.position, fallback)), cx);
    }

    pub(super) fn zoom_press(&mut self, streamer: &str, at: gpui_kit::Point<Pixels>) {
        let Some(call) = &mut self.call else { return };
        if let Some(w) = call.watching.iter_mut().find(|w| w.streamer_id == streamer) {
            (w.zoom.press, w.zoom.dragged) = (Some((f32::from(at.x), f32::from(at.y))), false);
        }
    }

    pub(super) fn zoom_drag(&mut self, streamer: &str, e: &MouseMoveEvent, size: TileSize, cx: &mut Context<Self>) {
        let fallback = tiles::effect_area(size);
        self.change_zoom(streamer, |z| {
            let Some(from) = z.press.filter(|_| e.pressed_button == Some(MouseButton::Left) && z.is_zoomed()) else { return false };
            let to = (f32::from(e.position.x), f32::from(e.position.y));
            z.dragged |= (to.0 - from.0).hypot(to.1 - from.1) > DRAG_SLOP;
            if !z.dragged {
                return false;
            }
            let (w, h) = z.size(fallback);
            z.press = Some(to);
            z.pan_by((to.0 - from.0) / w, (to.1 - from.1) / h)
        }, cx);
    }

    pub(super) fn zoom_release(&mut self, streamer: &str) {
        let Some(call) = &mut self.call else { return };
        if let Some(w) = call.watching.iter_mut().find(|w| w.streamer_id == streamer) {
            w.zoom.press = None;
        }
    }

    // Whether the click that ends a pan is spent: it moved the picture, so it doesn't focus the tile.
    pub(super) fn zoom_took_click(&mut self, streamer: &str) -> bool {
        let Some(call) = &mut self.call else { return false };
        call.watching.iter_mut().find(|w| w.streamer_id == streamer).is_some_and(|w| std::mem::take(&mut w.zoom.dragged))
    }

    pub(crate) fn set_stream_zoom(&mut self, streamer: &str, level: f32, cx: &mut Context<Self>) {
        self.change_zoom(streamer, |z| z.zoom_to(level, (0., 0.)), cx);
    }

    pub(crate) fn stream_zoom(&self, streamer: &str) -> f32 {
        self.call.as_ref().and_then(|c| c.watched(streamer)).map_or(1., |w| w.zoom.level())
    }

    // The level and its Reset, bottom centre of the tile; held in view while zoomed, else on hover. A drag hint
    // shows with it.
    pub(super) fn zoom_bar(&self, streamer: &str, zoom: &Zoom, group: SharedString, size: TileSize, cx: &mut Context<Self>) -> impl IntoElement {
        let (zoomed, level) = (zoom.is_zoomed(), zoom.level());
        let step = |id: &'static str, glyph, tip, to: f32| {
            let streamer = streamer.to_owned();
            bare_zoom_button(SharedString::from(format!("{id}-{streamer}")), glyph, tip).disabled(to == level).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_stream_zoom(&streamer, to, cx);
            }))
        };
        let reset = {
            let streamer = streamer.to_owned();
            ui::Button::new(SharedString::from(format!("zoom-reset-{streamer}"))).scope(zoom_scope()).size(ui::ButtonSize::Sm).child("Reset").disabled(!zoomed).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_stream_zoom(&streamer, 1., cx);
            }))
        };
        let percent = div().min_w_12().text_center().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(gpui_kit::white()).child(format!("{}%", (level * 100.).round()));
        let bottom = if matches!(size, TileSize::Card(_)) { BAR_ABOVE_FOOT } else { BAR_BOTTOM };
        // lint-allow(custom-mark): ui::media_label has no buttons and ui::pill is a role chip; this is a control bar floating over the stream, not a corner mark
        let bar = ui::row()
            .id(SharedString::from(format!("zoom-bar-{streamer}")))
            .occlude()
            .absolute()
            .bottom(px(bottom))
            .left_1_2()
            .gap_0p5()
            .p_0p5()
            .squircle(ui::RADIUS_LG)
            .bg(gpui_kit::black().opacity(BAR_FILL))
            .child(step("zoom-out", Glyph::Minus, "Zoom out", (level - BUTTON_STEP).max(1.)))
            .child(percent)
            .child(step("zoom-in", Glyph::Plus, "Zoom in", (level + BUTTON_STEP).min(MAX_ZOOM)))
            .child(reset);
        let hint = zoomed.then(|| ui::media_label().absolute().top_2().left_2().child("Drag to pan"));
        div().absolute().inset_0().opacity(if zoomed { 1. } else { 0. }).group_hover(group, |s| s.opacity(1.)).child(bar).children(hint)
    }

    pub(super) fn zoom_cursor(zoom: &Zoom) -> CursorStyle {
        match (zoom.is_zoomed(), zoom.press.is_some()) {
            (true, true) => CursorStyle::ClosedHand,
            (true, false) => CursorStyle::OpenHand,
            _ => CursorStyle::PointingHand,
        }
    }
}

fn zoom_scope() -> ui::ButtonScope {
    ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: stage::wash(BAR_HOVER), ink: gpui_kit::white(), ink_hover: gpui_kit::white() }
}

fn bare_zoom_button(id: SharedString, glyph: Glyph, tip: &'static str) -> ui::Button {
    ui::Button::new(id).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).scope(zoom_scope()).icon(glyph).tooltip_text(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zoom(level: f32) -> Zoom {
        Zoom { level, ..Default::default() }
    }

    #[test]
    fn the_level_stays_between_100_and_400_percent() {
        let mut z = Zoom::default();
        assert!(!z.is_zoomed());
        z.zoom_to(9., (0., 0.));
        assert_eq!(z.level(), MAX_ZOOM);
        z.zoom_to(0.2, (0., 0.));
        assert_eq!(z.level(), 1.);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_still() {
        let mut z = zoom(1.);
        // The pointer is a quarter tile right of centre; that picture point is at 0.25 before and after.
        z.zoom_to(2., (0.25, 0.));
        assert!((z.pan.0 - (0.25 - 2. * 0.25)).abs() < 1e-6, "{:?}", z.pan);
    }

    #[test]
    fn the_picture_cannot_be_dragged_off_the_tile() {
        let mut z = zoom(2.);
        z.pan_by(5., -5.);
        assert_eq!(z.pan, (0.5, -0.5));
        assert!(!z.pan_by(1., 0.), "already at the edge");
        z.zoom_to(1., (0., 0.));
        assert_eq!(z.pan, (0., 0.), "back at 100% it is centred again");
    }
}
