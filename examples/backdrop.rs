// A bare window showing nothing but the system backdrop, to compare Windows' Mica with macOS' Liquid Glass sidebar
// over the same wallpaper. Opens with no title bar: drag anywhere to move it, its edges to resize; Escape quits.
//   cargo run --example backdrop            Mica, dark
//   cargo run --example backdrop -- alt     Mica Alt
//   cargo run --example backdrop -- light   either, light
//   cargo run --example backdrop -- glass   Waffle's own glass (src/material/glass.rs), on an opaque window
//   ... -- at=X,Y,W,H                       opens at that frame (layout points, the main screen's top-left origin)
//   ... -- max                              opens maximised
// Prints the frame it got and the scale, to match captures taken on macOS with the same arguments.

use gpui_kit::{
    App, AppContext, Bounds, Context, IntoElement, KeyBinding, InteractiveElement, ParentElement, Render, Styled, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, actions, div, size,
};

actions!(backdrop, [Quit]);

// The app's glass, compiled here as it is in the app, with the little it asks of the app stood in for.
mod material {
    #[path = "../../src/material/glass.rs"]
    #[allow(dead_code)]
    mod glass;
    pub use glass::{install, layer};

    thread_local! {
        pub static GLASS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn glass() -> bool {
        GLASS.get()
    }

    pub static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

    fn dark() -> bool {
        DARK.load(std::sync::atomic::Ordering::Relaxed)
    }
}

// The two surfaces the glass starts from: the raised step in the dark, the sidebar in the light.
mod palette {
    pub enum Level {
        Raised,
        Sidebar,
    }

    pub fn surface(level: Level, _: &gpui_kit::App) -> gpui_kit::Hsla {
        match level {
            Level::Raised => gpui_kit::rgb(0x202224).into(),
            Level::Sidebar => gpui_kit::rgb(0xECEEF0).into(),
        }
    }
}

mod perf {
    pub fn probe(_: &'static str) {}
}

struct Bare;

impl Render for Bare {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("bare").size_full().window_control_area(gpui_kit::WindowControlArea::Drag).children(material::layer(cx))
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let alt = args.iter().any(|a| a == "alt");
    let dark = !args.iter().any(|a| a == "light");
    let glass = args.iter().any(|a| a == "glass");
    let max = args.iter().any(|a| a == "max");
    let at = args.iter().find_map(|a| frame(a.strip_prefix("at=")?));
    material::GLASS.set(glass);
    material::DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
    gpui_kit::application().run(move |cx: &mut App| {
        cx.bind_keys([KeyBinding::new("escape", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let backdrop = match (glass, alt) {
            (true, _) => WindowBackgroundAppearance::Opaque,
            (false, true) => WindowBackgroundAppearance::MicaAltBackdrop,
            (false, false) => WindowBackgroundAppearance::MicaBackdrop,
        };
        let bounds = at.unwrap_or_else(|| Bounds::centered(None, size(gpui_kit::px(1280.), gpui_kit::px(800.)), cx));
        let options = WindowOptions {
            window_bounds: Some(if max { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
            titlebar: Some(TitlebarOptions { title: Some("Backdrop".into()), appears_transparent: true, traffic_light_position: None }),
            window_background: backdrop,
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            match_theme(window, dark);
            window.set_background_appearance(backdrop);
            if glass {
                material::install(window, cx);
            }
            let got = window.bounds();
            println!(
                "frame {},{},{},{} scale {}",
                f32::from(got.origin.x),
                f32::from(got.origin.y),
                f32::from(got.size.width),
                f32::from(got.size.height),
                window.scale_factor()
            );
            cx.new(|_| Bare)
        })
        .expect("open backdrop window");
        cx.activate(true);
    });
}

// `X,Y,W,H` in layout points.
fn frame(text: &str) -> Option<Bounds<gpui_kit::Pixels>> {
    let numbers: Vec<f32> = text.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let [x, y, w, h] = numbers[..] else { return None };
    Some(Bounds::new(gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)), size(gpui_kit::px(w), gpui_kit::px(h))))
}

// Mica follows the window's dark-mode flag, not the app's colours.
#[cfg(target_os = "windows")]
fn match_theme(window: &Window, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut _);
    let dark = windows::core::BOOL::from(dark);
    // SAFETY: the window's own handle, on the thread that owns it.
    let _ = unsafe {
        windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, std::mem::size_of_val(&dark) as u32)
    };
}

#[cfg(not(target_os = "windows"))]
fn match_theme(_: &Window, _: bool) {}
