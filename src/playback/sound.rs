// A sound track's packets into stereo samples, whatever codec and however many speakers they were made for.
use std::{ffi::c_int, ptr::NonNull};

use symphonia::core::{
    audio::{Channels, SampleBuffer},
    codecs::{
        CODEC_TYPE_FLAC, CODEC_TYPE_MP2, CODEC_TYPE_MP3, CODEC_TYPE_VORBIS, CodecParameters,
        CodecType, DecoderOptions,
    },
    formats::Packet,
};

use super::demux::{Audio, AudioCodec, Pcm};

const OPUS_RATE: u32 = 48_000;
// The longest an Opus packet can be: 120 ms.
const OPUS_FRAMES: usize = 5760;
// A frame that hasn't ended by now never will.
const MAX_CARRIED: usize = 64 << 10;

// How long the frame a packet starts with is.
type Length = fn(&[u8]) -> Option<usize>;

// Where a channel is heard from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Left,
    Right,
    Middle,
    // Behind or beside, by its side.
    BackLeft,
    BackRight,
    Back,
    // The deep bass channel, which stereo mixes leave out.
    Deep,
}

use Role::*;

// WAV's order for so many channels, which nearly every codec's decoder gives.
fn usual(channels: usize) -> &'static [Role] {
    match channels {
        0 | 1 => &[Middle],
        2 => &[Left, Right],
        3 => &[Left, Right, Middle],
        4 => &[Left, Right, BackLeft, BackRight],
        5 => &[Left, Right, Middle, BackLeft, BackRight],
        6 => &[Left, Right, Middle, Deep, BackLeft, BackRight],
        7 => &[Left, Right, Middle, Deep, Back, BackLeft, BackRight],
        _ => &[
            Left, Right, Middle, Deep, BackLeft, BackRight, BackLeft, BackRight,
        ],
    }
}

// Opus keeps Vorbis's order.
fn vorbis(channels: usize) -> &'static [Role] {
    match channels {
        3 => &[Left, Middle, Right],
        5 => &[Left, Middle, Right, BackLeft, BackRight],
        6 => &[Left, Middle, Right, BackLeft, BackRight, Deep],
        7 => &[Left, Middle, Right, BackLeft, BackRight, Back, Deep],
        8 => &[
            Left, Middle, Right, BackLeft, BackRight, BackLeft, BackRight, Deep,
        ],
        other => usual(other),
    }
}

// Interleaved channels down to two, quiet enough that a loud moment on every speaker doesn't clip.
fn stereo(samples: &[f32], roles: &[Role]) -> Vec<f32> {
    match roles {
        [Middle] => return samples.iter().flat_map(|s| [*s; 2]).collect(),
        [Left, Right] => return samples.to_vec(),
        _ => {}
    }
    const FRONT: f32 = 0.6;
    const REST: f32 = FRONT * std::f32::consts::FRAC_1_SQRT_2;
    let gains: Vec<[f32; 2]> = roles
        .iter()
        .map(|role| match role {
            Left => [FRONT, 0.],
            Right => [0., FRONT],
            Middle => [REST; 2],
            BackLeft => [REST, 0.],
            BackRight => [0., REST],
            Back => [REST * std::f32::consts::FRAC_1_SQRT_2; 2],
            Deep => [0.; 2],
        })
        .collect();
    let mix = |frame: &[f32]| {
        let [left, right] = frame
            .iter()
            .zip(&gains)
            .fold([0.; 2], |[l, r], (s, [a, b])| [l + s * a, r + s * b]);
        [left.clamp(-1., 1.), right.clamp(-1., 1.)]
    };
    samples.chunks_exact(roles.len()).flat_map(mix).collect()
}

// Stereo samples, side by side, at the rate the track is in.
#[derive(Debug, Default, PartialEq)]
pub struct Heard {
    pub rate: u32,
    pub samples: Vec<f32>,
}

pub struct SoundDecoder {
    engine: Engine,
    // The start of a frame that carries on in the next packet: AVI and transport streams cut wherever they like.
    carried: Vec<u8>,
    audio: Audio,
}

enum Engine {
    Aac(Box<rusty_aac::AacDecoder>),
    Ac3(Box<filmcraft_ac3::Decoder>),
    Opus(Opus),
    Symphonia(Box<dyn symphonia::core::codecs::Decoder>, CodecType),
    Pcm(Pcm),
}

impl SoundDecoder {
    pub fn new(audio: &Audio) -> Result<Self, String> {
        let engine = match &audio.codec {
            AudioCodec::Aac if audio.setup.len() >= 2 => Engine::Aac(Box::new(
                rusty_aac::AacDecoder::with_config_bytes(&audio.setup)
                    .map_err(|e| e.to_string())?,
            )),
            AudioCodec::Aac => Engine::Aac(Box::new(rusty_aac::AacDecoder::new())),
            AudioCodec::Ac3 => Engine::Ac3(Box::new(filmcraft_ac3::Decoder::new())),
            AudioCodec::Opus => Engine::Opus(Opus::new(audio)?),
            AudioCodec::Mp3 => symphonia_engine(CODEC_TYPE_MP3, None)?,
            AudioCodec::Mp2 => symphonia_engine(CODEC_TYPE_MP2, None)?,
            AudioCodec::Vorbis => symphonia_engine(
                CODEC_TYPE_VORBIS,
                Some(vorbis_headers(&audio.setup).ok_or("damaged Vorbis headers")?),
            )?,
            AudioCodec::Flac => symphonia_engine(
                CODEC_TYPE_FLAC,
                Some(flac_header(&audio.setup).ok_or("damaged FLAC header")?),
            )?,
            AudioCodec::Pcm(pcm) => Engine::Pcm(*pcm),
            AudioCodec::Other(name) => return Err(name.clone()),
        };
        Ok(Self {
            engine,
            carried: Vec::new(),
            audio: audio.clone(),
        })
    }

    // After a jump: nothing carries over.
    pub fn reset(&mut self) {
        self.carried.clear();
        match &mut self.engine {
            Engine::Ac3(decoder) => decoder.reset(),
            Engine::Symphonia(decoder, _) => decoder.reset(),
            Engine::Pcm(_) => {}
            // Cheap to make again, and the set-up worked the first time.
            Engine::Aac(_) | Engine::Opus(_) => {
                if let Ok(fresh) = Self::new(&self.audio) {
                    self.engine = fresh.engine;
                }
            }
        }
    }

    // What a packet holds, or nothing when it's damaged or only starts something.
    pub fn decode(&mut self, data: &[u8]) -> Heard {
        let mut out = Heard::default();
        let length: Option<Length> = match (&self.engine, &self.audio.codec) {
            (Engine::Aac(_), _) if self.audio.setup.len() < 2 => {
                Some(|b| rusty_aac::parse_adts(b).ok().map(|h| h.frame_length))
            }
            (Engine::Ac3(_), _) => {
                Some(|b| filmcraft_ac3::parse_header(b).ok().map(|h| h.frame_bytes))
            }
            (_, AudioCodec::Mp3 | AudioCodec::Mp2) => Some(|b| mpeg(b).map(|(length, _)| length)),
            _ => None,
        };
        let Some(length) = length else {
            self.frame(data, &mut out);
            return out;
        };
        self.carried.extend_from_slice(data);
        let carried = std::mem::take(&mut self.carried);
        let mut rest = carried.as_slice();
        // A header needs seven bytes at most to say how long its frame is.
        while rest.len() >= 7 {
            match length(rest) {
                Some(length) if length > rest.len() => break,
                Some(length) => {
                    self.frame(&rest[..length.max(1)], &mut out);
                    rest = &rest[length.max(1)..];
                }
                None => rest = &rest[1..],
            }
        }
        if rest.len() < MAX_CARRIED {
            self.carried = rest.to_vec();
        }
        out
    }

    fn frame(&mut self, data: &[u8], out: &mut Heard) {
        // Layer III in a track that calls itself layer II, as transport streams' do.
        if let Engine::Symphonia(_, kind) = &self.engine
            && let Some((_, layer)) =
                mpeg(data).filter(|_| matches!(*kind, CODEC_TYPE_MP2 | CODEC_TYPE_MP3))
            && let wanted = if layer == 3 {
                CODEC_TYPE_MP3
            } else {
                CODEC_TYPE_MP2
            }
            && wanted != *kind
            && let Ok(engine) = symphonia_engine(wanted, None)
        {
            self.engine = engine;
        }
        match &mut self.engine {
            Engine::Aac(decoder) => {
                if let Ok(audio) = decoder.decode(data, None) {
                    out.rate = audio.sample_rate;
                    out.samples
                        .extend(stereo(&audio.samples, usual(usize::from(audio.channels))));
                }
            }
            Engine::Ac3(decoder) => {
                let Ok(audio) = decoder.decode(data) else {
                    return;
                };
                if audio.channels.is_empty() {
                    return;
                }
                let mut roles = match audio.header.acmod {
                    1 => vec![Middle],
                    3 => vec![Left, Right, Middle],
                    4 => vec![Left, Right, Back],
                    5 => vec![Left, Right, Middle, Back],
                    6 => vec![Left, Right, BackLeft, BackRight],
                    7 => vec![Left, Right, Middle, BackLeft, BackRight],
                    _ => vec![Left, Right],
                };
                if audio.header.lfeon {
                    let after = roles
                        .iter()
                        .filter(|role| matches!(role, Left | Right | Middle))
                        .count();
                    roles.insert(after, Deep);
                }
                if roles.len() == audio.channels.len() {
                    let frames = audio.channels.iter().map(Vec::len).min().unwrap_or(0);
                    let together: Vec<f32> = (0..frames)
                        .flat_map(|i| audio.channels.iter().map(move |channel| channel[i]))
                        .collect();
                    out.rate = audio.header.sample_rate;
                    out.samples.extend(stereo(&together, &roles));
                }
            }
            Engine::Opus(decoder) => {
                out.rate = OPUS_RATE;
                let channels = decoder.channels;
                if let Some(samples) = decoder.decode(data) {
                    out.samples.extend(stereo(samples, vorbis(channels)));
                }
            }
            Engine::Symphonia(decoder, _) => {
                let Ok(audio) = decoder.decode(&Packet::new_from_slice(0, 0, 0, data)) else {
                    return;
                };
                if audio.frames() == 0 {
                    return;
                }
                let spec = *audio.spec();
                let mut samples = SampleBuffer::<f32>::new(audio.capacity() as u64, spec);
                samples.copy_interleaved_ref(audio);
                out.rate = spec.rate;
                out.samples
                    .extend(stereo(samples.samples(), &speakers(spec.channels)));
            }
            Engine::Pcm(kind) => {
                out.rate = self.audio.rate;
                out.samples.extend(stereo(
                    &plain(data, *kind),
                    usual(usize::from(self.audio.channels)),
                ));
            }
        }
    }
}

fn symphonia_engine(codec: CodecType, setup: Option<Vec<u8>>) -> Result<Engine, String> {
    let mut parameters = CodecParameters::new();
    parameters.for_codec(codec);
    if let Some(setup) = setup {
        parameters.with_extra_data(setup.into_boxed_slice());
    }
    let decoder = symphonia::default::get_codecs()
        .make(&parameters, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;
    Ok(Engine::Symphonia(decoder, codec))
}

fn speakers(channels: Channels) -> Vec<Role> {
    let all = channels.iter().map(|channel| match channel {
        c if c == Channels::FRONT_LEFT => Left,
        c if c == Channels::FRONT_RIGHT => Right,
        c if c == Channels::FRONT_CENTRE => Middle,
        c if c == Channels::LFE1 || c == Channels::LFE2 => Deep,
        c if c == Channels::REAR_LEFT || c == Channels::SIDE_LEFT => BackLeft,
        c if c == Channels::REAR_RIGHT || c == Channels::SIDE_RIGHT => BackRight,
        c if c == Channels::FRONT_LEFT_CENTRE => Left,
        c if c == Channels::FRONT_RIGHT_CENTRE => Right,
        _ => Back,
    });
    match all.collect::<Vec<_>>() {
        // One channel, wherever it says it is, is for both ears.
        one if one.len() == 1 => vec![Middle],
        roles => roles,
    }
}

// An MPEG audio frame's length and layer, from its header.
fn mpeg(data: &[u8]) -> Option<(usize, u8)> {
    let head = u32::from_be_bytes(data.get(..4)?.try_into().ok()?);
    if head >> 21 != 0x7FF {
        return None;
    }
    let (version, layer) = (head >> 19 & 3, 4 - (head >> 17 & 3));
    let (bits, rate, padding) = (
        (head >> 12 & 15) as usize,
        (head >> 10 & 3) as usize,
        head >> 9 & 1,
    );
    if version == 1 || !matches!(layer, 2 | 3) || !(1..15).contains(&bits) || rate == 3 {
        return None;
    }
    const FIRST: [[u32; 14]; 2] = [
        [
            32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
        ],
        [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ],
    ];
    const SECOND: [u32; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let first = version == 3;
    let kbps = if first {
        FIRST[layer as usize - 2][bits - 1]
    } else {
        SECOND[bits - 1]
    };
    let rate = [44_100, 48_000, 32_000][rate]
        >> if first {
            0
        } else if version == 2 {
            1
        } else {
            2
        };
    // Layer III halves its frames at the lower rates.
    let samples = if layer == 3 && !first { 72 } else { 144 };
    Some((
        (samples * kbps * 1000 / rate + padding) as usize,
        layer as u8,
    ))
}

// The first and third of the headers Matroska packs together; the second is comments.
fn vorbis_headers(setup: &[u8]) -> Option<Vec<u8>> {
    let (&2, mut rest) = setup.split_first()? else {
        return None;
    };
    let mut sizes = [0usize; 2];
    for size in &mut sizes {
        loop {
            let (&byte, after) = rest.split_first()?;
            rest = after;
            *size += usize::from(byte);
            if byte < 255 {
                break;
            }
        }
    }
    let third = rest.get(sizes[0] + sizes[1]..)?;
    Some([rest.get(..sizes[0])?, third].concat())
}

// The stream's own block, past Matroska's marker or MP4's block header.
fn flac_header(setup: &[u8]) -> Option<Vec<u8>> {
    let from = if setup.starts_with(b"fLaC") { 8 } else { 4 };
    setup.get(from..from + 34).map(<[u8]>::to_vec)
}

fn plain(data: &[u8], kind: Pcm) -> Vec<f32> {
    let whole = |n: u8, big: bool| {
        data.chunks_exact(usize::from(n)).map(move |bytes| {
            // The biggest bytes first, at the top of 32 bits.
            let mut value = [0; 4];
            for (i, place) in value.iter_mut().enumerate().take(usize::from(n)) {
                *place = if big {
                    bytes[i]
                } else {
                    bytes[usize::from(n) - 1 - i]
                };
            }
            i32::from_be_bytes(value) as f32 / 2_147_483_648.
        })
    };
    match kind {
        Pcm::U8 => data.iter().map(|b| (f32::from(*b) - 128.) / 128.).collect(),
        Pcm::Int(n, big) => whole(n.clamp(1, 8), big).collect(),
        Pcm::Float(8, big) => data.as_chunks::<8>().0.iter().map(|b| if big { f64::from_be_bytes(*b) } else { f64::from_le_bytes(*b) } as f32).collect(),
        Pcm::Float(_, big) => data.as_chunks::<4>().0.iter().map(|b| if big { f32::from_be_bytes(*b) } else { f32::from_le_bytes(*b) }).collect(),
        Pcm::ALaw => data.iter().map(|b| alaw(*b)).collect(),
        Pcm::MuLaw => data.iter().map(|b| mulaw(*b)).collect(),
    }
}

// G.711's two ways to fit speech in a byte.
fn alaw(byte: u8) -> f32 {
    let byte = byte ^ 0x55;
    let (exponent, mantissa) = (byte >> 4 & 7, i32::from(byte & 15));
    let size = if exponent == 0 {
        (mantissa << 4) + 8
    } else {
        ((mantissa << 4) + 0x108) << (exponent - 1)
    };
    (if byte & 0x80 != 0 { size } else { -size }) as f32 / 32_768.
}

fn mulaw(byte: u8) -> f32 {
    let byte = !byte;
    let size = (((i32::from(byte & 15) << 3) + 0x84) << (byte >> 4 & 7)) - 0x84;
    (if byte & 0x80 != 0 { -size } else { size }) as f32 / 32_768.
}

// libopus's decoder for any number of channels, which the `opus` crate stops short of.
struct Opus {
    decoder: NonNull<opusic_sys::OpusMSDecoder>,
    channels: usize,
    samples: Vec<f32>,
}

// SAFETY: the decoder is ours alone, and libopus's may move between threads.
unsafe impl Send for Opus {}

impl Opus {
    fn new(audio: &Audio) -> Result<Self, String> {
        // Matroska keeps Ogg's header whole; MP4's lacks the first eight bytes.
        let head = audio
            .setup
            .strip_prefix(b"OpusHead")
            .unwrap_or(&audio.setup);
        let channels = head
            .get(1)
            .copied()
            .unwrap_or(audio.channels.min(255) as u8)
            .max(1);
        let family = head.get(10).copied().unwrap_or(0);
        let (streams, coupled, mapping) = match head.get(11..13 + usize::from(channels)) {
            Some(table) if family != 0 => (table[0], table[1], table[2..].to_vec()),
            _ if channels <= 2 => (1, channels - 1, vec![0, 1]),
            _ => return Err("damaged Opus header".into()),
        };
        if channels > 8 {
            return Err("Opus with more than eight channels".into());
        }
        let mut error: c_int = 0;
        // SAFETY: `mapping` has an entry for every channel, and the call checks the numbers against each other.
        let decoder = unsafe {
            opusic_sys::opus_multistream_decoder_create(
                OPUS_RATE as i32,
                c_int::from(channels),
                c_int::from(streams),
                c_int::from(coupled),
                mapping.as_ptr(),
                &mut error,
            )
        };
        let decoder = NonNull::new(decoder)
            .filter(|_| error == 0)
            .ok_or_else(|| format!("no Opus decoder ({error})"))?;
        Ok(Self {
            decoder,
            channels: usize::from(channels),
            samples: vec![0.; OPUS_FRAMES * usize::from(channels)],
        })
    }

    fn decode(&mut self, data: &[u8]) -> Option<&[f32]> {
        let length = i32::try_from(data.len())
            .ok()
            .filter(|length| *length > 0)?;
        // SAFETY: `samples` holds the longest packet for every channel.
        let frames = unsafe {
            opusic_sys::opus_multistream_decode_float(
                self.decoder.as_ptr(),
                data.as_ptr(),
                length,
                self.samples.as_mut_ptr(),
                OPUS_FRAMES as c_int,
                0,
            )
        };
        self.samples
            .get(..usize::try_from(frames).ok()? * self.channels)
    }
}

impl Drop for Opus {
    fn drop(&mut self) {
        // SAFETY: made by `create`, and freed once.
        unsafe { opusic_sys::opus_multistream_decoder_destroy(self.decoder.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_speakers_come_down_to_two() {
        assert_eq!(stereo(&[0.5, -0.5], &[Middle]), [0.5, 0.5, -0.5, -0.5]);
        assert_eq!(stereo(&[0.1, 0.2], &[Left, Right]), [0.1, 0.2]);
        // Left alone is only heard on the left, bass isn't heard, and everything at once doesn't clip past one.
        assert_eq!(stereo(&[1., 0., 0., 0., 0., 0.], usual(6)), [0.6, 0.]);
        assert_eq!(stereo(&[0., 0., 0., 1., 0., 0.], usual(6)), [0., 0.]);
        assert_eq!(stereo(&[1.; 6], usual(6)), [1., 1.]);
        assert_eq!(
            stereo(&[0., 1., 0., 0., 0., 0.], vorbis(6))[0],
            stereo(&[0., 0., 1., 0., 0., 0.], usual(6))[0]
        );
    }

    #[test]
    fn plain_samples_scale_alike_whatever_their_size() {
        assert_eq!(
            plain(&[0x00, 0x40, 0x00, 0xC0], Pcm::Int(2, false)),
            [0.5, -0.5]
        );
        assert_eq!(plain(&[0x40, 0, 0], Pcm::Int(3, true)), [0.5]);
        assert_eq!(plain(&0.25f32.to_le_bytes(), Pcm::Float(4, false)), [0.25]);
        assert_eq!(plain(&[128, 192], Pcm::U8), [0., 0.5]);
        assert_eq!(
            plain(&[1, 2, 3], Pcm::Int(2, false)).len(),
            1,
            "a cut-off sample is left out"
        );
        assert!(mulaw(0xFF).abs() < 0.001 && mulaw(0x80) > 0.9 && mulaw(0) < -0.9);
        assert!(alaw(0xD5).abs() < 0.001 && alaw(0xAA) > 0.9 && alaw(0x2A) < -0.9);
    }

    #[test]
    fn mpeg_frames_know_their_length() {
        // Layer III, 128 kbit/s, 44.1 kHz, without and with padding.
        assert_eq!(mpeg(&[0xFF, 0xFB, 0x90, 0]), Some((417, 3)));
        assert_eq!(mpeg(&[0xFF, 0xFB, 0x92, 0]), Some((418, 3)));
        assert_eq!(
            mpeg(&[0xFF, 0xFD, 0xA4, 0]),
            Some((576, 2)),
            "layer II, 192 kbit/s, 48 kHz"
        );
        assert_eq!(mpeg(&[0xFF, 0xFF, 0xFF, 0]), None);
        assert_eq!(mpeg(b"ID3"), None);
    }

    #[test]
    fn vorbis_headers_come_unpacked() {
        assert_eq!(
            vorbis_headers(&[2, 2, 1, 9, 8, 7, 5, 5]),
            Some(vec![9, 8, 5, 5])
        );
        assert_eq!(vorbis_headers(&[2, 200, 1, 9]), None);
        assert_eq!(vorbis_headers(&[]), None);
    }

    #[test]
    fn unknown_codecs_say_their_name() {
        let audio = Audio {
            codec: AudioCodec::Other("DTS".into()),
            rate: 48_000,
            channels: 6,
            setup: Vec::new(),
        };
        assert_eq!(SoundDecoder::new(&audio).err(), Some("DTS".into()));
    }
}
