// Hardware H.264 decoding on macOS through VideoToolbox. video.rs falls back to OpenH264 when there is no
// hardware decoder or it fails, and stays the judge of which units may be decoded at all: VideoToolbox
// decodes a unit whose reference was lost into a smeared picture and calls it a success.

use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{Mutex, PoisonError},
};

use objc2_core_foundation::{CFBoolean, CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime, CMVideoFormatDescriptionCreate, CMVideoFormatDescriptionCreateFromH264ParameterSets, CMVideoFormatDescriptionGetDimensions,
    kCMBlockBufferAssureMemoryNowFlag, kCMVideoCodecType_H264,
};
use objc2_core_video::{
    CVImageBuffer, CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVImageBufferYCbCrMatrixKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_video_toolbox::*;

use super::video::{VideoFrame, nal_units};

const NAL_SPS: u8 = 7;
const NAL_PPS: u8 = 8;
const NAL_DELIMITER: u8 = 9;

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    // This unit can't be decoded, nor can those after it until a keyframe.
    Unit(i32),
    // The session is gone, as after the Mac slept: another can be made at a keyframe.
    Session(i32),
}

// One decoded picture, still in the decoder's own buffer.
pub struct Picture(CFRetained<CVPixelBuffer>);

// SAFETY: a CoreVideo buffer may be used and released from any thread; nothing writes to a decoded one.
unsafe impl Send for Picture {}

type Decoded = Option<Result<Option<Picture>, i32>>;

pub struct VtDecoder {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    // The parameter sets `format` was made from.
    sets: (Vec<u8>, Vec<u8>),
    // What the session's callback leaves for `decode`; freed once the session is invalidated.
    out: *mut Mutex<Decoded>,
}

// SAFETY: a session may be used from any thread, one at a time, which `&mut self` sees to; `out` is ours alone
// outside the callback, which runs only within `decode`.
unsafe impl Send for VtDecoder {}

impl VtDecoder {
    // A decoder for the stream `keyframe` starts: the unit carries its parameter sets.
    pub fn new(keyframe: &[u8]) -> Result<Self, String> {
        let sets = parameter_sets(keyframe).ok_or("no parameter sets")?;
        let format = format_description(&sets).map_err(|e| format!("format description: {e}"))?;
        let format_type = CFNumber::new_i32(kCVPixelFormatType_32BGRA as i32);
        // SAFETY: framework constants.
        let (specification, attributes) = unsafe {
            (
                dictionary(&[(kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder, CFBoolean::new(true))]),
                dictionary(&[(kCVPixelBufferPixelFormatTypeKey, &format_type)]),
            )
        };
        let out = Box::into_raw(Box::new(Mutex::new(None)));
        let callback = VTDecompressionOutputCallbackRecord { decompressionOutputCallback: Some(on_picture), decompressionOutputRefCon: out.cast() };
        let mut session = std::ptr::null_mut();
        // SAFETY: every pointer lives for the call, and `out` outlives the session (see Drop).
        let status = unsafe { VTDecompressionSession::create(None, &format, Some(specification.as_opaque()), Some(attributes.as_opaque()), &callback, NonNull::from(&mut session)) };
        let Some(session) = NonNull::new(session).filter(|_| status == 0) else {
            // SAFETY: no session was made, so nothing else holds `out`.
            drop(unsafe { Box::from_raw(out) });
            return Err(format!("no hardware H.264 decoder (VTDecompressionSessionCreate: {status})"));
        };
        // SAFETY: `create` returned it with one retain, which this takes over.
        let session = unsafe { CFRetained::from_raw(session) };
        // SAFETY: the property takes a boolean. A decoder without it still decodes.
        unsafe { VTSessionSetProperty(&session, kVTDecompressionPropertyKey_RealTime, Some(CFBoolean::new(true))) };
        Ok(Self { session, format, sets, out })
    }

    // Whether this session decodes what `unit` starts, moving to its parameter sets when they changed. Without,
    // a new decoder is needed.
    pub fn follows(&mut self, unit: &[u8]) -> bool {
        let Some(sets) = parameter_sets(unit).filter(|sets| *sets != self.sets) else { return true };
        let Ok(format) = format_description(&sets) else { return false };
        // SAFETY: both are live.
        if !unsafe { self.session.can_accept_format_description(&format) } {
            return false;
        }
        (self.format, self.sets) = (format, sets);
        true
    }

    // The unit's picture, or None when the decoder skipped it. Synchronous: without the asynchronous flag the
    // callback has run by the time the call returns.
    pub fn decode(&mut self, unit: &[u8]) -> Result<Option<Picture>, Failure> {
        let sample = sample(unit, &self.format).map_err(Failure::Unit)?;
        // SAFETY: `out` lives as long as the session.
        let out = unsafe { &*self.out };
        *out.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // SAFETY: the sample lives for the call, which finishes with it before returning.
        let status = unsafe { self.session.decode_frame(&sample, VTDecodeFrameFlags(0), std::ptr::null_mut(), std::ptr::null_mut()) };
        let decoded = out.lock().unwrap_or_else(PoisonError::into_inner).take();
        let failed = match (status, decoded) {
            (0, Some(Ok(picture))) => return Ok(picture),
            (0, None) => return Ok(None),
            (0, Some(Err(status))) | (status, _) => status,
        };
        let session_gone = [kVTInvalidSessionErr, kVTVideoDecoderMalfunctionErr, kVTSessionMalfunctionErr].contains(&failed);
        Err(if session_gone { Failure::Session(failed) } else { Failure::Unit(failed) })
    }

    #[cfg(test)]
    pub fn end(&self) {
        // SAFETY: a session may be invalidated more than once; decoding then fails.
        unsafe { self.session.invalidate() };
    }
}

impl Drop for VtDecoder {
    fn drop(&mut self) {
        // SAFETY: with the session invalidated there are no more callbacks, so `out` has no other user.
        unsafe {
            self.session.wait_for_asynchronous_frames();
            self.session.invalidate();
            drop(Box::from_raw(self.out));
        }
    }
}

unsafe extern "C-unwind" fn on_picture(out: *mut c_void, _: *mut c_void, status: i32, _: VTDecodeInfoFlags, image: *mut CVImageBuffer, _: CMTime, _: CMTime) {
    // SAFETY: `out` is the box `new` made, freed after the last callback.
    let out = unsafe { &*out.cast::<Mutex<Decoded>>() };
    let decoded = match status {
        // SAFETY: a decoded image is a pixel buffer, alive for this call and retained for after it.
        0 => Ok(NonNull::new(image).map(|image| unsafe { Picture(CFRetained::retain(image.cast::<CVPixelBuffer>())) })),
        status => Err(status),
    };
    *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(decoded);
}

impl Picture {
    pub fn to_frame(&self) -> Option<VideoFrame> {
        let picture = &*self.0;
        const READ_ONLY: CVPixelBufferLockFlags = CVPixelBufferLockFlags(1);
        // SAFETY: the rows are read inside the buffer's own stride while it's locked.
        unsafe {
            if CVPixelBufferLockBaseAddress(picture, READ_ONLY) != 0 {
                return None;
            }
            let (width, height, stride) = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture), CVPixelBufferGetBytesPerRow(picture));
            let base = CVPixelBufferGetBaseAddress(picture).cast::<u8>().cast_const();
            let mut bgra = Vec::with_capacity(width * height * 4);
            if !base.is_null() {
                for y in 0..height {
                    bgra.extend_from_slice(std::slice::from_raw_parts(base.add(y * stride), width * 4));
                }
            }
            CVPixelBufferUnlockBaseAddress(picture, READ_ONLY);
            (!bgra.is_empty()).then_some(VideoFrame { width: width as u32, height: height as u32, bgra })
        }
    }
}

fn parameter_sets(unit: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let nals = nal_units(unit);
    let first = |kind| nals.iter().find(|nal| nal.first().is_some_and(|h| h & 0x1f == kind)).map(|nal| nal.to_vec());
    Some((first(NAL_SPS)?, first(NAL_PPS)?))
}

fn format_description((sps, pps): &(Vec<u8>, Vec<u8>)) -> Result<CFRetained<CMFormatDescription>, i32> {
    let pointers = [NonNull::from(sps.as_slice()).cast::<u8>(), NonNull::from(pps.as_slice()).cast::<u8>()];
    let sizes = [sps.len(), pps.len()];
    let mut format = std::ptr::null();
    // SAFETY: two sets with their sizes, alive for the call, which copies them.
    let status = unsafe { CMVideoFormatDescriptionCreateFromH264ParameterSets(None, 2, NonNull::from(&pointers).cast(), NonNull::from(&sizes).cast(), 4, NonNull::from(&mut format)) };
    // SAFETY: made with one retain, which this takes over.
    let format = NonNull::new(format.cast_mut()).map(|format| unsafe { CFRetained::from_raw(format) }).ok_or(status)?;
    with_matrix(format)
}

// VideoToolbox reads a 720p stream that doesn't name its colour matrix as BT.709, where OpenH264's path (yuv.rs)
// reads BT.601: greens came out darker and reds brighter. One that names its matrix keeps it.
fn with_matrix(format: CFRetained<CMFormatDescription>) -> Result<CFRetained<CMFormatDescription>, i32> {
    // SAFETY: framework constants, and a live description, whose extensions are keyed by strings.
    unsafe {
        if format.extension(kCVImageBufferYCbCrMatrixKey).is_some() {
            return Ok(format);
        }
        let extensions = CFMutableDictionary::<CFString, CFType>::empty();
        if let Some(named) = format.extensions() {
            let named = CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(named);
            let (keys, values) = named.to_vecs();
            keys.iter().zip(&values).for_each(|(key, value)| extensions.set(key, value));
        }
        extensions.set(kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_601_4);
        let size = CMVideoFormatDescriptionGetDimensions(&format);
        let mut tagged = std::ptr::null();
        let status = CMVideoFormatDescriptionCreate(None, kCMVideoCodecType_H264, size.width, size.height, Some(extensions.as_opaque()), NonNull::from(&mut tagged));
        NonNull::new(tagged.cast_mut()).map(|tagged| CFRetained::from_raw(tagged)).ok_or(status)
    }
}

// The unit as VideoToolbox takes it: a length ahead of each NAL, the parameter sets in the format alone.
fn sample(unit: &[u8], format: &CMFormatDescription) -> Result<CFRetained<CMSampleBuffer>, i32> {
    let mut bytes = Vec::with_capacity(unit.len() + 16);
    for nal in nal_units(unit) {
        if nal.first().is_some_and(|h| ![NAL_SPS, NAL_PPS, NAL_DELIMITER].contains(&(h & 0x1f))) {
            bytes.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            bytes.extend_from_slice(nal);
        }
    }
    let (mut block, mut sample) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: the block allocates its own memory, as long as `bytes`, which is copied in; both objects come with
    // one retain, taken over here.
    unsafe {
        let status = CMBlockBuffer::create_with_memory_block(None, std::ptr::null_mut(), bytes.len(), None, std::ptr::null(), 0, bytes.len(), kCMBlockBufferAssureMemoryNowFlag, NonNull::from(&mut block));
        let block = NonNull::new(block).map(|block| CFRetained::from_raw(block)).ok_or(status)?;
        let status = CMBlockBuffer::replace_data_bytes(NonNull::from(bytes.as_slice()).cast(), &block, 0, bytes.len());
        if status != 0 {
            return Err(status);
        }
        let sizes = [bytes.len()];
        let status = CMSampleBuffer::create_ready(None, Some(&block), Some(format), 1, 0, std::ptr::null(), 1, sizes.as_ptr(), NonNull::from(&mut sample));
        NonNull::new(sample).map(|sample| CFRetained::from_raw(sample)).ok_or(status)
    }
}

fn dictionary(entries: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let (keys, values): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
    CFDictionary::from_slices(&keys, &values)
}

#[cfg(test)]
mod tests {
    use openh264::{
        encoder::Encoder,
        formats::{RgbSliceU8, YUVBuffer},
    };

    use super::super::video::{Content, Decoded as Shown, VideoDecoder, VideoEncoder};
    use super::*;

    const BARS: [[u8; 3]; 8] = [[255; 3], [255, 255, 0], [0, 255, 255], [0, 192, 0], [255, 0, 255], [192, 0, 0], [0, 0, 255], [16; 3]];

    // Colour bars (RGB) whose brightness steps with `i`, so every frame of a clip differs.
    fn bars(w: usize, h: usize, i: usize) -> Vec<u8> {
        let dim = |c: u8| (usize::from(c) * (100 - i * 3 % 40) / 100) as u8;
        (0..w * h).flat_map(|p| BARS[p % w * BARS.len() / w].map(dim)).collect()
    }

    // OpenH264's encoder: a keyframe, then frames that refer to the one before, with no colour matrix named.
    fn untagged_clip(w: usize, h: usize, frames: usize) -> Vec<Vec<u8>> {
        let mut encoder = Encoder::new().unwrap();
        (0..frames).map(|i| encoder.encode(&YUVBuffer::from_rgb8_source(RgbSliceU8::new(&bars(w, h, i), (w, h)))).unwrap().to_vec()).collect()
    }

    fn own_clip(w: usize, h: usize, frames: usize) -> Vec<Vec<u8>> {
        let mut encoder = VideoEncoder::new(30, 4_000_000, Content::Camera).unwrap();
        let frame = |i| VideoFrame { width: w as u32, height: h as u32, bgra: bars(w, h, i).as_chunks().0.iter().flat_map(|&[r, g, b]| [b, g, r, 255]).collect() };
        (0..frames).filter_map(|i| encoder.encode(&frame(i))).collect()
    }

    // The colour in the middle of each bar.
    fn picked(frame: &VideoFrame) -> Vec<[u8; 3]> {
        let (w, h) = (frame.width as usize, frame.height as usize);
        let pixel = |bar: usize| (h / 2 * w + (bar * 2 + 1) * w / (BARS.len() * 2)) * 4;
        (0..BARS.len()).map(|bar| frame.bgra[pixel(bar)..][..3].try_into().unwrap()).collect()
    }

    fn hardware(keyframe: &[u8]) -> bool {
        VtDecoder::new(keyframe).inspect_err(|e| eprintln!("skipped: {e}")).is_ok()
    }

    fn assert_matches_openh264(clip: &[Vec<u8>]) {
        let (mut ours, mut reference) = (VideoDecoder::new().unwrap(), VideoDecoder::software());
        for (i, unit) in clip.iter().enumerate() {
            let (a, b) = (ours.show(unit).expect("a picture"), reference.show(unit).expect("a picture"));
            assert_eq!((a.width, a.height, a.bgra.len()), (b.width, b.height, b.bgra.len()));
            for (a, b) in picked(&a).iter().zip(picked(&b)) {
                assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3), "frame {i}: {a:?}, {b:?} from OpenH264");
            }
        }
        assert!(ours.is_hardware());
    }

    #[test]
    fn our_own_clip_decodes_with_openh264s_colours() {
        for (w, h) in [(320, 240), (1280, 720)] {
            let clip = own_clip(w, h, 6);
            if hardware(&clip[0]) {
                assert_matches_openh264(&clip);
            }
        }
    }

    #[test]
    fn a_stream_that_names_no_matrix_is_read_as_bt601() {
        for (w, h) in [(640, 360), (1280, 720), (1920, 1080)] {
            let clip = untagged_clip(w, h, 3);
            if hardware(&clip[0]) {
                assert_matches_openh264(&clip);
            }
        }
    }

    #[test]
    fn a_lost_reference_shows_nothing_until_a_keyframe() {
        let clip = untagged_clip(320, 240, 5);
        if !hardware(&clip[0]) {
            return;
        }
        let mut decoder = VideoDecoder::new().unwrap();
        assert!(decoder.show(&clip[0]).is_some() && decoder.show(&clip[1]).is_some());
        // Unit 2 never came.
        decoder.frame_lost();
        assert!(decoder.show(&clip[3]).is_none() && decoder.awaiting_keyframe());
        assert!(decoder.show(&clip[0]).is_some() && !decoder.awaiting_keyframe());
        // A damaged unit, which only the decoder notices.
        assert!(decoder.show(&[0, 0, 0, 1, 0x41, 0xff, 0x13, 0x37]).is_none());
        assert!(decoder.awaiting_keyframe() && decoder.is_hardware(), "a bad unit isn't the hardware's fault");
        assert!(decoder.show(&clip[1]).is_none() && decoder.show(&clip[0]).is_some());
    }

    #[test]
    fn a_new_size_mid_stream_is_followed() {
        let clips = [untagged_clip(640, 360, 2), untagged_clip(1280, 720, 2), untagged_clip(320, 240, 2)];
        if !hardware(&clips[0][0]) {
            return;
        }
        let mut decoder = VideoDecoder::new().unwrap();
        for (clip, size) in clips.iter().zip([(640, 360), (1280, 720), (320, 240)]) {
            for unit in clip {
                let frame = decoder.show(unit).expect("a picture");
                assert_eq!((frame.width, frame.height), size);
            }
        }
        assert!(decoder.is_hardware());
    }

    #[test]
    fn a_session_lost_to_sleep_comes_back_once_then_openh264_takes_over() {
        let clip = untagged_clip(320, 240, 3);
        if !hardware(&clip[0]) {
            return;
        }
        let mut decoder = VideoDecoder::new().unwrap();
        assert!(decoder.show(&clip[0]).is_some());
        decoder.end_session();
        assert!(decoder.show(&clip[1]).is_none() && decoder.awaiting_keyframe(), "a new session needs a keyframe");
        assert!(decoder.show(&clip[0]).is_some() && decoder.show(&clip[1]).is_some());
        decoder.end_session();
        assert!(decoder.show(&clip[0]).is_some() && decoder.is_hardware(), "at a keyframe nothing is missed");
        // Lost, and lost again before the next session showed a picture.
        decoder.end_session();
        assert!(decoder.show(&clip[1]).is_none());
        decoder.open_ended_session(&clip[0]);
        assert!(decoder.show(&clip[0]).is_some() && !decoder.is_hardware());
    }

    #[test]
    fn a_picture_held_back_can_be_shown_later() {
        let clip = untagged_clip(320, 240, 3);
        for (mut decoder, mut reference) in [(VideoDecoder::new().unwrap(), VideoDecoder::software()), (VideoDecoder::software(), VideoDecoder::software())] {
            assert!(matches!(decoder.decode(&clip[0], false), Shown::Held) && matches!(decoder.decode(&clip[1], false), Shown::Held));
            reference.show(&clip[0]);
            let (held, expected) = (decoder.held().expect("the newest"), reference.show(&clip[1]).unwrap());
            assert!(picked(&held).iter().flatten().zip(picked(&expected).iter().flatten()).all(|(a, b)| a.abs_diff(*b) <= 3));
            assert!(decoder.held().is_none(), "once");
            assert!(decoder.show(&clip[2]).is_some() && decoder.held().is_none(), "the pictures after it still have their reference");
        }
    }

    // `cargo test --release --bin waffle -- --ignored bench_decode --nocapture`
    #[test]
    #[ignore]
    fn bench_decode() {
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
            let clip = own_clip(w, h, 60);
            for (name, mut decoder) in [("hardware", VideoDecoder::new().unwrap()), ("OpenH264", VideoDecoder::software())] {
                decoder.show(&clip[0]);
                for (shown, what) in [(true, "shown"), (false, "held back")] {
                    decoder.decode(&clip[0], shown);
                    let mut took: Vec<_> = clip[1..].iter().map(|unit| {
                        let started = std::time::Instant::now();
                        decoder.decode(unit, shown);
                        started.elapsed()
                    }).collect();
                    took.sort_unstable();
                    eprintln!("BENCH {name} {w}x{h} {what}: best {:?}, median {:?}", took[0], took[took.len() / 2]);
                }
            }
        }
    }
}
