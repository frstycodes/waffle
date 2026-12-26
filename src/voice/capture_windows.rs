// Screen, window and audio capture for Go Live on Windows, behind the same interface as the macOS
// ScreenCaptureKit backend (capture.rs): packed BGRA frames and interleaved 48 kHz stereo audio.
//
// Video: Windows.Graphics.Capture through the `windows-capture` crate. It delivers frames only when
// the content changes; media.rs repeats the last frame on a still screen. Frames stay on the GPU
// (gpu_frames.rs): scaled and converted there, and read in place by the hardware encoder. Where the
// encoder can't take textures they're scaled on the GPU and read back as pixels; where the driver
// has no video processor at all, they're read back whole and downscaled on the CPU (area average).
// Audio: WASAPI process loopback (Windows 10 2004+). The whole screen captures every process except
// Waffle's own tree, so viewers don't hear the call echoed; an app or window captures only that
// app's process tree.
// ponytail: `ShareSource::App` captures the app's largest window (Windows.Graphics.Capture has no
// "all windows of an app" item); its audio does cover the whole app.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, SyncSender, channel, sync_channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Direct3D11::{ID3D11Device, ID3D11DeviceContext},
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    },
    UI::WindowsAndMessaging::IsIconic,
};
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl},
    monitor::Monitor,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
    window::Window,
};

use super::{
    ShareSource, ShareableScreen, ShareableWindow,
    gpu_frames::Scaler,
    video::{Picture, VideoFrame},
};

// Stops capturing when dropped.
pub struct Capture {
    control: Option<CaptureControl<FrameHandler, String>>,
    audio_stop: Arc<AtomicBool>,
    audio_thread: Option<JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            let _ = control.stop();
        }
        self.audio_stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.audio_thread.take() {
            let _ = thread.join();
        }
    }
}

// Frames arrive scaled to fit `max_width` x `max_height`; when the encoder lags, new frames are
// dropped rather than queued so latency stays flat.
pub struct Captured {
    pub capture: Capture,
    pub frames: Receiver<Picture>,
    pub audio: Receiver<Vec<f32>>,
    // The shared window is minimized: Discord pauses the stream.
    pub covered: Arc<AtomicBool>,
}

// Frames waiting for the send loop, which takes the newest: enough to outlast one slow encode.
const FRAME_QUEUE: usize = 3;
const MINIMIZED_POLL: Duration = Duration::from_millis(250);

pub fn start(source: ShareSource, fps: u32, max_width: u32, max_height: u32, with_audio: bool) -> Result<Captured, String> {
    start_with(source, fps, (max_width, max_height), with_audio, Arc::default())
}

// `pixels_only` set from the start sends pixels rather than GPU frames (thumbnails); the encoder sets
// it later when it can't take GPU frames.
fn start_with(source: ShareSource, fps: u32, max: (u32, u32), with_audio: bool, pixels_only: Arc<AtomicBool>) -> Result<Captured, String> {
    let (tx, frames) = sync_channel(FRAME_QUEUE);
    // Half a frame, as OBS asks for. Windows looks whether the interval has passed only when it draws the
    // screen, so a whole one loses every refresh that comes a hair early (60 Hz) or doesn't divide into the
    // frame rate (144 Hz gives 48). The send loop thins the extra frames evenly (media/cadence.rs).
    let interval = Duration::from_micros(500_000 / u64::from(fps.max(1)));
    let supported = Supported::here();
    let flags = FrameFlags { tx: Some(tx), max_width: max.0, max_height: max.1, fps, pixels_only, hold: (!supported.interval).then_some(interval) };
    let mut shown = None;
    let (control, audio_pid) = match source {
        ShareSource::Screen(id) => {
            let monitor = monitor(id)?;
            (FrameHandler::start_free_threaded(settings(monitor, &supported, interval, flags)), AudioTarget::AllExcept(std::process::id()))
        }
        ShareSource::App(pid) => {
            let window = app_window(pid)?;
            shown = Some(window);
            (FrameHandler::start_free_threaded(settings(window, &supported, interval, flags)), AudioTarget::Only(pid as u32))
        }
        ShareSource::Device { .. } => return Err("A capture device isn't on the screen".into()),
        ShareSource::Window(id) => {
            let window = window_from_id(id);
            if !window.is_valid() {
                return Err("That window is gone".into());
            }
            let pid = window.process_id().map_err(|e| e.to_string())?;
            shown = Some(window);
            (FrameHandler::start_free_threaded(settings(window, &supported, interval, flags)), AudioTarget::Only(pid))
        }
    };
    let control = control.map_err(|e| format!("Screen capture failed: {e}"))?;

    let audio_stop = Arc::new(AtomicBool::new(false));
    let covered = Arc::new(AtomicBool::new(false));
    if let Some(window) = shown {
        let hwnd = window_id(&window);
        let (covered, stop) = (covered.clone(), audio_stop.clone());
        // Windows.Graphics.Capture just goes quiet for a minimized window, so it is asked about, as OBS does.
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                // SAFETY: takes any window handle, live or not.
                let minimized = unsafe { IsIconic(HWND(window_from_id(hwnd).as_raw_hwnd())) }.as_bool();
                covered.store(minimized, Ordering::Relaxed);
                std::thread::sleep(MINIMIZED_POLL);
            }
        });
    }
    let (audio_tx, audio) = channel();
    let audio_thread = with_audio.then(|| {
        let stop = audio_stop.clone();
        std::thread::spawn(move || {
            if let Err(e) = loopback(audio_pid, &audio_tx, &stop) {
                eprintln!("voice: go live audio: {e}");
            }
        })
    });
    Ok(Captured { capture: Capture { control: Some(control), audio_stop, audio_thread }, frames, audio, covered })
}

// `ShareableScreen::id` is the display number Windows gives the monitor (`\\.\DISPLAYn`); 0 is the primary one.
fn monitor(id: u32) -> Result<Monitor, String> {
    let mut all = Monitor::enumerate().map_err(|e| format!("No display to capture: {e}"))?;
    let numbers: Vec<Option<usize>> = all.iter().map(|m| m.index().ok()).collect();
    match super::share::pick_screen(id, &numbers)? {
        Some(at) => Ok(all.swap_remove(at)),
        None => Monitor::primary().map_err(|e| format!("No display to capture: {e}")),
    }
}

// Every display, the primary first, then in Windows' display order.
pub fn screens() -> Result<Vec<ShareableScreen>, String> {
    let primary = Monitor::primary().ok().map(|m| m.as_raw_hmonitor());
    let mut monitors: Vec<(bool, usize, Monitor)> = Monitor::enumerate()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|m| Some((Some(m.as_raw_hmonitor()) != primary, m.index().ok()?, m)))
        .collect();
    monitors.sort_by_key(|(not_primary, index, _)| (*not_primary, *index));
    let screens = monitors.iter().enumerate().map(|(n, (_, index, m))| ShareableScreen {
        id: *index as u32,
        name: format!("Screen {}", n + 1),
        width: m.width().unwrap_or(0),
        height: m.height().unwrap_or(0),
    });
    Ok(screens.collect())
}

// One still of `source`, fitted to `max_width`: a short capture session that keeps its first
// frame. Minimized windows draw nothing, so they time out.
pub fn thumbnail(source: ShareSource, max_width: u32) -> Result<VideoFrame, String> {
    let captured = start_with(source, 10, (max_width, u32::MAX), false, Arc::new(AtomicBool::new(true)))?;
    let picture = captured.frames.recv_timeout(Duration::from_secs(2)).map_err(|_| "No picture from that source".to_owned())?;
    drop(captured);
    let Picture::Pixels(frame) = picture else { return Err("No picture from that source".into()) };
    Ok(Arc::try_unwrap(frame).unwrap_or_else(|shared| VideoFrame { width: shared.width, height: shared.height, bgra: shared.bgra.clone() }))
}

// The capture settings this Windows has. windows-capture refuses to start when asked for one it lacks.
struct Supported {
    // Windows 10 2004. Without it the cursor is always captured, which is what we ask for.
    cursor: bool,
    // Windows 11. Without it Windows draws its yellow border around what's shared.
    border: bool,
    // Windows 11 24H2. Without it `FrameHandler` paces the capture.
    interval: bool,
}

impl Supported {
    fn here() -> Self {
        Self {
            cursor: GraphicsCaptureApi::is_cursor_settings_supported().unwrap_or(false),
            border: GraphicsCaptureApi::is_border_settings_supported().unwrap_or(false),
            interval: GraphicsCaptureApi::is_minimum_update_interval_supported().unwrap_or(false),
        }
    }
}

fn settings<T: TryInto<GraphicsCaptureItemType>>(item: T, supported: &Supported, interval: Duration, flags: FrameFlags) -> Settings<FrameFlags, T> {
    Settings::new(
        item,
        if supported.cursor { CursorCaptureSettings::WithCursor } else { CursorCaptureSettings::Default },
        // The yellow capture border is a privacy cue Windows shows by default; keep it off the stream.
        if supported.border { DrawBorderSettings::WithoutBorder } else { DrawBorderSettings::Default },
        SecondaryWindowSettings::Default,
        if supported.interval { MinimumUpdateIntervalSettings::Custom(interval) } else { MinimumUpdateIntervalSettings::Default },
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        flags,
    )
}

// `ShareableWindow::id` is the HWND. Windows keeps HWNDs within 32 bits so 32- and 64-bit processes
// can share them; they're sign-extended back to pointer width.
fn window_from_id(id: u32) -> Window {
    Window::from_raw_hwnd(id as i32 as isize as *mut std::ffi::c_void)
}

fn window_id(window: &Window) -> u32 {
    window.as_raw_hwnd() as isize as u32
}

fn app_window(pid: i32) -> Result<Window, String> {
    let windows = Window::enumerate().map_err(|e| e.to_string())?;
    let area = |w: &Window| i64::from(w.width().unwrap_or(0)) * i64::from(w.height().unwrap_or(0));
    windows
        .into_iter()
        .filter(|w| w.process_id().ok() == Some(pid as u32))
        .max_by_key(area)
        .ok_or_else(|| "That app has no window to share".to_owned())
}

// Whether Windows keeps the window off the screen though it counts as visible, as it does a suspended Store app's
// or one on another desktop.
fn cloaked(window: &Window) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: writes one u32 about a window handle, which may be gone by now.
    let read = unsafe { DwmGetWindowAttribute(HWND(window.as_raw_hwnd()), DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) };
    read.is_ok() && cloaked != 0
}

pub fn shareable_windows() -> Result<Vec<ShareableWindow>, String> {
    let own_pid = std::process::id();
    let windows = Window::enumerate().map_err(|e| e.to_string())?.into_iter().filter_map(|w| {
        let pid = w.process_id().ok()?;
        let title = w.title().ok().filter(|t| !t.trim().is_empty())?;
        if pid == own_pid || cloaked(&w) {
            return None;
        }
        let app_name = w.process_name().map(|n| n.trim_end_matches(".exe").to_owned()).unwrap_or_default();
        Some(ShareableWindow { id: window_id(&w), title, app_name, pid: pid as i32 })
    });
    Ok(windows.collect())
}

struct FrameFlags {
    // Dropped when the capture ends, which is how the send loop hears of it: windows-capture holds on to this
    // handler until `Capture` goes.
    tx: Option<SyncSender<Picture>>,
    max_width: u32,
    max_height: u32,
    fps: u32,
    pixels_only: Arc<AtomicBool>,
    // The least time between frames, where Windows can't be told it.
    hold: Option<Duration>,
}

struct FrameHandler {
    flags: FrameFlags,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    scaler: Option<Scaler>,
    // The driver has no video processor, or it failed: frames are read back and scaled on the CPU.
    cpu_only: bool,
    scratch: Vec<u8>,
}

// SAFETY: windows-capture keeps the handler behind a mutex and calls it from its capture thread
// only; the D3D11 device is multithread-protected once the scaler exists.
unsafe impl Send for FrameHandler {}

impl GraphicsCaptureApiHandler for FrameHandler {
    type Flags = FrameFlags;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { flags: ctx.flags, device: ctx.device, context: ctx.device_context, scaler: None, cpu_only: false, scratch: Vec::new() })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        // An error ends the capture.
        self.forward(frame, control).inspect_err(|e| {
            eprintln!("voice: screen capture stopped: {e}");
            self.flags.tx = None;
        })
    }

    // The window closed or the display went away.
    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.flags.tx = None;
        Ok(())
    }
}

impl FrameHandler {
    fn forward(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), String> {
        let arrived = Instant::now();
        let source = (frame.width(), frame.height());
        let size = fit(source.0, source.1, self.flags.max_width, self.flags.max_height);
        let pixels_only = self.flags.pixels_only.clone();
        let picture = match self.scaler(source, size) {
            Some(scaler) => match gpu_picture(scaler, frame, size, &pixels_only) {
                Ok(picture) => picture,
                Err(e) => {
                    eprintln!("voice: GPU scaling failed ({e}); scaling on the CPU");
                    (self.scaler, self.cpu_only) = (None, true);
                    return Ok(());
                }
            },
            None => Some(Picture::Pixels(Arc::new(cpu_pixels(frame, &mut self.scratch, size)?))),
        };
        // None: every pooled GPU frame is still in use, so this one is skipped.
        let Some(picture) = picture else { return Ok(()) };
        // The receiver is gone once Go Live stops; end the capture thread too.
        let Some(tx) = &self.flags.tx else { return Ok(()) };
        if let Err(std::sync::mpsc::TrySendError::Disconnected(_)) = tx.try_send(picture) {
            control.stop();
        } else if let Some(hold) = self.flags.hold {
            // Windows draws no new frame until this one, the pool's only one, is given back on return; what
            // changes meanwhile is in the next. So nothing is lost, unlike dropping frames that come too soon.
            std::thread::sleep(hold.saturating_sub(arrived.elapsed()));
        }
        Ok(())
    }

    // The GPU scaler for frames this big, made on the first frame (and again if the source resizes).
    fn scaler(&mut self, source: (u32, u32), size: (u32, u32)) -> Option<&mut Scaler> {
        if self.cpu_only {
            return None;
        }
        if self.scaler.as_ref().is_none_or(|scaler| scaler.source() != source) {
            self.scaler = None;
            match Scaler::new(&self.device, &self.context, source, size, self.flags.fps) {
                Ok(scaler) => self.scaler = Some(scaler),
                Err(e) => {
                    eprintln!("voice: no GPU scaling ({e}); scaling on the CPU");
                    self.cpu_only = true;
                }
            }
        }
        self.scaler.as_mut()
    }
}

fn gpu_picture(scaler: &mut Scaler, frame: &Frame, size: (u32, u32), pixels_only: &Arc<AtomicBool>) -> Result<Option<Picture>, String> {
    if pixels_only.load(Ordering::Relaxed) {
        return Ok(Some(Picture::Pixels(Arc::new(scaler.pixels(frame.as_raw_texture(), size)?))));
    }
    Ok(scaler.surface(frame.as_raw_texture(), size, pixels_only)?.map(|surface| Picture::Surface(Arc::new(surface))))
}

// The whole frame read back and downscaled on the CPU: the path for drivers without a video processor.
fn cpu_pixels(frame: &mut Frame, scratch: &mut Vec<u8>, size: (u32, u32)) -> Result<VideoFrame, String> {
    let buffer = frame.buffer().map_err(|e| e.to_string())?;
    let (width, height) = (buffer.width(), buffer.height());
    let pixels = buffer.as_nopadding_buffer(scratch);
    Ok(VideoFrame { width: size.0, height: size.1, bgra: downscale(pixels, width, height, size.0, size.1) })
}

// Largest even size with the source's aspect ratio inside the bounds (H.264 needs even sides).
pub(super) fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = (max_width as f64 / width as f64).min(max_height as f64 / height as f64).min(1.0);
    let even = |v: f64| ((v as u32) & !1).max(2);
    (even(width as f64 * scale), even(height as f64 * scale))
}

// Area-average BGRA resize: each output pixel averages the source block it covers. At 1:1 (or when
// only an odd edge is trimmed) rows are copied as they are.
fn downscale(src: &[u8], width: u32, height: u32, out_w: u32, out_h: u32) -> Vec<u8> {
    let (w, h, ow, oh) = (width as usize, height as usize, out_w as usize, out_h as usize);
    let mut out = Vec::with_capacity(ow * oh * 4);
    if ow * 2 > w && oh * 2 > h && w - ow <= 1 && h - oh <= 1 {
        for y in 0..oh {
            out.extend_from_slice(&src[y * w * 4..(y * w + ow) * 4]);
        }
        return out;
    }
    let spans = |from: usize, to: usize| -> Vec<(usize, usize)> { (0..to).map(|i| (i * from / to, ((i + 1) * from / to).max(i * from / to + 1))).collect() };
    let (xs, ys) = (spans(w, ow), spans(h, oh));
    let mut row = vec![0u32; w * 4];
    for &(y0, y1) in &ys {
        row.iter_mut().for_each(|v| *v = 0);
        for y in y0..y1 {
            for (acc, &px) in row.iter_mut().zip(&src[y * w * 4..(y + 1) * w * 4]) {
                *acc += u32::from(px);
            }
        }
        for &(x0, x1) in &xs {
            let count = ((x1 - x0) * (y1 - y0)) as u32;
            for c in 0..4 {
                let sum: u32 = (x0..x1).map(|x| row[x * 4 + c]).sum();
                out.push((sum / count) as u8);
            }
        }
    }
    out
}

#[derive(Clone, Copy)]
enum AudioTarget {
    // Everything the system plays except this process tree (Waffle itself).
    AllExcept(u32),
    // Only this process tree.
    Only(u32),
}

// Process loopback in event mode, converted by Windows to 48 kHz stereo float; forwards
// interleaved samples until `stop` is set or the receiver is dropped.
fn loopback(target: AudioTarget, tx: &Sender<Vec<f32>>, stop: &AtomicBool) -> Result<(), String> {
    use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
    let _ = wasapi::initialize_mta();
    let (pid, include) = match target {
        AudioTarget::AllExcept(pid) => (pid, false),
        AudioTarget::Only(pid) => (pid, true),
    };
    let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
    let mut client = AudioClient::new_application_loopback_client(pid, include).map_err(|e| e.to_string())?;
    client
        .initialize_client(&format, Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 }, None)
        .map_err(|e| e.to_string())?;
    let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
    let capture = client.get_audiocaptureclient().map_err(|e| e.to_string())?;
    client.start_stream().map_err(|e| e.to_string())?;
    let mut bytes = std::collections::VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        // Process loopback signals only while the target plays; a timeout just means silence.
        if event.wait_for_event(200).is_err() {
            continue;
        }
        if capture.read_from_device_to_deque(&mut bytes).is_err() {
            break;
        }
        let whole = bytes.len() / 4 * 4;
        let samples: Vec<f32> = bytes.drain(..whole).collect::<Vec<u8>>().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        if !samples.is_empty() && tx.send(samples).is_err() {
            break;
        }
    }
    let _ = client.stop_stream();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_inside_bounds_keeping_aspect() {
        assert_eq!(fit(2560, 1440, 1280, 720), (1280, 720));
        assert_eq!(fit(3440, 1440, 1280, 720), (1280, 534));
        assert_eq!(fit(801, 601, 1280, 720), (800, 600));
    }

    #[test]
    fn downscale_averages_blocks() {
        // 4x2 → 2x1: each output pixel is the mean of a 2x2 block.
        let gray = |v: u8| [v, v, v, 255];
        let src: Vec<u8> = [gray(0), gray(100), gray(200), gray(40), gray(100), gray(200), gray(0), gray(40)].concat();
        assert_eq!(downscale(&src, 4, 2, 2, 1), [100, 100, 100, 255, 70, 70, 70, 255]);
        // An odd edge is trimmed, not resampled.
        let odd: Vec<u8> = (0..3 * 3).flat_map(|i| gray(i as u8)).collect();
        assert_eq!(downscale(&odd, 3, 3, 2, 2), [gray(0), gray(1), gray(3), gray(4)].concat());
    }

    // Live: captures the primary monitor for a moment. `cargo test --example voice_join -- --ignored capture_windows`
    #[test]
    #[ignore]
    fn captures_primary_monitor_and_lists_windows() {
        let captured = start(ShareSource::Screen(0), 30, 1280, 720, true).unwrap();
        let frame = captured.frames.recv_timeout(Duration::from_secs(5)).expect("a frame within 5 s").preview().expect("a first frame carries a preview");
        assert!(frame.width <= 1280 && frame.height <= 720 && frame.width.is_multiple_of(2));
        assert_eq!(frame.bgra.len(), (frame.width * frame.height * 4) as usize);
        eprintln!("captured {}x{}", frame.width, frame.height);
        let screens = screens().unwrap();
        eprintln!("screens: {:?}", screens.iter().map(|s| (s.id, &s.name, s.width, s.height)).collect::<Vec<_>>());
        assert!(!screens.is_empty());
        let still = thumbnail(ShareSource::Screen(screens[0].id), 512).unwrap();
        assert!(still.width <= 512 && still.bgra.len() == (still.width * still.height * 4) as usize);
        eprintln!("thumbnail {}x{}", still.width, still.height);
        let windows = shareable_windows().unwrap();
        eprintln!("{} shareable windows, e.g. {:?}", windows.len(), windows.first().map(|w| (&w.app_name, &w.title)));
        assert!(windows.iter().all(|w| w.pid != std::process::id() as i32));
    }

    // Live: screen frames stay on the GPU and the hardware encoder turns them into H.264. A still
    // screen sends nothing, so the last frame is repeated as the send loop does.
    // `cargo test -- --ignored gpu_frames_reach_the_hardware_encoder`
    #[test]
    #[ignore]
    fn gpu_frames_reach_the_hardware_encoder() {
        let captured = start(ShareSource::Screen(0), 30, 1920, 1080, false).unwrap();
        let mut encoder = super::super::video::VideoEncoder::new(30, 4_000_000, super::super::video::Content::Screen).unwrap();
        let mut last = captured.frames.recv_timeout(Duration::from_secs(5)).expect("a first frame");
        let mut units = 0;
        for _ in 0..60 {
            assert!(matches!(last, Picture::Surface(_)), "frames fell back to pixels");
            units += usize::from(encoder.encode_picture(&last).is_some());
            last = captured.frames.recv_timeout(Duration::from_millis(33)).unwrap_or(last);
        }
        assert!(units > 30, "only {units} of 60 frames encoded");
    }

    // Live: both loopback modes open, run for a moment and stop cleanly. Samples only flow while
    // something plays, so this reports how many arrived rather than requiring any.
    #[test]
    #[ignore]
    fn process_loopback_starts_in_both_modes() {
        for target in [AudioTarget::AllExcept(std::process::id()), AudioTarget::Only(std::process::id())] {
            let (tx, rx) = channel();
            let stop = Arc::new(AtomicBool::new(false));
            let thread = { let stop = stop.clone(); std::thread::spawn(move || loopback(target, &tx, &stop)) };
            std::thread::sleep(Duration::from_millis(700));
            stop.store(true, Ordering::Relaxed);
            thread.join().unwrap().unwrap();
            let samples: Vec<f32> = rx.try_iter().flatten().collect();
            let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
            eprintln!("loopback {}: {} samples, peak {peak:.3}", if matches!(target, AudioTarget::Only(_)) { "only us" } else { "all but us" }, samples.len());
            if matches!(target, AudioTarget::Only(_)) {
                assert_eq!(peak, 0.0, "this test process plays nothing, so its own tree must be silent");
            }
        }
    }
}
