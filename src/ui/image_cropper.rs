// Cropping a picture to a shape before it's used: the picture moves and grows behind a fixed window, everything
// outside the window dimmed.
use std::{io::Cursor, sync::Arc};

use gpui_kit::{
    App, Bounds, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, PathBuilder, Pixels, Point, Render, RenderImage, RenderOnce, ScrollEvent, StatefulInteractiveElement,
    Styled, Window, canvas, div, point, px,
};
use image::{DynamicImage, GenericImageView, imageops::FilterType};

use super::{Button, ButtonSize, ButtonVariant, ICON_MD, Icon, RADIUS_XS, Slider, TEXT_XS, all, col, media, palette, row};
use crate::icons::Glyph;

// The cropper's stage, and the least room it leaves around the window it cuts.
const STAGE: (f32, f32) = (472., 300.);
const STAGE_MARGIN: f32 = 16.;
const MAX_ZOOM: f32 = 4.;
// The picture on screen is a copy this large at most; the crop itself is cut from the original.
const PREVIEW_SIDE: u32 = 1200;
// How much a wheel notch zooms, per pixel scrolled.
const WHEEL_ZOOM: f32 = 0.004;
const LINE_PIXELS: f32 = 20.;
// How far an arrow key moves the picture, and with Shift held.
const NUDGE: f32 = 4.;
const NUDGE_FAR: f32 = 40.;
// The window's edge, and points per quarter circle when a corner is flattened.
const WINDOW_EDGE: f32 = 2.;
const CORNER_STEPS: usize = 12;
const JPEG_QUALITY: u8 = 92;

// The shape a cropper cuts: a circle, or a rectangle of a width-to-height ratio.
// Keywords: crop shape, circle mask, aspect ratio, avatar crop, banner crop
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CropMask {
    Circle,
    Ratio(f32),
}

impl CropMask {
    fn ratio(self) -> f32 {
        match self {
            CropMask::Circle => 1.,
            CropMask::Ratio(ratio) => ratio.max(0.01),
        }
    }

    // The largest window of this shape the stage holds.
    fn window(self) -> (f32, f32) {
        let (w, h) = (STAGE.0 - 2. * STAGE_MARGIN, STAGE.1 - 2. * STAGE_MARGIN);
        let ratio = self.ratio();
        if w / h > ratio { (h * ratio, h) } else { (w, w / ratio) }
    }
}

// What a cropper holds while someone works on it: the picture, how far it's zoomed, moved and turned.
// Keywords: crop state, zoom, pan, rotate, picture editing
pub struct CropperState {
    source: Arc<DynamicImage>,
    preview: DynamicImage,
    shown: Arc<RenderImage>,
    mask: CropMask,
    zoom: f32,
    // The picture's centre from the window's, in stage pixels.
    offset: (f32, f32),
    turns: u8,
    grabbed: Option<(Point<Pixels>, (f32, f32))>,
}

// A cut on its way to being encoded, which belongs off the UI thread.
// Keywords: crop result, encode picture
pub struct Crop {
    source: Arc<DynamicImage>,
    turns: u8,
    area: (f32, f32, f32, f32),
    output: (u32, u32),
}

struct CropDrag;

struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl CropperState {
    pub fn new(source: DynamicImage, mask: CropMask) -> Self {
        let preview = match source.width().max(source.height()) > PREVIEW_SIDE {
            true => source.resize(PREVIEW_SIDE, PREVIEW_SIDE, FilterType::Triangle),
            false => source.clone(),
        };
        Self { shown: drawable(&preview), source: Arc::new(source), preview, mask, zoom: 1., offset: (0., 0.), turns: 0, grabbed: None }
    }

    // The picture's size on the stage: it always covers the window.
    fn drawn(&self) -> (f32, f32) {
        let (w, h) = turned(self.source.dimensions(), self.turns);
        let scale = fit(w, h, self.mask.window()) * self.zoom;
        (w * scale, h * scale)
    }

    fn hold(&mut self) {
        let (window, drawn) = (self.mask.window(), self.drawn());
        self.offset = clamp(self.offset, drawn, window);
    }

    // Whether the picture can move at all: it reaches past the window on some side.
    fn movable(&self) -> bool {
        let (window, drawn) = (self.mask.window(), self.drawn());
        drawn.0 - window.0 > 0.5 || drawn.1 - window.1 > 0.5
    }

    // Moves the picture by one arrow key; false for any other key.
    fn nudge(&mut self, key: &str, far: bool, cx: &mut Context<Self>) -> bool {
        let step = if far { NUDGE_FAR } else { NUDGE };
        let (x, y) = match key {
            "left" => (-step, 0.),
            "right" => (step, 0.),
            "up" => (0., -step),
            "down" => (0., step),
            _ => return false,
        };
        let before = self.offset;
        self.offset = (before.0 + x, before.1 + y);
        self.hold();
        if self.offset != before {
            cx.notify();
        }
        true
    }

    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(1., MAX_ZOOM);
        if zoom == self.zoom {
            return;
        }
        // What's in the middle of the window stays there.
        let grow = zoom / self.zoom;
        self.offset = (self.offset.0 * grow, self.offset.1 * grow);
        self.zoom = zoom;
        self.hold();
        cx.notify();
    }

    fn rotate(&mut self, cx: &mut Context<Self>) {
        self.turns = (self.turns + 1) % 4;
        self.offset = (-self.offset.1, self.offset.0);
        self.hold();
        self.redraw_picture(cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        let turned = std::mem::take(&mut self.turns) != 0;
        (self.zoom, self.offset) = (1., (0., 0.));
        match turned {
            true => self.redraw_picture(cx),
            false => cx.notify(),
        }
    }

    fn redraw_picture(&mut self, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.shown, drawable(&turn(&self.preview, self.turns)));
        cx.drop_image(old, None);
        cx.notify();
    }

    fn untouched(&self) -> bool {
        self.zoom == 1. && self.offset == (0., 0.) && self.turns == 0
    }

    // The cut as it stands, no larger than `output` and never blown up past the picture's own pixels.
    pub fn crop(&self, output: (u32, u32)) -> Crop {
        let (w, h) = turned(self.source.dimensions(), self.turns);
        let window = self.mask.window();
        let area = area((w, h), window, fit(w, h, window) * self.zoom, self.offset);
        Crop { source: self.source.clone(), turns: self.turns, area, output }
    }
}

impl Crop {
    // The encoded picture and its MIME type: PNG where it has see-through parts, JPEG otherwise.
    pub fn encode(self) -> Option<(Vec<u8>, &'static str)> {
        let picture = turn(&self.source, self.turns);
        let (x, y, w, h) = self.area;
        let cut = picture.crop_imm(x.round() as u32, y.round() as u32, (w.round() as u32).max(1), (h.round() as u32).max(1));
        let cut = match cut.width() > self.output.0 {
            true => cut.resize_exact(self.output.0, self.output.1, FilterType::Lanczos3),
            false => cut,
        };
        let mut bytes = Vec::new();
        let see_through = cut.color().has_alpha() && cut.to_rgba8().pixels().any(|p| p.0[3] < 255);
        if see_through {
            cut.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
            return Some((bytes, "image/png"));
        }
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY).encode_image(&cut.to_rgb8()).ok()?;
        Some((bytes, "image/jpeg"))
    }
}

fn turned((w, h): (u32, u32), turns: u8) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if turns % 2 == 1 { (h, w) } else { (w, h) }
}

fn turn(picture: &DynamicImage, turns: u8) -> DynamicImage {
    match turns % 4 {
        1 => picture.rotate90(),
        2 => picture.rotate180(),
        3 => picture.rotate270(),
        _ => picture.clone(),
    }
}

// The scale at which a `w` by `h` picture just covers the window.
fn fit(w: f32, h: f32, window: (f32, f32)) -> f32 {
    (window.0 / w).max(window.1 / h)
}

fn clamp(offset: (f32, f32), drawn: (f32, f32), window: (f32, f32)) -> (f32, f32) {
    let one = |at: f32, drawn: f32, window: f32| {
        let room = ((drawn - window) / 2.).max(0.);
        at.clamp(-room, room)
    };
    (one(offset.0, drawn.0, window.0), one(offset.1, drawn.1, window.1))
}

// The part of a picture the window shows, as x, y, width and height in the picture's own pixels.
fn area((w, h): (f32, f32), window: (f32, f32), scale: f32, offset: (f32, f32)) -> (f32, f32, f32, f32) {
    let (cw, ch) = ((window.0 / scale).min(w), (window.1 / scale).min(h));
    let x = (w / 2. - offset.0 / scale - cw / 2.).clamp(0., w - cw);
    let y = (h / 2. - offset.1 / scale - ch / 2.).clamp(0., h - ch);
    (x, y, cw, ch)
}

// gpui draws BGRA.
fn drawable(picture: &DynamicImage) -> Arc<RenderImage> {
    let mut buffer = picture.to_rgba8();
    for pixel in buffer.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

// The veil over the stage with the window cut out of it (lyon fills even-odd), and the window's edge.
fn paint_veil(bounds: Bounds<Pixels>, mask: CropMask, window: &mut Window, cx: &App) {
    let (w, h) = mask.window();
    let radius = if mask == CropMask::Circle { w / 2. } else { RADIUS_XS };
    let centre = bounds.center();
    let corners = [(1., -1., -90f32), (1., 1., 0.), (-1., 1., 90.), (-1., -1., 180.)];
    let hole: Vec<Point<Pixels>> = corners
        .iter()
        .flat_map(|&(sx, sy, from)| {
            (0..=CORNER_STEPS).map(move |i| {
                let angle = (from + 90. * i as f32 / CORNER_STEPS as f32).to_radians();
                point(centre.x + px(sx * (w / 2. - radius) + radius * angle.cos()), centre.y + px(sy * (h / 2. - radius) + radius * angle.sin()))
            })
        })
        .collect();
    let mut veil = PathBuilder::fill();
    veil.add_polygon(&[bounds.origin, bounds.top_right(), bounds.bottom_right(), bounds.bottom_left()], true);
    veil.add_polygon(&hole, true);
    if let Ok(path) = veil.build() {
        window.paint_path(path, palette::scrim(cx));
    }
    let mut edge = PathBuilder::stroke(px(WINDOW_EDGE));
    edge.add_polygon(&hole, true);
    if let Ok(path) = edge.build() {
        window.paint_path(path, palette::stage::strong());
    }
}

// Crops a picture to a circle or a ratio: drag or press the arrow keys to move it, scroll or slide to zoom, turn it a quarter at a time,
// or start over. `CropperState::crop` gives the cut.
// Keywords: image cropper, crop, avatar editor, banner editor, zoom, rotate, edit image, picture
#[derive(IntoElement)]
pub struct ImageCropper {
    state: Entity<CropperState>,
}

impl ImageCropper {
    pub fn new(state: &Entity<CropperState>) -> Self {
        Self { state: state.clone() }
    }
}

impl RenderOnce for ImageCropper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.state.entity_id();
        // Off screen for good, its picture leaves the graphics memory with it.
        window.use_keyed_state(("cropper-picture", id), cx, |_, cx| {
            // lint-allow(detached-task): ends with the keyed state it is about
            cx.on_release(|cropped: &mut Entity<CropperState>, cx| {
                let shown = cropped.read(cx).shown.clone();
                cx.drop_image(shown, None);
            })
            .detach();
            self.state.clone()
        });
        // It takes the keyboard as it opens, so the arrows move the picture at once.
        let focus = window.use_keyed_state(("cropper-focus", id), cx, |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            focus
        });
        let focus = focus.read(cx).clone();
        let state = self.state.read(cx);
        let hint = if state.movable() { "↑↓←→ to reposition. Hold Shift to move faster." } else { "Zoom in to enable repositioning" };
        let (mask, zoom, offset, drawn, untouched) = (state.mask, state.zoom, state.offset, state.drawn(), state.untouched());
        let picture = media(gpui_kit::ImageSource::Render(state.shown.clone()), all(0.))
            .absolute()
            .left(px((STAGE.0 - drawn.0) / 2. + offset.0))
            .top(px((STAGE.1 - drawn.1) / 2. + offset.1))
            .w(px(drawn.0))
            .h(px(drawn.1));
        let veil = canvas(|_, _, _| {}, move |bounds, _, window, cx| paint_veil(bounds, mask, window, cx)).absolute().size_full();
        let moving = self.state.clone();
        let stage = div()
            .id(("cropper-stage", id))
            .relative()
            .w(px(STAGE.0))
            .max_w_full()
            .h(px(STAGE.1))
            .flex_none()
            .overflow_hidden()
            .bg(palette::surface(palette::Level::Page, cx))
            .cursor_grab()
            .track_focus(&focus)
            .on_key_down(window.listener_for(&self.state, |s, e: &gpui_kit::KeyDownEvent, _, cx| {
                if s.nudge(&e.keystroke.key, e.keystroke.modifiers.shift, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(picture)
            .child(veil)
            .on_mouse_down(MouseButton::Left, window.listener_for(&self.state, |s, e: &MouseDownEvent, _, _| s.grabbed = Some((e.position, s.offset))))
            .on_scroll(window.listener_for(&self.state, |s, e: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let by = f32::from(e.delta.pixel_delta(px(LINE_PIXELS)).y);
                s.set_zoom(s.zoom * (1. + by * WHEEL_ZOOM).max(0.1), cx);
            }))
            .on_drag(CropDrag, |_, _, _, cx| gpui_kit::AppContext::new(cx, |_| Nothing))
            .on_drag_move(move |e: &gpui_kit::DragMoveEvent<CropDrag>, _, cx| {
                let at = e.event.position;
                moving.update(cx, |s, cx| {
                    let Some((from, was)) = s.grabbed else { return };
                    let before = s.offset;
                    s.offset = (was.0 + f32::from(at.x - from.x), was.1 + f32::from(at.y - from.y));
                    s.hold();
                    if s.offset != before {
                        cx.notify();
                    }
                });
            });
        let zooming = self.state.clone();
        let slider = Slider::new(("cropper-zoom", id)).value((zoom - 1.) / (MAX_ZOOM - 1.)).on_value_change(move |v, _, cx| zooming.update(cx, |s, cx| s.set_zoom(1. + v * (MAX_ZOOM - 1.), cx)));
        let rotate = Button::new(("cropper-rotate", id)).variant(ButtonVariant::Ghost).size(ButtonSize::IconSm).icon(Glyph::Retry).tooltip_text("Rotate").on_click(window.listener_for(&self.state, |s, _, _, cx| s.rotate(cx)));
        let reset = Button::new(("cropper-reset", id)).variant(ButtonVariant::Ghost).disabled(untouched).child("Reset").on_click(window.listener_for(&self.state, |s, _, _, cx| s.reset(cx)));
        let controls = row()
            .gap_3()
            .child(Icon::new(Glyph::Image).size(ICON_MD).flex_none().text_color(palette::muted(cx)))
            .child(div().flex_1().min_w_0().child(slider))
            .child(rotate)
            .child(reset);
        let hint = row().justify_center().text_size(TEXT_XS).text_color(palette::muted(cx)).child(hint);
        col().gap_3().child(row().justify_center().child(stage)).child(hint).child(controls)
    }
}

// A picture whose movement a crop would throw away: a GIF, or an animated WebP or PNG.
// Keywords: animated picture, gif check, skip cropping
pub fn is_animated(bytes: &[u8]) -> bool {
    let has = |tag: &[u8]| bytes.iter().take(4096).copied().collect::<Vec<u8>>().windows(tag.len()).any(|w| w == tag);
    bytes.starts_with(b"GIF8") || (bytes.starts_with(b"RIFF") && has(b"ANIM")) || (bytes.starts_with(b"\x89PNG") && has(b"acTL"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_opens_on_its_middle_and_moves_only_as_far_as_its_edge() {
        let window = (200., 100.);
        let scale = fit(800., 200., window);
        assert_eq!(scale, 0.5);
        assert_eq!(area((800., 200.), window, scale, (0., 0.)), (200., 0., 400., 200.));
        let held = clamp((900., 40.), (400., 100.), window);
        assert_eq!(held, (100., 0.));
        assert_eq!(area((800., 200.), window, scale, held).0, 0.);
    }

    #[test]
    fn the_window_keeps_its_ratio_inside_the_stage() {
        let (w, h) = CropMask::Ratio(2.5).window();
        assert!((w / h - 2.5).abs() < 0.001 && w <= STAGE.0 && h <= STAGE.1);
        let (w, h) = CropMask::Circle.window();
        assert_eq!(w, h);
    }

    #[test]
    fn a_cut_is_scaled_down_to_the_output_but_never_up() {
        let crop = |side: u32| Crop { source: Arc::new(DynamicImage::new_rgb8(side, side)), turns: 1, area: (0., 0., side as f32, side as f32), output: (64, 64) }.encode().and_then(|(bytes, mime)| Some((image::load_from_memory(&bytes).ok()?.width(), mime)));
        assert_eq!(crop(256), Some((64, "image/jpeg")));
        assert_eq!(crop(32), Some((32, "image/jpeg")));
    }

    #[test]
    fn moving_pictures_are_told_apart() {
        assert!(is_animated(b"GIF89a......"));
        assert!(is_animated(b"RIFF....WEBPVP8X..ANIM"));
        assert!(!is_animated(b"RIFF....WEBPVP8 "));
        assert!(!is_animated(b"\x89PNG....IHDR"));
    }
}
