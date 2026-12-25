// Webcam capture. Our own AVFoundation (`avf`) or Media Foundation (`mf`) capture on macOS and Windows,
// which asks the OS for BGRA and so takes virtual cameras' formats too (OBS); `nokhwa` on Linux, and for a
// camera the native capture can't open. Frames come out as BGRA scaled to fit the camera stream size.
// `nokhwa` lists the devices. Their ids are the OS's own, so one saved means the same camera whatever else comes
// and goes; Linux has only the device's number.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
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
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(60);

// What `start` and the native backends say; everything else is the OS's own words (see `plain`).
pub const NO_CAMERA: &str = "No camera found";
pub const NO_PERMISSION: &str = "Camera permission was not granted";
const GONE: &str = "That camera is no longer connected";
const STOPPED: &str = "The camera stopped";
// Turned off while it was opening: not a failure to tell anyone about.
pub const NOT_WANTED: &str = "Camera turned off";
// A camera that has only failed for this long has stopped, for the backends that don't say so themselves.
const DEAD_AFTER: Duration = Duration::from_secs(5);

pub fn cameras() -> Vec<Device> {
    devices(&nokhwa::query(ApiBackend::Auto).unwrap_or_default())
}

fn devices(found: &[CameraInfo]) -> Vec<Device> {
    found.iter().enumerate().map(|(i, info)| Device { id: device_id(info), name: info.human_name(), default: i == 0 }).collect()
}

// AVCaptureDevice's uniqueID on macOS, the symbolic link on Windows, the device's number on Linux.
fn device_id(info: &CameraInfo) -> String {
    match (info.misc(), info.index()) {
        (id, _) if !id.is_empty() => id,
        (_, CameraIndex::Index(i)) => i.to_string(),
        (_, CameraIndex::String(s)) => s.clone(),
    }
}

// The camera a saved choice means now: that one, or the first when it's gone or none was picked. A number is a
// choice saved before ids were the OS's own, a place in the list.
pub fn present(chosen: Option<&str>, cameras: &[Device]) -> Option<String> {
    let exact = |id: &str| cameras.iter().find(|camera| camera.id == id);
    let place = |id: &str| cameras.get(id.parse::<usize>().ok()?);
    chosen.and_then(|id| exact(id).or_else(|| place(id))).or(cameras.first()).map(|camera| camera.id.clone())
}

fn nokhwa_index(id: &str) -> CameraIndex {
    id.parse().map(CameraIndex::Index).unwrap_or_else(|_| CameraIndex::String(id.to_owned()))
}

// Why a camera isn't on, as a sentence to show.
pub fn plain(error: &str) -> String {
    match error {
        NO_CAMERA | GONE => error.to_owned(),
        NO_PERMISSION => "Waffle doesn't have permission to use your camera".to_owned(),
        STOPPED => "Your camera stopped working".to_owned(),
        _ => "Your camera couldn't be opened. Another app may be using it.".to_owned(),
    }
}

type OnFrame = Box<dyn Fn(VideoFrame) + Send>;
// Told why, once, when a camera that opened stops by itself; never after it's dropped.
type OnEnd = Box<dyn FnOnce(String) + Send>;

// Stops the camera when dropped.
pub struct CameraCapture {
    _running: Box<dyn Send>,
}

#[cfg(test)]
impl CameraCapture {
    pub fn fake() -> Self {
        Self { _running: Box::new(()) }
    }
}

// Opens camera `id` (asking for camera permission on macOS) and calls `on_frame` per frame, and `on_end` if the
// device stops by itself. `wanted` is asked once permission is there: the camera can have been turned off while the
// prompt was up. A camera the native capture can't open goes through `nokhwa` instead.
pub fn start(id: &str, max_size: (u32, u32), wanted: &dyn Fn() -> bool, on_frame: impl Fn(VideoFrame) + Send + Sync + 'static, on_end: impl Fn(String) + Send + Sync + 'static) -> Result<CameraCapture, String> {
    ensure_permission()?;
    if !wanted() {
        return Err(NOT_WANTED.into());
    }
    let (on_frame, on_end) = (Arc::new(on_frame), Arc::new(on_end));
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let (frame, end) = (on_frame.clone(), on_end.clone());
        match start_native(id, max_size, Box::new(move |f| frame(f)), Box::new(move |e| end(e))) {
            Ok(capture) => return Ok(capture),
            Err(e) if e == GONE || !wanted() => return Err(e),
            Err(e) => eprintln!("camera: native capture failed ({e}); trying nokhwa"),
        }
    }
    start_nokhwa(id, max_size, move |frame| on_frame(frame), Box::new(move |e| on_end(e)))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn start_native(id: &str, max_size: (u32, u32), on_frame: OnFrame, on_end: OnEnd) -> Result<CameraCapture, String> {
    #[cfg(target_os = "macos")]
    let running = avf::start(id, max_size, on_frame, on_end)?;
    #[cfg(target_os = "windows")]
    let running = mf::start(id, max_size, on_frame, on_end)?;
    Ok(CameraCapture { _running: Box::new(running) })
}

struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn start_nokhwa(id: &str, max_size: (u32, u32), on_frame: impl Fn(VideoFrame) + Send + 'static, on_end: OnEnd) -> Result<CameraCapture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel();
    let (index, flag) = (nokhwa_index(id), stop.clone());
    thread::Builder::new()
        .name("waffle-camera".into())
        .spawn(move || {
            let mut camera = match open(index) {
                Ok(camera) => camera,
                Err(e) => return drop(ready_tx.send(Err(e))),
            };
            let _ = ready_tx.send(Ok(()));
            // A device that never yields a usable frame would otherwise fail without a word.
            let mut reported = false;
            let mut failing: Option<Instant> = None;
            let mut dead = false;
            while !flag.load(Ordering::Relaxed) && !dead {
                let image = camera.frame().and_then(|buffer| buffer.decode_image::<RgbAFormat>());
                match image {
                    Ok(image) => {
                        failing = None;
                        let (width, height) = (image.width(), image.height());
                        let stride = width as usize * 4;
                        on_frame(fit(width, height, max_size, true, |y| image.as_raw().get(y * stride..(y + 1) * stride).unwrap_or(&[])));
                    }
                    Err(e) => {
                        if !std::mem::replace(&mut reported, true) {
                            eprintln!("camera: {e}");
                        }
                        dead = failing.get_or_insert_with(Instant::now).elapsed() >= DEAD_AFTER;
                        // An unplugged device fails at once, over and over.
                        thread::sleep(Duration::from_millis(10));
                    }
                }
            }
            let _ = camera.stop_stream();
            if dead && !flag.load(Ordering::Relaxed) {
                on_end(STOPPED.into());
            }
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
        _ => Err(NO_PERMISSION.into()),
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
    }

    fn info(name: &str, id: &str, place: u32) -> CameraInfo {
        CameraInfo::new(name, "", id, CameraIndex::Index(place))
    }

    #[test]
    fn a_camera_keeps_its_id_wherever_it_is_listed() {
        let before = devices(&[info("Built-in", "uid-a", 0), info("Desk", "uid-b", 1)]);
        let after = devices(&[info("Phone", "uid-c", 0), info("Built-in", "uid-a", 1), info("Desk", "uid-b", 2)]);
        let id = |list: &[Device], name: &str| list.iter().find(|d| d.name == name).unwrap().id.clone();
        assert_eq!(id(&before, "Desk"), id(&after, "Desk"));
        assert_eq!(present(Some("uid-b"), &after).as_deref(), Some("uid-b"));
        assert_eq!(present(Some("unplugged"), &after).as_deref(), Some("uid-c"), "the first stands in for one that's gone");
        assert_eq!(present(None, &after).as_deref(), Some("uid-c"));
        assert_eq!(present(Some("1"), &before).as_deref(), Some("uid-b"), "a choice saved as a place in the list");
        assert_eq!(present(Some("uid-b"), &[]), None);
    }

    #[test]
    fn a_camera_with_no_id_of_its_own_goes_by_its_number() {
        assert_eq!(device_id(&info("V4L", "", 2)), "2");
        assert_eq!(nokhwa_index("2"), CameraIndex::Index(2));
        assert_eq!(nokhwa_index("uid-a"), CameraIndex::String("uid-a".into()));
    }

    #[test]
    fn what_went_wrong_is_a_plain_sentence() {
        assert_eq!(plain(NO_CAMERA), "No camera found");
        assert_eq!(plain("MFStartup: 0x80004005"), "Your camera couldn't be opened. Another app may be using it.");
    }

    // cargo test native_capture -- --ignored, with a camera attached and camera access granted.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    #[ignore = "opens the first camera"]
    fn native_capture_delivers_frames() {
        let (tx, rx) = mpsc::channel();
        let _capture = start(&cameras()[0].id, (1280, 720), &|| true, move |frame| drop(tx.send(frame)), |e| panic!("{e}")).expect("camera opens");
        let frame = rx.recv_timeout(Duration::from_secs(10)).expect("a frame within 10s");
        eprintln!("first frame {}x{}", frame.width, frame.height);
        assert!(frame.width > 0 && frame.width <= 1280 && frame.height <= 720);
        assert_eq!(frame.bgra.len(), (frame.width * frame.height * 4) as usize);
        assert!(frame.bgra.chunks(4).any(|px| px[..3] != [0, 0, 0]), "not all black");
    }
}
