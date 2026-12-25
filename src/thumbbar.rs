// Windows: Camera, Mute, Deafen and Disconnect buttons under the taskbar thumbnail while in a call, as Discord's.
// The buttons are added once, hidden, and shown or updated as the call state changes (call_controls.rs).
// Clicks arrive as WM_COMMAND on the window, read through a subclass so gpui's window procedure stays untouched.
use std::{cell::RefCell, collections::HashMap, sync::OnceLock};

use futures::{StreamExt, channel::mpsc};
use gpui_kit::App;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            Shell::{DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THBF_DISABLED, THBF_ENABLED, THBF_HIDDEN, THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON},
            WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO, RegisterWindowMessageW, WM_COMMAND},
        },
    },
    core::w,
};

use crate::icons::Glyph;
use crate::{Waffle, call_controls::CallState};

// Drawn at the small-icon size the taskbar asks for at 100%; it scales them itself.
const ICON_PX: u32 = 16;
const SUBCLASS_ID: usize = 0x7742;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Button {
    Camera,
    Mute,
    Deafen,
    Disconnect,
}

const BUTTONS: [Button; 4] = [Button::Camera, Button::Mute, Button::Deafen, Button::Disconnect];

#[derive(Default)]
struct Thumbbar {
    hwnd: Option<HWND>,
    taskbar: Option<ITaskbarList3>,
    added: bool,
    state: CallState,
    // Rendered glyphs, keyed by file and whether they're drawn dark for a light taskbar; fourteen at most, kept for the process.
    icons: HashMap<(usize, bool), HICON>,
    clicks: Option<mpsc::UnboundedSender<Button>>,
}

static BUTTON_CREATED: OnceLock<u32> = OnceLock::new();

thread_local! {
    // Lives on the UI thread with the window it subclasses.
    static THUMBBAR: RefCell<Thumbbar> = RefCell::default();
}

pub fn install(hwnd: HWND, cx: &mut App) {
    let (tx, mut rx) = mpsc::unbounded();
    THUMBBAR.with(|t| {
        let mut t = t.borrow_mut();
        t.hwnd = Some(hwnd);
        t.clicks = Some(tx);
    });
    // SAFETY: our own top-level window, subclassed for the life of the process on the thread that owns it.
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0);
    }
    cx.spawn(async move |cx| {
        while let Some(button) = rx.next().await {
            let act = match button {
                Button::Camera => Waffle::toggle_camera,
                Button::Mute => Waffle::toggle_mute,
                Button::Deafen => Waffle::toggle_deafen,
                Button::Disconnect => Waffle::leave_voice,
            };
            cx.update(|cx| crate::call_controls::act(cx, act));
        }
    })
    // lint-allow(detached-task): reads thumbnail clicks for the life of the process; the sender lives with the window's subclass.
    .detach();
    sync();
}

pub fn set_call_state(state: CallState) {
    THUMBBAR.with(|t| t.borrow_mut().state = state);
    sync();
}

fn sync() {
    THUMBBAR.with(|t| {
        // The taskbar calls can pump messages back into `subclass`, which then finds this busy and leaves it.
        let Ok(mut t) = t.try_borrow_mut() else { return };
        let Some(hwnd) = t.hwnd else { return };
        if t.taskbar.is_none() {
            // SAFETY: gpui has initialised COM (OLE) on this thread.
            t.taskbar = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok().filter(|tb: &ITaskbarList3| unsafe { tb.HrInit() }.is_ok());
        }
        let light = taskbar_is_light();
        let state = t.state;
        let buttons = BUTTONS.map(|button| thumb_button(button, state, light, &mut t.icons));
        let Some(taskbar) = &t.taskbar else { return };
        // Adding fails until the taskbar button exists; TaskbarButtonCreated (see `subclass`) tries again.
        // SAFETY: `hwnd` is our live window and `buttons` outlives the calls.
        let added = unsafe {
            if t.added { taskbar.ThumbBarUpdateButtons(hwnd, &buttons).is_ok() } else { taskbar.ThumbBarAddButtons(hwnd, &buttons).is_ok() }
        };
        t.added |= added;
    });
}

fn thumb_button(button: Button, state: CallState, light: bool, icons: &mut HashMap<(usize, bool), HICON>) -> THUMBBUTTON {
    let (glyph, tooltip) = match button {
        Button::Camera if state.camera => (Glyph::Video, "Turn Off Camera"),
        Button::Camera => (Glyph::VideoOff, "Turn On Camera"),
        Button::Mute if state.muted => (Glyph::MicOff, "Unmute"),
        Button::Mute => (Glyph::Mic, "Mute"),
        Button::Deafen if state.deafened => (Glyph::HeadphonesOff, "Undeafen"),
        Button::Deafen => (Glyph::Headphones, "Deafen"),
        Button::Disconnect => (Glyph::CallEnd, "Disconnect"),
    };
    let icon = *icons.entry((glyph as usize, light)).or_insert_with(|| icon(&glyph.svg(), light).unwrap_or_default());
    let mut tip = [0u16; 260];
    for (slot, unit) in tip.iter_mut().zip(tooltip.encode_utf16()) {
        *slot = unit;
    }
    THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: button as u32,
        hIcon: icon,
        szTip: tip,
        dwFlags: match (state.in_call, button == Button::Camera && !state.camera_ready) {
            (false, _) => THBF_HIDDEN,
            (true, true) => THBF_DISABLED,
            (true, false) => THBF_ENABLED,
        },
        ..Default::default()
    }
}

// A glyph as a 32-bit icon: white on the dark taskbar, graphite on a light one.
fn icon(svg: &str, light: bool) -> Option<HICON> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(ICON_PX, ICON_PX)?;
    let scale = ICON_PX as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // lint-allow(raw-color): a Win32 icon is drawn outside gpui, so the palette's graphite is written as BGRA bytes
    let [b, g, r] = if light { [0x24, 0x1f, 0x1d] } else { [0xff, 0xff, 0xff] };
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: ICON_PX as i32,
        // Negative: rows run top to bottom, as the pixmap's do.
        biHeight: -(ICON_PX as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    // SAFETY: the DIB holds ICON_PX² BGRA pixels, written once below; both bitmaps are freed once the icon has copied them.
    unsafe {
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (ICON_PX * ICON_PX * 4) as usize);
        // Only the coverage is kept; the glyph is recoloured whole, with straight alpha as icons take it.
        for (out, px) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.pixels()) {
            *out = [b, g, r, px.alpha()];
        }
        let mask = CreateBitmap(ICON_PX as i32, ICON_PX as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.ok()
    }
}

// Windows' own "Choose your default Windows mode", which colours the taskbar and its thumbnails.
fn taskbar_is_light() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: reads one DWORD into `value`, whose size is passed.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && value == 1
}

unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_COMMAND && (wparam.0 >> 16) as u32 == THBN_CLICKED {
        let button = BUTTONS.into_iter().find(|b| *b as usize == wparam.0 & 0xffff);
        if let Some(button) = button {
            THUMBBAR.with(|t| t.try_borrow().ok().and_then(|t| t.clicks.as_ref().map(|tx| tx.unbounded_send(button))));
            return LRESULT(0);
        }
    }
    // SAFETY: registering a message name only returns its id.
    if msg == *BUTTON_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) }) {
        // A new taskbar button (first show, or Explorer restarted) has no thumbnail buttons yet.
        THUMBBAR.with(|t| t.try_borrow_mut().map(|mut t| t.added = false).ok());
        sync();
    }
    // SAFETY: passes the message on to gpui's window procedure.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
