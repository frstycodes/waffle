// H.264 video: frames reassembled from RTP (the rtp crate's RFC 6184 depacketizer, in our own
// reorder buffer), decode to BGRA (the hardware's decoder on Windows and macOS, else OpenH264), and BGRA encode
// (the hardware's encoder on Windows and macOS, else OpenH264). Sending packetizes with the rtp crate's payloader (media.rs).
// ponytail: H.264 only, and it is the only video codec we advertise, so Discord should not send
// VP8/VP9/AV1 to us. Add those decoders (libvpx, dav1d) if streams arrive in another codec.

use std::{
    ffi::c_int,
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use bytes::Bytes;
use openh264::{
    OpenH264API,
    decoder::Decoder,
    encoder::{BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, UsageType},
    formats::{BgraSliceU8, YUVBuffer, YUVSource},
};
use openh264_sys2::{ENCODER_OPTION_BITRATE, SBitrateInfo, SPATIAL_LAYER_ALL};
use rtp::{codecs::h264::H264Packet, packet::Packet, packetizer::Depacketizer};

const START_CODE: [u8; 4] = [0, 0, 0, 1];
const NAL_IDR: u8 = 5;

// One decoded picture. Pixels are BGRA, the order GPUI's RenderImage expects.
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl VideoFrame {
    // Shrunk to fit `width` x `height` by nearest sample, keeping even sides for H.264; one that already fits is copied.
    pub fn fit(&self, width: u32, height: u32) -> VideoFrame {
        let scale = (f64::from(width) / f64::from(self.width)).min(f64::from(height) / f64::from(self.height)).min(1.0);
        let (w, h) = (((f64::from(self.width) * scale) as u32 & !1).max(2), ((f64::from(self.height) * scale) as u32 & !1).max(2));
        let pixels = self.bgra.as_chunks::<4>().0;
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                bgra.extend_from_slice(pixels.get(((y * self.height / h) * self.width + x * self.width / w) as usize).unwrap_or(&[0; 4]));
            }
        }
        VideoFrame { width: w, height: h, bgra }
    }

    // Turned clockwise by `quarter_turns` x 90°, CVO's rotation bits (libwebrtc's `VideoRotation` is
    // clockwise; not verified against a live phone).
    pub fn rotated(self, quarter_turns: u8) -> VideoFrame {
        let (w, h) = (self.width as usize, self.height as usize);
        let turns = quarter_turns % 4;
        if turns == 0 {
            return self;
        }
        let (width, height) = if turns == 2 { (w, h) } else { (h, w) };
        let source = |x: usize, y: usize| match turns {
            1 => (y, h - 1 - x),
            2 => (w - 1 - x, h - 1 - y),
            _ => (w - 1 - y, x),
        };
        let pixels = self.bgra.as_chunks::<4>().0;
        let mut bgra = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = source(x, y);
                bgra.extend_from_slice(pixels.get(sy * w + sx).unwrap_or(&[0; 4]));
            }
        }
        VideoFrame { width: width as u32, height: height as u32, bgra }
    }
}

// What a video source hands the encoder: BGRA pixels, or a frame still where the capture drew it
// (GPU memory on Windows, a pixel buffer on macOS) that the hardware encoder reads in place.
#[derive(Clone)]
pub enum Picture {
    Pixels(Arc<VideoFrame>),
    #[cfg(target_os = "windows")]
    Surface(Arc<super::gpu_frames::Surface>),
    #[cfg(target_os = "macos")]
    Surface(Arc<super::video_vt::Surface>),
}

impl From<Arc<VideoFrame>> for Picture {
    fn from(frame: Arc<VideoFrame>) -> Self {
        Picture::Pixels(frame)
    }
}

impl Picture {
    // What the self-view shows: every frame's pixels, but on Windows an occasional thumbnail of a GPU frame.
    pub fn preview(&self) -> Option<Arc<VideoFrame>> {
        match self {
            Picture::Pixels(frame) => Some(frame.clone()),
            #[cfg(target_os = "windows")]
            Picture::Surface(surface) => surface.preview.clone(),
            #[cfg(target_os = "macos")]
            Picture::Surface(surface) => Some(surface.pixels.clone()),
        }
    }
}

// A sequence this far behind the next frame means the sender restarted; nearer is a late duplicate.
const RESTART_GAP: u64 = 1000;
const MAX_PACKETS: usize = 4096;

// A picture's RTP packets wait here, by sequence, until their frame is whole: reordering is absorbed
// and a gap gets the caller's wait for its retransmission. A frame comes out as soon as its marker packet
// closes a complete run, as in libwebrtc's packet buffer. (webrtc-media's SampleBuilder holds each
// frame until the next one starts: a frame of latency, and up to the idle repeat on a still screen.)
#[derive(Default)]
pub struct FrameAssembler {
    // By extended (unwrapped) sequence number, with arrival time.
    packets: BTreeMap<u64, (Packet, Instant)>,
    highest: Option<u64>,
    // The first sequence of the next frame.
    next: Option<u64>,
    // Started over, dropping whatever was between: the next `pop` says so.
    restarted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Lost;

impl FrameAssembler {
    pub fn push(&mut self, packet: Packet, now: Instant) {
        let seq = self.extend(packet.header.sequence_number);
        if let Some(next) = self.next
            && seq < next
        {
            if seq + RESTART_GAP < next {
                *self = Self { restarted: true, ..Self::default() };
                self.push(packet, now);
            }
            return;
        }
        self.highest = Some(self.highest.map_or(seq, |h| h.max(seq)));
        self.next.get_or_insert(seq);
        self.packets.entry(seq).or_insert((packet, now));
        if self.packets.len() > MAX_PACKETS {
            *self = Self { restarted: true, ..Self::default() };
        }
    }

    // The next frame in order, as Annex-B with its RTP timestamp: Some(Ok) when whole, Some(Err) once
    // given up on, None while waiting.
    pub fn pop(&mut self, now: Instant, wait: Duration) -> Option<Result<(Vec<u8>, u32), Lost>> {
        if std::mem::take(&mut self.restarted) {
            return Some(Err(Lost));
        }
        let next = self.next?;
        let end = self.packets.range(next..).find(|(_, (p, _))| p.header.marker).map(|(&seq, _)| seq)?;
        let frame = self.packets.range(next..=end);
        let whole = frame.clone().count() as u64 == end - next + 1;
        if !whole && frame.clone().all(|(_, (_, at))| now.duration_since(*at) < wait) {
            return None;
        }
        let timestamp = self.packets.get(&end).map(|(p, _)| p.header.timestamp).unwrap_or_default();
        let unit = whole.then(|| assemble(frame.map(|(_, (p, _))| &p.payload))).flatten().map(|unit| (unit, timestamp));
        self.packets.retain(|&seq, _| seq > end);
        self.next = Some(end + 1);
        Some(unit.ok_or(Lost))
    }

    // The 16-bit sequence unwrapped against the highest one seen.
    fn extend(&self, sequence: u16) -> u64 {
        let Some(highest) = self.highest else { return 1 << 32 | sequence as u64 };
        let delta = sequence.wrapping_sub(highest as u16) as i16;
        highest.saturating_add_signed(delta as i64)
    }
}

// One frame's payloads through the rtp crate's H.264 depacketizer. It doesn't check that a
// fragmented NAL's first fragment was there, so a frame must start at a partition head: one that
// doesn't is a NAL we joined halfway through.
fn assemble<'a>(mut payloads: impl Iterator<Item = &'a Bytes>) -> Option<Vec<u8>> {
    let mut depacketizer = H264Packet::default();
    let first = payloads.next()?;
    if !depacketizer.is_partition_head(first) {
        return None;
    }
    let mut unit = depacketizer.depacketize(first).ok()?.to_vec();
    for payload in payloads {
        unit.extend_from_slice(&depacketizer.depacketize(payload).ok()?);
    }
    (!unit.is_empty()).then_some(unit)
}

// On Windows and macOS the first keyframe opens the hardware's decoder (video_mfd.rs, video_vtd.rs); OpenH264 takes
// over if there is none, it fails, or WAFFLE_VIDEO_DECODER=software.
enum DecoderBackend {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    Undecided,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    Hardware(HardwareDecoder),
    Software(Box<Decoder>),
}

// A picture nobody has seen, as the decoder left it.
enum Held {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    Buffer(DecodedPicture),
    Planes(super::yuv::Planes),
}

// What a unit came to: a picture, one held back because it wasn't to be shown (`VideoDecoder::held`), or none.
pub enum Decoded {
    Frame(VideoFrame),
    Held,
    Nothing,
}

// The unit couldn't be decoded: nothing can until a keyframe.
struct Broken;

pub struct VideoDecoder {
    backend: DecoderBackend,
    awaiting_keyframe: bool,
    held: Option<Held>,
    // The hardware session was lost, and no picture has come from the one after it yet.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    session_lost: bool,
}

impl VideoDecoder {
    pub fn new() -> Result<Self, String> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if std::env::var("WAFFLE_VIDEO_DECODER").as_deref() != Ok("software") {
            return Ok(Self::with(DecoderBackend::Undecided));
        }
        Ok(Self::with(DecoderBackend::Software(software_decoder()?)))
    }

    fn with(backend: DecoderBackend) -> Self {
        Self {
            backend,
            awaiting_keyframe: true,
            held: None,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            session_lost: false,
        }
    }

    // A dropped frame breaks the reference chain, so frames are skipped until the next IDR.
    pub fn frame_lost(&mut self) {
        self.awaiting_keyframe = true;
    }

    pub fn awaiting_keyframe(&self) -> bool {
        self.awaiting_keyframe
    }

    // Every unit is decoded, since later ones refer to it, but turned into pixels only when `shown`: that's
    // most of the work for OpenH264.
    pub fn decode(&mut self, unit: &[u8], shown: bool) -> Decoded {
        if self.awaiting_keyframe && !has_idr(unit) {
            return Decoded::Nothing;
        }
        let decoded = self.decode_unit(unit, shown);
        self.awaiting_keyframe = decoded.is_err();
        decoded.unwrap_or(Decoded::Nothing)
    }

    #[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
    pub fn software() -> Self {
        Self::with(DecoderBackend::Software(software_decoder().unwrap()))
    }

    #[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
    pub fn is_hardware(&self) -> bool {
        matches!(self.backend, DecoderBackend::Hardware(_))
    }

    // Ends the hardware session under the decoder, as sleep does.
    #[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
    pub fn end_session(&mut self) {
        let DecoderBackend::Hardware(decoder) = &mut self.backend else { panic!("no session") };
        decoder.end();
    }

    #[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
    pub fn open_ended_session(&mut self, keyframe: &[u8]) {
        self.backend = DecoderBackend::Hardware(HardwareDecoder::new(keyframe).unwrap());
        self.end_session();
    }

    #[cfg(test)]
    pub fn show(&mut self, unit: &[u8]) -> Option<VideoFrame> {
        match self.decode(unit, true) {
            Decoded::Frame(frame) => Some(frame),
            Decoded::Held | Decoded::Nothing => None,
        }
    }

    // The last picture that was decoded without being shown, once.
    pub fn held(&mut self) -> Option<VideoFrame> {
        match self.held.take()? {
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Held::Buffer(picture) => picture.to_frame(),
            Held::Planes(planes) => Some(planes.to_frame()),
        }
    }

    fn decode_unit(&mut self, unit: &[u8], shown: bool) -> Result<Decoded, Broken> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(picture) = self.decode_hardware(unit) {
            let Some(picture) = picture? else { return Ok(Decoded::Nothing) };
            if shown {
                self.held = None;
                return Ok(picture.to_frame().map_or(Decoded::Nothing, Decoded::Frame));
            }
            self.held = Some(Held::Buffer(picture));
            return Ok(Decoded::Held);
        }
        #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(irrefutable_let_patterns))]
        let DecoderBackend::Software(decoder) = &mut self.backend else { return Err(Broken) };
        let Some(yuv) = decoder.decode(unit).map_err(|_| Broken)? else { return Ok(Decoded::Nothing) };
        let (planes, strides, size) = ([yuv.y(), yuv.u(), yuv.v()], yuv.strides(), yuv.dimensions());
        if shown {
            self.held = None;
            return Ok(Decoded::Frame(VideoFrame { width: size.0 as u32, height: size.1 as u32, bgra: super::yuv::to_bgra(planes, strides, size) }));
        }
        // The planes are the decoder's until its next unit, so they're copied, into the last ones' memory.
        let mut held = match self.held.take() {
            Some(Held::Planes(held)) => held,
            _ => Default::default(),
        };
        held.set(planes, strides, size);
        self.held = Some(Held::Planes(held));
        Ok(Decoded::Held)
    }

    // The hardware's picture (None when it skipped the unit), or None once OpenH264 has taken over.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn decode_hardware(&mut self, unit: &[u8]) -> Option<Result<Option<DecodedPicture>, Broken>> {
        let keyframe = has_idr(unit);
        loop {
            let fits = match &mut self.backend {
                DecoderBackend::Software(_) => return None,
                DecoderBackend::Undecided => false,
                DecoderBackend::Hardware(decoder) => !keyframe || decoder.follows(unit),
            };
            if !fits {
                match HardwareDecoder::new(unit) {
                    Ok(decoder) => self.backend = DecoderBackend::Hardware(decoder),
                    Err(e) => return self.give_up_hardware(&e),
                }
            }
            let DecoderBackend::Hardware(decoder) = &mut self.backend else { return Some(Err(Broken)) };
            match decoder.decode(unit) {
                Ok(picture) => {
                    self.session_lost &= picture.is_none();
                    return Some(Ok(picture));
                }
                Err(Failure::Session(status)) => {
                    self.backend = DecoderBackend::Undecided;
                    if std::mem::replace(&mut self.session_lost, true) {
                        return self.give_up_hardware(&format!("session lost twice: {status}"));
                    }
                    // A new session starts at a keyframe: this one, or the next.
                    if !keyframe {
                        return Some(Err(Broken));
                    }
                }
                Err(Failure::Unit(status)) if keyframe => return self.give_up_hardware(&format!("keyframe refused: {status}")),
                Err(Failure::Unit(_)) => return Some(Err(Broken)),
            }
        }
    }

    // OpenH264 from here on, starting with the unit at hand.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn give_up_hardware<T>(&mut self, why: &str) -> Option<Result<T, Broken>> {
        eprintln!("voice: no hardware decoding ({why}); using OpenH264");
        match software_decoder() {
            Ok(decoder) => {
                self.backend = DecoderBackend::Software(decoder);
                None
            }
            Err(_) => Some(Err(Broken)),
        }
    }
}

fn software_decoder() -> Result<Box<Decoder>, String> {
    Decoder::new().map(Box::new).map_err(|e| e.to_string())
}

#[cfg(target_os = "windows")]
use super::video_mfd::{Failure, MfDecoder as HardwareDecoder, Picture as DecodedPicture};
#[cfg(target_os = "macos")]
use super::video_vtd::{Failure, Picture as DecodedPicture, VtDecoder as HardwareDecoder};
#[cfg(target_os = "windows")]
use super::video_mf::MfEncoder as HardwareEncoder;
#[cfg(target_os = "macos")]
use super::video_vt::VtEncoder as HardwareEncoder;

// On Windows and macOS the first frame opens a hardware encoder (video_mf.rs, video_vt.rs) at that size;
// OpenH264 takes over if there is none, it fails, or WAFFLE_VIDEO_ENCODER=software. A size change
// reopens the hardware encoder; OpenH264 follows size changes by itself.
pub struct VideoEncoder {
    // Reopening an encoder after a size change or a hardware failure, which only platforms with one do.
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    fps: u32,
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    bitrate: u32,
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    content: Content,
    backend: Backend,
    keyframe_pending: bool,
}

enum Backend {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    Undecided,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    Hardware(HardwareEncoder),
    Software(Box<Encoder>),
}

impl VideoEncoder {
    pub fn new(fps: u32, bitrate: u32, content: Content) -> Result<Self, String> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let backend = if std::env::var("WAFFLE_VIDEO_ENCODER").as_deref() == Ok("software") { Backend::Software(Box::new(software(fps, bitrate, content)?)) } else { Backend::Undecided };
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let backend = Backend::Software(Box::new(software(fps, bitrate, content)?));
        Ok(Self { fps, bitrate, content, backend, keyframe_pending: false })
    }

    pub fn force_keyframe(&mut self) {
        match &mut self.backend {
            Backend::Software(encoder) => encoder.force_intra_frame(),
            // Applied once the encoder for the next frame exists.
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            _ => self.keyframe_pending = true,
        }
    }

    // Follows the network between frames; a reopened hardware encoder starts from the same figure.
    pub fn set_bitrate(&mut self, bitrate: u32) {
        self.bitrate = bitrate;
        match &mut self.backend {
            Backend::Software(encoder) => set_software_bitrate(encoder, bitrate),
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Backend::Hardware(encoder) => encoder.set_bitrate(bitrate),
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Backend::Undecided => {}
        }
    }

    /// Which encoder is in use: "OpenH264", the hardware encoder's name, or "undecided" before the first frame.
    #[cfg(test)]
    pub fn backend_name(&self) -> String {
        match &self.backend {
            Backend::Software(_) => "OpenH264".into(),
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Backend::Hardware(encoder) => encoder.name.clone(),
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Backend::Undecided => "undecided".into(),
        }
    }

    pub fn encode_picture(&mut self, picture: &Picture) -> Option<Vec<u8>> {
        match picture {
            Picture::Pixels(frame) => self.encode(frame),
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Picture::Surface(surface) => self.encode_surface(surface),
        }
    }

    // One Annex-B access unit, or None when the encoder skipped or is still holding the frame.
    pub fn encode(&mut self, frame: &VideoFrame) -> Option<Vec<u8>> {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        self.ensure_hardware(frame.width, frame.height);
        let keyframe = std::mem::take(&mut self.keyframe_pending);
        match &mut self.backend {
            Backend::Software(encoder) => {
                if keyframe {
                    encoder.force_intra_frame();
                }
                let size = (frame.width as usize, frame.height as usize);
                let yuv = YUVBuffer::from_rgb8_source(BgraSliceU8::new(&frame.bgra, size));
                let unit = encoder.encode(&yuv).ok()?.to_vec();
                (!unit.is_empty()).then_some(unit)
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Backend::Hardware(encoder) => {
                if keyframe {
                    encoder.force_keyframe();
                }
                let encoded = encoder.encode(frame);
                self.or_software(encoded, frame)
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            Backend::Undecided => None,
        }
    }

    // What the hardware gave, or once it breaks, OpenH264's keyframe of the same picture.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn or_software(&mut self, encoded: Result<Option<Vec<u8>>, String>, frame: &VideoFrame) -> Option<Vec<u8>> {
        let e = match encoded {
            Ok(unit) => return unit,
            Err(e) => e,
        };
        eprintln!("voice: the hardware encoder failed ({e}); switching to OpenH264");
        self.backend = Backend::Software(Box::new(software(self.fps, self.bitrate, self.content).ok()?));
        self.keyframe_pending = true;
        self.encode(frame)
    }

    // Opens the hardware encoder for this size, or settles on OpenH264.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn ensure_hardware(&mut self, width: u32, height: u32) {
        let fits = match &self.backend {
            Backend::Undecided => false,
            Backend::Hardware(encoder) => takes_pixels(encoder) && (encoder.width, encoder.height) == (width, height),
            Backend::Software(_) => return,
        };
        if fits {
            return;
        }
        self.backend = match open_hardware(width, height, self.fps, self.bitrate) {
            Ok(encoder) => {
                if super::debug() {
                    eprintln!("voice: video encoder: {} at {}x{}", encoder.name, width, height);
                }
                Backend::Hardware(encoder)
            }
            Err(e) => {
                if super::debug() {
                    eprintln!("voice: no hardware H.264 encoder ({e}); using OpenH264");
                }
                match software(self.fps, self.bitrate, self.content) {
                    Ok(encoder) => Backend::Software(Box::new(encoder)),
                    Err(_) => return,
                }
            }
        };
        // A new encoder starts with a keyframe anyway; a stale request would only cost bandwidth.
        self.keyframe_pending = false;
    }

    // A GPU frame goes only to a hardware encoder opened on its device. When there is none, or it
    // fails, the capture is told to send pixels instead, and the next frames take the usual path.
    #[cfg(target_os = "windows")]
    fn encode_surface(&mut self, surface: &super::gpu_frames::Surface) -> Option<Vec<u8>> {
        let fits = match &self.backend {
            Backend::Hardware(encoder) => encoder.on_gpu && (encoder.width, encoder.height) == (surface.width, surface.height),
            Backend::Undecided => false,
            Backend::Software(_) => {
                surface.give_up();
                return None;
            }
        };
        if !fits {
            let on = super::video_mf::OnDevice { manager: &surface.manager, adapter_luid: surface.adapter_luid };
            match super::video_mf::MfEncoder::new(surface.width, surface.height, self.fps, self.bitrate, Some(on)) {
                Ok(encoder) => {
                    if super::debug() {
                        eprintln!("voice: video encoder: {} on GPU frames at {}x{}", encoder.name, surface.width, surface.height);
                    }
                    self.backend = Backend::Hardware(encoder);
                    self.keyframe_pending = false;
                }
                Err(e) => {
                    eprintln!("voice: no hardware encoder takes GPU frames ({e}); capturing pixels instead");
                    self.backend = Backend::Undecided;
                    surface.give_up();
                    return None;
                }
            }
        }
        let Backend::Hardware(encoder) = &mut self.backend else { return None };
        if std::mem::take(&mut self.keyframe_pending) {
            encoder.force_keyframe();
        }
        match encoder.encode_sample(&surface.sample) {
            Ok(unit) => unit,
            Err(e) => {
                eprintln!("voice: {} failed on GPU frames ({e}); capturing pixels instead", encoder.name);
                self.backend = Backend::Undecided;
                self.keyframe_pending = true;
                surface.give_up();
                None
            }
        }
    }
}

#[cfg(target_os = "macos")]
impl VideoEncoder {
    // The buffer goes to the hardware as it is; anything else takes its pixels.
    fn encode_surface(&mut self, surface: &super::video_vt::Surface) -> Option<Vec<u8>> {
        self.ensure_hardware(surface.pixels.width, surface.pixels.height);
        let Backend::Hardware(encoder) = &mut self.backend else { return self.encode(&surface.pixels) };
        if std::mem::take(&mut self.keyframe_pending) {
            encoder.force_keyframe();
        }
        let encoded = encoder.encode_surface(surface);
        self.or_software(encoded, &surface.pixels)
    }
}

// An encoder opened for GPU textures reads nothing else.
#[cfg(target_os = "windows")]
fn takes_pixels(encoder: &HardwareEncoder) -> bool {
    !encoder.on_gpu
}

#[cfg(target_os = "macos")]
fn takes_pixels(_: &HardwareEncoder) -> bool {
    true
}

#[cfg(target_os = "windows")]
fn open_hardware(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<HardwareEncoder, String> {
    HardwareEncoder::new(width, height, fps, bitrate, None)
}

#[cfg(target_os = "macos")]
fn open_hardware(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<HardwareEncoder, String> {
    HardwareEncoder::new(width, height, fps, bitrate)
}

// What an encoder is tuned for: a camera's motion and noise, or a screen's text and still areas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Camera,
    Screen,
}

// Frames between keyframes nobody asked for (libwebrtc's for VideoToolbox). Viewers and the server ask when they
// need one. Each is dozens of times a normal frame, which takes the pacer half a second to send: one every
// few seconds was a hitch every few seconds.
pub const KEYFRAME_INTERVAL: u32 = 7200;

fn software(fps: u32, bitrate: u32, content: Content) -> Result<Encoder, String> {
    let camera = content == Content::Camera;
    let usage = if camera { UsageType::CameraVideoRealTime } else { UsageType::ScreenContentRealTime };
    let config = EncoderConfig::new()
        .usage_type(usage)
        .adaptive_quantization(camera)
        .background_detection(camera)
        .bitrate(BitRate::from_bps(bitrate))
        .max_frame_rate(FrameRate::from_hz(fps as f32))
        .intra_frame_period(IntraFramePeriod::from_num_frames(KEYFRAME_INTERVAL));
    Encoder::with_api_config(OpenH264API::from_source(), config).map_err(|e| e.to_string())
}

fn set_software_bitrate(encoder: &mut Encoder, bitrate: u32) {
    let mut info = SBitrateInfo { iLayer: SPATIAL_LAYER_ALL, iBitrate: bitrate.try_into().unwrap_or(c_int::MAX) };
    // SAFETY: `ENCODER_OPTION_BITRATE` takes a pointer to an `SBitrateInfo`, which `info` is and which
    // outlives the call. It is the documented way to change a running encoder's rate, and touches none
    // of the options `Encoder` itself relies on (trace level, data format, dimensions).
    let status = unsafe { encoder.raw_api().set_option(ENCODER_OPTION_BITRATE, (&raw mut info).cast()) };
    if status != 0 && super::debug() {
        eprintln!("voice: openh264 bitrate {bitrate}: status {status}");
    }
}

/// The NAL unit types in an Annex-B access unit, in order.
// Used by the hardware encoders (video_mf.rs, video_vt.rs) and the tests.
#[cfg(any(test, target_os = "windows", target_os = "macos"))]
pub fn nal_types(unit: &[u8]) -> Vec<u8> {
    nal_units(unit).iter().filter_map(|nal| nal.first().map(|h| h & 0x1f)).collect()
}

/// The access unit rebuilt with 4-byte start codes, leaving out NALs of the given types.
pub fn without_nal_types(unit: &[u8], drop: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    for nal in nal_units(unit) {
        if nal.first().is_some_and(|h| !drop.contains(&(h & 0x1f))) {
            out.extend_from_slice(&START_CODE);
            out.extend_from_slice(nal);
        }
    }
    out
}

fn has_idr(unit: &[u8]) -> bool {
    nal_units(unit).iter().any(|nal| nal.first().is_some_and(|h| h & 0x1f == NAL_IDR))
}

// NAL units of an Annex-B stream, without start codes. A zero before `00 00 01` belongs to a
// 4-byte start code, not the previous NAL — the same split DAVE uses, so bytes stay identical.
pub(super) fn nal_units(unit: &[u8]) -> Vec<&[u8]> {
    let starts: Vec<usize> = unit.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i).collect();
    starts
        .iter()
        .enumerate()
        .map(|(n, &at)| {
            let end = starts.get(n + 1).map_or(unit.len(), |&next| if next > 0 && unit[next - 1] == 0 { next - 1 } else { next });
            &unit[at + 3..end.max(at + 3)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use openh264::{
        encoder::Encoder,
        formats::{RgbSliceU8, YUVBuffer},
    };

    use super::*;

    #[test]
    fn rotation_turns_clockwise() {
        // A 2x1 row [a b]: clockwise stands it up with a on top, counter-clockwise with b on top.
        let frame = || VideoFrame { width: 2, height: 1, bgra: vec![1, 1, 1, 1, 2, 2, 2, 2] };
        let turned = frame().rotated(1);
        assert_eq!((turned.width, turned.height, turned.bgra[0], turned.bgra[4]), (1, 2, 1, 2));
        let back = frame().rotated(3);
        assert_eq!((back.width, back.height, back.bgra[0], back.bgra[4]), (1, 2, 2, 1));
        assert_eq!(frame().rotated(2).bgra[0], 2);
        assert_eq!(frame().rotated(4).bgra[0], 1);
    }

    #[test]
    fn drops_delimiter_and_filler_nals() {
        let unit = [0, 0, 0, 1, 0x09, 0xf0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x65, 2, 0, 0, 0, 1, 0x0c, 0xff, 0xff];
        assert_eq!(without_nal_types(&unit, &[9, 12]), [0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x65, 2]);
    }

    // How media.rs sends a unit: delimiters and filler out, then the rtp crate's payloader.
    fn send(unit: &[u8], mtu: usize, first_sequence: u16, timestamp: u32) -> Vec<Packet> {
        use rtp::{codecs::h264::H264Payloader, header::Header, packetizer::Payloader};
        let payloads = H264Payloader::default().payload(mtu, &Bytes::from(without_nal_types(unit, &[9, 12]))).unwrap();
        let last = payloads.len() - 1;
        let header = |n: usize| Header { version: 2, marker: n == last, payload_type: 101, sequence_number: first_sequence.wrapping_add(n as u16), timestamp, ssrc: 1, ..Default::default() };
        payloads.into_iter().enumerate().map(|(n, payload)| Packet { header: header(n), payload }).collect()
    }

    const WAIT: Duration = Duration::from_millis(300);

    fn receive(packets: impl IntoIterator<Item = Packet>, now: Instant) -> Vec<Result<Vec<u8>, Lost>> {
        let mut frames = FrameAssembler::default();
        let mut out = Vec::new();
        for packet in packets {
            frames.push(packet, now);
            out.extend(std::iter::from_fn(|| frames.pop(now, WAIT).map(|frame| frame.map(|(unit, _)| unit))));
        }
        out
    }

    fn single(sequence: u16, marker: bool, payload: &'static [u8]) -> Packet {
        let header = rtp::header::Header { version: 2, marker, sequence_number: sequence, ..Default::default() };
        Packet { header, payload: Bytes::from_static(payload) }
    }

    #[test]
    fn reordered_packets_make_the_frame_as_soon_as_it_is_whole() {
        let mut unit = vec![0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 4, 0, 0, 0, 1, 0x65];
        unit.extend(1..=40);
        let mut packets = send(&unit, 20, 65_534, 0);
        assert!(packets.len() > 3, "fragments, and wraps the sequence");
        packets.swap(1, 2);
        assert_eq!(receive(packets, Instant::now()), [Ok(unit)], "out the moment its last packet lands, not with the next frame");
    }

    #[test]
    fn a_gap_that_isnt_filled_loses_only_its_frame() {
        let (mut frames, now) = (FrameAssembler::default(), Instant::now());
        frames.push(single(10, false, &[0x7c, 0x85, 1]), now);
        frames.push(single(12, true, &[0x7c, 0x45, 2]), now);
        frames.push(single(13, true, &[0x41, 3, 3]), now);
        assert_eq!(frames.pop(now, WAIT), None, "waits for 11");
        let later = now + WAIT;
        assert_eq!(frames.pop(later, WAIT), Some(Err(Lost)));
        assert_eq!(frames.pop(later, WAIT).map(|frame| frame.map(|(unit, _)| unit)), Some(Ok(vec![0, 0, 0, 1, 0x41, 3, 3])));
        frames.push(single(11, false, &[0x7c, 0x05, 2]), later);
        assert_eq!(frames.pop(later, WAIT), None, "a late duplicate is ignored");
    }

    #[test]
    fn joining_mid_nal_or_a_restarted_sender_recovers() {
        let now = Instant::now();
        let got = receive([single(5, true, &[0x7c, 0x45, 9]), single(60_000, true, &[0x41, 1, 1])], now);
        assert_eq!(got, [Err(Lost), Err(Lost), Ok(vec![0, 0, 0, 1, 0x41, 1, 1])], "a fragment without its start, then a sequence restarted far behind, which is a break of its own");
    }

    // A moving gradient so every frame differs, like scrolling content.
    fn moving_frame(w: u32, h: u32, i: u32) -> VideoFrame {
        let bgra: Vec<u8> = (0..w * h).flat_map(|p| { let x = (p % w + i * 8) as u8; let y = (p / w) as u8; [x, y, x ^ y, 255] }).collect();
        VideoFrame { width: w, height: h, bgra }
    }

    // `cargo test --release --example voice_join -- --ignored bench_ --nocapture`. On Windows set
    // WAFFLE_VIDEO_ENCODER=software to time OpenH264 instead of the hardware encoder.
    #[test]
    #[ignore]
    fn bench_720p_encode() {
        bench_encode(1280, 720);
    }

    #[test]
    #[ignore]
    fn bench_1080p_encode() {
        bench_encode(1920, 1080);
    }

    fn bench_encode(w: u32, h: u32) {
        let mut encoder = VideoEncoder::new(30, 2_500_000, Content::Camera).unwrap();
        let frames: Vec<VideoFrame> = (0..90).map(|i| moving_frame(w, h, i)).collect();
        // The first frame opens the encoder; time steady state only.
        encoder.encode(&frames[0]);
        let (mut total, mut units, mut bytes) = (std::time::Duration::ZERO, 0, 0);
        for frame in &frames[1..] {
            let t = std::time::Instant::now();
            if let Some(unit) = encoder.encode(frame) {
                units += 1;
                bytes += unit.len();
            }
            total += t.elapsed();
        }
        let n = frames.len() as u32 - 1;
        eprintln!("BENCH {} {w}x{h}: avg {:?} per frame (incl. colour conversion), {units}/{n} frames out, {} KB/frame", encoder.backend_name(), total / n, bytes / units.max(1) / 1024);
    }

    // Whatever encoder `VideoEncoder` picks (hardware on Windows when present) must produce streams
    // our own receive path accepts: Annex-B with SPS/PPS before the IDR, no B-frames (output in
    // input order), RTP round trip byte for byte, decodable by OpenH264, keyframes on request.
    #[test]
    fn chosen_encoder_output_survives_the_receive_path() {
        let (w, h) = (320, 240);
        let mut encoder = VideoEncoder::new(30, 1_000_000, Content::Camera).unwrap();
        let mut decoder = VideoDecoder::new().unwrap();
        let mut decoded = 0;
        let mut units = Vec::new();
        for i in 0..30 {
            if i == 20 {
                encoder.force_keyframe();
            }
            let Some(unit) = encoder.encode(&moving_frame(w, h, i)) else { continue };
            let [Ok(rebuilt)] = &receive(send(&unit, 1200, i as u16 * 100, i * 3000), Instant::now())[..] else { panic!("unit {i} didn't survive RTP") };
            assert_eq!(rebuilt, &without_nal_types(&unit, &[9, 12]), "byte for byte, as DAVE needs");
            if decoder.show(rebuilt).is_some_and(|f| (f.width, f.height) == (w, h)) {
                decoded += 1;
            }
            units.push(nal_types(&unit));
        }
        eprintln!("{}: {} units, {decoded} decoded, first {:?}", encoder.backend_name(), units.len(), units.first());
        assert!(units.iter().flatten().all(|t| ![9, 12].contains(t) || encoder.backend_name() == "OpenH264"), "no delimiters or filler on the wire");
        let first = units.first().expect("encoder produced output");
        assert!(first.contains(&7) && first.contains(&8) && first.contains(&5), "first unit is SPS+PPS+IDR: {first:?}");
        assert!(units.iter().skip(1).any(|t| t.contains(&5)), "a requested keyframe arrives");
        assert!(decoded + 2 >= units.len(), "nearly every unit decodes ({decoded}/{})", units.len());
    }

    #[test]
    fn keyframes_come_only_when_asked_for() {
        // Ten seconds of motion; a keyframe every three used to hold the stream up each time.
        let mut encoder = VideoEncoder::new(10, 500_000, Content::Screen).unwrap();
        let mut keyframes = Vec::new();
        for i in 0..100u32 {
            if i == 70 {
                encoder.force_keyframe();
            }
            let bgra = (0..320 * 240u32).flat_map(|p| [(p + i * 3) as u8, (p / 320) as u8, 90, 255]).collect();
            if encoder.encode(&VideoFrame { width: 320, height: 240, bgra }).is_some_and(|unit| nal_types(&unit).contains(&5)) {
                keyframes.push(i);
            }
        }
        assert_eq!(keyframes, [0, 70]);
    }

    #[test]
    fn a_new_size_starts_again_from_a_keyframe() {
        let mut encoder = VideoEncoder::new(30, 1_000_000, Content::Screen).unwrap();
        for (w, h) in [(320, 240), (640, 360)] {
            let unit = encoder.encode(&moving_frame(w, h, 0)).expect("a unit");
            let picture = VideoDecoder::new().unwrap().show(&unit).expect("a picture without earlier frames");
            assert_eq!((picture.width, picture.height), (w, h));
        }
    }

    #[test]
    fn fit_shrinks_to_the_rung_and_keeps_even_sides() {
        let frame = VideoFrame { width: 1280, height: 720, bgra: vec![7; 1280 * 720 * 4] };
        let small = frame.fit(640, 360);
        assert_eq!((small.width, small.height, small.bgra.len()), (640, 360, 640 * 360 * 4));
        assert_eq!(small.bgra[0], 7);
        let odd = frame.fit(301, 301);
        assert_eq!((odd.width % 2, odd.height % 2), (0, 0));
        assert_eq!((frame.fit(4000, 4000).width, frame.fit(4000, 4000).height), (1280, 720), "never enlarged");
    }

    #[test]
    fn encode_packetize_depacketize_decode_round_trip() {
        let (width, height) = (96, 64);
        let bgra: Vec<u8> = (0..width * height).flat_map(|i| [(i % 251) as u8, 40, 200, 255]).collect();
        let frame = VideoFrame { width, height, bgra };
        let mut encoder = VideoEncoder::new(30, 500_000, Content::Camera).unwrap();
        let unit = encoder.encode(&frame).unwrap();

        let packets = send(&unit, 100, 0, 0);
        assert!(packets.iter().all(|p| p.payload.len() <= 100));
        assert!(packets.iter().any(|p| p.payload[0] & 0x1f == 28), "small MTU forces FU-A fragmentation");
        let [Ok(rebuilt)] = &receive(packets, Instant::now())[..] else { panic!("frame didn't survive RTP") };
        assert_eq!(rebuilt, &unit, "Annex-B survives the RTP round trip byte for byte");

        let decoded = VideoDecoder::new().unwrap().show(rebuilt).unwrap();
        assert_eq!((decoded.width, decoded.height), (width, height));
    }

    #[test]
    fn decodes_openh264_keyframe_to_bgra() {
        let (w, h) = (64, 48);
        let red: Vec<u8> = [255u8, 0, 0].repeat(w * h);
        let yuv = YUVBuffer::from_rgb8_source(RgbSliceU8::new(&red, (w, h)));
        let mut encoder = Encoder::new().unwrap();
        let unit = encoder.encode(&yuv).unwrap().to_vec();

        let mut decoder = VideoDecoder::new().unwrap();
        assert!(decoder.show(&[0, 0, 0, 1, 0x41, 0]).is_none(), "non-IDR before a keyframe is skipped");
        let frame = decoder.show(&unit).unwrap();
        assert_eq!((frame.width, frame.height, frame.bgra.len()), (64, 48, 64 * 48 * 4));
        let px = &frame.bgra[..4];
        assert!(px[2] > 200 && px[0] < 60, "red lands in the R slot of BGRA: {px:?}");
    }
}
