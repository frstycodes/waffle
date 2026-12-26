// macOS's own decoder, VideoToolbox: hardware for most of what turns up. Ordinary video comes out as BGRA already scaled to
// the size it's drawn at; HDR as ten-bit planes, which pixels.rs brings down to the screen.
use std::{
    collections::BTreeSet,
    ffi::c_void,
    ptr::NonNull,
    sync::{Mutex, PoisonError},
};

use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_media::*;
use objc2_core_video::*;
use objc2_video_toolbox::*;

use super::{
    decoder::{Decoder, Image, Order, Picture, Stream},
    demux::{Color, Micros, Packet, Video, VideoCodec},
    nal::{Family, Framing, Sets, lengths, units},
    pixels::{Planes, Shape, is_hdr, matrix, paint, turned},
};

unsafe extern "C-unwind" {
    // In VideoToolbox since macOS 11: VP9 and AV1 are left out until asked for.
    fn VTRegisterSupplementalVideoDecoderIfAvailable(codec: CMVideoCodecType);
}

const READ_ONLY: CVPixelBufferLockFlags = CVPixelBufferLockFlags(1);

// A decoded picture in the decoder's own buffer.
pub struct Surface {
    buffer: CFRetained<CVPixelBuffer>,
    // The size of the video, which the buffer's may be scaled from.
    pub full: (u32, u32),
}

// SAFETY: a CoreVideo buffer may be used and released from any thread; nothing writes to a decoded one.
unsafe impl Send for Surface {}

type Decoded = Option<Result<Option<CFRetained<CVPixelBuffer>>, i32>>;

struct Session {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    // What the session's callback leaves for `decode`; freed once the session is invalidated.
    out: *mut Mutex<Decoded>,
}

pub struct VideoToolbox {
    session: Session,
    video: Video,
    family: Option<Family>,
    framing: Framing,
    sets: Sets,
    order: Order<Surface>,
    // MPEG-4 Part 2 out of an AVI: its times count pictures as they're stored, and only their kinds tell their order.
    late: Option<Late>,
}

#[derive(Default)]
struct Late {
    times: BTreeSet<Micros>,
    // The last picture others lean on, shown once the next such one turns up.
    held: Option<Surface>,
}

// SAFETY: a session may be used from any thread, one at a time, which `&mut self` sees to; `out` is ours alone
// outside the callback, which runs only within `decode`.
unsafe impl Send for VideoToolbox {}

fn kind(codec: &VideoCodec) -> Option<CMVideoCodecType> {
    Some(match codec {
        VideoCodec::H264 => kCMVideoCodecType_H264,
        VideoCodec::Hevc => kCMVideoCodecType_HEVC,
        VideoCodec::Vp9 => kCMVideoCodecType_VP9,
        VideoCodec::Av1 => kCMVideoCodecType_AV1,
        VideoCodec::Mpeg4 => kCMVideoCodecType_MPEG4Video,
        VideoCodec::Mpeg2 => kCMVideoCodecType_MPEG2Video,
        VideoCodec::Mjpeg => kCMVideoCodecType_JPEG,
        VideoCodec::ProRes(letters) => u32::from_be_bytes(*letters),
        VideoCodec::Vp8 | VideoCodec::Other(_) => return None,
    })
}

impl VideoToolbox {
    pub fn new(stream: &Stream) -> Result<Self, String> {
        let codec = kind(&stream.video.codec).ok_or("not one VideoToolbox knows")?;
        // It takes ten-bit H.264 and calls the smears it makes a success.
        if stream.family == Some(Family::H264)
            && stream
                .sequence
                .as_ref()
                .is_some_and(|s| s.depth > 8 || s.chroma != 1)
        {
            return Err("H.264 past eight bits".into());
        }
        if matches!(stream.video.codec, VideoCodec::Vp9 | VideoCodec::Av1) {
            // SAFETY: both take a codec's number.
            let hardware = unsafe {
                VTRegisterSupplementalVideoDecoderIfAvailable(codec);
                VTIsHardwareDecodeSupported(codec)
            };
            if !hardware {
                return Err("no hardware decoder".into());
            }
        }
        let format = describe(&stream.video, stream.family, &stream.sets)
            .map_err(|status| format!("format description: {status}"))?;
        let session = Session::new(format, &stream.video)?;
        let depth = match (&stream.sequence, &stream.video.codec) {
            (Some(sequence), _) => sequence.reorder,
            (None, VideoCodec::Mpeg2 | VideoCodec::Mpeg4) => 1,
            _ => 0,
        };
        Ok(Self {
            session,
            video: stream.video.clone(),
            family: stream.family,
            framing: stream.framing,
            sets: stream.sets.clone(),
            order: Order::new(depth),
            late: (stream.video.stored_order && stream.video.codec == VideoCodec::Mpeg4)
                .then(Late::default),
        })
    }

    fn give(&mut self, pts: Micros, buffer: CFRetained<CVPixelBuffer>, out: &mut Vec<Picture>) {
        let surface = Surface {
            buffer,
            full: (self.video.width, self.video.height),
        };
        out.extend(self.order.push(pts, surface).map(|(pts, surface)| Picture {
            pts,
            image: Image::Surface(surface),
        }));
    }
}

impl Decoder for VideoToolbox {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        let framed;
        let data = match self.family {
            None => &packet.data,
            Some(family) => {
                let units = units(&packet.data, self.framing);
                if self.sets.take_in(family, &units) {
                    let format = describe(&self.video, Some(family), &self.sets)
                        .map_err(|status| format!("format description: {status}"))?;
                    // SAFETY: both are live.
                    if unsafe { self.session.session.can_accept_format_description(&format) } {
                        self.session.format = format;
                    } else {
                        if let Some(sequence) = self.sets.sequence(family) {
                            (self.video.width, self.video.height) =
                                (sequence.width, sequence.height);
                        }
                        self.session = Session::new(format, &self.video)?;
                    }
                }
                framed = lengths(family, &units);
                &framed
            }
        };
        if data.is_empty() {
            return Ok(());
        }
        let decoded = self
            .session
            .decode(data)
            .map_err(|status| format!("VideoToolbox: {status}"))?;
        let Some(buffer) = decoded else { return Ok(()) };
        let Some(late) = &mut self.late else {
            self.give(packet.pts, buffer, out);
            return Ok(());
        };
        late.times.insert(packet.pts);
        let surface = Surface {
            buffer,
            full: (self.video.width, self.video.height),
        };
        let between = data
            .windows(5)
            .find(|code| code[..4] == [0, 0, 1, 0xB6])
            .is_some_and(|code| code[4] >> 6 == 2);
        let next = if between {
            Some(surface)
        } else {
            late.held.replace(surface)
        };
        if let Some(surface) = next
            && let Some(pts) = late.times.pop_first()
        {
            out.push(Picture {
                pts,
                image: Image::Surface(surface),
            });
        }
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<Picture>) {
        while let Some((pts, surface)) = self.order.pop() {
            out.push(Picture {
                pts,
                image: Image::Surface(surface),
            });
        }
        if let Some(late) = &mut self.late
            && let (Some(surface), Some(pts)) = (late.held.take(), late.times.pop_first())
        {
            out.push(Picture {
                pts,
                image: Image::Surface(surface),
            });
        }
    }

    fn reset(&mut self) -> Result<(), String> {
        self.order.clear();
        self.late = self.late.take().map(|_| Late::default());
        Ok(())
    }
}

impl Session {
    fn new(format: CFRetained<CMFormatDescription>, video: &Video) -> Result<Self, String> {
        let shape = Shape::of(video, video.width, video.height);
        let hdr = is_hdr(&video.color);
        let number = |n: u32| CFNumber::new_i32(n as i32);
        let kind = number(if hdr {
            kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange
        } else {
            kCVPixelFormatType_32BGRA
        });
        let (width, height) = (number(shape.width), number(shape.height));
        // SAFETY: framework constants.
        let attributes = unsafe {
            let all: [(&CFString, &CFType); 3] = [
                (kCVPixelBufferPixelFormatTypeKey, &kind),
                (kCVPixelBufferWidthKey, &width),
                (kCVPixelBufferHeightKey, &height),
            ];
            dictionary(if hdr { &all[..1] } else { &all })
        };
        let out = Box::into_raw(Box::new(Mutex::new(None)));
        let callback = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(on_picture),
            decompressionOutputRefCon: out.cast(),
        };
        let mut session = std::ptr::null_mut();
        // SAFETY: every pointer lives for the call, and `out` outlives the session (see Drop).
        let status = unsafe {
            VTDecompressionSession::create(
                None,
                &format,
                None,
                Some(attributes.as_opaque()),
                &callback,
                NonNull::from(&mut session),
            )
        };
        let Some(session) = NonNull::new(session).filter(|_| status == 0) else {
            // SAFETY: no session was made, so nothing else holds `out`.
            drop(unsafe { Box::from_raw(out) });
            return Err(format!("no VideoToolbox decoder: {status}"));
        };
        // SAFETY: `create` returned it with one retain, which this takes over.
        Ok(Self {
            session: unsafe { CFRetained::from_raw(session) },
            format,
            out,
        })
    }

    // Synchronous: without the asynchronous flag the callback has run by the time the call returns.
    fn decode(&mut self, data: &[u8]) -> Result<Option<CFRetained<CVPixelBuffer>>, i32> {
        let sample = sample(data, &self.format)?;
        // SAFETY: `out` lives as long as the session.
        let out = unsafe { &*self.out };
        *out.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // SAFETY: the sample lives for the call, which finishes with it before returning.
        let status = unsafe {
            self.session.decode_frame(
                &sample,
                VTDecodeFrameFlags(0),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        let decoded = out.lock().unwrap_or_else(PoisonError::into_inner).take();
        match (status, decoded) {
            (0, Some(decoded)) => decoded,
            (0, None) => Ok(None),
            (status, _) => Err(status),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: with the session invalidated there are no more callbacks, so `out` has no other user.
        unsafe {
            self.session.wait_for_asynchronous_frames();
            self.session.invalidate();
            drop(Box::from_raw(self.out));
        }
    }
}

unsafe extern "C-unwind" fn on_picture(
    out: *mut c_void,
    _: *mut c_void,
    status: i32,
    _: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _: CMTime,
    _: CMTime,
) {
    // SAFETY: `out` is the box `new` made, freed after the last callback.
    let out = unsafe { &*out.cast::<Mutex<Decoded>>() };
    let decoded = match status {
        // SAFETY: a decoded image is a pixel buffer, alive for this call and retained for after it.
        0 => Ok(NonNull::new(image)
            .map(|image| unsafe { CFRetained::retain(image.cast::<CVPixelBuffer>()) })),
        status => Err(status),
    };
    *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(decoded);
}

impl Surface {
    pub fn draw(&self, color: &Color, shape: Shape) -> Option<Vec<u8>> {
        let buffer = &*self.buffer;
        // SAFETY: the rows are read inside the buffer's own strides while it's locked.
        unsafe {
            if CVPixelBufferLockBaseAddress(buffer, READ_ONLY) != 0 {
                return None;
            }
            let drawn = if CVPixelBufferGetPlaneCount(buffer) == 2 {
                planes(buffer).and_then(|planes| paint(&planes, color, shape))
            } else {
                packed(buffer, shape)
            };
            CVPixelBufferUnlockBaseAddress(buffer, READ_ONLY);
            drawn
        }
    }
}

// SAFETY: for the caller: the buffer is locked for as long as the planes are used.
unsafe fn planes(buffer: &CVPixelBuffer) -> Option<Planes<'_>> {
    let plane = |n: usize| {
        let (stride, height) = (
            CVPixelBufferGetBytesPerRowOfPlane(buffer, n),
            CVPixelBufferGetHeightOfPlane(buffer, n),
        );
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, n)
            .cast::<u8>()
            .cast_const();
        // SAFETY: a plane is `height` rows of `stride` bytes.
        (!base.is_null()).then(|| {
            (
                unsafe { std::slice::from_raw_parts(base, stride * height) },
                stride,
            )
        })
    };
    let (luma, chroma) = (plane(0)?, plane(1)?);
    Some(Planes {
        width: CVPixelBufferGetWidthOfPlane(buffer, 0),
        height: CVPixelBufferGetHeightOfPlane(buffer, 0),
        depth: 10,
        shift: 6,
        halved: (true, true),
        step: 2,
        luma,
        chroma: Some((chroma.0, chroma.0.get(2..)?, chroma.1)),
    })
}

// SAFETY: for the caller: the buffer is locked.
unsafe fn packed(buffer: &CVPixelBuffer, shape: Shape) -> Option<Vec<u8>> {
    let (width, height, stride) = (
        CVPixelBufferGetWidth(buffer),
        CVPixelBufferGetHeight(buffer),
        CVPixelBufferGetBytesPerRow(buffer),
    );
    let base = CVPixelBufferGetBaseAddress(buffer)
        .cast::<u8>()
        .cast_const();
    if base.is_null()
        || (width, height) != (shape.width as usize, shape.height as usize)
        || stride < width * 4
    {
        return None;
    }
    let mut bgra = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        // SAFETY: `height` rows of `width` pixels, `stride` apart.
        bgra.extend_from_slice(unsafe {
            std::slice::from_raw_parts(base.add(y * stride), width * 4)
        });
    }
    Some(turned(bgra, shape))
}

fn describe(
    video: &Video,
    family: Option<Family>,
    sets: &Sets,
) -> Result<CFRetained<CMFormatDescription>, i32> {
    let extensions = CFMutableDictionary::<CFString, CFType>::empty();
    let mut size = (video.width as i32, video.height as i32);
    if let Some(family) = family {
        let plain = from_sets(family, sets)?;
        // SAFETY: a live description, whose extensions are keyed by strings.
        unsafe {
            if let Some(named) = plain.extensions() {
                let named = CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(named);
                let (keys, values) = named.to_vecs();
                keys.iter()
                    .zip(&values)
                    .for_each(|(key, value)| extensions.set(key, value));
            }
            let dimensions = CMVideoFormatDescriptionGetDimensions(&plain);
            size = (dimensions.width, dimensions.height);
        }
    } else if let Some((name, record)) = atom(video) {
        let record = CFData::from_bytes(&record);
        let atoms = dictionary(&[(&CFString::from_str(name), &record)]);
        // SAFETY: a framework constant.
        extensions.set(
            unsafe { kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms },
            &atoms,
        );
    }
    // SAFETY: framework constants.
    unsafe {
        // What nobody says is guessed at by size, the way every other decoder here does it.
        let name = match matrix(&video.color, video.height) {
            1 => kCVImageBufferYCbCrMatrix_ITU_R_709_2,
            7 => kCVImageBufferYCbCrMatrix_SMPTE_240M_1995,
            9 | 10 => kCVImageBufferYCbCrMatrix_ITU_R_2020,
            _ => kCVImageBufferYCbCrMatrix_ITU_R_601_4,
        };
        extensions.set(kCVImageBufferYCbCrMatrixKey, name);
        if video.color.full {
            extensions.set(
                kCMFormatDescriptionExtension_FullRangeVideo,
                CFBoolean::new(true),
            );
        }
    }
    let codec = kind(&video.codec).ok_or(-1)?;
    let mut format = std::ptr::null();
    // SAFETY: everything lives for the call, which returns the description with one retain, taken over here.
    unsafe {
        let status = CMVideoFormatDescriptionCreate(
            None,
            codec,
            size.0,
            size.1,
            Some(extensions.as_opaque()),
            NonNull::from(&mut format),
        );
        NonNull::new(format.cast_mut())
            .map(|format| CFRetained::from_raw(format))
            .ok_or(status)
    }
}

fn from_sets(family: Family, sets: &Sets) -> Result<CFRetained<CMFormatDescription>, i32> {
    if !sets.is_whole(family) {
        return Err(-1);
    }
    let pointers: Vec<NonNull<u8>> = sets
        .0
        .iter()
        .map(|set| NonNull::from(set.as_slice()).cast())
        .collect();
    let sizes: Vec<usize> = sets.0.iter().map(Vec::len).collect();
    let mut format = std::ptr::null();
    let (pointers, sizes) = (
        NonNull::from(pointers.as_slice()).cast(),
        NonNull::from(sizes.as_slice()).cast(),
    );
    // SAFETY: as many pointers as sizes, alive for the call, which copies the sets.
    let status = unsafe {
        match family {
            Family::H264 => CMVideoFormatDescriptionCreateFromH264ParameterSets(
                None,
                sets.0.len(),
                pointers,
                sizes,
                4,
                NonNull::from(&mut format),
            ),
            Family::Hevc => CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                None,
                sets.0.len(),
                pointers,
                sizes,
                4,
                None,
                NonNull::from(&mut format),
            ),
        }
    };
    // SAFETY: made with one retain, which this takes over.
    NonNull::new(format.cast_mut())
        .map(|format| unsafe { CFRetained::from_raw(format) })
        .ok_or(status)
}

// The set-up record a codec is described with, under the name MP4 gives it.
fn atom(video: &Video) -> Option<(&'static str, Vec<u8>)> {
    let setup = video.setup.clone();
    match video.codec {
        VideoCodec::Av1 => Some(("av1C", setup)),
        // Matroska has none for VP9: profile 0 at level 4.1, eight bits of 4:2:0, or profile 2 for HDR's ten.
        VideoCodec::Vp9 if setup.is_empty() => {
            let (profile, depth) = if is_hdr(&video.color) {
                (2, 0xA2)
            } else {
                (0, 0x82)
            };
            Some((
                "vpcC",
                vec![
                    1,
                    0,
                    0,
                    0,
                    profile,
                    41,
                    depth | u8::from(video.color.full),
                    video.color.primaries,
                    video.color.transfer,
                    video.color.matrix,
                    0,
                    0,
                ],
            ))
        }
        VideoCodec::Vp9 => Some(("vpcC", setup)),
        VideoCodec::Mpeg4 => Some((
            "esds",
            if setup.first() == Some(&0) && setup.get(4) == Some(&3) {
                setup
            } else {
                elementary(&setup)
            },
        )),
        _ => None,
    }
}

// An `esds` around MPEG-4 Part 2's own headers, which AVI and Matroska keep bare.
fn elementary(headers: &[u8]) -> Vec<u8> {
    let sized = |tag: u8, body: &[u8]| {
        let size = body.len() as u32;
        let mut out = vec![
            tag,
            0x80 | (size >> 21) as u8 & 0x7F,
            0x80 | (size >> 14) as u8 & 0x7F,
            0x80 | (size >> 7) as u8 & 0x7F,
            size as u8 & 0x7F,
        ];
        out.extend_from_slice(body);
        out
    };
    let config = [
        &[0x20, 0x11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0][..],
        &sized(5, headers),
    ]
    .concat();
    let stream = [&[0, 1, 0][..], &sized(4, &config), &sized(6, &[2])].concat();
    [&[0; 4][..], &sized(3, &stream)].concat()
}

fn sample(data: &[u8], format: &CMFormatDescription) -> Result<CFRetained<CMSampleBuffer>, i32> {
    let (mut block, mut sample) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: the block allocates its own memory, as long as `data`, which is copied in; both objects come with
    // one retain, taken over here.
    unsafe {
        let status = CMBlockBuffer::create_with_memory_block(
            None,
            std::ptr::null_mut(),
            data.len(),
            None,
            std::ptr::null(),
            0,
            data.len(),
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        );
        let block = NonNull::new(block)
            .map(|block| CFRetained::from_raw(block))
            .ok_or(status)?;
        let status =
            CMBlockBuffer::replace_data_bytes(NonNull::from(data).cast(), &block, 0, data.len());
        if status != 0 {
            return Err(status);
        }
        let sizes = [data.len()];
        let status = CMSampleBuffer::create_ready(
            None,
            Some(&block),
            Some(format),
            1,
            0,
            std::ptr::null(),
            1,
            sizes.as_ptr(),
            NonNull::from(&mut sample),
        );
        NonNull::new(sample)
            .map(|sample| CFRetained::from_raw(sample))
            .ok_or(status)
    }
}

fn dictionary(entries: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let (keys, values): (Vec<_>, Vec<_>) = entries.iter().copied().unzip();
    CFDictionary::from_slices(&keys, &values)
}
