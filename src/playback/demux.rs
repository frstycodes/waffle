// What a media file holds, whatever wraps it: its tracks, and their packets in the order they're stored.
use std::sync::{Arc, atomic::AtomicBool};

use super::source::{Read_, Reader, Source, bad};

// Media times are whole microseconds from the file's own zero, which needn't be where it starts.
pub type Micros = i64;
pub const SECOND: Micros = 1_000_000;

#[derive(Clone, Debug, PartialEq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Vp8,
    Vp9,
    Av1,
    Mpeg4,
    Mpeg2,
    Mjpeg,
    // QuickTime's four letters: apcn, apch, ap4h…
    ProRes([u8; 4]),
    Other(String),
}

impl VideoCodec {
    pub fn name(&self) -> String {
        match self {
            Self::H264 => "H.264".into(),
            Self::Hevc => "HEVC (H.265)".into(),
            Self::Vp8 => "VP8".into(),
            Self::Vp9 => "VP9".into(),
            Self::Av1 => "AV1".into(),
            Self::Mpeg4 => "MPEG-4 Part 2".into(),
            Self::Mpeg2 => "MPEG-2".into(),
            Self::Mjpeg => "Motion JPEG".into(),
            Self::ProRes(_) => "ProRes".into(),
            Self::Other(name) => name.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pcm {
    U8,
    // Bytes per sample, and whether the biggest comes first.
    Int(u8, bool),
    Float(u8, bool),
    ALaw,
    MuLaw,
}

impl Pcm {
    pub fn width(self) -> usize {
        match self {
            Self::U8 | Self::ALaw | Self::MuLaw => 1,
            Self::Int(n, _) | Self::Float(n, _) => usize::from(n),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AudioCodec {
    Aac,
    Opus,
    Mp3,
    Mp2,
    Vorbis,
    Flac,
    // AC-3 and E-AC-3: each frame says which it is.
    Ac3,
    Pcm(Pcm),
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextCodec {
    Srt,
    Ass,
    WebVtt,
    // MP4's timed text: a length, then the words.
    Timed,
}

// H.273's numbers for primaries, transfer and matrix; 2 is "not said".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
    pub full: bool,
    // The brightest the picture was mastered for, in nits; 0 when it isn't said.
    pub peak: u32,
}

pub const UNSAID: u8 = 2;

impl Default for Color {
    fn default() -> Self {
        Self {
            primaries: UNSAID,
            transfer: UNSAID,
            matrix: UNSAID,
            full: false,
            peak: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    // A pixel's shape, across to down.
    pub pixel: (u32, u32),
    // Degrees clockwise the picture is turned to be shown.
    pub rotation: u16,
    pub color: Color,
    // The codec's own set-up record (avcC, hvcC, av1C, vpcC, esds). Without one, H.264 and HEVC carry start codes
    // and their parameter sets in the stream.
    pub setup: Vec<u8>,
    // The packets' times count pictures as they're stored, not as they're shown.
    pub stored_order: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub codec: AudioCodec,
    pub rate: u32,
    pub channels: u16,
    pub setup: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Video(Video),
    Audio(Audio),
    // `head` is ASS's own header, which names its columns.
    Text { codec: TextCodec, head: Vec<u8> },
    // Pictures for subtitles, chapters, timecode…
    Ignored,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub kind: Kind,
    pub default: bool,
    pub forced: bool,
    pub title: Option<String>,
    pub language: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Packet {
    pub track: usize,
    pub pts: Micros,
    // Zero when the file doesn't say.
    pub lasts: Micros,
    pub key: bool,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    // lint-allow(unbounded-growth): filled while the header is read, up to the demuxer's cap
    pub tracks: Vec<Track>,
    // Where the media starts and ends on its own timeline.
    pub start: Micros,
    pub end: Micros,
}

// 8K is the largest there is.
const MOST_PIXELS: u64 = 8192 * 4352;

impl Video {
    pub fn too_large(&self) -> bool {
        u64::from(self.width) * u64::from(self.height) > MOST_PIXELS
    }
}

pub trait Demuxer: Send {
    fn info(&self) -> &Info;
    // Only these tracks' packets come out of `next`.
    fn want(&mut self, tracks: &[bool]);
    // The next packet as stored; None at the end.
    fn next(&mut self) -> Read_<Option<Packet>>;
    // Moves to a place whose next video keyframe is at or before `at`, where there is one.
    fn seek(&mut self, at: Micros) -> Read_<()>;
}

// Opens a file by what's in it, not its name.
pub fn open(source: Arc<Source>, stop: Arc<AtomicBool>) -> Read_<Box<dyn Demuxer>> {
    let mut reader = Reader::new(source, stop);
    let head = reader.bytes(reader.len().min(8 << 10))?;
    reader.seek(0);
    match sniff(&head) {
        Some(Container::Matroska) => Ok(Box::new(super::mkv::Matroska::open(reader)?)),
        Some(Container::Mp4) => Ok(Box::new(super::mp4::Mp4::open(reader)?)),
        Some(Container::Avi) => Ok(Box::new(super::avi::Avi::open(reader)?)),
        Some(Container::Ts { stride, first }) => {
            Ok(Box::new(super::ts::Ts::open(reader, stride, first)?))
        }
        Some(Container::Named(name)) => bad(format!("{name} files")),
        None => bad("this kind of file"),
    }
}

#[derive(Debug, PartialEq)]
pub enum Container {
    Matroska,
    Mp4,
    Avi,
    Ts { stride: usize, first: usize },
    // Known, but not one that plays here.
    Named(&'static str),
}

pub fn sniff(head: &[u8]) -> Option<Container> {
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some(Container::Matroska);
    }
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"AVI ") {
        return Some(Container::Avi);
    }
    if head.starts_with(&[0x30, 0x26, 0xB2, 0x75]) {
        return Some(Container::Named("Windows Media"));
    }
    if head.starts_with(b"FLV") {
        return Some(Container::Named("Flash video"));
    }
    if head.starts_with(b"OggS") {
        return Some(Container::Named("Ogg video"));
    }
    if head.starts_with(&[0, 0, 1, 0xBA]) {
        return Some(Container::Named("MPEG program stream"));
    }
    if head.get(4..8).is_some_and(|kind| {
        [
            b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip", b"styp", b"moof", b"pnot",
        ]
        .contains(&kind.try_into().expect("4 bytes"))
    }) {
        return Some(Container::Mp4);
    }
    // Transport streams are 188-byte packets that each start with 0x47; Blu-ray's put 4 bytes ahead of each.
    [(188, 0), (192, 4)]
        .into_iter()
        .find(|(stride, first)| (0..5).all(|n| head.get(first + n * stride) == Some(&0x47)))
        .map(|(stride, first)| Container::Ts { stride, first })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_known_by_their_first_bytes() {
        assert_eq!(
            sniff(&[0x1A, 0x45, 0xDF, 0xA3, 1]),
            Some(Container::Matroska)
        );
        assert_eq!(sniff(b"\0\0\0\x20ftypisom"), Some(Container::Mp4));
        assert_eq!(sniff(b"RIFF\0\0\0\0AVI LIST"), Some(Container::Avi));
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVEfmt "), None);
        let ts: Vec<u8> = (0..188 * 6)
            .map(|i| if i % 188 == 0 { 0x47 } else { 0 })
            .collect();
        assert_eq!(
            sniff(&ts),
            Some(Container::Ts {
                stride: 188,
                first: 0
            })
        );
        assert_eq!(sniff(b"import { x } from 'y'"), None);
        assert_eq!(sniff(&[]), None);
    }
}
