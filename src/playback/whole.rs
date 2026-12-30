// A video file read as fast as it decodes and shown to nobody: for making another file of it, or a picture of a moment
// in it. Times here count from the file's own start.
use std::{ops::ControlFlow, path::Path, sync::Arc};

use image::RgbaImage;

use super::{
    decoder::{self, Decoder, Picture, Stream},
    demux::{self, Demuxer, Kind, Micros, Packet, SECOND, Track},
    engine::{MAX_ERRORS, MAX_SILENT, RUN_UP, picture_stream},
    pixels::Shape,
    sound::SoundDecoder,
    source::Source,
    tracks,
};
use crate::voice::Resampler;

/// The rate `Whole::sound` gives samples at.
pub const SOUND_RATE: u32 = 48_000;
// Pictures looked at to tell how many there are a second.
const PACED_BY: usize = 60;
// What a file with a single picture counts as.
const USUAL_PACE: f64 = 30.;
// Sound further than this from where its time says it goes is put there; nearer is a clock's rounding.
const SLIP: i64 = SOUND_RATE as i64 / 20;

pub struct Whole {
    demuxer: Box<dyn Demuxer>,
    // lint-allow(unbounded-growth): the file's own tracks, read once as it opens and dropped with it
    tracks: Vec<Track>,
    video: usize,
    stream: Stream,
    decoder: Box<dyn Decoder>,
    hardware: bool,
    start: Micros,
    about: About,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct About {
    // As it's shown: turned upright, its pixels square.
    pub width: u32,
    pub height: u32,
    pub secs: f64,
    pub fps: f64,
    // Bits a second of the whole file.
    pub bps: u32,
}

impl Whole {
    // Blocking, as is everything here: call off the UI thread.
    pub fn open(path: &Path) -> Result<Self, String> {
        let source = Source::file(path).map_err(|e| e.to_string())?;
        let bytes = source.len();
        let mut demuxer = demux::open(source, Arc::default()).map_err(|e| e.to_string())?;
        let info = demuxer.info().clone();
        let (video, stream) = picture_stream(demuxer.as_mut()).map_err(|e| e.sentence())?;
        if stream.video.too_large() {
            return Err("its picture is too large".into());
        }
        let secs = (info.end - info.start) as f64 / SECOND as f64;
        if secs <= 0. {
            return Err("its length can't be read".into());
        }
        // VideoToolbox's pictures can only be drawn at their own size.
        let opened = if cfg!(target_os = "macos") { decoder::software(&stream).map(|decoder| (decoder, false)) } else { decoder::open(&stream) };
        let (decoder, hardware) = opened.map_err(|codec| format!("{codec} can't be read"))?;
        let (width, height) = shown(&stream);
        let about = About {
            width,
            height,
            secs,
            fps: pace(demuxer.as_mut(), info.start),
            bps: (bytes as f64 * 8. / secs) as u32,
        };
        Ok(Self { demuxer, tracks: info.tracks, video, stream, decoder, hardware, start: info.start, about })
    }

    pub fn about(&self) -> About {
        self.about
    }

    /// The picture on screen at `at`, drawn `width` by `height`.
    pub fn picture(&mut self, at: Micros, (width, height): (u32, u32)) -> Option<RgbaImage> {
        let mut found = None;
        self.pictures((at, Micros::MAX), (width, height), &mut |_, picture| {
            found = Some(picture);
            Ok(ControlFlow::Break(()))
        })
        .ok()?;
        found
    }

    /// Gives `each` the pictures shown between two times, upright, `width` by `height` and in BGRA, with how long after
    /// the first time each comes. The first is whatever was on screen then, so it comes at zero.
    pub fn pictures(&mut self, (from, to): (Micros, Micros), size: (u32, u32), each: &mut dyn FnMut(Micros, RgbaImage) -> Result<ControlFlow<()>, String>) -> Result<(), String> {
        let (from, to) = (self.start + from, self.start.saturating_add(to));
        let mut given = None;
        loop {
            match self.run(from, to, size, &mut given, each) {
                Err(Stop::Decoder(why)) if self.hardware => {
                    // Taken up by the one in software, from the picture after the last one given.
                    eprintln!("video: {why}");
                    self.decoder = decoder::software(&self.stream).map_err(|codec| format!("{codec} can't be read"))?;
                    self.hardware = false;
                }
                Err(Stop::Decoder(why) | Stop::Other(why)) => return Err(why),
                Ok(()) if given.is_none() => return Err("no pictures come out of it".into()),
                Ok(()) => return Ok(()),
            }
        }
    }

    fn run(&mut self, from: Micros, to: Micros, size: (u32, u32), given: &mut Option<Micros>, each: &mut dyn FnMut(Micros, RgbaImage) -> Result<ControlFlow<()>, String>) -> Result<(), Stop> {
        let wanted: Vec<bool> = (0..self.tracks.len()).map(|i| i == self.video).collect();
        self.demuxer.want(&wanted);
        self.decoder.reset().map_err(Stop::Decoder)?;
        self.demuxer.seek(from).map_err(|e| Stop::Other(e.to_string()))?;
        let turned = self.stream.video.rotation % 180 == 90;
        let shape = Shape { width: if turned { size.1 } else { size.0 }, height: if turned { size.0 } else { size.1 }, rotation: self.stream.video.rotation };
        let stream = &self.stream;
        let mut give = |picture: &Picture| {
            let at = (picture.pts - from).max(0);
            if given.is_some_and(|last| at <= last) {
                return Ok(ControlFlow::Continue(()));
            }
            let Some(image) = picture.image.draw_as(&stream.video, shape).and_then(|bgra| RgbaImage::from_raw(size.0, size.1, bgra)) else {
                return Ok(ControlFlow::Continue(()));
            };
            *given = Some(at);
            each(at, image).map_err(Stop::Other)
        };
        let (mut key, mut before, mut out) = (None::<Micros>, None::<Picture>, Vec::new());
        let (mut silent, mut errors) = (0, 0);
        loop {
            let packet = self.demuxer.next().map_err(|e| Stop::Other(e.to_string()))?;
            let ended = packet.is_none();
            match packet {
                Some(packet) => {
                    // Pictures shown before the keyframe it starts at lean on ones never read.
                    match key {
                        None if !packet.key => continue,
                        None => key = Some(packet.pts),
                        Some(key) if packet.pts < key && !stream.video.stored_order => continue,
                        Some(_) => {}
                    }
                    let decoded = self.decoder.decode(&packet, &mut out);
                    silent = if out.is_empty() { silent + 1 } else { 0 };
                    if let Err(why) = decoded {
                        errors += 1;
                        if self.hardware || errors > MAX_ERRORS {
                            return Err(Stop::Decoder(why));
                        }
                    } else if self.hardware && silent > MAX_SILENT {
                        return Err(Stop::Decoder("no pictures come out of it".into()));
                    }
                }
                None => self.decoder.finish(&mut out),
            }
            for picture in out.drain(..) {
                if picture.pts < from {
                    before = Some(picture);
                    continue;
                }
                if let Some(before) = before.take().filter(|_| picture.pts > from)
                    && give(&before)?.is_break()
                {
                    return Ok(());
                }
                if picture.pts >= to || give(&picture)?.is_break() {
                    return Ok(());
                }
            }
            if ended {
                // Its last picture stays up past its own time.
                if let Some(before) = before {
                    _ = give(&before)?;
                }
                return Ok(());
            }
        }
    }

    /// Gives `each` the sound between two times as interleaved stereo at `SOUND_RATE`, in order and without gaps.
    /// Nothing for a file without sound that can be read.
    pub fn sound(&mut self, (from, to): (Micros, Micros), each: &mut dyn FnMut(&[f32]) -> Result<(), String>) -> Result<(), String> {
        let Some(track) = tracks::choose(&self.tracks).audio else { return Ok(()) };
        let Kind::Audio(audio) = &self.tracks[track].kind else { return Ok(()) };
        let mut decoder = SoundDecoder::new(audio)?;
        let wanted: Vec<bool> = (0..self.tracks.len()).map(|i| i == track).collect();
        self.demuxer.want(&wanted);
        let (from, to) = (self.start + from, self.start + to);
        self.demuxer.seek((from - RUN_UP).max(self.start)).map_err(|e| e.to_string())?;
        let samples = |time: Micros| time * i64::from(SOUND_RATE) / SECOND;
        let (mut given, length) = (0i64, samples(to - from));
        let mut resampler: Option<(u32, Resampler)> = None;
        while given < length
            && let Some(packet) = self.demuxer.next().map_err(|e| e.to_string())?
        {
            if packet.pts + packet.lasts.max(SECOND / 10) < from - RUN_UP {
                continue;
            }
            let Packet { pts, data, .. } = packet;
            let heard = decoder.decode(&data);
            if heard.samples.is_empty() {
                continue;
            }
            if resampler.as_ref().is_none_or(|(rate, _)| *rate != heard.rate) {
                resampler = Some((heard.rate, Resampler::new(heard.rate, SOUND_RATE)));
            }
            let Some((_, resampler)) = &mut resampler else { continue };
            let mut stereo = resampler.process(&heard.samples);
            let ahead = samples(pts - from) - given;
            if ahead > SLIP {
                each(&vec![0.; (ahead.min(length - given) * 2) as usize])?;
                given += ahead.min(length - given);
            } else if ahead < -SLIP || (given == 0 && ahead < 0) {
                stereo.drain(..((-ahead * 2) as usize).min(stereo.len()));
            }
            stereo.truncate(((length - given) * 2) as usize);
            given += stereo.len() as i64 / 2;
            if !stereo.is_empty() {
                each(&stereo)?;
            }
        }
        Ok(())
    }
}

enum Stop {
    // The decoder's own trouble, which another may not have.
    Decoder(String),
    Other(String),
}

// The size it's shown at, with nothing scaled down.
fn shown(stream: &Stream) -> (u32, u32) {
    let video = &stream.video;
    let (across, down) = (f64::from(video.pixel.0.max(1)), f64::from(video.pixel.1.max(1)));
    let width = (f64::from(video.width) * (across / down).max(1.)).round() as u32;
    let height = (f64::from(video.height) * (down / across).max(1.)).round() as u32;
    if video.rotation % 180 == 90 { (height, width) } else { (width, height) }
}

// Pictures a second at the start, which is all a file as a whole is asked to say.
fn pace(demuxer: &mut dyn Demuxer, start: Micros) -> f64 {
    let mut times = Vec::new();
    if demuxer.seek(start).is_ok() {
        while times.len() < PACED_BY
            && let Ok(Some(packet)) = demuxer.next()
        {
            times.push(packet.pts);
        }
    }
    // Pictures are stored ahead of ones shown before them, so the latest few have gaps still to be filled.
    times.sort_unstable();
    times.truncate(times.len() - times.len() / 4);
    match times[..] {
        [first, .., last] if last > first => (times.len() - 1) as f64 * SECOND as f64 / (last - first) as f64,
        _ => USUAL_PACE,
    }
}
