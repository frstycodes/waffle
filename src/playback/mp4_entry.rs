// MP4's sample descriptions: which codec a track is in, and its set-up record.
use super::{
    demux::{Audio, AudioCodec, Color, Kind, Pcm, TextCodec, Video, VideoCodec},
    mp4::{Boxes, be16, be32, child},
};

pub fn kind(handler: &[u8; 4], entry: [u8; 4], body: &[u8]) -> Kind {
    match handler {
        b"vide" => Kind::Video(video(entry, body)),
        b"soun" => Kind::Audio(audio(entry, body)),
        b"sbtl" | b"text" | b"subt" if &entry == b"tx3g" || &entry == b"text" => Kind::Text {
            codec: TextCodec::Timed,
            head: Vec::new(),
        },
        _ => Kind::Ignored,
    }
}

fn video(entry: [u8; 4], body: &[u8]) -> Video {
    // 8 bytes every entry has, then 70 of picture fields.
    let (width, height) = (u32::from(be16(body, 24)), u32::from(be16(body, 26)));
    let children = Boxes(body.get(78..).unwrap_or_default());
    let find = |kind: &[u8; 4]| {
        children
            .clone()
            .find(|(found, _)| found == kind)
            .map(|(_, body)| body)
    };
    let setup = |kind: &[u8; 4]| find(kind).unwrap_or_default().to_vec();
    let (codec, setup) = match &entry {
        b"avc1" | b"avc3" | b"avc2" | b"avc4" | b"dva1" | b"dvav" => {
            (VideoCodec::H264, setup(b"avcC"))
        }
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => (VideoCodec::Hevc, setup(b"hvcC")),
        b"vp08" => (VideoCodec::Vp8, Vec::new()),
        b"vp09" => (VideoCodec::Vp9, setup(b"vpcC")),
        b"av01" => (VideoCodec::Av1, setup(b"av1C")),
        b"mp4v" => (VideoCodec::Mpeg4, setup(b"esds")),
        b"jpeg" | b"mjpa" | b"mjpb" => (VideoCodec::Mjpeg, Vec::new()),
        b"mp2v" | b"m2v1" | b"mpg2" | b"hdv2" | b"hdv3" | b"xdvb" => {
            (VideoCodec::Mpeg2, Vec::new())
        }
        b"apcn" | b"apch" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => {
            (VideoCodec::ProRes(entry), Vec::new())
        }
        b"encv" => (VideoCodec::Other("copy-protected video".into()), Vec::new()),
        other => (VideoCodec::Other(letters(other)), Vec::new()),
    };
    let mut color = find(b"colr").map(colours).unwrap_or_default();
    // The mastering display's brightest, in ten-thousandths of a nit; or the content's own, in nits.
    color.peak = match (
        find(b"clli").map(|body| u32::from(be16(body, 0))),
        find(b"mdcv").map(|body| be32(body, 16) / 10_000),
    ) {
        (Some(content @ 1..), _) => content,
        (_, mastered) => mastered.unwrap_or(0),
    }
    .min(10_000);
    let pixel = find(b"pasp").map_or((1, 1), |body| (be32(body, 0), be32(body, 4)));
    let pixel = if pixel.0 == 0 || pixel.1 == 0 {
        (1, 1)
    } else {
        pixel
    };
    Video {
        codec,
        width,
        height,
        pixel,
        rotation: 0,
        color,
        setup,
        stored_order: false,
    }
}

fn audio(entry: [u8; 4], body: &[u8]) -> Audio {
    let version = be16(body, 8);
    let (mut channels, mut depth, mut rate) =
        (be16(body, 16), be16(body, 18), be32(body, 24) >> 16);
    // QuickTime's later versions add fields before the children.
    let children = match version {
        1 => 44,
        2 => 64,
        _ => 28,
    };
    let mut flags = 0;
    if version == 2 {
        rate = body
            .get(32..40)
            .map_or(0., |b| f64::from_be_bytes(b.try_into().expect("8 bytes")))
            .clamp(0., 768_000.) as u32;
        channels = be32(body, 40).min(32) as u16;
        depth = be32(body, 48).min(64) as u16;
        flags = be32(body, 52);
    }
    let children = body.get(children..).unwrap_or_default();
    let wave = child(children, b"wave").unwrap_or_default();
    let find = |kind: &[u8; 4]| {
        child(children, kind)
            .or_else(|| child(wave, kind))
            .unwrap_or_default()
    };
    let little = child(find(b"enda"), b"enda").is_some() || find(b"enda") == [0, 1];
    let bytes = (depth / 8).clamp(1, 8) as u8;
    let (codec, setup) = match &entry {
        b"mp4a" => descriptor(find(b"esds")),
        b"Opus" => (AudioCodec::Opus, find(b"dOps").to_vec()),
        // Past the box's own version, a metadata block's 4-byte header, then the stream's.
        b"fLaC" => (
            AudioCodec::Flac,
            find(b"dfLa").get(4..).unwrap_or_default().to_vec(),
        ),
        b"ac-3" | b"ec-3" => (AudioCodec::Ac3, Vec::new()),
        b".mp3" | b"ms\0\x55" => (AudioCodec::Mp3, Vec::new()),
        b".mp2" => (AudioCodec::Mp2, Vec::new()),
        b"sowt" => (AudioCodec::Pcm(Pcm::Int(bytes.max(2), false)), Vec::new()),
        b"twos" => (AudioCodec::Pcm(Pcm::Int(bytes, true)), Vec::new()),
        b"in24" => (AudioCodec::Pcm(Pcm::Int(3, !little)), Vec::new()),
        b"in32" => (AudioCodec::Pcm(Pcm::Int(4, !little)), Vec::new()),
        b"fl32" => (AudioCodec::Pcm(Pcm::Float(4, !little)), Vec::new()),
        b"fl64" => (AudioCodec::Pcm(Pcm::Float(8, !little)), Vec::new()),
        b"ipcm" | b"fpcm" => {
            let config = find(b"pcmC");
            let (big, bytes) = (
                config.get(4).is_none_or(|b| b & 1 == 0),
                config.get(5).map_or(bytes, |b| (b / 8).clamp(1, 8)),
            );
            (
                AudioCodec::Pcm(if &entry == b"fpcm" {
                    Pcm::Float(bytes, big)
                } else {
                    Pcm::Int(bytes, big)
                }),
                Vec::new(),
            )
        }
        // Flags: 1 float, 2 biggest byte first.
        b"lpcm" => (
            AudioCodec::Pcm(if flags & 1 == 1 {
                Pcm::Float(bytes, flags & 2 != 0)
            } else {
                Pcm::Int(bytes, flags & 2 != 0)
            }),
            Vec::new(),
        ),
        b"raw " => (AudioCodec::Pcm(Pcm::U8), Vec::new()),
        b"ulaw" => (AudioCodec::Pcm(Pcm::MuLaw), Vec::new()),
        b"alaw" => (AudioCodec::Pcm(Pcm::ALaw), Vec::new()),
        b"alac" => (AudioCodec::Other("Apple Lossless".into()), Vec::new()),
        b"dtsc" | b"dtse" | b"dtsh" | b"dtsl" => (AudioCodec::Other("DTS".into()), Vec::new()),
        b"mlpa" => (AudioCodec::Other("Dolby TrueHD".into()), Vec::new()),
        other => (AudioCodec::Other(letters(other)), Vec::new()),
    };
    Audio {
        codec,
        rate: rate.max(1),
        channels: channels.max(1),
        setup,
    }
}

fn letters(entry: &[u8]) -> String {
    entry
        .iter()
        .map(|b| {
            if b.is_ascii_graphic() {
                char::from(*b)
            } else {
                ' '
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

// `esds`: the codec by number, and its own set-up record.
fn descriptor(esds: &[u8]) -> (AudioCodec, Vec<u8>) {
    let (object, setup) = elementary(esds);
    let codec = match object {
        0x69 | 0x6B => AudioCodec::Mp3,
        0xA5 | 0xA6 => AudioCodec::Ac3,
        0xA9..=0xAC => AudioCodec::Other("DTS".into()),
        0xAD => AudioCodec::Opus,
        0xDD => AudioCodec::Vorbis,
        // Layers I and II hide behind AAC's number in the oldest files.
        _ => AudioCodec::Aac,
    };
    (codec, setup)
}

// The object type and decoder-specific bytes of an `esds` body.
pub fn elementary(esds: &[u8]) -> (u8, Vec<u8>) {
    let mut rest = esds.get(4..).unwrap_or_default();
    let mut object = 0;
    while let Some((&tag, after)) = rest.split_first() {
        let (mut size, mut used) = (0usize, 0);
        for &byte in after.iter().take(4) {
            size = size << 7 | usize::from(byte & 0x7F);
            used += 1;
            if byte & 0x80 == 0 {
                break;
            }
        }
        let body = after.get(used..).unwrap_or_default();
        rest = match tag {
            // The elementary stream: an id and flags that say which fields follow.
            3 => {
                let flags = body.get(2).copied().unwrap_or(0);
                let mut skip = 3;
                if flags & 0x80 != 0 {
                    skip += 2;
                }
                if flags & 0x40 != 0 {
                    skip += 1 + usize::from(body.get(skip).copied().unwrap_or(0));
                }
                if flags & 0x20 != 0 {
                    skip += 2;
                }
                body.get(skip..).unwrap_or_default()
            }
            4 => {
                object = body.first().copied().unwrap_or(0);
                body.get(13..).unwrap_or_default()
            }
            5 => return (object, body.get(..size).unwrap_or(body).to_vec()),
            _ => body.get(size..).unwrap_or_default(),
        };
    }
    (object, Vec::new())
}

// How far the track's matrix turns the picture, in quarter turns clockwise.
pub fn rotation(tkhd: &[u8]) -> u16 {
    let at = if tkhd.first() == Some(&1) { 52 } else { 40 };
    let part = |n: usize| be32(tkhd, at + n * 4) as i32;
    match (
        part(0).signum(),
        part(1).signum(),
        part(3).signum(),
        part(4).signum(),
    ) {
        (0, 1, -1, 0) => 90,
        (-1, 0, 0, -1) => 180,
        (0, -1, 1, 0) => 270,
        _ => 0,
    }
}

// A language packed five bits a letter.
pub fn spelled(packed: u16) -> Option<String> {
    let letters: String = [10, 5, 0]
        .iter()
        .map(|shift| char::from((packed >> shift & 31) as u8 + 0x60))
        .collect();
    (packed != 0 && letters != "und" && letters.chars().all(|c| c.is_ascii_lowercase()))
        .then_some(letters)
}

// `colr`: the numbers themselves, which QuickTime writes without the range.
fn colours(body: &[u8]) -> Color {
    match body.get(..4) {
        Some(b"nclx" | b"nclc") => Color {
            primaries: be16(body, 4) as u8,
            transfer: be16(body, 6) as u8,
            matrix: be16(body, 8) as u8,
            full: body.starts_with(b"nclx") && body.get(10).is_some_and(|b| b >> 7 == 1),
            peak: 0,
        },
        _ => Color::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_descriptor_gives_the_codec_and_its_setup() {
        let esds = [
            0, 0, 0, 0, 3, 0x80, 0x80, 0x80, 34, 0, 2, 0, 4, 0x80, 0x80, 0x80, 20, 0x40, 0x15, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0x80, 0x80, 0x80, 2, 0x12, 0x10, 6, 1, 2,
        ];
        assert_eq!(elementary(&esds), (0x40, vec![0x12, 0x10]));
        assert_eq!(descriptor(&esds).0, AudioCodec::Aac);
        assert_eq!(elementary(&[]), (0, Vec::new()));
        assert_eq!(
            elementary(&[0, 0, 0, 0, 5, 100, 1]),
            (0, vec![1]),
            "a size past the end"
        );
    }
}
