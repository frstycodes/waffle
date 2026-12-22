// Explorer's picture of a file or an app on Windows, as BGRA with premultiplied alpha. Under src/voice for the
// Go Live picker's app icons, since the voice example compiles that folder alone; os_image.rs uses it too.

use std::{
    os::windows::ffi::{OsStrExt as _, OsStringExt as _},
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, SIZE},
        Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT},
    },
    core::{PCWSTR, PWSTR},
};

use super::VideoFrame;

// Windows' limit for an extended-length path.
const LONGEST_PATH: usize = 32_768;

// Explorer's own picture: a thumbnail where the type has one (images, videos), else the icon.
pub fn thumbnail(path: &Path, side: u32) -> Option<(u32, u32, Vec<u8>)> {
    shell_image(path, side, SIIGBF_RESIZETOFIT)
}

pub fn icon(path: &Path, side: u32) -> Option<(u32, u32, Vec<u8>)> {
    shell_image(path, side, SIIGBF_ICONONLY)
}

// The icon of the program process `pid` runs. Store apps in a shared frame window show that frame's icon.
pub fn app_icon(pid: i32, side: u32) -> Option<VideoFrame> {
    let (width, height, bgra) = icon(&program(pid as u32)?, side)?;
    Some(VideoFrame { width, height, bgra })
}

fn program(pid: u32) -> Option<PathBuf> {
    let mut path = vec![0u16; LONGEST_PATH];
    let mut len = path.len() as u32;
    // SAFETY: a read-only query into a buffer of `len`; the handle is closed before returning.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        named.ok()?;
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize])))
}

fn shell_image(path: &Path, side: u32, flags: SIIGBF) -> Option<(u32, u32, Vec<u8>)> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: COM calls on this thread with a NUL-terminated path; the bitmap is freed below.
    unsafe {
        // Already initialised on this thread (in either mode) is fine: the shell item works in both.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let bitmap = factory.GetImage(SIZE { cx: side as i32, cy: side as i32 }, flags).ok()?;
        let pixels = bgra(bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        pixels
    }
}

// SAFETY (caller): `bitmap` is a live HBITMAP.
unsafe fn bgra(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut info = BITMAP::default();
    if unsafe { GetObjectW(HGDIOBJ(bitmap.0), size_of::<BITMAP>() as i32, Some((&raw mut info).cast())) } == 0 {
        return None;
    }
    let (width, height) = (info.bmWidth.max(1) as u32, info.bmHeight.unsigned_abs().max(1));
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative: rows top-down.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut out = vec![0u8; (width * height * 4) as usize];
    let dc = unsafe { CreateCompatibleDC(None) };
    let rows = unsafe { GetDIBits(dc, bitmap, 0, height, Some(out.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS) };
    let _ = unsafe { DeleteDC(dc) };
    (rows > 0).then_some((width, height, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_app_has_an_icon() {
        let icon = app_icon(std::process::id() as i32, 40).expect("an icon");
        assert_eq!(icon.bgra.len(), (icon.width * icon.height * 4) as usize);
        assert!(icon.bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0), "it has visible pixels");
    }
}
