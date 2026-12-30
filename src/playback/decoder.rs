// Turns a video track's packets into pictures: the machine's own decoder where it has one for the codec, a software one
// where it hasn't or it fails.
use std::collections::BinaryHeap;

use super::{
    demux::{Color, Micros, Packet, UNSAID, Video, VideoCodec},
    nal::{Family, Framing, Sequence, Sets, units},
    pixels::{Planes, Shape, paint},
};

// A picture still as the decoder gave it: only those that get shown are converted.
pub struct Picture {
    pub pts: Micros,
    pub image: Image,
}

pub enum Image {
    Planes(Box<Owned>),
    #[cfg(target_os = "macos")]
    Surface(super::vt::Surface),
}

pub struct Owned {
    pub width: usize,
    pub height: usize,
    pub depth: u8,
    pub shift: u8,
    pub halved: (bool, bool),
    // Interleaved chroma is all in the second plane.
    pub interleaved: bool,
    pub planes: [Vec<u8>; 3],
    // Bytes from row to row, for luma and for chroma.
    pub strides: (usize, usize),
    // What the stream itself says, when the decoder passes it on.
    pub color: Option<Color>,
}

impl Image {
    fn size(&self) -> (u32, u32) {
        match self {
            Self::Planes(planes) => (planes.width as u32, planes.height as u32),
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.full,
        }
    }

    // BGRA as it's shown, and its size.
    pub fn draw(&self, video: &Video) -> Option<(Vec<u8>, u32, u32)> {
        let (width, height) = self.size();
        let shape = Shape::of(video, width, height);
        let bgra = self.draw_as(video, shape)?;
        let (width, height) = shape.shown();
        Some((bgra, width, height))
    }

    // The same at a size of the caller's.
    pub fn draw_as(&self, video: &Video, shape: Shape) -> Option<Vec<u8>> {
        match self {
            Self::Planes(planes) => {
                let color = planes
                    .color
                    .map_or(video.color, |stream| said(video.color, stream));
                paint(&planes.view(), &color, shape)
            }
            #[cfg(target_os = "macos")]
            Self::Surface(surface) => surface.draw(&video.color, shape),
        }
    }
}

impl Owned {
    fn view(&self) -> Planes<'_> {
        let [luma, first, second] = &self.planes;
        let bytes = if self.depth > 8 { 2 } else { 1 };
        let chroma = match self.interleaved {
            true => first.get(bytes..).map(|after| (first.as_slice(), after)),
            false => Some((first.as_slice(), second.as_slice())),
        };
        Planes {
            width: self.width,
            height: self.height,
            depth: self.depth,
            shift: self.shift,
            halved: self.halved,
            step: if self.interleaved { 2 } else { 1 },
            luma: (luma, self.strides.0),
            chroma: chroma
                .filter(|(first, _)| !first.is_empty())
                .map(|(first, second)| (first, second, self.strides.1)),
        }
    }
}

// The file's word on colour goes first, then the stream's for what the file leaves out.
pub fn said(file: Color, stream: Color) -> Color {
    let pick = |file: u8, stream: u8| {
        if matches!(file, 0 | UNSAID) {
            stream
        } else {
            file
        }
    };
    Color {
        primaries: pick(file.primaries, stream.primaries),
        transfer: pick(file.transfer, stream.transfer),
        matrix: pick(file.matrix, stream.matrix),
        full: file.full || stream.full,
        peak: if file.peak > 0 {
            file.peak
        } else {
            stream.peak
        },
    }
}

pub trait Decoder: Send {
    // Pictures come out in the order they're shown, some later than the packet they were in.
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String>;
    // The end of the stream: everything still held.
    fn finish(&mut self, out: &mut Vec<Picture>);
    // After a jump: the next packet is a keyframe that owes nothing to what came before.
    fn reset(&mut self) -> Result<(), String>;
}

// How a video's packets are put together, worked out from the file and its first keyframe.
pub struct Stream {
    pub video: Video,
    pub family: Option<Family>,
    pub framing: Framing,
    pub sets: Sets,
    pub sequence: Option<Sequence>,
}

impl Stream {
    // `first` is the first keyframe, for files that keep their parameter sets in the stream.
    pub fn new(mut video: Video, first: Option<&[u8]>) -> Self {
        let family = match video.codec {
            VideoCodec::H264 => Some(Family::H264),
            VideoCodec::Hevc => Some(Family::Hevc),
            _ => None,
        };
        let setup = family.and_then(|family| Sets::from_setup(family, &video.setup));
        let (mut sets, framing) = setup.unwrap_or((Sets::default(), Framing::StartCodes));
        if let (Some(family), Some(first)) = (family, first) {
            // An AVI's setup is its first units, start codes and all.
            sets.take_in(family, &units(&video.setup, Framing::StartCodes));
            sets.take_in(family, &units(first, framing));
        }
        // MPEG-4 Part 2 out of an AVI has its headers ahead of the first picture instead.
        if video.codec == VideoCodec::Mpeg4
            && video.setup.is_empty()
            && let Some(first) = first
            && let Some(end) = first.windows(4).position(|code| code == [0, 0, 1, 0xB6])
        {
            video.setup = first[..end].to_vec();
        }
        let sequence = family.and_then(|family| sets.sequence(family));
        if let Some(sequence) = &sequence {
            video.color = said(video.color, sequence.color);
            if video.pixel == (1, 1) {
                video.pixel = sequence.pixel;
            }
            (video.width, video.height) = (sequence.width, sequence.height);
        }
        Self {
            video,
            family,
            framing,
            sets,
            sequence,
        }
    }

    // How a codec is named when it can't be played.
    pub fn name(&self) -> String {
        let depth = self.sequence.as_ref().map_or(8, |sequence| sequence.depth);
        let chroma = match self.sequence.as_ref().map(|sequence| sequence.chroma) {
            Some(2) => " 4:2:2",
            Some(3) => " 4:4:4",
            _ => "",
        };
        let depth = if depth > 8 {
            format!(" {depth}-bit")
        } else {
            String::new()
        };
        format!("{}{chroma}{depth}", self.video.codec.name())
    }
}

// With whether it's the machine's own.
pub fn open(stream: &Stream) -> Result<(Box<dyn Decoder>, bool), String> {
    // Pictures stored out of order, without times of their own, need a decoder that puts them in order itself.
    let ordered = !(stream.video.stored_order && stream.family.is_some());
    #[cfg(target_os = "macos")]
    if ordered && let Ok(decoder) = super::vt::VideoToolbox::new(stream) {
        return Ok((Box::new(decoder), true));
    }
    #[cfg(target_os = "windows")]
    if ordered && let Ok(decoder) = super::mf::MediaFoundation::new(stream) {
        return Ok((Box::new(decoder), true));
    }
    _ = ordered;
    Ok((software(stream)?, false))
}

pub fn software(stream: &Stream) -> Result<Box<dyn Decoder>, String> {
    use super::software::*;
    Ok(match stream.video.codec {
        VideoCodec::H264
            if stream
                .sequence
                .as_ref()
                .is_none_or(|s| matches!(s.depth, 8 | 10) && s.chroma < 3) =>
        {
            Box::new(H264::new(stream))
        }
        VideoCodec::Hevc
            if stream
                .sequence
                .as_ref()
                .is_none_or(|s| s.depth <= 12 && s.chroma != 2) =>
        {
            Box::new(Hevc::new(stream))
        }
        VideoCodec::Vp8 => Box::new(Vp8::new()),
        VideoCodec::Vp9 => Box::new(Vp9::new()),
        VideoCodec::Av1 => Box::new(super::av1::Av1::new()),
        VideoCodec::Mjpeg => Box::new(Jpeg),
        _ => return Err(stream.name()),
    })
}

// Puts pictures that come out as they're stored into the order they're shown, holding back `depth` of them.
pub struct Order<T> {
    depth: usize,
    held: BinaryHeap<Held<T>>,
}

struct Held<T>(Micros, T);

impl<T> PartialEq for Held<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Eq for Held<T> {}

impl<T> PartialOrd for Held<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

// The earliest is the greatest, to come off the heap first.
impl<T> Ord for Held<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.cmp(&self.0)
    }
}

impl<T> Order<T> {
    pub fn new(depth: usize) -> Self {
        Self {
            depth,
            held: BinaryHeap::new(),
        }
    }

    pub fn push(&mut self, pts: Micros, item: T) -> Option<(Micros, T)> {
        self.held.push(Held(pts, item));
        if self.held.len() > self.depth {
            self.pop()
        } else {
            None
        }
    }

    pub fn pop(&mut self) -> Option<(Micros, T)> {
        self.held.pop().map(|Held(pts, item)| (pts, item))
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_come_out_in_the_order_theyre_shown() {
        let mut order = Order::new(2);
        let mut out: Vec<Micros> = [0, 4, 2, 1, 3, 8, 6, 5, 7]
            .into_iter()
            .filter_map(|pts| order.push(pts, ()))
            .map(|(pts, ())| pts)
            .collect();
        out.extend(std::iter::from_fn(|| order.pop()).map(|(pts, ())| pts));
        assert_eq!(out, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn the_file_is_believed_before_the_stream() {
        let file = Color {
            matrix: 9,
            ..Color::default()
        };
        let stream = Color {
            primaries: 1,
            matrix: 1,
            full: true,
            ..Color::default()
        };
        assert_eq!(
            said(file, stream),
            Color {
                primaries: 1,
                transfer: UNSAID,
                matrix: 9,
                full: true,
                peak: 0
            }
        );
    }
}
