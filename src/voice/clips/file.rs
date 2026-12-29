// A clip as an MP4: the pictures go in as they were encoded, and the mixed sound as AAC from the system's encoder.
// GAP: macOS only. Windows needs the same AAC from Media Foundation's encoder; until then Clips isn't offered there.
use std::{ffi::c_void, fs::File, io::BufWriter, path::Path, ptr::NonNull};

use mp4::{AacConfig, AudioObjectType, AvcConfig, ChannelConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType};
use objc2_audio_toolbox::{AudioConverterDispose, AudioConverterFillComplexBuffer, AudioConverterNew, AudioConverterRef, AudioConverterSetProperty, kAudioConverterEncodeBitRate};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioStreamPacketDescription, kAudioFormatLinearPCM, kAudioFormatMPEG4AAC, kLinearPCMFormatFlagIsPacked, kLinearPCMFormatFlagIsSignedInteger};

use super::{IDR, PPS, SPS, Taken, nal_units};
use crate::voice::{audio::SAMPLE_RATE, video::{Decoded, VideoDecoder}};

const AAC_BITRATE: u32 = 192_000;
const AAC_FRAMES: usize = 1024;
// The encoder's lead-in, in packets: silence it puts before the first sample. The 64 samples left over are 1 ms.
const AAC_LEAD: usize = 2;
const PACKET_BYTES: usize = 1536;
// Video's clock, RTP's own.
const VIDEO_CLOCK: u32 = 90_000;
const VIDEO_TRACK: u32 = 1;
const AUDIO_TRACK: u32 = 2;

/// Writes `taken` to `path`, whole or not at all.
pub fn write(taken: &Taken, path: &Path) -> Result<(), String> {
    let part = path.with_extension("part");
    let written = write_to(taken, &part).and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if written.is_err() {
        _ = std::fs::remove_file(&part);
    }
    written
}

fn write_to(taken: &Taken, path: &Path) -> Result<(), String> {
    let first = taken.units.first().ok_or("nothing was recorded")?;
    let (width, height) = match VideoDecoder::new().map(|mut decoder| decoder.decode(&first.bytes, true)) {
        Ok(Decoded::Frame(frame)) => (frame.width, frame.height),
        _ => return Err("its first picture can't be read".into()),
    };
    let sound = encode_aac(&taken.mix())?;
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

struct Converter(AudioConverterRef);

impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: made by `AudioConverterNew` and disposed of once, here.
        unsafe { AudioConverterDispose(self.0) };
    }
}

// What the converter reads from: the samples, and how many of them it has had.
struct Source<'a> {
    pcm: &'a [i16],
    at: usize,
}

unsafe extern "C-unwind" fn feed(_: AudioConverterRef, frames: NonNull<u32>, data: NonNull<AudioBufferList>, _: *mut *mut AudioStreamPacketDescription, source: *mut c_void) -> i32 {
    // SAFETY: the converter calls this only inside `AudioConverterFillComplexBuffer`, with the `Source` handed to it
    // there and a list of one buffer; the samples outlive the call.
    unsafe {
        let source = &mut *source.cast::<Source>();
        let left = (source.pcm.len() - source.at) / 2;
        let given = left.min(frames.read() as usize);
        let buffer = &mut (*data.as_ptr()).mBuffers[0];
        buffer.mNumberChannels = 2;
        buffer.mDataByteSize = (given * 4) as u32;
        buffer.mData = source.pcm.as_ptr().add(source.at).cast_mut().cast();
        source.at += given * 2;
        // None given ends the stream.
        frames.write(given as u32);
    }
    0
}

fn encode_aac(pcm: &[i16]) -> Result<Vec<Vec<u8>>, String> {
    let mut from = AudioStreamBasicDescription {
        mSampleRate: f64::from(SAMPLE_RATE),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked,
        mBytesPerPacket: 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4,
        mChannelsPerFrame: 2,
        mBitsPerChannel: 16,
        mReserved: 0,
    };
    let mut to = AudioStreamBasicDescription {
        mSampleRate: f64::from(SAMPLE_RATE),
        mFormatID: kAudioFormatMPEG4AAC,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: AAC_FRAMES as u32,
        mBytesPerFrame: 0,
        mChannelsPerFrame: 2,
        mBitsPerChannel: 0,
        mReserved: 0,
    };
    let mut made: AudioConverterRef = std::ptr::null_mut();
    // SAFETY: the pointers live for the call.
    let status = unsafe { AudioConverterNew(NonNull::from(&mut from), NonNull::from(&mut to), NonNull::from(&mut made)) };
    if status != 0 {
        return Err(format!("no AAC encoder ({status})"));
    }
    let converter = Converter(made);
    let mut bitrate = AAC_BITRATE;
    // SAFETY: the property takes a u32. A refusal leaves the encoder's own rate, which is fine too.
    unsafe { AudioConverterSetProperty(converter.0, kAudioConverterEncodeBitRate, size_of::<u32>() as u32, NonNull::from(&mut bitrate).cast()) };
    let mut source = Source { pcm, at: 0 };
    let mut packets = Vec::with_capacity(pcm.len() / 2 / AAC_FRAMES + AAC_LEAD);
    let mut bytes = [0u8; PACKET_BYTES];
    loop {
        let mut wanted = 1u32;
        let mut described = AudioStreamPacketDescription { mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: 0 };
        let mut list = AudioBufferList { mNumberBuffers: 1, mBuffers: [AudioBuffer { mNumberChannels: 2, mDataByteSize: PACKET_BYTES as u32, mData: bytes.as_mut_ptr().cast() }] };
        // SAFETY: `source`, `bytes` and the rest outlive the call, which fills at most the one packet asked for.
        let status = unsafe { AudioConverterFillComplexBuffer(converter.0, Some(feed), (&raw mut source).cast(), NonNull::from(&mut wanted), NonNull::from(&mut list), &raw mut described) };
        if status != 0 {
            return Err(format!("the sound couldn't be encoded ({status})"));
        }
        if wanted == 0 {
            break;
        }
        packets.push(bytes[..described.mDataByteSize as usize].to_vec());
    }
    packets.drain(..AAC_LEAD.min(packets.len()));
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
        write(&taken, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mp4 = mp4::Mp4Reader::read_header(std::io::Cursor::new(&bytes), bytes.len() as u64).unwrap();
        let (video, audio) = (&mp4.tracks()[&VIDEO_TRACK], &mp4.tracks()[&AUDIO_TRACK]);
        assert_eq!((video.width(), video.height()), (320, 180));
        assert!(video.sample_count() > 50, "{}", video.sample_count());
        assert!((video.duration().as_secs_f64() - 2.).abs() < 0.1 && (audio.duration().as_secs_f64() - 2.).abs() < 0.1, "{:?} {:?}", video.duration(), audio.duration());
        let mut track = crate::h264::Track::open(Arc::from(&bytes[..])).unwrap();
        let mut shown = 0;
        track.decode(0, |_, _| { shown += 1; std::ops::ControlFlow::Continue(()) }).unwrap();
        assert!(shown > 50, "the app's own player reads it: {shown}");
        match std::env::var_os("WAFFLE_KEEP_CLIP") {
            Some(to) => std::fs::rename(&path, to).unwrap(),
            None => _ = std::fs::remove_file(&path),
        }
    }
}
