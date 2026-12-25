// The decoders written in Rust, for what the machine can't decode itself.
use std::collections::BTreeSet;

use rust_h264::{decoder::OrderedDecoder, nal::parse_annex_b};
use rust_h265::PixelData;

use super::{
    decoder::{Decoder, Image, Owned, Picture, Stream},
    demux::{Micros, Packet},
    nal::{Family, Framing, start_codes, units},
};

// Larger pictures than this aren't decoded here: 4K, as large as software keeps up with.
pub const MAX_PIXELS: u32 = 4096 * 2304;
const MAX_PICTURE_BYTES: u64 = 256 << 20;

// Before the decoder makes room for it: no parameter set may ask for more.
fn fits(family: Family, units: &[&[u8]]) -> Result<(), String> {
    let too_large = units
        .iter()
        .filter(|unit| family.is_sequence(unit))
        .filter_map(|unit| family.sequence(unit))
        .any(|sequence| sequence.width.saturating_mul(sequence.height) > MAX_PIXELS);
    if too_large {
        return Err("the picture is too large".into());
    }
    Ok(())
}

fn picture(pts: Micros, planes: Owned) -> Picture {
    Picture {
        pts,
        image: Image::Planes(Box::new(planes)),
    }
}

pub struct H264 {
    decoder: OrderedDecoder<Micros>,
    sets: Vec<Vec<u8>>,
    framing: Framing,
    // Times of the pictures under way, for files whose times count them as they're stored.
    stored: Option<BTreeSet<Micros>>,
    fresh: bool,
}

impl H264 {
    pub fn new(stream: &Stream) -> Self {
        Self {
            decoder: OrderedDecoder::new(),
            sets: stream.sets.0.clone(),
            framing: stream.framing,
            stored: stream.video.stored_order.then(BTreeSet::new),
            fresh: true,
        }
    }

    fn give(
        stored: &mut Option<BTreeSet<Micros>>,
        frames: Vec<(rust_h264::decoder::Frame, Micros)>,
        out: &mut Vec<Picture>,
    ) {
        for (frame, pts) in frames {
            let pts = stored.as_mut().and_then(BTreeSet::pop_first).unwrap_or(pts);
            let (width, height, bytes) = (
                frame.width as usize,
                frame.height as usize,
                frame.bytes_per_sample(),
            );
            let halved = (true, frame.chroma_height() != frame.height);
            let strides = (width * bytes, frame.chroma_width() as usize * bytes);
            out.push(picture(
                pts,
                Owned {
                    width,
                    height,
                    depth: frame.bit_depth,
                    shift: 0,
                    halved,
                    interleaved: false,
                    planes: [frame.y, frame.u, frame.v],
                    strides,
                    color: None,
                },
            ));
        }
    }
}

impl Decoder for H264 {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        let sets = if std::mem::take(&mut self.fresh) {
            self.sets.as_slice()
        } else {
            &[]
        };
        let units = units(&packet.data, self.framing);
        let held: Vec<&[u8]> = sets.iter().map(Vec::as_slice).collect();
        fits(Family::H264, &held)?;
        fits(Family::H264, &units)?;
        let data = start_codes(sets, &units);
        if let Some(stored) = &mut self.stored {
            stored.insert(packet.pts);
        }
        for unit in parse_annex_b(&data) {
            let frames = self
                .decoder
                .decode_nal_with_meta(&unit, packet.pts)
                .map_err(|e| e.to_string())?;
            Self::give(&mut self.stored, frames, out);
        }
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<Picture>) {
        let frames = self.decoder.flush_with_meta();
        Self::give(&mut self.stored, frames, out);
    }

    fn reset(&mut self) -> Result<(), String> {
        self.decoder = OrderedDecoder::new();
        self.stored.iter_mut().for_each(BTreeSet::clear);
        self.fresh = true;
        Ok(())
    }
}

pub struct Hevc {
    decoder: rust_h265::Decoder,
    sets: Vec<Vec<u8>>,
    framing: Framing,
    // The decoder doesn't carry times, but gives pictures in the order they're shown: the earliest time under way is
    // the next one's.
    times: BTreeSet<Micros>,
    fresh: bool,
}

fn hevc() -> rust_h265::Decoder {
    let threads = std::thread::available_parallelism()
        .map_or(2, usize::from)
        .clamp(1, 6);
    let limits = rust_h265::DecodeLimits {
        max_picture_pixels: MAX_PIXELS.into(),
        max_picture_memory_bytes: MAX_PICTURE_BYTES,
    };
    rust_h265::Decoder::with_limits(limits)
        .with_display_order()
        .with_threads(threads)
}

impl Hevc {
    pub fn new(stream: &Stream) -> Self {
        Self {
            decoder: hevc(),
            sets: stream.sets.0.clone(),
            framing: stream.framing,
            times: BTreeSet::new(),
            fresh: true,
        }
    }

    fn give(&mut self, frame: rust_h265::Frame, out: &mut Vec<Picture>) {
        let Some(pts) = self.times.pop_first() else {
            return;
        };
        let (width, height) = (frame.width as usize, frame.height as usize);
        let halved = (frame.chroma_format_idc != 3, frame.chroma_format_idc != 3);
        let bytes = if frame.bit_depth > 8 { 2 } else { 1 };
        let chroma = if halved.0 { width.div_ceil(2) } else { width };
        let planes = [frame.y, frame.u, frame.v].map(|plane| match plane {
            PixelData::U8(samples) => samples,
            PixelData::U16(samples) => samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect(),
        });
        out.push(picture(
            pts,
            Owned {
                width,
                height,
                depth: frame.bit_depth,
                shift: 0,
                halved,
                interleaved: false,
                planes,
                strides: (width * bytes, chroma * bytes),
                color: None,
            },
        ));
    }
}

impl Decoder for Hevc {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        let sets = if std::mem::take(&mut self.fresh) {
            self.sets.as_slice()
        } else {
            &[]
        };
        let data = start_codes(sets, &units(&packet.data, self.framing));
        self.times.insert(packet.pts);
        for unit in rust_h265::parse_annex_b(&data) {
            if let Err(error) = self.decoder.decode_nal(&unit) {
                self.times.remove(&packet.pts);
                return Err(error.to_string());
            }
            while let Some(frame) = self.decoder.next_output() {
                self.give(frame, out);
            }
        }
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<Picture>) {
        while let Some(frame) = self.decoder.flush() {
            self.give(frame, out);
        }
    }

    fn reset(&mut self) -> Result<(), String> {
        self.decoder = hevc();
        self.times.clear();
        self.fresh = true;
        Ok(())
    }
}

pub struct Vp9(rusty_vp9::Vp9Decoder);

impl Vp9 {
    pub fn new() -> Self {
        Self(rusty_vp9::Vp9Decoder::new())
    }
}

impl Decoder for Vp9 {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        if let Ok(header) = rusty_vp9::parse_uncompressed_header(
            &mut rusty_vp9::BitReader::new(&packet.data),
            &[(0, 0); 8],
        ) && header.width.saturating_mul(header.height) > MAX_PIXELS
        {
            return Err("the picture is too large".into());
        }
        self.0
            .push(&packet.data, Some(packet.pts))
            .map_err(|e| e.to_string())?;
        loop {
            match self.0.next_frame() {
                Ok(frame) => {
                    let (width, height) = (frame.width as usize, frame.height as usize);
                    let halved = (frame.subsampling_x == 1, frame.subsampling_y == 1);
                    let strides = (
                        frame.strides.first().copied().unwrap_or(0),
                        frame.strides.get(1).copied().unwrap_or(0),
                    );
                    let Ok(planes) = <[Vec<u8>; 3]>::try_from(frame.planes) else {
                        continue;
                    };
                    let pts = frame.pts.unwrap_or(packet.pts);
                    out.push(picture(
                        pts,
                        Owned {
                            width,
                            height,
                            depth: frame.bit_depth as u8,
                            shift: 0,
                            halved,
                            interleaved: false,
                            planes,
                            strides,
                            color: None,
                        },
                    ));
                }
                Err(rusty_vp9::Error::Again | rusty_vp9::Error::Eof) => return Ok(()),
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    fn finish(&mut self, _: &mut Vec<Picture>) {}

    fn reset(&mut self) -> Result<(), String> {
        *self = Self::new();
        Ok(())
    }
}

pub struct Vp8(vp8_decoder::Decoder);

impl Vp8 {
    pub fn new() -> Self {
        Self(vp8_decoder::Decoder::new())
    }
}

impl Decoder for Vp8 {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        // An empty packet repeats the picture before it.
        if packet.data.is_empty() {
            return Ok(());
        }
        if let Some(frame) = self.0.decode(&packet.data).map_err(|e| e.to_string())? {
            let planes = [frame.y.to_vec(), frame.u.to_vec(), frame.v.to_vec()];
            let strides = (frame.y_stride, frame.uv_stride);
            let (width, height) = (frame.width as usize, frame.height as usize);
            out.push(picture(
                packet.pts,
                Owned {
                    width,
                    height,
                    depth: 8,
                    shift: 0,
                    halved: (true, true),
                    interleaved: false,
                    planes,
                    strides,
                    color: None,
                },
            ));
        }
        Ok(())
    }

    fn finish(&mut self, _: &mut Vec<Picture>) {}

    fn reset(&mut self) -> Result<(), String> {
        *self = Self::new();
        Ok(())
    }
}

// Every picture a JPEG of its own.
pub struct Jpeg;

impl Decoder for Jpeg {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        let mut reader = image::ImageReader::with_format(
            std::io::Cursor::new(&packet.data),
            image::ImageFormat::Jpeg,
        );
        let mut limits = image::Limits::default();
        (limits.max_image_width, limits.max_image_height) = (Some(4096), Some(4096));
        reader.limits(limits);
        let frame = reader.decode().map_err(|e| e.to_string())?.into_rgb8();
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        // Back to full-range luma and chroma, the one form everything else is drawn from.
        let mut planes = [(); 3].map(|()| Vec::with_capacity(width * height));
        for pixel in frame.pixels() {
            let [r, g, b] = pixel.0.map(f32::from);
            let y = 0.299 * r + 0.587 * g + 0.114 * b;
            planes[0].push((y + 0.5) as u8);
            planes[1].push(((b - y) / 1.772 + 128.5) as u8);
            planes[2].push(((r - y) / 1.402 + 128.5) as u8);
        }
        let color = super::demux::Color {
            matrix: 6,
            full: true,
            ..Default::default()
        };
        out.push(picture(
            packet.pts,
            Owned {
                width,
                height,
                depth: 8,
                shift: 0,
                halved: (false, false),
                interleaved: false,
                planes,
                strides: (width, width),
                color: Some(color),
            },
        ));
        Ok(())
    }

    fn finish(&mut self, _: &mut Vec<Picture>) {}

    fn reset(&mut self) -> Result<(), String> {
        Ok(())
    }
}
