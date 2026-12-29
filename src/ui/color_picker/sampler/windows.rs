// The magnifier Windows doesn't have: a picture of every screen laid over them, with the pixels under the pointer
// drawn large around it. A click takes the one in the middle; Esc, a right click or another window puts it away.
use std::cell::RefCell;

use futures::channel::oneshot;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetThreadDpiAwarenessContext},
            Input::KeyboardAndMouse::VK_ESCAPE,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("WaffleColourPicker");
// Pixels across the magnifier, odd so that one is in the middle, and how large each is drawn at 100% scale.
const ACROSS: i32 = 15;
const ZOOM: i32 = 10;

struct Pick {
    // Every screen as it was, and the same with the magnifier drawn on it.
    before: Canvas,
    shown: Canvas,
    zoom: i32,
    // Where the magnifier is drawn now.
    over: Option<RECT>,
    pressed: bool,
    color: Option<u32>,
}

thread_local! {
    static PICK: RefCell<Option<Pick>> = const { RefCell::new(None) };
}

pub fn pick() -> oneshot::Receiver<Option<u32>> {
    let (tell, answer) = oneshot::channel();
    // A thread of its own: the window needs a message loop, and lives only until the click.
    let started = std::thread::Builder::new().name("colour-picker".into()).spawn(move || _ = tell.send(run()));
    if let Err(error) = started {
        eprintln!("colour picker: {error}");
    }
    answer
}

fn run() -> Option<u32> {
    // SAFETY: a window class, a window and its message loop, all of this thread; the canvases are freed after the window
    // that draws them is gone.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let [x, y, width, height] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|of| GetSystemMetrics(of));
        let screen = GetDC(None);
        let canvases = Canvas::new(screen, width, height).zip(Canvas::new(screen, width, height));
        let copied = canvases.filter(|(before, shown)| {
            BitBlt(before.dc, 0, 0, width, height, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok() && BitBlt(shown.dc, 0, 0, width, height, Some(before.dc), 0, 0, SRCCOPY).is_ok()
        });
        ReleaseDC(None, screen);
        let (before, shown) = copied?;
        SetStretchBltMode(shown.dc, COLORONCOLOR);
        let zoom = (ZOOM * GetDpiForSystem() as i32 / 96).max(ZOOM);
        PICK.set(Some(Pick { before, shown, zoom, over: None, pressed: false, color: None }));

        let instance = GetModuleHandleW(None).ok()?.into();
        // Registered again by a second pick, which is refused and harmless.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: CLASS, ..Default::default() });
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, CLASS, PCWSTR::null(), WS_POPUP, x, y, width, height, None, None, Some(instance), None);
        if let Ok(window) = window {
            let mut at = Default::default();
            if GetCursorPos(&mut at).is_ok() {
                move_to(window, at.x - x, at.y - y);
            }
            _ = ShowWindow(window, SW_SHOW);
            _ = SetForegroundWindow(window);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        PICK.take()?.color
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // From the window's own corner, which is that of all the screens together.
    let (x, y) = (i32::from(lparam.0 as i16), i32::from((lparam.0 >> 16) as i16));
    // SAFETY: calls on this thread's own window, from its message loop.
    unsafe {
        match message {
            WM_MOUSEMOVE => move_to(window, x, y),
            WM_LBUTTONDOWN => with(|pick| pick.pressed = true),
            // Taken as the button comes up, so the click ends here and not in the app under it.
            WM_LBUTTONUP => {
                let mut done = false;
                with(|pick| {
                    done = pick.pressed;
                    pick.color = done.then(|| rgb(GetPixel(pick.before.dc, x, y))).flatten();
                });
                if done {
                    _ = DestroyWindow(window);
                }
            }
            WM_RBUTTONUP | WM_KILLFOCUS => _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)),
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)),
            // The magnifier is the pointer.
            WM_SETCURSOR => _ = SetCursor(None),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let to = BeginPaint(window, &mut paint);
                let RECT { left, top, right, bottom } = paint.rcPaint;
                with(|pick| _ = BitBlt(to, left, top, right - left, bottom - top, Some(pick.shown.dc), left, top, SRCCOPY));
                _ = EndPaint(window, &paint);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

// Skipped where a call made from inside it comes back here: nothing then needs what it guards.
fn with(act: impl FnOnce(&mut Pick)) {
    PICK.with(|pick| {
        if let Ok(mut pick) = pick.try_borrow_mut()
            && let Some(pick) = pick.as_mut()
        {
            act(pick);
        }
    });
}

fn move_to(window: HWND, x: i32, y: i32) {
    with(|pick| {
        let old = pick.over;
        // SAFETY: the canvases live as long as `pick`, and the window is this thread's.
        unsafe {
            if let Some(old) = old {
                _ = BitBlt(pick.shown.dc, old.left, old.top, old.right - old.left, old.bottom - old.top, Some(pick.before.dc), old.left, old.top, SRCCOPY);
            }
            let new = pick.magnify(x, y);
            pick.over = Some(new);
            for changed in old.iter().chain([&new]) {
                _ = InvalidateRect(Some(window), Some(changed), false);
            }
        }
    });
}

impl Pick {
    // Draws the pixels around `x`, `y` large in a circle centred there, the one in the middle framed.
    unsafe fn magnify(&self, x: i32, y: i32) -> RECT {
        let (side, reach) = (ACROSS * self.zoom, ACROSS / 2);
        let (left, top) = (x - side / 2, y - side / 2);
        let dc = self.shown.dc;
        // SAFETY: drawing on our own canvas; the region and pens are put back and deleted here.
        unsafe {
            let circle = CreateEllipticRgn(left, top, left + side, top + side);
            SelectClipRgn(dc, Some(circle));
            _ = PatBlt(dc, left, top, side, side, BLACKNESS);
            _ = StretchBlt(dc, left, top, side, side, Some(self.before.dc), x - reach, y - reach, ACROSS, ACROSS, SRCCOPY);
            SelectClipRgn(dc, None);
            _ = DeleteObject(circle.into());

            let hollow = SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
            let middle = [left + reach * self.zoom, top + reach * self.zoom];
            for (pen, inset) in [(BLACK_PEN, 0), (WHITE_PEN, 1)] {
                let pen = SelectObject(dc, GetStockObject(pen));
                _ = Ellipse(dc, left + inset, top + inset, left + side - inset, top + side - inset);
                _ = Rectangle(dc, middle[0] - 1 + inset, middle[1] - 1 + inset, middle[0] + self.zoom + 1 - inset, middle[1] + self.zoom + 1 - inset);
                SelectObject(dc, pen);
            }
            SelectObject(dc, hollow);
        }
        RECT { left, top, right: left + side, bottom: top + side }
    }
}

// Windows keeps blue on top; a place outside every screen has no colour.
fn rgb(COLORREF(color): COLORREF) -> Option<u32> {
    (color != CLR_INVALID).then_some((color & 0xFF) << 16 | color & 0xFF00 | color >> 16 & 0xFF)
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    was: HGDIOBJ,
}

impl Canvas {
    unsafe fn new(like: HDC, width: i32, height: i32) -> Option<Self> {
        // SAFETY: made here and freed in Drop; a canvas without a bitmap is freed at once.
        unsafe {
            let dc = CreateCompatibleDC(Some(like));
            let bitmap = CreateCompatibleBitmap(like, width, height);
            if dc.is_invalid() || bitmap.is_invalid() {
                _ = DeleteDC(dc);
                return None;
            }
            Some(Self { dc, bitmap, was: SelectObject(dc, bitmap.into()) })
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and freed once.
        unsafe {
            SelectObject(self.dc, self.was);
            _ = DeleteObject(self.bitmap.into());
            _ = DeleteDC(self.dc);
        }
    }
}
