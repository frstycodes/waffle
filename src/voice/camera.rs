// Webcam capture. Our own AVFoundation (`avf`) or Media Foundation (`mf`) capture on macOS and Windows,
// which asks the OS for BGRA and so takes virtual cameras' formats too (OBS); `nokhwa` on Linux, and for a
// camera the native capture can't open. Frames come out as BGRA scaled to fit the camera stream size.
// `nokhwa` lists the devices, so ids match either way.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use nokhwa::{
    Camera,
    pixel_format::RgbAFormat,
    utils::{ApiBackend, CameraIndex, CameraInfo, RequestedFormat, RequestedFormatType},
};

use super::{audio::Device, video::VideoFrame};

#[cfg(target_os = "macos")]
mod avf;
#[cfg(target_os = "windows")]
mod mf;

// How long to wait for the camera permission prompt (macOS only).
#[cfg(target_os = "macos")]
const PERMISSION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

pub fn cameras() -> Vec<Device> {
    let found = nokhwa::query(ApiBackend::Auto).unwrap_or_default();
    found.iter().enumerate().map(|(i, info)| Device { id: index_id(info.index()), name: info.human_name(), default: i == 0 }).collect()
}

fn index_id(index: &CameraIndex) -> String {
    match index {
        CameraIndex::Index(i) => i.to_string(),
        CameraIndex::String(s) => s.clone(),
    }
}

fn parse_index(id: &str) -> CameraIndex {
    id.parse().map(CameraIndex::Index).unwrap_or_else(|_| CameraIndex::String(id.to_owned()))
}

// The OS's own id for camera `id`: AVCaptureDevice's uniqueID on macOS, the symbolic link on Windows.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
fn unique_id(id: &str) -> Result<String, String> {
    let found = nokhwa::query(ApiBackend::Auto).map_err(|e| e.to_string())?;
    found.iter().find(|info| index_id(info.index()) == id).map(CameraInfo::misc).ok_or_else(|| "That camera is no longer connected".to_owned())
}

// Stops the camera when dropped.
pub struct CameraCapture {
    _running: Box<dyn Send>,
}

// Opens camera `id` (asking for camera permission on macOS) and calls `on_frame` per frame. A camera the
// native capture can't open goes through `nokhwa` instead.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn start(id: &str, max_size: (u32, u32), on_frame: impl Fn(VideoFrame) + Send + Sync + 'static) -> Result<CameraCapture, String> {
    ensure_permission()?;
    let on_frame = Arc::new(on_frame);
    let forward = on_frame.clone();
    match start_native(id, max_size, Box::new(move |frame| forward(frame))) {
        Ok(capture) => Ok(capture),
        Err(e) => {
            eprintln!("camera: native capture failed ({e}); trying nokhwa");
            start_nokhwa(id, max_size, move |frame| on_frame(frame))
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn start(id: &str, max_size: (u32, u32), on_frame: impl Fn(VideoFrame) + Send + Sync + 'static) -> Result<CameraCapture, String> {
    start_nokhwa(id, max_size, on_frame)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn start_native(id: &str, max_size: (u32, u32), on_frame: Box<dyn Fn(VideoFrame) + Send>) -> Result<CameraCapture, String> {
    let unique = unique_id(id)?;
    #[cfg(target_os = "macos")]
    let running = avf::start(&unique, max_size, on_frame)?;
    #[cfg(target_os = "windows")]
    let running = mf::start(&unique, max_size, on_frame)?;
    Ok(CameraCapture { _running: Box::new(running) })
}

struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn start_nokhwa(id: &str, max_size: (u32, u32), on_frame: impl Fn(VideoFrame) + Send + 'static) -> Result<CameraCapture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel();
    let (index, flag) = (parse_index(id), stop.clone());
    thread::Builder::new()
        .name("waffle-camera".into())
        .spawn(move || {
            let camera = ensure_permission().and_then(|()| open(index));
            let mut camera = match camera {
                Ok(camera) => camera,
                Err(e) => return drop(ready_tx.send(Err(e))),
            };
            let _ = ready_tx.send(Ok(()));
            // A device that never yields a usable frame would otherwise fail without a word.
            let mut reported = false;
            while !flag.load(Ordering::Relaxed) {
                let image = camera.frame().and_then(|buffer| buffer.decode_image::<RgbAFormat>());
                match image {
                    Ok(image) => {
                        let (width, height) = (image.width(), image.height());
                        let stride = width as usize * 4;
                        on_frame(fit(width, height, max_size, true, |y| image.as_raw().get(y * stride..(y + 1) * stride).unwrap_or(&[])));
                    }
                    Err(e) if !reported => {
                        reported = true;
                        eprintln!("camera: {e}");
                    }
                    Err(_) => {}
                }
            }
            let _ = camera.stop_stream();
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(CameraCapture { _running: Box::new(StopOnDrop(stop)) })
}

fn open(index: CameraIndex) -> Result<Camera, String> {
    let format = RequestedFormat::new::<RgbAFormat>(RequestedFormatType::AbsoluteHighestFrameRate);
    let mut camera = Camera::new(index, format).map_err(|e| e.to_string())?;
    camera.open_stream().map_err(|e| e.to_string())?;
    Ok(camera)
}

#[cfg(target_os = "macos")]
fn ensure_permission() -> Result<(), String> {
    if nokhwa::nokhwa_check() {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    nokhwa::nokhwa_initialize(move |granted| {
        let _ = tx.send(granted);
    });
    match rx.recv_timeout(PERMISSION_TIMEOUT) {
        Ok(true) => Ok(()),
        _ => Err("Camera permission was not granted".into()),
    }
}

#[cfg(not(target_os = "macos"))]
fn ensure_permission() -> Result<(), String> {
    Ok(())
}

// Nearest-neighbour scaled to fit `max` with even sides (H.264 needs even sizes), as opaque BGRA. `row(y)`
// is source row y, four bytes a pixel, in RGBA order when `rgba`, else BGRA; a short row reads as black.
fn fit<'a>(width: u32, height: u32, (max_w, max_h): (u32, u32), rgba: bool, row: impl Fn(usize) -> &'a [u8]) -> VideoFrame {
    let scale = (max_w as f64 / width as f64).min(max_h as f64 / height as f64).min(1.0);
    let even = |v: f64| ((v as u32) & !1).max(2);
    let (out_w, out_h) = (even(width as f64 * scale), even(height as f64 * scale));
    let mut bgra = Vec::with_capacity((out_w * out_h * 4) as usize);
    for y in 0..out_h {
        let line = row((y as u64 * height as u64 / out_h as u64) as usize);
        for x in 0..out_w {
            let i = (x as u64 * width as u64 / out_w as u64) as usize * 4;
            let px = line.get(i..i + 4).unwrap_or(&[0, 0, 0, 255]);
            let (b, r) = if rgba { (px[2], px[0]) } else { (px[0], px[2]) };
            bgra.extend_from_slice(&[b, px[1], r, 255]);
        }
    }
    VideoFrame { width: out_w, height: out_h, bgra }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_and_swaps_channels() {
        let rgba: Vec<u8> = [10u8, 20, 30, 128].repeat(1920 * 1080);
        let row = |y: usize| &rgba[y * 1920 * 4..(y + 1) * 1920 * 4];
        let frame = fit(1920, 1080, (1280, 720), true, row);
        assert_eq!((frame.width, frame.height), (1280, 720));
        assert_eq!(&frame.bgra[..4], &[30, 20, 10, 255], "swapped, and opaque");
        let small = fit(640, 480, (1280, 720), false, |_| &[1, 2, 3, 4]);
        assert_eq!((small.width, small.height), (640, 480), "never upscaled");
        assert_eq!(&small.bgra[..8], &[1, 2, 3, 255, 0, 0, 0, 255], "BGRA kept; past a short row is black");
        assert_eq!(parse_index("2"), CameraIndex::Index(2));
    }

    // cargo test native_capture -- --ignored, with a camera attached and camera access granted.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    #[ignore = "opens the first camera"]
    fn native_capture_delivers_frames() {
        let (tx, rx) = mpsc::channel();
        let _capture = start("0", (1280, 720), move |frame| drop(tx.send(frame))).expect("camera opens");
        let frame = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("a frame within 10s");
        eprintln!("first frame {}x{}", frame.width, frame.height);
        assert!(frame.width > 0 && frame.width <= 1280 && frame.height <= 720);
        assert_eq!(frame.bgra.len(), (frame.width * frame.height * 4) as usize);
        assert!(frame.bgra.chunks(4).any(|px| px[..3] != [0, 0, 0]), "not all black");
    }
}
