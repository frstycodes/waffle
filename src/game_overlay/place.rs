// Where the game's own window is, so the overlay covers that and not the main display when the game runs in a window
// or on another screen.
use gpui_kit::Window;

// How far a frame may be off, in the system's units, before the overlay moves.
const SETTLED: f64 = 1.;
// Smaller than this a window is a splash or a tool, not the game.
const SMALLEST: f64 = 200.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Frame {
    fn near(self, other: Frame) -> bool {
        [self.x - other.x, self.y - other.y, self.w - other.w, self.h - other.h].iter().all(|d| d.abs() <= SETTLED)
    }
}

// The game's window among its process's: the biggest, unless none is big enough to be one.
fn main_window(windows: impl Iterator<Item = Frame>) -> Option<Frame> {
    windows.filter(|f| f.w >= SMALLEST && f.h >= SMALLEST).max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
}

// A move of the overlay's window that is due. Moving one calls back into gpui, so `go` runs outside any update.
pub struct Move {
    window: platform::Handle,
    to: Frame,
}

impl Move {
    // On the main thread, right after `over_game` made it: the window can't have closed between.
    pub fn go(self) {
        platform::place(self.window, self.to);
    }
}

// Where `window` must go to cover the game run by `pid`; None when it's there, or the game shows no window.
pub fn over_game(window: &Window, pid: u32) -> Option<Move> {
    let to = main_window(platform::windows_of(pid).into_iter())?;
    let window = platform::handle(window)?;
    (!platform::frame(window)?.near(to)).then_some(Move { window, to })
}

#[cfg(target_os = "macos")]
mod platform {
    use gpui_kit::Window;
    use objc2::{msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString, ns_string};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::Frame;

    pub type Handle = *mut AnyObject;
    type Entry = NSDictionary<NSString, AnyObject>;

    // kCGWindowListOptionOnScreenOnly and kCGWindowListExcludeDesktopElements.
    const ON_SCREEN: u32 = 1 | 1 << 4;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(options: u32, relative_to: u32) -> *mut NSArray<Entry>;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> NSRect;
    }

    fn number(entry: &NSDictionary<NSString, AnyObject>, key: &NSString) -> Option<f64> {
        entry.objectForKey(key)?.downcast::<NSNumber>().ok().map(|n| n.as_f64())
    }

    // The process's ordinary windows, from the top left of the main display. Reading where they are needs no permission.
    pub fn windows_of(pid: u32) -> Vec<Frame> {
        // SAFETY: the call returns a retained CFArray of CFDictionary, bridged toll-free, or null.
        let Some(list) = (unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(ON_SCREEN, 0)) }) else { return Vec::new() };
        list.iter()
            .filter(|entry| number(entry, ns_string!("kCGWindowOwnerPID")) == Some(f64::from(pid)) && number(entry, ns_string!("kCGWindowLayer")) == Some(0.))
            .filter_map(|entry| {
                let bounds = entry.objectForKey(ns_string!("kCGWindowBounds"))?;
                // SAFETY: documented as a CFDictionary of four CFNumbers, and each is checked as it's read.
                let bounds: Retained<Entry> = unsafe { Retained::cast_unchecked(bounds) };
                let side = |key| number(&bounds, key);
                Some(Frame { x: side(ns_string!("X"))?, y: side(ns_string!("Y"))?, w: side(ns_string!("Width"))?, h: side(ns_string!("Height"))? })
            })
            .collect()
    }

    // AppKit counts from the main display's bottom left.
    fn flipped(y: f64, h: f64) -> f64 {
        // SAFETY: plain queries.
        let main = unsafe { CGDisplayBounds(CGMainDisplayID()) };
        main.size.height - y - h
    }

    pub fn handle(window: &Window) -> Option<Handle> {
        let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        let view = handle.ns_view.as_ptr() as *mut AnyObject;
        // SAFETY: gpui's live content view, on the main thread.
        let window: *mut AnyObject = unsafe { msg_send![view, window] };
        (!window.is_null()).then_some(window)
    }

    pub fn frame(window: Handle) -> Option<Frame> {
        // SAFETY: a live NSWindow, on the main thread.
        let rect: NSRect = unsafe { msg_send![window, frame] };
        Some(Frame { x: rect.origin.x, y: flipped(rect.origin.y, rect.size.height), w: rect.size.width, h: rect.size.height })
    }

    pub fn place(window: Handle, to: Frame) {
        let rect = NSRect::new(NSPoint::new(to.x, flipped(to.y, to.h)), NSSize::new(to.w, to.h));
        // SAFETY: a live NSWindow, on the main thread, with no gpui update running that its resize would re-enter.
        let _: () = unsafe { msg_send![window, setFrame: rect, display: true] };
    }
}

// Not verified: written against the Win32 docs, not run on Windows.
#[cfg(target_os = "windows")]
mod platform {
    use gpui_kit::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, POINT, RECT},
            Graphics::Gdi::ClientToScreen,
            UI::WindowsAndMessaging::{EnumWindows, GetClientRect, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos},
        },
        core::BOOL,
    };

    use super::Frame;

    pub type Handle = HWND;

    struct Search {
        pid: u32,
        found: Vec<Frame>,
    }

    fn of(rect: RECT) -> Frame {
        Frame { x: f64::from(rect.left), y: f64::from(rect.top), w: f64::from(rect.right - rect.left), h: f64::from(rect.bottom - rect.top) }
    }

    unsafe extern "system" fn each(hwnd: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the one `windows_of` passes, alive for the whole enumeration.
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let (mut client, mut origin) = (RECT::default(), POINT::default());
            if pid == search.pid && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && GetClientRect(hwnd, &mut client).is_ok() && ClientToScreen(hwnd, &mut origin).as_bool() {
                search.found.push(Frame { x: f64::from(origin.x), y: f64::from(origin.y), ..of(client) });
            }
        }
        true.into()
    }

    // The picture area of the process's windows, without their title bars, in physical pixels.
    pub fn windows_of(pid: u32) -> Vec<Frame> {
        let mut search = Search { pid, found: Vec::new() };
        // SAFETY: the callback runs only during this call, on this thread.
        _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut search as isize)) };
        search.found
    }

    pub fn handle(window: &Window) -> Option<Handle> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        Some(HWND(handle.hwnd.get() as *mut _))
    }

    pub fn frame(window: Handle) -> Option<Frame> {
        let mut rect = RECT::default();
        // SAFETY: the overlay's own window, on the thread that owns it.
        unsafe { GetWindowRect(window, &mut rect) }.ok()?;
        Some(of(rect))
    }

    pub fn place(window: Handle, to: Frame) {
        // SAFETY: as in `frame`.
        _ = unsafe { SetWindowPos(window, None, to.x as i32, to.y as i32, to.w as i32, to.h as i32, SWP_NOACTIVATE | SWP_NOZORDER) };
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use gpui_kit::Window;

    use super::Frame;

    pub type Handle = ();

    pub fn windows_of(_: u32) -> Vec<Frame> {
        Vec::new()
    }

    pub fn handle(_: &Window) -> Option<Handle> {
        None
    }

    pub fn frame(_: Handle) -> Option<Frame> {
        None
    }

    pub fn place(_: Handle, _: Frame) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_biggest_window_is_the_game() {
        let frame = |w, h| Frame { x: 10., y: 20., w, h };
        assert_eq!(main_window([frame(300., 220.), frame(1280., 720.), frame(40., 4000.)].into_iter()), Some(frame(1280., 720.)));
        assert_eq!(main_window([frame(120., 80.)].into_iter()), None, "a splash isn't the game");
        assert!(frame(1280., 720.).near(frame(1280.5, 720.)));
        assert!(!frame(1280., 720.).near(frame(1290., 720.)));
    }
}
