// Waffle's own glass for Windows, after macOS 27's sidebar (the colour maths is in `look`): a tinted grey inside,
// with the desktop's colour bleeding in from the window's edges. Mica can't do this: it tints the whole window
// evenly and apps can't adjust it.
//
// Two pictures, each built once and reused. The edge colour is the blurred wallpaper over the whole display, in
// screen space: moving the window only shifts where it's drawn, so a move uploads nothing and repaints nothing.
// The fade is the inside colour, see-through at the edges and opaque deep in, in window space: it's rebuilt
// only when the window changes size.
use std::sync::Arc;

// Named by path so the backdrop example, which includes this file by path, finds it too.
#[path = "glass/look.rs"]
mod look;

use futures::StreamExt as _;

use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, Global, Hsla, ImageSource, IntoElement, ObjectFit, ParentElement as _,
    Pixels, Render, RenderImage, Rgba, Size, Styled as _, StyledImage as _, Subscription, Task, Window, div, img,
};

use crate::palette;

// The blurred wallpaper's width, and the screen width its blur is worked out for: the bleed's blur on a
// 2560-wide screen, in those pixels.
const WALLPAPER_WIDTH: u32 = 160;
const TYPICAL_SCREEN: f32 = 2560.;
// How long after Windows starts writing a new wallpaper to read it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const WALLPAPER_SETTLE: std::time::Duration = std::time::Duration::from_millis(400);
// Layout pixels per picture pixel; the GPU's linear filter smooths them back out.
// The fade is fine enough that its steps don't show as rings.
const COLOUR_CELL: f32 = 4.;
// How long a window rests after moving before the glass takes the wallpaper's colour under its new place:
// that rebuilds both pictures, which a move itself never does.
const MOVE_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);
const FALLOFF_CELL: f32 = 2.;

// The glass under the main window's chrome, made with the window.
struct GlassLayer(Entity<Glass>);

impl Global for GlassLayer {}

pub fn install(window: &mut Window, cx: &mut App) {
    let glass = cx.new(|cx| Glass::new(window, cx));
    cx.set_global(GlassLayer(glass));
}

// The glass to draw under everything else this frame, while it's the picked backdrop.
pub fn layer(cx: &App) -> Option<gpui_kit::AnyElement> {
    (super::glass()).then(|| cx.try_global::<GlassLayer>().map(|layer| gpui_kit::IntoElement::into_any_element(layer.0.clone()))).flatten()
}

// The wallpaper, shrunk and blurred, as linear-ish sRGB.
struct Wallpaper {
    width: u32,
    height: u32,
    pixels: Vec<[f32; 3]>,
    average: [f32; 3],
}

struct Glass {
    // Counts the wallpapers loaded, so a new one rebuilds the colour even at the same display and fill.
    loaded: u32,
    wallpaper: Option<Arc<Wallpaper>>,
    colour: Option<(ColourKey, Arc<RenderImage>)>,
    falloff: Option<(FalloffKey, Arc<RenderImage>)>,
    origin: gpui_kit::Point<Pixels>,
    // Where the window last came to rest, and the wallpaper's average colour under it (macOS tints its glass
    // with the desktop under the window's frame, not the whole screen's), with what it was worked out for.
    settled: Bounds<Pixels>,
    under: Option<(UnderKey, [f32; 3])>,
    _settle: Option<Task<()>>,
    _bounds: Subscription,
    _load: Task<()>,
}

#[derive(Clone, Copy, PartialEq)]
struct UnderKey {
    frame: Bounds<Pixels>,
    display: Bounds<Pixels>,
    wallpaper: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct ColourKey {
    display: Bounds<Pixels>,
    params: look::Params,
    wallpaper: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct FalloffKey {
    size: Size<Pixels>,
    params: look::Params,
    // Whether there's screen past each edge (left, top, right, bottom).
    open: [bool; 4],
}

impl Glass {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A move redraws only when the glass shows, and only this view: the pictures stay as they are.
        // Once it rests, it takes the colour under its new place.
        let bounds = cx.observe_window_bounds(window, |this, window, cx| {
            let bounds = window.bounds();
            if !super::glass() {
                return;
            }
            if this.origin != bounds.origin {
                this.origin = bounds.origin;
                cx.notify();
            }
            if this.settled != bounds {
                this._settle = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(MOVE_SETTLE).await;
                    this.update_in(cx, |this, window, cx| {
                        this.settled = window.bounds();
                        cx.notify();
                    })
                    .ok();
                }));
            }
        });
        // Loads the wallpaper, then again each time Windows writes a new one. Ends with the view.
        let load = cx.spawn(async move |this, cx| {
            let mut changes = watch_wallpaper();
            loop {
                let wallpaper = cx.background_executor().spawn(async { load_wallpaper() }).await;
                let kept = this.update(cx, |this, cx| {
                    if let Some(wallpaper) = wallpaper {
                        this.wallpaper = Some(Arc::new(wallpaper));
                        this.loaded += 1;
                        cx.notify();
                    }
                });
                if kept.is_err() || changes.next().await.is_none() {
                    break;
                }
            }
        });
        let (origin, settled) = (window.bounds().origin, window.bounds());
        Self { loaded: 0, wallpaper: None, colour: None, falloff: None, origin, settled, under: None, _settle: None, _bounds: bounds, _load: load }
    }

    // The wallpaper's average colour under where the window last rested, worked out again only when that, the
    // display or the wallpaper changes.
    fn under(&mut self, display: Bounds<Pixels>) -> Option<[f32; 3]> {
        let wallpaper = self.wallpaper.as_ref()?;
        let key = UnderKey { frame: self.settled, display, wallpaper: self.loaded };
        if self.under.is_none_or(|(old, _)| old != key) {
            self.under = Some((key, average_under(wallpaper, display, self.settled)));
        }
        self.under.map(|(_, mean)| mean)
    }

    // Rebuilds a picture only when what it shows changed, and lets the GPU drop the one it replaces.
    // Returns the window's background around the glass.
    fn refresh(&mut self, display: Bounds<Pixels>, bounds: Bounds<Pixels>, grey: Hsla, dark: bool, window: &mut Window) -> Hsla {
        let size = bounds.size;
        let grey = channels(grey);
        let mean = self.under(display);
        let mean = mean.unwrap_or(grey);
        let params = look::Params::new(grey, mean, if dark { look::DARK } else { look::LIGHT });
        if let Some(wallpaper) = &self.wallpaper {
            let key = ColourKey { display, params, wallpaper: self.loaded };
            if self.colour.as_ref().is_none_or(|(old, _)| *old != key) {
                let image = Arc::new(colour_picture(wallpaper, display.size, &params));
                if let Some((_, old)) = self.colour.replace((key, image)) {
                    window.drop_image(old).ok();
                }
            }
        }
        // Moving the window anywhere but against the screen's edge leaves these alone.
        let gap = |near: Pixels, far: Pixels| f32::from(far - near) >= 1.;
        let open = [
            gap(display.left(), bounds.left()),
            gap(display.top(), bounds.top()),
            gap(bounds.right(), display.right()),
            gap(bounds.bottom(), display.bottom()),
        ];
        let key = FalloffKey { size, params, open };
        if self.falloff.as_ref().is_none_or(|(old, _)| *old != key) {
            let image = Arc::new(falloff_picture(size, &params, open));
            if let Some((_, old)) = self.falloff.replace((key, image)) {
                window.drop_image(old).ok();
            }
        }
        let [r, g, b] = params.background;
        Rgba { r, g, b, a: 1. }.into()
    }
}

impl Render for Glass {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Glass");
        // The window background under macOS's dark glass is a 30/255 grey; the raised step is the nearest.
        let dark = super::dark();
        let fill = palette::surface(if dark { palette::Level::Raised } else { palette::Level::Sidebar }, cx);
        let bounds = window.bounds();
        let display = window.display(cx).map(|d| d.bounds()).unwrap_or(bounds);
        // One glass under all the chrome (sidebar, header and side rail), the chat panel on top. macOS shapes
        // its glass to the sidebar alone, but there the header and rail aren't glass.
        let background = self.refresh(display, bounds, fill, dark, window);
        // Where the display's corner sits in the window, so the wallpaper's colour stays put on screen.
        let at = display.origin - bounds.origin;
        let picture = |image: &Arc<RenderImage>| img(ImageSource::Render(image.clone())).object_fit(ObjectFit::Fill);
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(background)
            .children(self.colour.as_ref().map(|(_, image)| {
                picture(image).absolute().left(at.x).top(at.y).w(display.size.width).h(display.size.height)
            }))
            .children(self.falloff.as_ref().map(|(_, image)| picture(image).absolute().inset_0().size_full()))
    }
}

fn channels(colour: Hsla) -> [f32; 3] {
    let Rgba { r, g, b, .. } = colour.into();
    [r, g, b]
}

// gpui's pictures are BGRA.
// Dithered: a gradient this gentle steps every few dozen pixels in 8 bits, and the steps read as contour lines.
fn bgra(width: u32, height: u32, pixel: impl Fn(u32, u32) -> ([f32; 3], f32)) -> RenderImage {
    let picture = image::RgbaImage::from_fn(width, height, |x, y| {
        let ([r, g, b], a) = pixel(x, y);
        let noise = dither(x, y);
        let byte = |v: f32| (v.clamp(0., 1.) * 255. + noise).clamp(0., 255.) as u8;
        image::Rgba([byte(b), byte(g), byte(r), byte(a)])
    });
    RenderImage::new([image::Frame::new(picture)])
}

// Triangular noise of about one step, the same for the same pixel every time.
fn dither(x: u32, y: u32) -> f32 {
    let hash = |seed: u32| {
        let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ seed;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        (h & 0xFFFF) as f32 / 65535.
    };
    hash(0x68E3_1DA4) + hash(0xB529_7A4D)
}

// The wallpaper's average colour under `frame`, a window on `display`, placed as Windows' Fill places it.
fn average_under(wallpaper: &Wallpaper, display: Bounds<Pixels>, frame: Bounds<Pixels>) -> [f32; 3] {
    let (dw, dh) = (f32::from(display.size.width).max(1.), f32::from(display.size.height).max(1.));
    let (ww, wh) = (wallpaper.width as f32, wallpaper.height as f32);
    let scale = (dw / ww).max(dh / wh);
    // The frame's corners, in the wallpaper's pixels.
    let at = |x: Pixels, y: Pixels| {
        let (sx, sy) = (f32::from(x - display.origin.x), f32::from(y - display.origin.y));
        ((sx - dw / 2.) / scale + ww / 2., (sy - dh / 2.) / scale + wh / 2.)
    };
    let (x0, y0) = at(frame.left(), frame.top());
    let (x1, y1) = at(frame.right(), frame.bottom());
    let span = |a: f32, b: f32, end: u32| (a.floor().clamp(0., end as f32) as u32, b.ceil().clamp(0., end as f32) as u32);
    let ((left, right), (top, bottom)) = (span(x0, x1, wallpaper.width), span(y0, y1, wallpaper.height));
    let mut sum = [0.; 3];
    let mut count = 0.;
    for y in top..bottom {
        for x in left..right {
            let pixel = wallpaper.pixels[(y * wallpaper.width + x) as usize];
            (0..3).for_each(|i| sum[i] += pixel[i]);
            count += 1.;
        }
    }
    if count == 0. { wallpaper.average } else { sum.map(|v| v / count) }
}

// The edge colour over the whole display, from the blurred wallpaper. The wallpaper covers the display the way
// Windows' Fill does: scaled to cover, centred.
fn colour_picture(wallpaper: &Wallpaper, display: Size<Pixels>, params: &look::Params) -> RenderImage {
    let (dw, dh) = (f32::from(display.width).max(1.), f32::from(display.height).max(1.));
    let (ww, wh) = (wallpaper.width as f32, wallpaper.height as f32);
    let scale = (dw / ww).max(dh / wh);
    let (width, height) = ((dw / COLOUR_CELL).ceil() as u32, (dh / COLOUR_CELL).ceil() as u32);
    bgra(width, height, |x, y| {
        let (sx, sy) = ((x as f32 + 0.5) * COLOUR_CELL, (y as f32 + 0.5) * COLOUR_CELL);
        let wall = sample(wallpaper, (sx - dw / 2.) / scale + ww / 2., (sy - dh / 2.) / scale + wh / 2.);
        (params.edge(wall), 1.)
    })
}

// The inside colour over the window, see-through near its edges and opaque deep in. As macOS does it: each
// point reads the desktop once, pushed out past the window's nearest edge. `open` says which edges have screen
// past them.
fn falloff_picture(size: Size<Pixels>, params: &look::Params, open: [bool; 4]) -> RenderImage {
    let (w, h) = (f32::from(size.width).max(1.), f32::from(size.height).max(1.));
    let (width, height) = ((w / FALLOFF_CELL).ceil() as u32, (h / FALLOFF_CELL).ceil() as u32);
    bgra(width, height, |x, y| {
        let (px, py) = ((x as f32 + 0.5) * FALLOFF_CELL, (y as f32 + 0.5) * FALLOFF_CELL);
        let (depth, out) = look::nearest_edge((px, py), (w, h));
        let push = look::push(depth);
        let at = (px + out.0 * push, py + out.1 * push);
        (params.inside, params.alpha(look::desktop(at, (w, h), open)))
    })
}

// Bilinear, clamped to the picture.
fn sample(wallpaper: &Wallpaper, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (wallpaper.width as i64, wallpaper.height as i64);
    let (x, y) = ((x - 0.5).clamp(0., (w - 1) as f32), (y - 0.5).clamp(0., (h - 1) as f32));
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: i64, y: i64| wallpaper.pixels[(y * w + x) as usize];
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    std::array::from_fn(|i| (a[i] * (1. - fx) + b[i] * fx) * (1. - fy) + (c[i] * (1. - fx) + d[i] * fx) * fy)
}

// The desktop's wallpaper as Windows keeps it, shrunk and blurred. Off the main thread: decoding takes a while.
fn load_wallpaper() -> Option<Wallpaper> {
    let path = wallpaper_path()?;
    let picture = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let height = (WALLPAPER_WIDTH as f32 * picture.height() as f32 / picture.width().max(1) as f32).round().max(1.) as u32;
    let small = picture.resize_exact(WALLPAPER_WIDTH, height, image::imageops::FilterType::Triangle).to_rgb8();
    let blurred = image::imageops::blur(&small, look::BLEED_BLUR * WALLPAPER_WIDTH as f32 / TYPICAL_SCREEN);
    let pixels: Vec<[f32; 3]> = blurred.pixels().map(|p| p.0.map(|v| v as f32 / 255.)).collect();
    let count = pixels.len().max(1) as f32;
    let average = pixels.iter().fold([0.; 3], |sum, p| std::array::from_fn(|i| sum[i] + p[i] / count));
    Some(Wallpaper { width: blurred.width(), height: blurred.height(), pixels, average })
}

#[cfg(target_os = "windows")]
fn wallpaper_path() -> Option<std::path::PathBuf> {
    let themes = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Microsoft").join("Windows").join("Themes");
    Some(themes.join("TranscodedWallpaper")).filter(|p| p.exists())
}

#[cfg(not(target_os = "windows"))]
fn wallpaper_path() -> Option<std::path::PathBuf> {
    None
}

// A tick each time the wallpaper file changes. One thread parked in the kernel on the folder Windows writes it
// to: it wakes only when something there is written, and sends only when the wallpaper itself differs.
#[cfg(target_os = "windows")]
fn watch_wallpaper() -> futures::channel::mpsc::UnboundedReceiver<()> {
    use std::os::windows::ffi::OsStrExt as _;

    use windows::Win32::{
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindCloseChangeNotification, FindFirstChangeNotificationW,
            FindNextChangeNotification,
        },
        System::Threading::{INFINITE, WaitForSingleObject},
    };
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    let Some(path) = wallpaper_path() else { return receiver };
    let Some(folder) = path.parent().map(|f| f.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>()) else { return receiver };
    let stamp = move || std::fs::metadata(&path).ok().map(|m| (m.modified().ok(), m.len()));
    std::thread::Builder::new()
        .name("wallpaper-watch".into())
        .spawn(move || {
            // SAFETY: a NUL-terminated path that outlives the handle; the handle is closed below.
            let Ok(handle) = (unsafe {
                FindFirstChangeNotificationW(windows::core::PCWSTR(folder.as_ptr()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME)
            }) else {
                return;
            };
            let mut last = stamp();
            loop {
                // SAFETY: the change handle opened above.
                unsafe { WaitForSingleObject(handle, INFINITE) };
                // Windows writes the file in pieces; let it finish before reading it.
                std::thread::sleep(WALLPAPER_SETTLE);
                let now = stamp();
                if now != last {
                    last = now;
                    // The view is gone: stop watching.
                    if sender.unbounded_send(()).is_err() {
                        break;
                    }
                }
                // SAFETY: the same handle, still open.
                if unsafe { FindNextChangeNotification(handle) }.is_err() {
                    break;
                }
            }
            // SAFETY: closed once, after its last use.
            unsafe { FindCloseChangeNotification(handle) }.ok();
        })
        .ok();
    receiver
}

#[cfg(not(target_os = "windows"))]
fn watch_wallpaper() -> futures::channel::mpsc::UnboundedReceiver<()> {
    futures::channel::mpsc::unbounded().1
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::px;

    #[test]
    fn falloff_lets_the_bleed_through_at_the_edge_only() {
        const SIDE: f32 = 600.;
        let params = look::Params::new([0.12; 3], [0.3, 0.4, 0.7], look::DARK);
        let picture = falloff_picture(Size { width: px(SIDE), height: px(SIDE) }, &params, [true; 4]);
        let across = (SIDE / FALLOFF_CELL) as u32;
        let alpha = |x: u32, y: u32| picture.as_bytes(0).map(|b| b[((y * across + x) * 4 + 3) as usize]).unwrap_or(0);
        assert!(alpha(0, across / 2) < 200, "the bleed shows at the edge");
        assert!(alpha(across / 2, across / 2) > 230, "the middle is nearly the inside colour");
    }
}
