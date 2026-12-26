// The taskbar button on Windows: a badge over it (the unread count, or a dot) and its flash for new
// notifications, which Windows ends once the window is in front. Elsewhere both do nothing: macOS badges the
// Dock icon (notify/badge.rs), and Linux desktops share no such place.
// Not verified on Windows: how the badge's digits sit at each display scale.
#[cfg(target_os = "windows")]
pub(crate) use windows_taskbar::*;

#[cfg(not(target_os = "windows"))]
mod elsewhere {
    pub(crate) fn attach(_: &gpui_kit::Window) {}

    pub(crate) fn flash() {}

    #[cfg(not(target_os = "macos"))]
    pub(crate) fn set(_: crate::notify::Badge) -> bool {
        true
    }
}
#[cfg(not(target_os = "windows"))]
pub(crate) use elsewhere::*;

#[cfg(target_os = "windows")]
mod windows_taskbar {
    use std::cell::RefCell;

    use windows::{
        Win32::{
            Foundation::HWND,
            Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject},
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::{
                Shell::{ITaskbarList3, TaskbarList},
                WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, HICON, ICONINFO},
            },
        },
        core::{HSTRING, PCWSTR},
    };

    use crate::notify::Badge;

    // Twice the 16px the taskbar draws, so it stays sharp on scaled displays.
    const ICON_PX: u32 = 32;

    #[derive(Default)]
    struct Button {
        hwnd: Option<HWND>,
        taskbar: Option<ITaskbarList3>,
    }

    thread_local! {
        // The UI thread's, which owns the window and gpui's COM apartment.
        static BUTTON: RefCell<Button> = RefCell::default();
    }

    pub(crate) fn attach(window: &gpui_kit::Window) {
        BUTTON.with(|b| b.borrow_mut().hwnd = crate::tray::hwnd(window));
    }

    pub(crate) fn flash() {
        let Some(hwnd) = BUTTON.with(|b| b.borrow().hwnd) else { return };
        let info = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 0, dwTimeout: 0 };
        // SAFETY: our own live window; the struct outlives the call.
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }

    // False until the taskbar button exists, so the next event tries again.
    pub(crate) fn set(badge: Badge) -> bool {
        BUTTON.with(|b| {
            let Ok(mut b) = b.try_borrow_mut() else { return false };
            let Some(hwnd) = b.hwnd else { return false };
            if b.taskbar.is_none() {
                // SAFETY: gpui has initialised COM (OLE) on this thread.
                b.taskbar = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok().filter(|tb: &ITaskbarList3| unsafe { tb.HrInit() }.is_ok());
            }
            let Some(taskbar) = &b.taskbar else { return false };
            let icon = icon(badge);
            let said = HSTRING::from(match badge {
                Badge::None => String::new(),
                Badge::Dot => "Unread messages".to_owned(),
                Badge::Count(n) => format!("{n} unread mentions"),
            });
            // SAFETY: the taskbar copies the icon, which is ours to destroy after.
            unsafe {
                let set = taskbar.SetOverlayIcon(hwnd, icon.unwrap_or_default(), PCWSTR(said.as_ptr())).is_ok();
                if let Some(icon) = icon {
                    let _ = DestroyIcon(icon);
                }
                set
            }
        })
    }

    fn svg(badge: Badge) -> Option<String> {
        let red = "#f23f43";
        let label = match badge {
            Badge::None => return None,
            Badge::Dot => return Some(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="9" fill="{red}"/></svg>"##)),
            Badge::Count(n @ ..=99) => n.to_string(),
            Badge::Count(_) => "99+".to_owned(),
        };
        let size = [24, 20, 15][label.len().min(3) - 1];
        Some(format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="16" fill="{red}"/><text x="16" y="{}" text-anchor="middle" font-family="Segoe UI" font-weight="bold" font-size="{size}" fill="#ffffff">{label}</text></svg>"##,
            16 + size * 36 / 100
        ))
    }

    fn icon(badge: Badge) -> Option<HICON> {
        let svg = svg(badge)?;
        let mut options = resvg::usvg::Options::default();
        let _ = options.fontdb_mut().load_font_file(r"C:\Windows\Fonts\segoeuib.ttf");
        let tree = resvg::usvg::Tree::from_str(&svg, &options).ok()?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(ICON_PX, ICON_PX)?;
        resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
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
            for (out, px) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.pixels()) {
                let px = px.demultiply();
                *out = [px.blue(), px.green(), px.red(), px.alpha()];
            }
            let mask = CreateBitmap(ICON_PX as i32, ICON_PX as i32, 1, 1, None);
            let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() });
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.ok()
        }
    }
}
