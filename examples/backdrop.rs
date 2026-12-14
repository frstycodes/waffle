// A window with nothing in it but the system backdrop, to compare the platforms' materials over the same
// wallpaper: Mica on Windows, and on macOS the AppKit sidebar glass Waffle's sidebar uses (src/material.rs),
// stretched across the whole window.
//   cargo run --example backdrop [at=X,Y,W,H | max]
// at= places the window's frame in points from the main screen's top-left; max zooms it (not full screen).
// On launch it prints the frame it actually got and the backing scale, since the system may nudge it.

use gpui_kit::{App, AppContext, Bounds, Context, IntoElement, Render, Styled, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, point, px, size};

struct Backdrop;

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

#[derive(Clone, Copy)]
enum Placement {
    Centered,
    At { x: f32, y: f32, w: f32, h: f32 },
    Max,
}

fn placement() -> Placement {
    for arg in std::env::args().skip(1) {
        if arg == "max" {
            return Placement::Max;
        }
        let Some(frame) = arg.strip_prefix("at=") else { continue };
        let v: Vec<f32> = frame.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let [x, y, w, h] = v[..] else {
            eprintln!("at= wants X,Y,W,H in points, got {frame:?}");
            std::process::exit(2);
        };
        return Placement::At { x, y, w, h };
    }
    Placement::Centered
}

fn main() {
    let placement = placement();
    gpui_kit::application().run(move |cx: &mut App| {
        let bounds = match placement {
            Placement::At { x, y, w, h } => Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) },
            Placement::Centered | Placement::Max => Bounds::centered(None, size(px(1200.), px(800.)), cx),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Backdrop".into()), appears_transparent: true, traffic_light_position: None }),
            window_background: BACKGROUND,
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            #[cfg(target_os = "macos")]
            sidebar_glass(window, placement, cx);
            cx.new(|_| Backdrop)
        })
        .expect("open window");
        cx.activate(true);
    });
}

#[cfg(target_os = "windows")]
const BACKGROUND: WindowBackgroundAppearance = WindowBackgroundAppearance::MicaBackdrop;
#[cfg(not(target_os = "windows"))]
const BACKGROUND: WindowBackgroundAppearance = WindowBackgroundAppearance::Transparent;

// The split view from src/material.rs's `apply`, with the sidebar item across the whole window: the other
// pane held at nothing and the sidebar free to grow (its `fill` mode). No appearance is set on the window,
// so AppKit draws it for the system's light or dark setting.
#[cfg(target_os = "macos")]
fn sidebar_glass(window: &mut Window, placement: Placement, cx: &mut App) {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::NSRect;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // NSSplitViewItemUnspecifiedDimension.
    const UNSPECIFIED: f64 = -1.;
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    let ns_view = handle.ns_view.as_ptr() as *mut AnyObject;
    let class = |name: &std::ffi::CStr| AnyClass::get(name).expect("AppKit class");
    // SAFETY: AppKit calls on the main thread, where GPUI renders. The controller is never released: it
    // lives as long as the window.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![ns_view, window];
        // BACKDROP_CLEAR=1 leaves the window clear instead of Waffle's opaque window colour, to see what the
        // glass samples when nothing of the window is behind it.
        let clear = std::env::var_os("BACKDROP_CLEAR").is_some();
        let backing: *mut AnyObject = match clear {
            true => msg_send![class(c"NSColor"), clearColor],
            false => msg_send![class(c"NSColor"), windowBackgroundColor],
        };
        let _: () = msg_send![ns_window, setBackgroundColor: backing];
        let _: () = msg_send![ns_window, setOpaque: !clear];
        let content: *mut AnyObject = msg_send![ns_window, contentView];
        let bounds: NSRect = msg_send![content, bounds];
        let pane = || -> *mut AnyObject {
            let controller: *mut AnyObject = msg_send![class(c"NSViewController"), new];
            let view: *mut AnyObject = msg_send![class(c"NSView"), alloc];
            let view: *mut AnyObject = msg_send![view, initWithFrame: bounds];
            let _: () = msg_send![controller, setView: view];
            controller
        };
        let split: *mut AnyObject = msg_send![class(c"NSSplitViewController"), new];
        let sidebar: *mut AnyObject = msg_send![class(c"NSSplitViewItem"), sidebarWithViewController: pane()];
        let _: () = msg_send![sidebar, setCanCollapse: false];
        let rest: *mut AnyObject = msg_send![class(c"NSSplitViewItem"), splitViewItemWithViewController: pane()];
        let _: () = msg_send![split, addSplitViewItem: sidebar];
        let _: () = msg_send![split, addSplitViewItem: rest];
        let _: () = msg_send![sidebar, setMinimumThickness: 0f64];
        let _: () = msg_send![sidebar, setMaximumThickness: UNSPECIFIED];
        let _: () = msg_send![rest, setMaximumThickness: 0f64];
        let view: *mut AnyObject = msg_send![split, view];
        let _: () = msg_send![view, setFrame: bounds];
        // NSViewWidthSizable | NSViewHeightSizable
        let _: () = msg_send![view, setAutoresizingMask: 2usize | 16usize];
        let nil: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![content, addSubview: view, positioned: -1isize, relativeTo: nil];
        // BACKDROP_CHAMELEON=1 covers the window with a CAChameleonLayer at full opacity, so the colour the window
        // server hands the window for its wallpaper tint can be read off the screen.
        if std::env::var_os("BACKDROP_CHAMELEON").is_some() {
            // A layer-hosting view: setLayer before setWantsLayer, so AppKit keeps the chameleon layer.
            let layer: *mut AnyObject = msg_send![class(c"CAChameleonLayer"), new];
            let host: *mut AnyObject = msg_send![class(c"NSView"), alloc];
            let host: *mut AnyObject = msg_send![host, initWithFrame: bounds];
            let _: () = msg_send![host, setLayer: layer];
            let _: () = msg_send![host, setWantsLayer: true];
            let _: () = msg_send![host, setAutoresizingMask: 2usize | 16usize];
            // NSWindowAbove
            let _: () = msg_send![content, addSubview: host, positioned: 1isize, relativeTo: nil];
        }
        if let Placement::At { x, y, w, h } = placement {
            frame::place(ns_window, x, y, w, h);
        }
        let window_ptr = ns_window as usize;
        cx.spawn(async move |cx| {
            let ns_window = window_ptr as *mut AnyObject;
            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            if let Placement::Max = placement {
                cx.update(|_| frame::zoom(ns_window));
                cx.background_executor().timer(std::time::Duration::from_millis(1000)).await;
            }
            cx.update(|_| frame::report(ns_window));
        })
        .detach();
        if std::env::var_os("BACKDROP_DUMP").is_some() {
            let ns_window = ns_window as usize;
            cx.spawn(async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                cx.update(|_| dump::window(ns_window as *mut AnyObject));
            })
            .detach();
        }
    }
}

// Window frames in top-left points of the main screen; AppKit's own are bottom-left.
#[cfg(target_os = "macos")]
mod frame {
    use objc2::{
        msg_send,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    fn main_screen_height() -> f64 {
        // SAFETY: NSScreen class methods on the main thread; screens[0] is the main (menu bar) screen.
        unsafe {
            let class = AnyClass::get(c"NSScreen").expect("NSScreen");
            let screens: *mut AnyObject = msg_send![class, screens];
            let main: *mut AnyObject = msg_send![screens, objectAtIndex: 0usize];
            let frame: NSRect = msg_send![main, frame];
            frame.size.height
        }
    }

    pub fn place(ns_window: *mut AnyObject, x: f32, y: f32, w: f32, h: f32) {
        let flipped_y = main_screen_height() - (y + h) as f64;
        let rect = NSRect::new(NSPoint::new(x as f64, flipped_y), NSSize::new(w as f64, h as f64));
        // SAFETY: the example's window, on the main thread.
        unsafe {
            let _: () = msg_send![ns_window, setFrame: rect, display: true];
        }
    }

    pub fn zoom(ns_window: *mut AnyObject) {
        // SAFETY: the example's window, on the main thread.
        unsafe {
            let nil: *mut AnyObject = std::ptr::null_mut();
            let _: () = msg_send![ns_window, zoom: nil];
        }
    }

    pub fn report(ns_window: *mut AnyObject) {
        // SAFETY: the example's window, on the main thread.
        let (frame, scale): (NSRect, f64) = unsafe { (msg_send![ns_window, frame], msg_send![ns_window, backingScaleFactor]) };
        let top = main_screen_height() - (frame.origin.y + frame.size.height);
        println!(
            "frame {},{},{},{} scale {scale}",
            frame.origin.x, top, frame.size.width, frame.size.height
        );
        use std::io::Write;
        std::io::stdout().flush().ok();
    }
}

// BACKDROP_DUMP=1: prints the window's view and layer trees, every layer's filters included, so what AppKit
// builds for the sidebar material can be read instead of inferred from pixels.
#[cfg(target_os = "macos")]
mod dump {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSRect;

    fn text(object: *mut AnyObject) -> String {
        if object.is_null() {
            return "nil".into();
        }
        // SAFETY: any NSObject answers description; UTF8String lives as long as the string.
        unsafe {
            let s: *mut AnyObject = msg_send![object, description];
            let c: *const std::ffi::c_char = msg_send![s, UTF8String];
            std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned()
        }
    }

    fn class(object: *mut AnyObject) -> String {
        // SAFETY: a live object.
        unsafe { (*object).class().name().to_string_lossy().into_owned() }
    }

    pub fn window(ns_window: *mut AnyObject) {
        // SAFETY: the example's window, on the main thread.
        unsafe {
            let content: *mut AnyObject = msg_send![ns_window, contentView];
            let frame: *mut AnyObject = msg_send![content, superview];
            let tree: *mut AnyObject = msg_send![frame, _subtreeDescription];
            println!("=== views\n{}", text(tree));
            let layer: *mut AnyObject = msg_send![frame, layer];
            println!("=== layers");
            walk(layer, 0);
            println!("=== archives");
            archive_named(layer);
        }
    }

    // Core Animation layers and filters are NSCoding: a keyed archive of a layer carries every property and
    // filter input it has set, private ones included, which description doesn't print.
    unsafe fn archive_named(layer: *mut AnyObject) {
        let wanted = ["SDFLayer", "CAChameleonLayer", "kCUIVariantContentBackgroundMaterial"];
        // SAFETY: CALayer accessors, on the main thread.
        unsafe {
            let name: *mut AnyObject = msg_send![layer, name];
            let label = format!("{} {}", class(layer), text(name));
            if wanted.iter().any(|w| label.contains(w)) {
                println!("--- {label}\n{}", archive(layer));
                if label.contains("SDFLayer") && !label.contains("CASDF") {
                    return;
                }
            }
            let sublayers: *mut AnyObject = msg_send![layer, sublayers];
            if sublayers.is_null() {
                return;
            }
            let count: usize = msg_send![sublayers, count];
            for i in 0..count {
                let sub: *mut AnyObject = msg_send![sublayers, objectAtIndex: i];
                archive_named(sub);
            }
        }
    }

    fn archive(object: *mut AnyObject) -> String {
        use objc2::runtime::AnyClass;
        // SAFETY: Foundation archiving calls on a live NSCoding object.
        unsafe {
            let archiver = AnyClass::get(c"NSKeyedArchiver").expect("NSKeyedArchiver");
            let nil: *mut AnyObject = std::ptr::null_mut();
            let data: *mut AnyObject = msg_send![archiver, archivedDataWithRootObject: object, requiringSecureCoding: false, error: nil];
            if data.is_null() {
                return "(not archivable)".into();
            }
            let plist = AnyClass::get(c"NSPropertyListSerialization").expect("NSPropertyListSerialization");
            // NSPropertyListXMLFormat_v1_0
            let tree: *mut AnyObject = msg_send![plist, propertyListWithData: data, options: 0usize, format: nil, error: nil];
            let xml: *mut AnyObject = msg_send![plist, dataWithPropertyList: tree, format: 100usize, options: 0usize, error: nil];
            let len: usize = msg_send![xml, length];
            let bytes: *const u8 = msg_send![xml, bytes];
            String::from_utf8_lossy(std::slice::from_raw_parts(bytes, len)).into_owned()
        }
    }

    unsafe fn walk(layer: *mut AnyObject, depth: usize) {
        if layer.is_null() {
            return;
        }
        let pad = "  ".repeat(depth);
        // SAFETY: CALayer accessors, on the main thread.
        unsafe {
            let frame: NSRect = msg_send![layer, frame];
            let name: *mut AnyObject = msg_send![layer, name];
            let opacity: f32 = msg_send![layer, opacity];
            let contents: *mut AnyObject = msg_send![layer, contents];
            println!(
                "{pad}{} name={} frame=({:.0},{:.0} {:.0}x{:.0}) opacity={opacity} contents={}",
                class(layer),
                text(name),
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height,
                if contents.is_null() { "none".into() } else { class(contents) },
            );
            for key in ["filters", "backgroundFilters", "compositingFilter", "backgroundColor", "cornerRadius", "mask"] {
                let k = objc2_foundation::NSString::from_str(key);
                let value: *mut AnyObject = msg_send![layer, valueForKey: &*k];
                if !value.is_null() {
                    println!("{pad}  {key}: {}", text(value).replace('\n', &format!("\n{pad}    ")));
                }
            }
            let sublayers: *mut AnyObject = msg_send![layer, sublayers];
            if sublayers.is_null() {
                return;
            }
            let count: usize = msg_send![sublayers, count];
            for i in 0..count {
                let sub: *mut AnyObject = msg_send![sublayers, objectAtIndex: i];
                walk(sub, depth + 1);
            }
        }
    }
}
