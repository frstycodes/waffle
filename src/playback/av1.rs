// AV1 in software: filmcraft-av1, on one thread. With more it hands frames to workers of its own, where a panic would hang
// the video in place of ending it.
use filmcraft_av1::{Decoder as Frames, Picture as Frame, SequenceHeader};

use super::{
    decoder::{Decoder, Image, Owned, Picture},
    demux::{Color, Packet},
    software::MAX_PIXELS,
};

const SEQUENCE: u8 = 1;
const FRAME_HEADER: u8 = 3;
const FRAME: u8 = 6;
// Both screen content choices left to each frame.
const SELECT: u32 = 2;
const SWITCH: u32 = 3;
const KEY: u32 = 0;

pub struct Av1 {
    frames: Frames,
    // What the decoder keeps to itself: it takes any size a file claims.
    sequence: Option<SequenceHeader>,
}

impl Av1 {
    pub fn new() -> Self {
        Self {
            frames: Frames::with_threads(1),
            sequence: None,
        }
    }

    // Whether every picture in the packet is of a size worth making room for.
    fn fits(&mut self, data: &[u8]) -> Result<(), String> {
        for (kind, body) in Units(data) {
            match kind {
                SEQUENCE => {
                    let sequence = SequenceHeader::parse(body).map_err(|e| e.to_string())?;
                    if u64::from(sequence.max_frame_width) * u64::from(sequence.max_frame_height)
                        > u64::from(MAX_PIXELS)
                    {
                        return Err("the picture is too large".into());
                    }
                    self.sequence = Some(sequence);
                }
                FRAME_HEADER | FRAME => {
                    let Some(sequence) = &self.sequence else {
                        return Err("a picture before its sequence".into());
                    };
                    let largest = 1u64 << (sequence.frame_width_bits + sequence.frame_height_bits);
                    if largest > u64::from(MAX_PIXELS) * 2 && sizes_itself(sequence, body) {
                        return Err("the picture may be too large".into());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

// Whether a frame gives a size of its own in place of its sequence's. One too short to say doesn't get decoded either.
fn sizes_itself(sequence: &SequenceHeader, body: &[u8]) -> bool {
    let mut at = 0;
    let mut read = |bits: u32| {
        (0..bits).fold(0u32, |value, _| {
            let bit = body
                .get(at / 8)
                .map_or(0, |byte| u32::from(byte >> (7 - at % 8) & 1));
            at += 1;
            value << 1 | bit
        })
    };
    if sequence.reduced_still_picture_header || read(1) == 1 {
        return false;
    }
    let (kind, shown) = (read(2), read(1) == 1);
    if shown && sequence.decoder_model_info_present && !sequence.equal_picture_interval {
        read(sequence.frame_presentation_time_length_minus_1 + 1);
    }
    if !shown {
        read(1);
    }
    if kind != SWITCH && !(kind == KEY && shown) {
        read(1);
    }
    read(1);
    let screen = match sequence.seq_force_screen_content_tools {
        SELECT => read(1) == 1,
        forced => forced != 0,
    };
    if screen && sequence.seq_force_integer_mv == SELECT {
        read(1);
    }
    if sequence.frame_id_numbers_present {
        read(
            sequence.additional_frame_id_length_minus_1
                + sequence.delta_frame_id_length_minus_2
                + 3,
        );
    }
    kind == SWITCH || read(1) == 1
}

// The units of a packet, each with its kind.
struct Units<'a>(&'a [u8]);

impl<'a> Iterator for Units<'a> {
    type Item = (u8, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let head = *self.0.first()?;
        let mut rest = self.0.get(1 + usize::from(head >> 2 & 1)..)?;
        let mut size = rest.len();
        if head & 2 != 0 {
            let len = rest.iter().take(8).position(|byte| byte & 0x80 == 0)? + 1;
            let value = rest[..len]
                .iter()
                .rev()
                .fold(0u64, |value, byte| value << 7 | u64::from(byte & 0x7F));
            rest = &rest[len..];
            size = usize::try_from(value).ok()?;
        }
        let body = rest.get(..size)?;
        self.0 = &rest[size..];
        Some((head >> 3 & 15, body))
    }
}

fn picture(frame: Frame) -> Picture {
    let depth = frame.bit_depth;
    let bytes = if depth > 8 { 2 } else { 1 };
    let strides = (
        frame.plane_width(0) as usize * bytes,
        frame.plane_width(1) as usize * bytes,
    );
    let planes = frame.planes.map(|samples| match bytes {
        1 => samples.iter().map(|sample| *sample as u8).collect(),
        _ => samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect(),
    });
    Picture {
        pts: frame.pts,
        image: Image::Planes(Box::new(Owned {
            width: frame.width as usize,
            height: frame.height as usize,
            depth,
            shift: 0,
            halved: (frame.subsampling_x == 1, frame.subsampling_y == 1),
            interleaved: false,
            planes,
            strides,
            color: Some(Color {
                primaries: frame.color_primaries,
                transfer: frame.transfer_characteristics,
                matrix: frame.matrix_coefficients,
                full: frame.full_range,
                peak: 0,
            }),
        })),
    }
}

impl Decoder for Av1 {
    fn decode(&mut self, packet: &Packet, out: &mut Vec<Picture>) -> Result<(), String> {
        self.fits(&packet.data)?;
        let frames = self
            .frames
            .decode_pts(&packet.data, packet.pts)
            .map_err(|e| e.to_string())?;
        out.extend(frames.into_iter().map(picture));
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<Picture>) {
        out.extend(self.frames.flush().into_iter().map(picture));
    }

    fn reset(&mut self) -> Result<(), String> {
        *self = Self::new();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Temporal delimiter, then a sequence header for `size` pictures.
    fn sequence(width: u32, height: u32) -> Vec<u8> {
        let mut bits = String::new();
        // Profile, still picture, reduced header, level.
        bits += "000";
        bits += "1";
        bits += "1";
        bits += "00000";
        bits += "1111";
        bits += "1111";
        bits += &format!("{:016b}{:016b}", width - 1, height - 1);
        // No tools; then 8-bit colour, nothing said, limited range, unknown siting; no grain.
        bits += "000000";
        bits += "0000000";
        bits += "10000000";
        let body: Vec<u8> = bits
            .as_bytes()
            .as_chunks::<8>()
            .0
            .iter()
            .map(|byte| byte.iter().fold(0, |value, bit| value << 1 | (bit - b'0')))
            .collect();
        let mut out = vec![0x12, 0, 0x0A, body.len() as u8];
        out.extend(body);
        out
    }

    #[test]
    fn a_picture_too_large_is_refused_before_its_decoded() {
        assert_eq!(
            Units(&sequence(640, 360))
                .map(|(kind, _)| kind)
                .collect::<Vec<_>>(),
            [2, 1]
        );
        assert_eq!(Av1::new().fits(&sequence(1920, 1080)), Ok(()));
        assert!(Av1::new().fits(&sequence(60_000, 60_000)).is_err());
        assert!(Av1::new().fits(&[0x32, 1, 0x10]).is_err(), "no sequence");
        assert_eq!(Units(&[0x0A, 200, 1]).count(), 0, "a size past the end");
    }
}
