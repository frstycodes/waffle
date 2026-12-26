// Camera capture through AVFoundation, asked for BGRA: AVFoundation converts whatever the device sends
// (OBS's virtual camera only offers BGRA, which nokhwa can't open), and rows keep their padding.
use std::{
    ptr::NonNull,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use dispatch2::DispatchQueue;
use objc2::{AnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject}};
use objc2_av_foundation::{AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput, AVCaptureSession, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use super::{super::video::VideoFrame, GONE, OnEnd, OnFrame, STOPPED, fit};

// How often the device is asked whether it's still there. A session that isn't running is asked twice, as one
// can pause for a moment.
const ALIVE_POLL: Duration = Duration::from_millis(500);

// Capture runs while this is held; dropping it stops the session.
pub struct Running(#[allow(dead_code)] Sender<()>);

// Opens the device AVFoundation knows as `unique_id`; frames arrive on a capture queue of their own.
pub fn start(unique_id: &str, max: (u32, u32), on_frame: OnFrame, on_end: OnEnd) -> Result<Running, String> {
    let (stop, stopped) = mpsc::channel::<()>();
    let (ready_tx, ready_rx) = mpsc::channel();
    let unique_id = unique_id.to_owned();
    thread::Builder::new()
        .name("waffle-camera".into())
        .spawn(move || {
            let session = match open(&unique_id, max, on_frame) {
                Ok(session) => session,
                Err(e) => return drop(ready_tx.send(Err(e))),
            };
            let _ = ready_tx.send(Ok(()));
            let ended = watch(&session, &stopped);
            // SAFETY: the session was built on this thread and is stopped once.
            unsafe { session.session.stopRunning() };
            drop(session);
            if let Some(why) = ended {
                on_end(why.to_owned());
            }
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Running(stop))
}

// Until `Running` drops its sender (None), or the device goes or the session ends by itself: AVFoundation tells no
// one who doesn't ask.
fn watch(session: &Session, stopped: &mpsc::Receiver<()>) -> Option<&'static str> {
    let mut idle = false;
    while stopped.recv_timeout(ALIVE_POLL) == Err(RecvTimeoutError::Timeout) {
        // SAFETY: reads two flags of objects `session` keeps alive.
        let (connected, running) = unsafe { (session.device.isConnected(), session.session.isRunning()) };
        if !connected {
            return Some(GONE);
        }
        if !running && idle {
            return Some(STOPPED);
        }
        idle = !running;
    }
    None
}

// The session, with the delegate and queue it hands frames to kept alive beside it.
struct Session {
    session: Retained<AVCaptureSession>,
    device: Retained<AVCaptureDevice>,
    _delegate: Retained<FrameDelegate>,
    _queue: dispatch2::DispatchRetained<DispatchQueue>,
}

fn open(unique_id: &str, max: (u32, u32), on_frame: OnFrame) -> Result<Session, String> {
    // SAFETY: plain AVFoundation calls on objects this function owns, with arguments of the declared types.
    unsafe {
        let device = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(unique_id)).ok_or(GONE)?;
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|e| e.localizedDescription().to_string())?;
        let session = AVCaptureSession::new();
        if !session.canAddInput(&input) {
            return Err("The camera is in use".into());
        }
        session.addInput(&input);
        let output = AVCaptureVideoDataOutput::new();
        let key: &NSString = &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString);
        let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        let settings = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[&*format as &AnyObject]);
        output.setVideoSettings(Some(&settings));
        output.setAlwaysDiscardsLateVideoFrames(true);
        let delegate = FrameDelegate::new(max, on_frame);
        let queue = DispatchQueue::new("waffle-camera-frames", None);
        output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
        if !session.canAddOutput(&output) {
            return Err("The camera can't deliver frames".into());
        }
        session.addOutput(&output);
        session.startRunning();
        Ok(Session { session, device, _delegate: delegate, _queue: queue })
    }
}

struct Sink {
    max: (u32, u32),
    on_frame: OnFrame,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and FrameDelegate doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "WaffleCameraFrameDelegate"]
    #[ivars = Sink]
    struct FrameDelegate;

    unsafe impl NSObjectProtocol for FrameDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for FrameDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            let sink = self.ivars();
            if let Some(frame) = bgra_frame(sample, sink.max) {
                (sink.on_frame)(frame);
            }
        }
    }
);

impl FrameDelegate {
    fn new(max: (u32, u32), on_frame: OnFrame) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Sink { max, on_frame });
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

// The sample's pixels, read row by row from the locked buffer, scaled to fit `max`.
fn bgra_frame(sample: &CMSampleBuffer, max: (u32, u32)) -> Option<VideoFrame> {
    // SAFETY: the image buffer is retained for this call, and its memory is read only while it's locked.
    unsafe {
        let image = sample.image_buffer()?;
        if CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
        let (width, height, stride) = (CVPixelBufferGetWidth(&image), CVPixelBufferGetHeight(&image), CVPixelBufferGetBytesPerRow(&image));
        let frame = NonNull::new(CVPixelBufferGetBaseAddress(&image).cast::<u8>()).map(|base| {
            let pixels = std::slice::from_raw_parts(base.as_ptr(), stride * height);
            fit(width as u32, height as u32, max, false, |y| pixels.get(y * stride..y * stride + width * 4).unwrap_or(&[]))
        });
        CVPixelBufferUnlockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly);
        frame
    }
}
