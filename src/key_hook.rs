// A listen-only keyboard hook: reports the keys held, system-wide, each time they change. macOS uses a
// CGEventTap (needs Input Monitoring permission), Windows a WH_KEYBOARD_LL hook; both pass every key
// on untouched.
use crate::hotkeys;
use futures::channel::mpsc::UnboundedSender;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

struct Tracker {
    // Keycodes held, in the order pressed.
    codes: Vec<u16>,
    // Those the system said were up at the last look.
    missed: Vec<u16>,
    sent: Vec<&'static str>,
    tx: UnboundedSender<Vec<&'static str>>,
}

static TRACKER: Mutex<Option<Tracker>> = Mutex::new(None);
static HELD: Condvar = Condvar::new();

// How often the keys held are looked at, for a release that never came: push to talk would hold the mic open. A
// key goes after two looks in a row, since Windows calls the hook before the key's own state changes.
const RELEASE_POLL: Duration = Duration::from_millis(50);

pub fn start(tx: UnboundedSender<Vec<&'static str>>) {
    let Ok(mut tracker) = TRACKER.lock() else { return };
    let first = tracker.is_none();
    *tracker = Some(Tracker { codes: Vec::new(), missed: Vec::new(), sent: Vec::new(), tx });
    if first {
        let _ = std::thread::Builder::new().name("key-hook".into()).spawn(platform::listen);
        let _ = std::thread::Builder::new().name("key-hook-releases".into()).spawn(watch_releases);
    }
}

// Sleeps for as long as no key is held.
fn watch_releases() {
    let mut tracker = TRACKER.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if tracker.as_ref().is_none_or(|t| t.codes.is_empty()) {
            tracker = HELD.wait(tracker).unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        tracker = HELD.wait_timeout(tracker, RELEASE_POLL).unwrap_or_else(PoisonError::into_inner).0;
        if let Some(t) = tracker.as_mut() {
            t.drop_released(platform::is_down);
        }
    }
}

impl Tracker {
    fn drop_released(&mut self, is_down: impl Fn(u16) -> bool) {
        let up: Vec<u16> = self.codes.iter().copied().filter(|&code| !is_down(code)).collect();
        self.codes.retain(|code| !(up.contains(code) && self.missed.contains(code)));
        self.missed = up;
        self.report();
    }

    // Tells of the keys held, if they changed.
    fn report(&mut self) {
        let mut held: Vec<&'static str> = Vec::new();
        for name in self.codes.iter().filter_map(|&c| hotkeys::key_for_code(c)) {
            if !held.contains(&name) {
                held.push(name);
            }
        }
        if held != self.sent {
            self.sent = held.clone();
            let _ = self.tx.unbounded_send(held);
        }
    }
}

// The hook is in: an empty list tells Hotkeys it's listening.
fn listening() {
    if let Ok(Some(tracker)) = TRACKER.lock().as_deref() {
        let _ = tracker.tx.unbounded_send(Vec::new());
    }
}

fn key(code: u16, pressed: bool) {
    if hotkeys::key_for_code(code).is_none() {
        return;
    }
    let Ok(mut tracker) = TRACKER.lock() else { return };
    let Some(t) = tracker.as_mut() else { return };
    if pressed && t.codes.contains(&code) {
        return;
    }
    // A release can go missing (macOS secure input hides keys from taps, Windows an elevated window's from
    // hooks), so a press first drops keys the system says are up, and `watch_releases` looks between presses.
    t.codes.retain(|&c| c != code && (!pressed || platform::is_down(c)));
    t.missed.retain(|&c| c != code);
    if pressed {
        // Only the first key wakes the watcher: a look cut short by a second one would be too soon.
        if t.codes.is_empty() {
            HELD.notify_one();
        }
        t.codes.push(code);
    }
    t.report();
}

#[cfg(target_os = "macos")]
mod platform {
    use crate::hotkeys::MAC_MOUSE;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use std::time::Duration;

    type Ref = *mut c_void;
    type Callback = extern "C" fn(Ref, u32, Ref, Ref) -> Ref;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
        fn CGEventTapCreate(tap: u32, place: u32, options: u32, events: u64, callback: Callback, info: Ref) -> Ref;
        fn CGEventTapEnable(tap: Ref, enable: bool);
        fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
        fn CGEventGetFlags(event: Ref) -> u64;
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: Ref;
        fn CFMachPortCreateRunLoopSource(allocator: Ref, port: Ref, order: isize) -> Ref;
        fn CFRunLoopGetCurrent() -> Ref;
        fn CFRunLoopAddSource(run_loop: Ref, source: Ref, mode: Ref);
        fn CFRunLoopRun();
    }

    const SESSION_TAP: u32 = 1;
    const HEAD_INSERT: u32 = 0;
    const LISTEN_ONLY: u32 = 1;
    const KEY_DOWN: u32 = 10;
    const KEY_UP: u32 = 11;
    const FLAGS_CHANGED: u32 = 12;
    // Any button but the left and right ones.
    const MOUSE_DOWN: u32 = 25;
    const MOUSE_UP: u32 = 26;
    const MOUSE_BUTTON_FIELD: u32 = 3;
    const DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
    const DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
    const KEYCODE_FIELD: u32 = 9;
    const HID_STATE: i32 = 1;

    static TAP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

    // Asks for Input Monitoring once, then waits until it's granted. Without it the tap is still made, but
    // macOS strips key presses from it and it hears only modifiers, so a made tap doesn't mean listening.
    pub fn listen() {
        if !unsafe { CGPreflightListenEventAccess() } {
            unsafe { CGRequestListenEventAccess() };
        }
        while !unsafe { CGPreflightListenEventAccess() } {
            std::thread::sleep(Duration::from_secs(2));
        }
        let mask = (1 << KEY_DOWN) | (1 << KEY_UP) | (1 << FLAGS_CHANGED) | (1 << MOUSE_DOWN) | (1 << MOUSE_UP);
        let tap = loop {
            let tap = unsafe { CGEventTapCreate(SESSION_TAP, HEAD_INSERT, LISTEN_ONLY, mask, on_event, null_mut()) };
            if !tap.is_null() {
                break tap;
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        TAP.store(tap, Ordering::Relaxed);
        unsafe {
            let source = CFMachPortCreateRunLoopSource(null_mut(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
        }
        super::listening();
        unsafe { CFRunLoopRun() };
    }

    pub fn is_down(code: u16) -> bool {
        match code.checked_sub(MAC_MOUSE) {
            Some(button) => unsafe { CGEventSourceButtonState(HID_STATE, u32::from(button)) },
            None => unsafe { CGEventSourceKeyState(HID_STATE, code) },
        }
    }

    extern "C" fn on_event(_proxy: Ref, kind: u32, event: Ref, _info: Ref) -> Ref {
        if matches!(kind, DISABLED_BY_TIMEOUT | DISABLED_BY_USER_INPUT) {
            unsafe { CGEventTapEnable(TAP.load(Ordering::Relaxed), true) };
            return event;
        }
        let code = unsafe { CGEventGetIntegerValueField(event, KEYCODE_FIELD) } as u16;
        match kind {
            KEY_DOWN | KEY_UP => super::key(code, kind == KEY_DOWN),
            MOUSE_DOWN | MOUSE_UP => super::key(MAC_MOUSE.saturating_add(unsafe { CGEventGetIntegerValueField(event, MOUSE_BUTTON_FIELD) } as u16), kind == MOUSE_DOWN),
            FLAGS_CHANGED => {
                if let Some(mask) = side_mask(code) {
                    super::key(code, unsafe { CGEventGetFlags(event) } & mask != 0);
                }
            }
            _ => {}
        }
        event
    }

    // The device-dependent flag for each modifier key (IOKit's NX_DEVICE*KEYMASK), which tells the
    // left and right keys apart.
    fn side_mask(code: u16) -> Option<u64> {
        Some(match code {
            0x3B => 0x1,
            0x38 => 0x2,
            0x3C => 0x4,
            0x37 => 0x8,
            0x36 => 0x10,
            0x3A => 0x20,
            0x3D => 0x40,
            0x3E => 0x2000,
            _ => return None,
        })
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_SYSKEYDOWN, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, MSLLHOOKSTRUCT,
    };

    // Windows removes a low-level hook, silently and for good, the first time it answers later than
    // LowLevelHooksTimeout; a game pinning the CPU can starve this thread that long. So the thread runs
    // at top priority, and the hook is put back in every so often in case it was dropped anyway.
    const REHOOK_MS: u32 = 30_000;

    // The hook runs on this thread, so it pumps messages for as long as the app runs.
    pub fn listen() {
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        let Some(mut hook) = install() else { return };
        let mut mouse = install_mouse();
        super::listening();
        unsafe { SetTimer(None, 0, REHOOK_MS, None) };
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            if msg.message == WM_TIMER
                && let Some(fresh) = install()
            {
                let _ = unsafe { UnhookWindowsHookEx(hook) };
                hook = fresh;
                if let Some(old) = std::mem::replace(&mut mouse, install_mouse()) {
                    let _ = unsafe { UnhookWindowsHookEx(old) };
                }
            }
        }
    }

    fn install() -> Option<HHOOK> {
        let module = unsafe { GetModuleHandleW(None) }.ok().map(Into::into);
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0) }.ok()
    }

    fn install_mouse() -> Option<HHOOK> {
        let module = unsafe { GetModuleHandleW(None) }.ok().map(Into::into);
        unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0) }.ok()
    }

    // The middle and side buttons, by their virtual-key codes. Every move comes through here too: leave at once.
    unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let kind = wparam.0 as u32;
        if code == HC_ACTION as i32 && matches!(kind, WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP) {
            let side = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) }.mouseData >> 16;
            let key = if matches!(kind, WM_MBUTTONDOWN | WM_MBUTTONUP) { 0x04 } else { 0x04 + side as u16 };
            super::key(key, matches!(kind, WM_MBUTTONDOWN | WM_XBUTTONDOWN));
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    pub fn is_down(code: u16) -> bool {
        (unsafe { GetAsyncKeyState(i32::from(code)) } as u16) & 0x8000 != 0
    }

    // Windows drops a hook that takes too long, so this only records the key.
    unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            super::key(info.vkCode as u16, matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN));
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
}

// No hook on other systems yet; keybinds stay inert there.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    pub fn listen() {}

    pub fn is_down(_code: u16) -> bool {
        false
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn a_release_that_never_came_still_lets_go() {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let (first, second) = if cfg!(target_os = "macos") { (0x18, 0x33) } else { (0xBB, 0x08) };
        let mut keys = Tracker { codes: vec![first, second], missed: Vec::new(), sent: Vec::new(), tx };
        keys.drop_released(|_| true);
        assert_eq!(rx.try_recv().unwrap(), ["=", "backspace"]);
        keys.drop_released(|code| code == first);
        assert!(rx.try_recv().is_err(), "one look can be too early");
        keys.drop_released(|code| code == first);
        assert_eq!(rx.try_recv().unwrap(), ["="]);
        keys.drop_released(|_| false);
        keys.drop_released(|_| false);
        assert!(rx.try_recv().unwrap().is_empty(), "nothing held: push to talk ends");
    }

    #[test]
    fn a_key_seen_up_once_and_down_again_stays() {
        let (tx, _rx) = futures::channel::mpsc::unbounded();
        let mut keys = Tracker { codes: vec![7], missed: Vec::new(), sent: Vec::new(), tx };
        keys.drop_released(|_| false);
        keys.drop_released(|_| true);
        keys.drop_released(|_| false);
        assert_eq!(keys.codes, [7]);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use crate::hotkeys::{Action, Hotkeys, Keybind};
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> *mut c_void;
        fn CGEventCreateKeyboardEvent(source: *mut c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventPost(tap: u32, event: *mut c_void);
    }

    // Presses real (synthetic) keys, which reach whatever app is in front: put a harmless one there.
    // Needs Input Monitoring and Accessibility for the terminal running it (not a sandboxed agent shell,
    // whose taps hear nothing): cargo test -- --ignored hears_chords
    #[test]
    #[ignore]
    fn hears_chords_from_other_apps() {
        let (mut hotkeys, mut rx) = Hotkeys::start();
        let bind = |keys: &str, action| Keybind::new(action, Some(keys.into()));
        hotkeys.bind(&[bind("=+backspace", Action::PushToTalk), bind("[+\\", Action::ToggleMute)]);
        let mut fired = Vec::new();
        let mut drain = |hotkeys: &mut Hotkeys| {
            let until = Instant::now() + Duration::from_millis(300);
            while Instant::now() < until {
                match rx.try_recv() {
                    Ok(held) => fired.extend(hotkeys.update(held)),
                    _ => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        };
        drain(&mut hotkeys);
        assert!(hotkeys.listening, "no tap: is Input Monitoring granted?");
        let source = unsafe { CGEventSourceCreate(1) };
        // = (0x18), Backspace (0x33), [ (0x21), \ (0x2A): press both, release both.
        for (a, b) in [(0x18, 0x33), (0x21, 0x2A)] {
            for (key, down) in [(a, true), (b, true), (b, false), (a, false)] {
                unsafe { CGEventPost(0, CGEventCreateKeyboardEvent(source, key, down)) };
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        drain(&mut hotkeys);
        assert_eq!(fired, [(Action::PushToTalk, true), (Action::PushToTalk, false), (Action::ToggleMute, true), (Action::ToggleMute, false)]);
    }
}
