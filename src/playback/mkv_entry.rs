// Matroska's track descriptions: which codec a track is in, its set-up record and its colours.
use super::{
    demux::{Audio, AudioCodec, Color, Pcm, Video, VideoCodec},
    mkv::{Children, float, unsigned},
};

pub fn picture(codec: &str, setup: Vec<u8>, body: &[u8]) -> Video {
    let (mut width, mut height, mut shown, mut unit, mut crop) = (0u32, 0u32, (0, 0), 0, [0u32; 4]);
    let (mut color, mut roll) = (Color::default(), 0.);
    for (id, body) in Children(body) {
        let value = || unsigned(body).min(1 << 20) as u32;
        match id {
            0xB0 => width = value(),
            0xBA => height = value(),
            0x54B0 => shown.0 = value(),
            0x54BA => shown.1 = value(),
            0x54B2 => unit = value(),
            0x54AA => crop[0] = value(),
            0x54BB => crop[1] = value(),
            0x54CC => crop[2] = value(),
            0x54DD => crop[3] = value(),
            0x55B0 => color = colours(body),
            0x7670 => {
                roll = Children(body)
                    .find(|(id, _)| *id == 0x7675)
                    .map_or(0., |(_, body)| float(body))
            }
            _ => {}
        }
    }
    // The shape it's shown at against the pixels it has, whether that is given in pixels or as a ratio.
    let kept = (
        width.saturating_sub(crop[2] + crop[3]).max(1),
        height.saturating_sub(crop[0] + crop[1]).max(1),
    );
    let pixel = match shown {
        (0, _) | (_, 0) => (1, 1),
        _ if unit > 3 => (1, 1),
        (across, down) => ratio(
            u64::from(across) * u64::from(kept.1),
            u64::from(down) * u64::from(kept.0),
        ),
    };
    let (codec, setup) = match codec {
        "V_MPEG4/ISO/AVC" => (VideoCodec::H264, setup),
        "V_MPEGH/ISO/HEVC" => (VideoCodec::Hevc, setup),
        "V_VP8" => (VideoCodec::Vp8, setup),
        "V_VP9" => (VideoCodec::Vp9, Vec::new()),
        "V_AV1" => (VideoCodec::Av1, setup),
        "V_MPEG4/ISO/ASP" | "V_MPEG4/ISO/SP" | "V_MPEG4/ISO/AP" => (VideoCodec::Mpeg4, setup),
        "V_MPEG1" | "V_MPEG2" => (VideoCodec::Mpeg2, setup),
        "V_MJPEG" => (VideoCodec::Mjpeg, setup),
        "V_MS/VFW/FOURCC" => {
            let letters: [u8; 4] = setup
                .get(16..20)
                .and_then(|l| l.try_into().ok())
                .unwrap_or_default();
            (
                super::avi::codec(letters),
                setup.get(40..).unwrap_or_default().to_vec(),
            )
        }
        other => (
            VideoCodec::Other(other.trim_start_matches("V_").to_owned()),
            setup,
        ),
    };
    let rotation = ((-roll).round() as i64).rem_euclid(360) as u16;
    Video {
        codec,
        width,
        height,
        pixel,
        rotation: rotation / 90 * 90,
        color,
        setup,
        stored_order: false,
    }
}

fn colours(body: &[u8]) -> Color {
    let mut out = Color::default();
    for (id, body) in Children(body) {
        match id {
            0x55B1 => out.matrix = unsigned(body) as u8,
            0x55B9 => out.full = unsigned(body) == 2,
            0x55BA => out.transfer = unsigned(body) as u8,
            0x55BB => out.primaries = unsigned(body) as u8,
            0x55BC => out.peak = unsigned(body).min(10_000) as u32,
            0x55D0 if out.peak == 0 => {
                out.peak = Children(body)
                    .find(|(id, _)| *id == 0x55D9)
                    .map_or(0., |(_, body)| float(body))
                    .clamp(0., 10_000.) as u32
            }
            _ => {}
        }
    }
    out
}

pub fn sound(codec: &str, setup: Vec<u8>, body: &[u8]) -> Audio {
    let (mut rate, mut output, mut channels, mut depth) = (8000., 0., 1, 16);
    for (id, body) in Children(body) {
        match id {
            0xB5 => rate = float(body),
            0x78B5 => output = float(body),
            0x9F => channels = unsigned(body).min(32) as u16,
            0x6264 => depth = unsigned(body),
            _ => {}
        }
    }
    let bytes = (depth / 8).clamp(1, 8) as u8;
    let codec = match codec {
        c if c.starts_with("A_AAC") => AudioCodec::Aac,
        "A_OPUS" => AudioCodec::Opus,
        "A_MPEG/L3" => AudioCodec::Mp3,
        "A_MPEG/L2" | "A_MPEG/L1" => AudioCodec::Mp2,
        "A_VORBIS" => AudioCodec::Vorbis,
        "A_FLAC" => AudioCodec::Flac,
        "A_AC3" | "A_AC3/BSID9" | "A_AC3/BSID10" | "A_EAC3" => AudioCodec::Ac3,
        "A_PCM/INT/LIT" if bytes == 1 => AudioCodec::Pcm(Pcm::U8),
        "A_PCM/INT/LIT" => AudioCodec::Pcm(Pcm::Int(bytes, false)),
        "A_PCM/INT/BIG" => AudioCodec::Pcm(Pcm::Int(bytes, true)),
        "A_PCM/FLOAT/IEEE" => AudioCodec::Pcm(Pcm::Float(bytes, false)),
        "A_MS/ACM" => super::avi::sound_codec(
            setup
                .get(..2)
                .map_or(0, |tag| u16::from_le_bytes([tag[0], tag[1]])),
            depth as u16,
        ),
        "A_DTS" | "A_DTS/EXPRESS" | "A_DTS/LOSSLESS" => AudioCodec::Other("DTS".into()),
        "A_TRUEHD" | "A_MLP" => AudioCodec::Other("Dolby TrueHD".into()),
        "A_ALAC" => AudioCodec::Other("Apple Lossless".into()),
        other => AudioCodec::Other(other.trim_start_matches("A_").to_owned()),
    };
    let rate = if codec == AudioCodec::Aac {
        f64::max(rate, output)
    } else {
        rate
    };
    Audio {
        codec,
        rate: rate.clamp(1., 768_000.) as u32,
        channels,
        setup,
    }
}

pub fn ratio(across: u64, down: u64) -> (u32, u32) {
    let mut divisor = (across, down);
    while divisor.1 != 0 {
        divisor = (divisor.1, divisor.0 % divisor.1);
    }
    let by = divisor.0.max(1);
    match (u32::try_from(across / by), u32::try_from(down / by)) {
        (Ok(across @ 1..), Ok(down @ 1..)) => (across, down),
        _ => (1, 1),
    }
}
