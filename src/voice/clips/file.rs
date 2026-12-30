// A clip as an MP4: the pictures go in as they were encoded, and the mixed sound as AAC, from the system's encoder on
// macOS and our own elsewhere.
use std::{fs::File, io::BufWriter, path::Path};

use mp4::{AacConfig, AudioObjectType, AvcConfig, ChannelConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType};

use super::{IDR, PPS, SPS, Taken, nal_units};
use crate::voice::{audio::SAMPLE_RATE, video::{Decoded, VideoDecoder}};

#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
use apple::encode_aac;

const AAC_BITRATE: u32 = 192_000;
const AAC_FRAMES: usize = super::aac::FRAMES;
// Video's clock, RTP's own.
const VIDEO_CLOCK: u32 = 90_000;
const VIDEO_TRACK: u32 = 1;
const AUDIO_TRACK: u32 = 2;
// Units read for the picture's size.
const PEEKED: usize = 16;

// Interleaved stereo in, AAC packets out.
type Encode = fn(&[i16]) -> Result<Vec<Vec<u8>>, String>;

/// Writes `taken` to `path`, whole or not at all.
pub fn write(taken: &Taken, path: &Path) -> Result<(), String> {
    let part = path.with_extension("part");
    let written = write_to(taken, &part, encode_aac).and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if written.is_err() {
        _ = std::fs::remove_file(&part);
    }
    written
}

fn write_to(taken: &Taken, path: &Path, encode: Encode) -> Result<(), String> {
    let first = taken.units.first().ok_or("nothing was recorded")?;
    // A decoder may take a few units before it gives its first picture.
    let mut decoder = VideoDecoder::new()?;
    let (width, height) = taken
        .units
        .iter()
        .take(PEEKED)
        .find_map(|unit| match decoder.decode(&unit.bytes, true) {
            Decoded::Frame(frame) => Some((frame.width, frame.height)),
            Decoded::Held | Decoded::Nothing => None,
        })
        .ok_or("its first picture can't be read")?;
    let sound = encode(&taken.mix())?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let file = BufWriter::new(File::create(path).map_err(|e| e.to_string())?);
    let brand = |b: &[u8; 4]| mp4::FourCC::from(*b);
    let config = Mp4Config { major_brand: brand(b"isom"), minor_version: 512, compatible_brands: vec![brand(b"isom"), brand(b"iso2"), brand(b"avc1"), brand(b"mp41")], timescale: 1000 };
    let failed = |e: mp4::Error| e.to_string();
    let mut mp4 = Mp4Writer::write_start(file, &config).map_err(failed)?;
    let video = MediaConfig::AvcConfig(AvcConfig { width: width as u16, height: height as u16, seq_param_set: taken.sps.clone(), pic_param_set: taken.pps.clone() });
    mp4.add_track(&TrackConfig { track_type: TrackType::Video, timescale: VIDEO_CLOCK, language: "und".into(), media_conf: video }).map_err(failed)?;
    let audio = MediaConfig::AacConfig(AacConfig { bitrate: AAC_BITRATE, profile: AudioObjectType::AacLowComplexity, freq_index: SampleFreqIndex::Freq48000, chan_conf: ChannelConfig::Stereo });
    mp4.add_track(&TrackConfig { track_type: TrackType::Audio, timescale: SAMPLE_RATE, language: "und".into(), media_conf: audio }).map_err(failed)?;

    let clock = |at: std::time::Instant| (at.duration_since(first.at).as_secs_f64() * f64::from(VIDEO_CLOCK)).round() as u64;
    let mut packets = sound.into_iter().enumerate().peekable();
    for (i, unit) in taken.units.iter().enumerate() {
        let start = clock(unit.at);
        let ends = taken.units.get(i + 1).map_or(clock(taken.ends), |next| clock(next.at));
        // The sound up to this picture goes first, so the two are read side by side.
        while let Some((n, packet)) = packets.next_if(|(n, _)| (n * AAC_FRAMES) as u64 * u64::from(VIDEO_CLOCK) <= start * u64::from(SAMPLE_RATE)) {
            mp4.write_sample(AUDIO_TRACK, &aac_sample(n, packet)).map_err(failed)?;
        }
        let sample = Mp4Sample { start_time: start, duration: ends.saturating_sub(start).max(1) as u32, rendering_offset: 0, is_sync: unit.keyframe, bytes: length_prefixed(&unit.bytes).into() };
        mp4.write_sample(VIDEO_TRACK, &sample).map_err(failed)?;
    }
    for (n, packet) in packets {
        mp4.write_sample(AUDIO_TRACK, &aac_sample(n, packet)).map_err(failed)?;
    }
    mp4.write_end().map_err(failed)?;
    use std::io::Write;
    mp4.into_writer().flush().map_err(|e| e.to_string())
}

fn aac_sample(n: usize, packet: Vec<u8>) -> Mp4Sample {
    Mp4Sample { start_time: (n * AAC_FRAMES) as u64, duration: AAC_FRAMES as u32, rendering_offset: 0, is_sync: true, bytes: packet.into() }
}

// MP4's form of a picture: each part after its length, the parameter sets left to the file's header.
fn length_prefixed(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    for nal in nal_units(unit) {
        if nal.first().is_none_or(|h| [SPS, PPS].contains(&(h & 0x1f))) {
            continue;
        }
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    debug_assert!(!nal_units(unit).iter().any(|nal| nal.first().is_some_and(|h| h & 0x1f == IDR)) || !out.is_empty());
    out
}

#[cfg(not(target_os = "macos"))]
fn encode_aac(pcm: &[i16]) -> Result<Vec<Vec<u8>>, String> {
    in_rust(pcm)
}

#[cfg(any(not(target_os = "macos"), test))]
fn in_rust(pcm: &[i16]) -> Result<Vec<Vec<u8>>, String> {
    let mut encoder = super::aac::Encoder::new(SAMPLE_RATE, 2, AAC_BITRATE);
    let samples: Vec<f32> = pcm.iter().map(|s| f32::from(*s) / f32::from(i16::MAX)).collect();
    let mut packets = encoder.push(&samples)?;
    packets.extend(encoder.finish());
    Ok(packets)
}

#[cfg(test)]
mod tests {
    use super::super::{Buffer, Lane};
    use super::*;
    use crate::voice::video::{Content, Picture, VideoEncoder, VideoFrame};
    use std::{sync::Arc, time::{Duration, Instant}};

    #[test]
    fn a_clip_is_an_mp4_that_plays_with_its_sound() {
        let start = Instant::now();
        let mut buffer = Buffer { length: Duration::from_secs(30), ..Default::default() };
        let mut encoder = VideoEncoder::new(30, 1_000_000, Content::Screen).unwrap();
        encoder.force_keyframe();
        for i in 0..60u32 {
            let frame = VideoFrame { width: 320, height: 180, bgra: vec![(i * 4) as u8; 320 * 180 * 4] };
            let at = start + Duration::from_secs_f64(f64::from(i) / 30.);
            if let Some(unit) = encoder.encode_picture(&Picture::from(Arc::new(frame))) {
                buffer.video(&unit, at);
            }
            let tone: Vec<f32> = (0..1600).flat_map(|n| [((i * 1600 + n) as f32 * 0.0576).sin() * 0.5; 2]).collect();
            buffer.sound(Lane::Stream, &tone, at + Duration::from_secs_f64(1. / 30.));
        }
        let path = std::env::temp_dir().join(format!("waffle-clip-{:x}.mp4", rand::random::<u32>()));
        let taken = buffer.taken(start + Duration::from_secs(2)).unwrap();
        // Our own encoder's file first, as Windows writes it, then this system's.
        write_to(&taken, &path, in_rust).unwrap();
        check(&path);
        write(&taken, &path).unwrap();
        check(&path);
        match std::env::var_os("WAFFLE_KEEP_CLIP") {
            Some(to) => std::fs::rename(&path, to).unwrap(),
            None => _ = std::fs::remove_file(&path),
        }
    }

    fn check(path: &Path) {
        let bytes = std::fs::read(path).unwrap();
        let mp4 = mp4::Mp4Reader::read_header(std::io::Cursor::new(&bytes), bytes.len() as u64).unwrap();
        let (video, audio) = (&mp4.tracks()[&VIDEO_TRACK], &mp4.tracks()[&AUDIO_TRACK]);
        assert_eq!((video.width(), video.height()), (320, 180));
        assert!(video.sample_count() > 50, "{}", video.sample_count());
        assert!((video.duration().as_secs_f64() - 2.).abs() < 0.1 && (audio.duration().as_secs_f64() - 2.).abs() < 0.1, "{:?} {:?}", video.duration(), audio.duration());
        let mut track = crate::h264::Track::open(Arc::from(&bytes[..])).unwrap();
        let mut shown = 0;
        track.decode(0, |_, _| { shown += 1; std::ops::ControlFlow::Continue(()) }).unwrap();
        assert!(shown > 50, "the app's own player reads it: {shown}");
    }
}
