// Hardware H.264 encoding on macOS through VideoToolbox. video.rs falls back to OpenH264 when there is
// no hardware encoder or it fails. Output matches what OpenH264 gives the rest of the pipeline: Annex-B
// access units, Constrained Baseline, no B-frames, SPS/PPS ahead of every IDR, and a keyframe on request.
//
// Go Live frames stay in the pixel buffer ScreenCaptureKit drew them in (`Surface`) and the encoder reads
// them there; camera frames are copied into one. The session hands units back on its own thread, which
// `encode` hides behind the same one-in, at-most-one-out call as OpenH264.

use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{CMSampleBuffer, CMTime, CMVideoFormatDescriptionGetH264ParameterSetAtIndex, kCMTimeInvalid, kCMVideoCodecType_H264};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelFormatType_32BGRA,
};
use objc2_video_toolbox::*;

use super::video::{KEYFRAME_INTERVAL, VideoFrame, nal_types};

// How long one encode waits for the session to hand back the frame it was given.
const OUTPUT_WAIT: Duration = Duration::from_millis(100);
// This many waits with no answer: the session is stuck, not slow.
const STALLED: u32 = 30;
const NAL_LENGTH_LEN: usize = 4;
const START_CODE: [u8; 4] = [0, 0, 0, 1];

// One captured frame, still in the buffer the screen was drawn into.
pub struct Surface {
    pub buffer: screencapturekit::cv::CVPixelBuffer,
    // The same picture for the self-view, and for OpenH264 when the hardware can't take the buffer.
    pub pixels: Arc<VideoFrame>,
}

type Output = Result<Option<Vec<u8>>, String>;

pub struct VtEncoder {
    session: CFRetained<VTCompressionSession>,
    pub name: String,
    pub width: u32,
    pub height: u32,
    fps: u32,
    frame_index: i64,
    keyframe: bool,
    units: Units,
    // The session's callback sends through this; freed once the session is invalidated.
    sender: *mut Sender<Output>,
}

impl VtEncoder {
    pub fn new(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Self, String> {
        let fps = fps.max(1);
        let (sender, units) = channel();
        let sender = Box::into_raw(Box::new(sender));
        // Without the hardware there's OpenH264. Low-latency rate control is the one that keeps to a low
        // bitrate; the default sent 6 Mbps when asked for 1.
        // SAFETY: framework constants.
        let specification = unsafe {
            dictionary(&[(kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder, CFBoolean::new(true)), (kVTVideoEncoderSpecification_EnableLowLatencyRateControl, CFBoolean::new(true))])
        };
        let mut session = std::ptr::null_mut();
        // SAFETY: every pointer lives for the call, and `sender` outlives the session (see Drop).
        let status = unsafe {
            VTCompressionSession::create(None, width as i32, height as i32, kCMVideoCodecType_H264, Some(specification.as_opaque()), None, None, Some(on_unit), sender.cast(), NonNull::from(&mut session))
        };
        let Some(session) = NonNull::new(session).filter(|_| status == 0) else {
            // SAFETY: no session was made, so nothing else holds `sender`.
            drop(unsafe { Box::from_raw(sender) });
            return Err(format!("no hardware H.264 encoder (VTCompressionSessionCreate: {status})"));
        };
        // SAFETY: `create` returned it with one retain, which this takes over.
        let session = unsafe { CFRetained::from_raw(session) };
        let encoder = Self { session, name: "VideoToolbox".into(), width, height, fps, frame_index: 0, keyframe: false, units: Units::new(units), sender };
        // SAFETY: framework constants.
        unsafe {
            encoder.set(kVTCompressionPropertyKey_RealTime, CFBoolean::new(true))?;
            encoder.set(kVTCompressionPropertyKey_AllowFrameReordering, CFBoolean::new(false))?;
            encoder.set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel)?;
            encoder.set(kVTCompressionPropertyKey_AverageBitRate, &CFNumber::new_i32(bitrate as i32))?;
            // The matrix our decoder and the other encoders use.
            encoder.set(kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_601_4)?;
            encoder.set(kVTCompressionPropertyKey_MaxKeyFrameInterval, &CFNumber::new_i32(KEYFRAME_INTERVAL as i32))?;
            encoder.set(kVTCompressionPropertyKey_ExpectedFrameRate, &CFNumber::new_i32(fps as i32))?;
        }
        Ok(encoder)
    }

    fn set(&self, key: &CFString, value: &CFType) -> Result<(), String> {
        // SAFETY: a compression session is a VTSession, and the value has the type its key takes.
        match unsafe { VTSessionSetProperty(&self.session, key, Some(value)) } {
            0 => Ok(()),
            status => Err(format!("{key}: {status}")),
        }
    }

    pub fn force_keyframe(&mut self) {
        self.keyframe = true;
    }

    pub fn set_bitrate(&mut self, bitrate: u32) {
        // SAFETY: a framework constant.
        let set = self.set(unsafe { kVTCompressionPropertyKey_AverageBitRate }, &CFNumber::new_i32(bitrate as i32));
        if let Err(e) = set
            && super::debug()
        {
            eprintln!("voice: VideoToolbox bitrate {bitrate}: {e}");
        }
    }

    /// One Annex-B access unit, or None when the encoder skipped the frame or is still working on it. Err
    /// means the hardware path broke and the caller should switch to software.
    pub fn encode(&mut self, frame: &VideoFrame) -> Output {
        let buffer = pixel_buffer(frame)?;
        self.encode_buffer(&buffer)
    }

    pub fn encode_surface(&mut self, surface: &Surface) -> Output {
        // SAFETY: both crates wrap the same CoreVideo object, which `surface` keeps alive for the call.
        let buffer = unsafe { surface.buffer.as_ptr().cast::<CVPixelBuffer>().as_ref() }.ok_or("no pixel buffer")?;
        self.encode_buffer(buffer)
    }

    fn encode_buffer(&mut self, buffer: &CVPixelBuffer) -> Output {
        if let Some(late) = self.units.late() {
            let unit = late?;
            // A keyframe asked for since that frame went in is still to come, unless this is one.
            self.keyframe &= !unit.as_ref().is_some_and(|unit| nal_types(unit).contains(&5));
            return Ok(unit);
        }
        // SAFETY: a framework constant.
        let options = self.keyframe.then(|| unsafe { dictionary(&[(kVTEncodeFrameOptionKey_ForceKeyFrame, CFBoolean::new(true))]) });
        // SAFETY: the session retains the buffer for as long as it reads it.
        let status = unsafe {
            let (at, duration) = (CMTime::new(self.frame_index, self.fps as i32), CMTime::new(1, self.fps as i32));
            self.session.encode_frame(buffer, at, duration, options.as_deref().map(|o| o.as_opaque()), std::ptr::null_mut(), std::ptr::null_mut())
        };
        if status != 0 {
            return Err(format!("VTCompressionSessionEncodeFrame: {status}"));
        }
        self.frame_index += 1;
        let unit = self.units.next()?;
        // Rate control may skip even a forced frame; the next one is forced then.
        self.keyframe &= unit.is_none();
        Ok(unit)
    }
}

// What the session hands back: one unit for every frame, in order. A frame that took longer than OUTPUT_WAIT is
// waited for before the next goes in; otherwise each call would return the unit before its own from then on, and
// the picture stay a frame late for good.
struct Units {
    ready: Receiver<Output>,
    owed: bool,
    stalls: u32,
}

impl Units {
    fn new(ready: Receiver<Output>) -> Self {
        Self { ready, owed: false, stalls: 0 }
    }

    // The frame just put in.
    fn next(&mut self) -> Output {
        self.owed = true;
        self.wait()
    }

    // The frame before, if it's still owed: the one at hand is skipped for it.
    fn late(&mut self) -> Option<Output> {
        self.owed.then(|| self.wait())
    }

    fn wait(&mut self) -> Output {
        match self.ready.recv_timeout(OUTPUT_WAIT) {
            Ok(unit) => {
                (self.owed, self.stalls) = (false, 0);
                unit
            }
            Err(_) => {
                self.stalls += 1;
                if self.stalls >= STALLED { Err("the encoder stopped answering".into()) } else { Ok(None) }
            }
        }
    }
}

impl Drop for VtEncoder {
    fn drop(&mut self) {
        // SAFETY: with its frames completed and the session invalidated there are no more callbacks, so
        // `sender` has no other user.
        unsafe {
            self.session.complete_frames(kCMTimeInvalid);
            self.session.invalidate();
            drop(Box::from_raw(self.sender));
        }
    }
}

// Runs on the session's thread, once for every frame in order.
unsafe extern "C-unwind" fn on_unit(sender: *mut c_void, _: *mut c_void, status: i32, _: VTEncodeInfoFlags, sample: *mut CMSampleBuffer) {
    // SAFETY: `sender` is the box `new` made, freed after the last callback.
    let sender = unsafe { &*sender.cast::<Sender<Output>>() };
    let unit = match status {
        // SAFETY: the sample is the session's, alive for this call; null for a skipped frame.
        0 => Ok(unsafe { sample.as_ref() }.and_then(|sample| unsafe { annex_b(sample) })),
        status => Err(format!("encoding failed: {status}")),
    };
    let _ = sender.send(unit);
}

// VideoToolbox puts a length ahead of each NAL and keeps SPS and PPS in the format description.
// SAFETY (caller): `sample` is a live H.264 sample.
unsafe fn annex_b(sample: &CMSampleBuffer) -> Option<Vec<u8>> {
    let data = unsafe { sample.data_buffer() }?;
    let mut bytes = vec![0u8; unsafe { data.data_length() }];
    if unsafe { data.copy_data_bytes(0, bytes.len(), NonNull::new(bytes.as_mut_ptr())?.cast()) } != 0 {
        return None;
    }
    let slices = start_codes(bytes)?;
    if !nal_types(&slices).contains(&5) {
        return Some(slices);
    }
    let format = unsafe { sample.format_description() }?;
    let mut unit = Vec::with_capacity(slices.len() + 64);
    for index in 0..2 {
        let (mut set, mut len) = (std::ptr::null(), 0usize);
        let status = unsafe { CMVideoFormatDescriptionGetH264ParameterSetAtIndex(&format, index, &mut set, &mut len, std::ptr::null_mut(), std::ptr::null_mut()) };
        if status != 0 || set.is_null() {
            return None;
        }
        unit.extend_from_slice(&START_CODE);
        // SAFETY: the parameter set belongs to `format`, alive here.
        unit.extend_from_slice(unsafe { std::slice::from_raw_parts(set, len) });
    }
    unit.extend_from_slice(&slices);
    Some(unit)
}

// Each length replaced in place by a start code, which is as long.
fn start_codes(mut unit: Vec<u8>) -> Option<Vec<u8>> {
    let mut at = 0;
    while at < unit.len() {
        let length = unit.get_mut(at..at + NAL_LENGTH_LEN)?;
        let len = u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
        length.copy_from_slice(&START_CODE);
        at += NAL_LENGTH_LEN + len;
    }
    (at == unit.len()).then_some(unit)
}

fn pixel_buffer(frame: &VideoFrame) -> Result<CFRetained<CVPixelBuffer>, String> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let surface = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: a framework constant.
    let attributes = unsafe { dictionary(&[(kCVPixelBufferIOSurfacePropertiesKey, surface.as_opaque())]) };
    let mut buffer = std::ptr::null_mut();
    // SAFETY: the out-pointer lives for the call, which returns the buffer with one retain; the rows are
    // written inside the buffer's own stride while it's locked.
    unsafe {
        let status = CVPixelBufferCreate(None, width, height, kCVPixelFormatType_32BGRA, Some(attributes.as_opaque()), NonNull::from(&mut buffer));
        let buffer = NonNull::new(buffer).map(|b| CFRetained::from_raw(b)).ok_or(format!("CVPixelBufferCreate: {status}"))?;
        if CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0)) != 0 {
            return Err("pixel buffer can't be written".into());
        }
        let (base, stride) = (CVPixelBufferGetBaseAddress(&buffer).cast::<u8>(), CVPixelBufferGetBytesPerRow(&buffer));
        for (y, row) in frame.bgra.chunks_exact(width * 4).take(height).enumerate() {
            std::ptr::copy_nonoverlapping(row.as_ptr(), base.add(y * stride), row.len());
        }
        CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        Ok(buffer)
    }
}

fn dictionary(entries: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let (keys, values): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
    CFDictionary::from_slices(&keys, &values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_become_start_codes() {
        assert_eq!(start_codes(vec![0, 0, 0, 2, 9, 9, 0, 0, 0, 1, 7]), Some(vec![0, 0, 0, 1, 9, 9, 0, 0, 0, 1, 7]));
        assert_eq!(start_codes(vec![0, 0, 0, 5, 9]), None, "a length past the end is not a unit");
        assert_eq!(start_codes(vec![0, 0]), None);
    }

    #[test]
    fn a_late_unit_is_waited_for_and_the_next_frame_is_on_time_again() {
        let (session, ready) = channel();
        let mut units = Units::new(ready);
        assert!(units.late().is_none());
        assert_eq!(units.next(), Ok(None), "still encoding");
        session.send(Ok(Some(vec![1]))).unwrap();
        assert_eq!(units.late(), Some(Ok(Some(vec![1]))));
        assert!(units.late().is_none(), "nothing owed: the next frame goes in");
        session.send(Ok(Some(vec![2]))).unwrap();
        assert_eq!(units.next(), Ok(Some(vec![2])), "its own unit, not the one before");
    }

    // Skipped where there's no hardware encoder, as on a virtual machine.
    #[test]
    fn colours_come_back_as_they_went_in() {
        let Ok(mut encoder) = VtEncoder::new(640, 480, 30, 4_000_000) else { return };
        for colour in [[40u8, 60, 200, 255], [200, 60, 40, 255], [60, 180, 60, 255], [250, 250, 250, 255]] {
            encoder.force_keyframe();
            let frame = VideoFrame { width: 640, height: 480, bgra: colour.repeat(640 * 480) };
            let unit = encoder.encode(&frame).unwrap().expect("a unit");
            let back = super::super::video::VideoDecoder::new().unwrap().show(&unit).expect("a picture");
            let middle = (240 * 640 + 320) * 4;
            let off = back.bgra[middle..middle + 3].iter().zip(&colour).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(off <= Some(6), "{colour:?} came back as {:?}", &back.bgra[middle..middle + 3]);
        }
    }

    #[test]
    fn a_lower_bitrate_is_kept_to() {
        let (width, height) = (640, 480);
        let Ok(mut encoder) = VtEncoder::new(width, height, 30, 4_000_000) else { return };
        let mut noise = 1u32;
        let frames: Vec<VideoFrame> = (0..60).map(|_| {
            let mut byte = || { noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (noise >> 26) as u8 };
            VideoFrame { width, height, bgra: (0..width * height * 4).map(|_| byte()).collect() }
        }).collect();
        let second = |encoder: &mut VtEncoder| frames[30..].iter().filter_map(|f| encoder.encode(f).unwrap()).map(|unit| unit.len() * 8).sum::<usize>();
        frames[..30].iter().for_each(|f| drop(encoder.encode(f).unwrap()));
        let high = second(&mut encoder);
        encoder.set_bitrate(500_000);
        second(&mut encoder);
        let low = second(&mut encoder);
        assert!(low < 1_000_000 && low * 2 < high, "asked for 0.5 Mbps after 4: {high} then {low} bits a second");
    }
}
