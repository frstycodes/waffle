// Screen and system-audio capture for Go Live: ScreenCaptureKit on macOS, delivering packed BGRA
// frames and interleaved 48 kHz stereo audio. Waffle's own output (voice chat) is excluded so
// viewers don't hear the call echoed. Needs the Screen Recording permission; macOS asks the first time.

use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender, SyncSender, channel, sync_channel},
};
use std::time::Duration;

use screencapturekit::{SCFrameStatus, cv::CVPixelBufferLockFlags, prelude::*, screenshot_manager::SCScreenshotManager};

use objc2::AllocAnyThread;
use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext, NSRunningApplication};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{
    ShareSource, ShareableScreen, ShareableWindow,
    video::{Picture, VideoFrame},
    video_vt::Surface,
};

// Frames waiting for the send loop, which takes the newest: enough to outlast one slow encode.
const FRAME_QUEUE: usize = 3;
// ScreenCaptureKit draws into this many buffers in turn (8 at most) and stalls when all are held: the send
// loop's last frame, the one it's encoding, those queued for it, and room for the capture to draw the next.
const CAPTURE_BUFFERS: u32 = 8;

// A window's size has to hold still this long before the capture follows it, so dragging its edge doesn't
// restart the encoder on every step.
const RESIZE_SETTLES: Duration = Duration::from_millis(300);

// Stops capturing when dropped.
pub struct Capture {
    stream: Arc<SCStream>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stream.stop_capture();
    }
}

// Frames arrive scaled to fit `max_width` x `max_height`; when the encoder lags, new frames are
// dropped rather than queued so latency stays flat.
pub struct Captured {
    pub capture: Capture,
    pub frames: Receiver<Picture>,
    pub audio: Receiver<Vec<f32>>,
    // The shared window or app can't be seen (minimized, on another Space): Discord pauses the stream.
    pub covered: Arc<AtomicBool>,
}

pub fn start(source: ShareSource, fps: u32, max_width: u32, max_height: u32, with_audio: bool) -> Result<Captured, String> {
    let content = shareable_content()?;
    let filter = content_filter(&content, source)?;
    // Capture at the content's pixel size (points x Retina scale), then fit the stream bounds.
    let rect = filter.content_rect();
    let scale = filter.point_pixel_scale() as f64;
    let bounds = (max_width, max_height);
    let size = fit((rect.size.width * scale) as u32, (rect.size.height * scale) as u32, max_width, max_height);
    let configuration = move |(width, height)| {
        SCStreamConfiguration::new()
            .with_width(width)
            .with_height(height)
            .with_pixel_format(PixelFormat::BGRA)
            .with_shows_cursor(true)
            .with_fps(fps)
            .with_queue_depth(CAPTURE_BUFFERS)
            .with_captures_audio(with_audio)
            .with_sample_rate(48_000)
            .with_channel_count(2)
            .with_excludes_current_process_audio(true)
    };

    let (tx, rx) = sync_channel(FRAME_QUEUE);
    let covered = Arc::new(AtomicBool::new(false));
    // Dropped when macOS ends the capture (Stop Sharing in the menu bar, a display unplugged), which is how the
    // send loop hears of it.
    let tx = Arc::new(Mutex::new(Some(tx)));
    let frames = tx.clone();
    let ended = ErrorHandler::new(move |e| {
        eprintln!("voice: screen capture stopped: {e}");
        if let Ok(mut tx) = tx.lock() {
            *tx = None;
        }
    });
    let mut stream = SCStream::new_with_delegate(&filter, &configuration(size), ended).map_err(|e| e.to_string())?;
    let seen = covered.clone();
    let (resized, sizes) = channel();
    let follows = matches!(source, ShareSource::Window(_));
    stream
        .add_output_handler(
            move |sample: CMSampleBuffer, kind: SCStreamOutputType| {
                if kind != SCStreamOutputType::Screen {
                    return;
                }
                if follows && let Some((width, height)) = source_size(&sample) {
                    let _ = resized.send(fit(width, height, bounds.0, bounds.1));
                }
                if let Some(tx) = frames.lock().ok().and_then(|tx| tx.clone()) {
                    forward(&sample, &tx, &seen);
                }
            },
            SCStreamOutputType::Screen,
        )
        .map_err(|e| e.to_string())?;
    let (audio_tx, audio) = channel();
    stream
        .add_output_handler(move |sample: CMSampleBuffer, kind: SCStreamOutputType| forward_audio(&sample, kind, &audio_tx), SCStreamOutputType::Audio)
        .map_err(|e| e.to_string())?;
    stream.start_capture().map_err(|e| e.to_string())?;
    let stream = Arc::new(stream);
    let followed = Arc::downgrade(&stream);
    std::thread::spawn(move || follow_size(&followed, size, &sizes, configuration));
    Ok(Captured { capture: Capture { stream }, frames: rx, audio, covered })
}

// The size of what is captured, in pixels: frames say where in them it was drawn and how far it was scaled.
fn source_size(sample: &CMSampleBuffer) -> Option<(u32, u32)> {
    let (rect, drawn, scale) = (sample.content_rect()?, sample.content_scale()?, sample.scale_factor()?);
    let pixels = |points: f64| (points / drawn * scale).round() as u32;
    (drawn > 0.0 && rect.size.width >= 1.0 && rect.size.height >= 1.0).then(|| (pixels(rect.size.width), pixels(rect.size.height)))
}

// Captures a window at its new size once it stops changing, as libwebrtc does: the size a capture starts with
// is otherwise the one it keeps, and a larger window is drawn small, with bars where its shape differs. Ends
// with the capture, whose handler holds the sending side.
fn follow_size(stream: &Weak<SCStream>, mut size: (u32, u32), sizes: &Receiver<(u32, u32)>, configuration: impl Fn((u32, u32)) -> SCStreamConfiguration) {
    while let Ok(mut want) = sizes.recv() {
        if !resized(size, want) {
            continue;
        }
        let mut still = std::time::Instant::now();
        while let Some(left) = RESIZE_SETTLES.checked_sub(still.elapsed()) {
            match sizes.recv_timeout(left) {
                Ok(next) if resized(want, next) => (want, still) = (next, std::time::Instant::now()),
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        if !resized(size, want) {
            continue;
        }
        let Some(stream) = stream.upgrade() else { return };
        size = want;
        if let Err(e) = stream.update_configuration(&configuration(want)) {
            eprintln!("voice: resizing the capture: {e}");
        }
    }
}

// More than the rounding of a scaled frame's measurements.
fn resized(from: (u32, u32), to: (u32, u32)) -> bool {
    from.0.abs_diff(to.0) > 4 || from.1.abs_diff(to.1) > 4
}

fn shareable_content() -> Result<SCShareableContent, String> {
    SCShareableContent::get().map_err(|e| format!("Screen capture unavailable (Screen Recording permission?): {e}"))
}

// Audio capture follows the filter: a whole-display filter hears every app, an app or window
// filter only that app. Waffle's own audio is excluded separately in the stream configuration.
fn content_filter(content: &SCShareableContent, source: ShareSource) -> Result<SCContentFilter, String> {
    let displays = content.displays();
    let builder = SCContentFilter::create();
    let builder = match source {
        ShareSource::Screen(id) => {
            let display = displays.iter().find(|d| d.display_id() == id).ok_or("That screen is no longer connected")?;
            builder.with_display(display).with_excluding_windows(&[])
        }
        ShareSource::App(pid) => {
            // ponytail: an app filter needs a display; apps spread over several screens show the first.
            let display = displays.first().ok_or("No display to capture")?;
            let app = content.applications().into_iter().find(|a| a.process_id() == pid).ok_or("That app is no longer running")?;
            builder.with_display(display).with_including_applications(&[&app], &[])
        }
        ShareSource::Window(id) => {
            let window = content.windows().into_iter().find(|w| w.window_id() == id).ok_or("That window is gone")?;
            builder.with_window(&window)
        }
        ShareSource::Device { .. } => return Err("A capture device isn't on the screen".into()),
    };
    builder.build().map_err(|e| e.to_string())
}

pub fn shareable_windows() -> Result<Vec<ShareableWindow>, String> {
    let own_pid = std::process::id() as i32;
    let windows = shareable_content()?.windows().into_iter().filter_map(|w| {
        let app = w.owning_application()?;
        let title = w.title().filter(|t| !t.is_empty())?;
        let normal = w.is_on_screen() && w.window_layer() == 0 && app.process_id() != own_pid;
        normal.then(|| ShareableWindow { id: w.window_id(), title, app_name: app.application_name(), pid: app.process_id() })
    });
    Ok(windows.collect())
}

pub fn screens() -> Result<Vec<ShareableScreen>, String> {
    let displays = shareable_content()?.displays();
    let screens = displays.iter().enumerate().map(|(i, d)| ShareableScreen { id: d.display_id(), name: format!("Screen {}", i + 1), width: d.width(), height: d.height() });
    Ok(screens.collect())
}

pub fn thumbnail(source: ShareSource, max_width: u32) -> Result<VideoFrame, String> {
    let filter = content_filter(&shareable_content()?, source)?;
    let rect = filter.content_rect();
    let scale = filter.point_pixel_scale() as f64;
    let (width, height) = fit((rect.size.width * scale) as u32, (rect.size.height * scale) as u32, max_width, u32::MAX);
    let config = SCStreamConfiguration::new().with_width(width).with_height(height).with_pixel_format(PixelFormat::BGRA).with_shows_cursor(false);
    let sample = SCScreenshotManager::capture_sample_buffer(&filter, &config).map_err(|e| e.to_string())?;
    sample.pixel_buffer().and_then(|buffer| copy_bgra(&buffer)).ok_or_else(|| "Screenshot had no image".into())
}

// Draws NSRunningApplication's icon into a BGRA bitmap we own.
pub fn app_icon(pid: i32, size: u32) -> Option<VideoFrame> {
    let icon = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?.icon()?;
    let side = size.max(1) as isize;
    // SAFETY: null planes make AppKit allocate the buffer; the sizes describe 8-bit RGBA rows.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            side,
            side,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            side * 4,
            32,
        )
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    icon.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side as f64, side as f64)));
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();

    let (stride, len) = (bitmap.bytesPerRow() as usize, side as usize * 4);
    let data = bitmap.bitmapData();
    if data.is_null() {
        return None;
    }
    // SAFETY: AppKit owns `stride * side` bytes at `data` for as long as `bitmap` lives.
    let pixels = unsafe { std::slice::from_raw_parts(data, stride * side as usize) };
    let bgra = pixels.chunks(stride).flat_map(|row| row[..len].as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [b, g, r, a])).collect();
    Some(VideoFrame { width: side as u32, height: side as u32, bgra })
}

// ScreenCaptureKit hands over float32 audio, usually one buffer per channel.
fn forward_audio(sample: &CMSampleBuffer, kind: SCStreamOutputType, tx: &Sender<Vec<f32>>) {
    if kind != SCStreamOutputType::Audio {
        return;
    }
    let Ok(list) = sample.audio_buffer_list() else { return };
    let channels: Vec<Vec<f32>> = (0..list.num_buffers()).filter_map(|i| list.get(i)).map(|b| floats(b.data())).collect();
    let stereo = match channels.as_slice() {
        [interleaved] => interleaved.clone(),
        [left, right, ..] => left.iter().zip(right).flat_map(|(&l, &r)| [l, r]).collect(),
        [] => return,
    };
    let _ = tx.send(stereo);
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)).collect()
}

// Not verified on every macOS: a minimized or off-Space window comes as blank or suspended frames.
fn forward(sample: &CMSampleBuffer, tx: &SyncSender<Picture>, covered: &AtomicBool) {
    if matches!(sample.frame_status(), Some(SCFrameStatus::Blank | SCFrameStatus::Suspended)) {
        return covered.store(true, Ordering::Relaxed);
    }
    let Some((buffer, pixels)) = sample.pixel_buffer().and_then(|buffer| copy_bgra(&buffer).map(|pixels| (buffer, pixels))) else { return };
    covered.store(false, Ordering::Relaxed);
    let _ = tx.try_send(Picture::Surface(Arc::new(Surface { buffer, pixels: Arc::new(pixels) })));
}

fn copy_bgra(buffer: &screencapturekit::cv::CVPixelBuffer) -> Option<VideoFrame> {
    let guard = buffer.lock(CVPixelBufferLockFlags::READ_ONLY).ok()?;
    let (width, height, stride) = (guard.width(), guard.height(), guard.bytes_per_row());
    // SAFETY: the slice is only read while `guard` keeps the buffer locked.
    let pixels = unsafe { guard.as_slice() }?;
    let row = width * 4;
    let mut bgra = Vec::with_capacity(row * height);
    for y in 0..height {
        bgra.extend_from_slice(pixels.get(y * stride..y * stride + row)?);
    }
    Some(VideoFrame { width: width as u32, height: height as u32, bgra })
}

// Largest even size with the display's aspect ratio inside the bounds (H.264 needs even sides).
fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = (max_width as f64 / width as f64).min(max_height as f64 / height as f64).min(1.0);
    let even = |v: f64| ((v as u32) & !1).max(2);
    (even(width as f64 * scale), even(height as f64 * scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Needs the Screen Recording permission for the terminal running it.
    #[test]
    #[ignore]
    fn thumbnails_and_icons() {
        for screen in screens().expect("screens") {
            let thumb = thumbnail(ShareSource::Screen(screen.id), 400).expect("screen thumbnail");
            assert!(thumb.width <= 400 && thumb.bgra.len() == (thumb.width * thumb.height * 4) as usize, "{screen:?}");
            assert!(thumb.bgra.as_chunks::<4>().0.iter().any(|px| px[..3] != [0, 0, 0]), "{} is not all black", screen.name);
        }
        let window = shareable_windows().expect("windows").into_iter().next().expect("some window open");
        let thumb = thumbnail(ShareSource::Window(window.id), 400).expect("window thumbnail");
        assert!(thumb.width <= 400);
        let icon = app_icon(window.pid, 32).expect("app icon");
        assert_eq!((icon.width, icon.height, icon.bgra.len()), (32, 32, 32 * 32 * 4));
        assert!(icon.bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0), "{} icon has visible pixels", window.app_name);
    }

    #[test]
    fn fits_inside_bounds_keeping_aspect() {
        assert_eq!(fit(3024, 1964, 1280, 720), (1108, 720));
        assert_eq!(fit(1920, 1080, 1280, 720), (1280, 720));
        assert_eq!(fit(800, 600, 1280, 720), (800, 600));
    }
}
