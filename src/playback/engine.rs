// The thread behind a playing video: reads the file a little ahead of the clock, decodes its picture and sound, and
// goes where it's told to.
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use image::RgbaImage;
use rodio::mixer::Mixer;

use super::{
    decoder::{self, Decoder, Picture, Stream},
    demux::{self, Demuxer, Kind, Micros, Packet, SECOND, Track, VideoCodec},
    sound::SoundDecoder,
    source::{Fault, Source},
    speaker::{Feed, Speaker},
    subtitles::{self, Cue, Cues},
    tracks::{self, Chosen},
};

// Pictures drawn ahead of the clock: up to so many, and so many bytes of them once there are a few.
const AHEAD: usize = 8;
const AHEAD_BYTES: usize = 36 << 20;
const AHEAD_LEAST: usize = 3;
const SOUND_AHEAD: Micros = SECOND / 2;
// Packets read but not decoded yet, where picture and sound sit far apart in the file.
const MAX_HELD: usize = 64 << 20;
// Sound this far before a jump's target is decoded too, for the codecs that need a run-up.
pub const RUN_UP: Micros = SECOND / 5;
// A subtitle that doesn't say how long it lasts.
const CUE_LASTS: Micros = 4 * SECOND;
// Pictures this late aren't drawn, but one still is every so often.
const LATE: Micros = SECOND / 8;
const AT_LEAST_EVERY: Duration = Duration::from_millis(250);
// Sound that ought to be ready before a jump counts as landed.
const SOUND_READY: Micros = SECOND / 10;
// Pictures reaching this far past the clock without any sound: there's none here.
const SOUNDLESS: Micros = 3 * SECOND;
// Sound packets in a row that gave nothing.
const MAX_UNHEARD: usize = 30;
// How far in to look for the first keyframe.
const FIRST_PACKETS: usize = 5000;
pub const MAX_ERRORS: usize = 60;
// Packets a decoder may take without a picture before it's thought broken.
pub const MAX_SILENT: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    // Nothing here plays this codec.
    Codec(String),
    // Not a kind of file that's read here, or too damaged to be.
    File(String),
    Other(String),
}

impl Failure {
    // What's wrong, for the one who pressed Play.
    pub fn sentence(&self) -> String {
        match self {
            Self::Codec(name) => format!("It needs {name}, which Waffle can't play."),
            Self::File(what) => format!("Waffle can't read {what}."),
            Self::Other(why) => format!("It didn't load: {why}."),
        }
    }

    // Worth another try: the next one won't end the same way for sure.
    pub fn may_pass(&self) -> bool {
        matches!(self, Self::Other(_))
    }
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Bad(what) if what.ends_with("files") || what.starts_with("this") => {
                Self::File(what)
            }
            Fault::Bad(what) if what.starts_with("damaged") => {
                Self::File("this file, which is damaged".into())
            }
            Fault::End => Self::File("this file, which is cut short".into()),
            other => Self::Other(other.to_string()),
        }
    }
}

pub struct Drawn {
    pub pts: Micros,
    pub image: RgbaImage,
}

// What the window and the thread share.
pub struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    // Set with a command, to get the thread out of a read it's waiting on.
    interrupt: Arc<AtomicBool>,
}

pub struct State {
    pub drawn: VecDeque<Drawn>,
    pub clock: Clock,
    pub speaker: Option<Arc<Speaker>>,
    pub cues: Vec<Cues>,
    pub playing: bool,
    // The picture a jump goes to is ready; until then the clock waits.
    pub landed: bool,
    // The next picture is a jump's, to be shown whatever its time.
    pub fresh: bool,
    // Every picture has been drawn.
    pub over: bool,
    pub failed: Option<Failure>,
    pub volume: f32,
    pub audio: Option<usize>,
    jump: Option<Micros>,
    quit: bool,
}

impl State {
    fn wait_at(&mut self, at: Micros) {
        (self.landed, self.fresh, self.over) = (false, true, false);
        self.drawn.clear();
        let now = Instant::now();
        self.clock.run(false, now);
        self.clock.set(at, now);
        if let Some(speaker) = &self.speaker {
            speaker.play(false);
            speaker.restart(at);
        }
    }

    pub fn run(&mut self) {
        let on = self.playing && self.landed;
        self.clock.run(on, Instant::now());
        if let Some(speaker) = &self.speaker {
            speaker.play(on);
        }
    }
}

// The media's time, running or waiting.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    base: Micros,
    since: Option<Instant>,
}

impl Clock {
    pub fn at(&self, now: Instant) -> Micros {
        self.base
            + self.since.map_or(0, |since| {
                now.saturating_duration_since(since).as_micros() as Micros
            })
    }

    pub fn run(&mut self, on: bool, now: Instant) {
        if on != self.since.is_some() {
            self.base = self.at(now);
            self.since = on.then_some(now);
        }
    }

    pub fn set(&mut self, at: Micros, now: Instant) {
        self.base = at;
        self.since = self.since.map(|_| now);
    }

    // Follows the speakers, whose position moves in steps: small differences are taken up a little at a time, so
    // pictures keep an even pace.
    pub fn follow(&mut self, heard: Micros, now: Instant) {
        let off = heard - self.at(now);
        self.set(
            if off.abs() > SECOND / 20 {
                heard
            } else {
                self.at(now) + off / 10
            },
            now,
        );
    }
}

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Tells the thread something changed that it may be waiting for.
    pub fn nudge(&self) {
        self.wake.notify_all();
    }

    pub fn jump(&self, to: Micros) {
        let mut state = self.lock();
        state.jump = Some(to);
        state.wait_at(to);
        self.interrupt.store(true, Ordering::Relaxed);
        drop(state);
        self.nudge();
    }

    pub fn quit(&self) {
        let mut state = self.lock();
        state.quit = true;
        if let Some(speaker) = state.speaker.take() {
            speaker.close();
        }
        self.interrupt.store(true, Ordering::Relaxed);
        drop(state);
        self.nudge();
    }
}

pub struct Opened {
    pub shared: Arc<Shared>,
    // lint-allow(unbounded-growth): set once when the file opens; its demuxer caps how many
    pub tracks: Vec<Track>,
    pub chosen: Chosen,
    pub start: Micros,
    pub end: Micros,
}

pub struct Engine {
    demuxer: Box<dyn Demuxer>,
    stream: Stream,
    decoder: Box<dyn Decoder>,
    hardware: bool,
    // How often the machine's own decoder has been started over.
    retried: usize,
    video: usize,
    sound: Option<(usize, SoundDecoder)>,
    // lint-allow(unbounded-growth): set once when the file opens; its demuxer caps how many
    tracks: Vec<Track>,
    mixer: Option<Mixer>,
    shared: Arc<Shared>,
    pictures: VecDeque<Packet>,
    sounds: VecDeque<Packet>,
    held: usize,
    // The file has nothing more to read.
    drained: bool,
    finished: bool,
    // Where the last jump went, until its picture is ready, and the latest picture before it.
    target: Option<Micros>,
    before: Option<Picture>,
    // The keyframe decoding started from: pictures shown before it lean on ones never read.
    from: Option<Micros>,
    needs_key: bool,
    errors: usize,
    silent: usize,
    unheard: usize,
    ever: bool,
    drew_at: Instant,
}

// Opens a file, picks its tracks and starts its thread. Blocking: call off the UI thread.
pub fn open(source: Arc<Source>, mixer: Option<Mixer>) -> Result<Opened, Failure> {
    let interrupt = Arc::new(AtomicBool::new(false));
    let mut demuxer = demux::open(source.clone(), interrupt.clone())?;
    let info = demuxer.info().clone();
    let (video, stream) = picture_stream(demuxer.as_mut())?;
    if stream.video.too_large() {
        return Err(Failure::File(
            "this file, whose picture is too large".into(),
        ));
    }
    let (decoder, hardware) = decoder::open(&stream).map_err(Failure::Codec)?;
    let chosen = tracks::choose(&info.tracks);
    source.read_ahead(true);
    let state = State {
        drawn: VecDeque::new(),
        clock: Clock {
            base: info.start,
            since: None,
        },
        speaker: None,
        cues: info.tracks.iter().map(|_| Cues::default()).collect(),
        playing: false,
        landed: false,
        fresh: true,
        over: false,
        failed: None,
        volume: 1.,
        audio: chosen.audio,
        jump: Some(info.start),
        quit: false,
    };
    let shared = Arc::new(Shared {
        state: Mutex::new(state),
        wake: Condvar::new(),
        interrupt,
    });
    let engine = Engine {
        demuxer,
        stream,
        decoder,
        hardware,
        retried: 0,
        video,
        sound: None,
        tracks: info.tracks.clone(),
        mixer,
        shared: shared.clone(),
        pictures: VecDeque::new(),
        sounds: VecDeque::new(),
        held: 0,
        drained: false,
        finished: false,
        target: None,
        before: None,
        from: None,
        needs_key: true,
        errors: 0,
        silent: 0,
        unheard: 0,
        ever: false,
        drew_at: Instant::now(),
    };
    let watched = shared.clone();
    let run = move || {
        // A file no decoder was ready for ends this video, with a word about it, and nothing else.
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.run()));
        if ran.is_err() {
            watched
                .lock()
                .failed
                .get_or_insert(Failure::File("this file, which is damaged".into()));
        }
    };
    std::thread::Builder::new()
        .name("video-decode".into())
        .spawn(run)
        .map_err(|e| Failure::Other(e.to_string()))?;
    Ok(Opened {
        shared,
        tracks: info.tracks,
        chosen,
        start: info.start,
        end: info.end,
    })
}

// The first picture alone, for a poster.
pub fn still(source: Arc<Source>) -> Option<RgbaImage> {
    let mut demuxer = demux::open(source, Arc::default()).ok()?;
    let (video, stream) = picture_stream(demuxer.as_mut()).ok()?;
    if stream.video.too_large() {
        return None;
    }
    let mut decoder = decoder::open(&stream).ok()?.0;
    demuxer.seek(demuxer.info().start).ok()?;
    let mut out = Vec::new();
    for _ in 0..MAX_SILENT {
        let packet = demuxer.next().ok()??;
        if packet.track != video || !packet.key {
            continue;
        }
        decoder.decode(&packet, &mut out).ok()?;
        decoder.finish(&mut out);
        if let Some(picture) = out.first() {
            return draw(picture, &stream);
        }
    }
    None
}

fn draw(picture: &Picture, stream: &Stream) -> Option<RgbaImage> {
    let (bgra, width, height) = picture.image.draw(&stream.video)?;
    RgbaImage::from_raw(width, height, bgra)
}

// The video track and how its packets go together, from its first keyframe. Leaves the demuxer wanting only it.
pub fn picture_stream(demuxer: &mut dyn Demuxer) -> Result<(usize, Stream), Failure> {
    let tracks = &demuxer.info().tracks;
    let pictures = tracks
        .iter()
        .enumerate()
        .filter_map(|(i, track)| match &track.kind {
            Kind::Video(video) => Some((i, video.clone())),
            _ => None,
        });
    // Cover art is a video track of one JPEG; anything else is likelier to be the video.
    let mut pictures: Vec<_> = pictures.collect();
    pictures.sort_by_key(|(_, video)| video.codec == VideoCodec::Mjpeg);
    let Some((index, video)) = pictures.into_iter().next() else {
        return Err(Failure::File(
            "this file, which has no picture in it".into(),
        ));
    };
    let wanted: Vec<bool> = (0..tracks.len()).map(|i| i == index).collect();
    demuxer.want(&wanted);
    demuxer.seek(demuxer.info().start)?;
    let mut first = None;
    for _ in 0..FIRST_PACKETS {
        let Some(packet) = demuxer.next()? else { break };
        if packet.key {
            first = Some(packet.data);
            break;
        }
    }
    let stream = Stream::new(video, first.as_deref());
    if first.is_none() {
        return Err(Failure::File(
            "this file, which has no picture in it".into(),
        ));
    }
    Ok((index, stream))
}

impl Engine {
    fn run(mut self) {
        loop {
            let jump = {
                let mut state = self.shared.lock();
                if state.quit || state.failed.is_some() {
                    return;
                }
                let jump = state.jump.take();
                if jump.is_some() {
                    self.shared.interrupt.store(false, Ordering::Relaxed);
                }
                jump
            };
            let went = match jump {
                Some(to) => self.go(to),
                None => self.step(),
            };
            match went {
                Ok(()) | Err(Failure::Other(_))
                    if self.shared.interrupt.load(Ordering::Relaxed) => {}
                Ok(()) => {}
                Err(failure) => {
                    let mut state = self.shared.lock();
                    if state.jump.is_none() {
                        state.failed = Some(failure);
                    }
                }
            }
        }
    }

    fn go(&mut self, to: Micros) -> Result<(), Failure> {
        let audio = self.shared.lock().audio;
        if self.sound.as_ref().map(|(track, _)| *track) != audio {
            self.sound = audio.and_then(|track| match &self.tracks[track].kind {
                Kind::Audio(sound) => Some((track, SoundDecoder::new(sound).ok()?)),
                _ => None,
            });
        }
        let sound = self.sound.as_ref().map(|(track, _)| *track);
        let wanted: Vec<bool> = self
            .tracks
            .iter()
            .enumerate()
            .map(|(i, track)| {
                i == self.video || Some(i) == sound || matches!(track.kind, Kind::Text { .. })
            })
            .collect();
        self.demuxer.want(&wanted);
        self.pictures.clear();
        self.sounds.clear();
        (self.held, self.drained, self.finished) = (0, false, false);
        (self.target, self.before, self.from, self.needs_key) = (Some(to), None, None, true);
        (self.silent, self.unheard) = (0, 0);
        self.decoder.reset().map_err(Failure::Other)?;
        if let Some((_, sound)) = &mut self.sound {
            sound.reset();
        }
        if sound.is_none()
            && let Some(speaker) = self.shared.lock().speaker.take()
        {
            speaker.close();
        }
        Ok(self.demuxer.seek(to)?)
    }

    // One small thing: decode what's needed most, read when there's nothing to decode, or wait.
    fn step(&mut self) -> Result<(), Failure> {
        self.land();
        let (wants_picture, wants_sound, playing) = {
            let state = self.shared.lock();
            let bytes: usize = state.drawn.iter().map(|drawn| drawn.image.len()).sum();
            let room = state.drawn.len() < AHEAD_LEAST
                || (state.drawn.len() < AHEAD && bytes < AHEAD_BYTES);
            let waiting = state
                .speaker
                .as_ref()
                .map_or(0, |speaker| speaker.waiting());
            (
                room && !state.over,
                self.sound.is_some() && waiting < SOUND_AHEAD,
                state.playing,
            )
        };
        if wants_sound && let Some(packet) = self.sounds.pop_front() {
            self.held -= packet.data.len();
            self.hear(&packet);
            return Ok(());
        }
        if wants_picture && let Some(packet) = self.pictures.pop_front() {
            self.held -= packet.data.len();
            return self.see(&packet);
        }
        if !self.drained && (wants_picture || (wants_sound && self.held < MAX_HELD / 2)) {
            return self.read();
        }
        if self.drained && self.pictures.is_empty() && wants_picture {
            self.finish_pictures();
            return Ok(());
        }
        if self.drained && self.sounds.is_empty() && !std::mem::replace(&mut self.finished, true) {
            self.finish_sound();
            return Ok(());
        }
        // The speakers empty without a word, so a playing video looks again shortly.
        let wait = Duration::from_millis(if playing { 10 } else { 200 });
        let state = self.shared.lock();
        if state.jump.is_none() && !state.quit {
            drop(self.shared.wake.wait_timeout(state, wait));
        }
        Ok(())
    }

    fn read(&mut self) -> Result<(), Failure> {
        let Some(packet) = self.demuxer.next()? else {
            self.drained = true;
            return Ok(());
        };
        if packet.track == self.video {
            // A decoder starts at a keyframe, and skips what follows it but is shown before it.
            if self.needs_key {
                if !packet.key {
                    return Ok(());
                }
                self.needs_key = false;
                self.from = Some(packet.pts);
            } else if self.from.is_some_and(|from| packet.pts < from)
                && !self.stream.video.stored_order
            {
                return Ok(());
            }
            self.held += packet.data.len();
            self.pictures.push_back(packet);
        } else if self
            .sound
            .as_ref()
            .is_some_and(|(track, _)| *track == packet.track)
        {
            if self
                .target
                .is_none_or(|target| packet.pts + packet.lasts.max(SECOND / 10) >= target - RUN_UP)
            {
                self.held += packet.data.len();
                self.sounds.push_back(packet);
            }
        } else if let Kind::Text { codec, head } = &self.tracks[packet.track].kind
            && let Some(text) = subtitles::text(*codec, head, &packet.data)
        {
            let lasts = if packet.lasts > 0 {
                packet.lasts
            } else {
                CUE_LASTS
            };
            self.shared.lock().cues[packet.track].add(Cue {
                from: packet.pts,
                to: packet.pts + lasts,
                text,
            });
        }
        // Picture and sound too far apart to hold everything between: the older of the two goes unheard or unseen.
        while self.held > MAX_HELD {
            let sounds: usize = self.sounds.iter().map(|packet| packet.data.len()).sum();
            let queue = if sounds > self.held / 2 {
                &mut self.sounds
            } else {
                &mut self.pictures
            };
            let Some(dropped) = queue.pop_front() else {
                break;
            };
            self.held -= dropped.data.len();
        }
        Ok(())
    }

    fn hear(&mut self, packet: &Packet) {
        let Some((_, decoder)) = &mut self.sound else {
            return;
        };
        let heard = decoder.decode(&packet.data);
        if heard.samples.is_empty() {
            self.unheard += 1;
            return;
        }
        self.unheard = 0;
        let mut state = self.shared.lock();
        if state.jump.is_some() || state.quit {
            return;
        }
        if state
            .speaker
            .as_ref()
            .is_none_or(|speaker| speaker.rate() != heard.rate)
        {
            let Some(mixer) = &self.mixer else {
                self.sound = None;
                return;
            };
            let from = state.clock.at(Instant::now());
            let speaker = Speaker::new(
                heard.rate,
                from,
                state.volume,
                state.playing && state.landed,
            );
            mixer.add(Feed::new(speaker.clone()));
            if let Some(old) = state.speaker.replace(speaker) {
                old.close();
            }
        }
        if let Some(speaker) = &state.speaker {
            speaker.put(packet.pts, heard.samples);
        }
    }

    fn finish_sound(&mut self) {
        if let Some(speaker) = &self.shared.lock().speaker {
            speaker.finish();
        }
    }

    fn see(&mut self, packet: &Packet) -> Result<(), Failure> {
        let mut out = Vec::new();
        let decoded = self.decoder.decode(packet, &mut out);
        self.silent = if out.is_empty() { self.silent + 1 } else { 0 };
        self.show(out);
        match decoded {
            Err(error) => self.stumble(error),
            Ok(()) if self.silent > MAX_SILENT => self.stumble("no pictures come out of it".into()),
            Ok(()) => Ok(()),
        }
    }

    // A decoder that failed: the machine's own is started over, then given up for the one in software. Damage in the
    // file itself is passed over.
    fn stumble(&mut self, error: String) -> Result<(), Failure> {
        self.errors += 1;
        if self.hardware {
            (self.decoder, self.hardware) = match decoder::open(&self.stream) {
                Ok(again) if self.retried == 0 && self.ever => again,
                _ => (
                    decoder::software(&self.stream).map_err(Failure::Codec)?,
                    false,
                ),
            };
            self.retried += 1;
            let at = self
                .target
                .unwrap_or_else(|| self.shared.lock().clock.at(Instant::now()));
            self.shared.lock().wait_at(at);
            return self.go(at);
        }
        if !self.ever && self.errors > MAX_ERRORS {
            eprintln!("video: {error}");
            return Err(Failure::File("this file, which is damaged".into()));
        }
        Ok(())
    }

    fn finish_pictures(&mut self) {
        let mut out = Vec::new();
        self.decoder.finish(&mut out);
        self.show(out);
        if let Some(last) = self.before.take() {
            self.target = None;
            self.push(last);
        }
        let mut state = self.shared.lock();
        state.over = state.jump.is_none();
    }

    // Draws the pictures that are to be shown. After a jump that starts with the last one at or before its target:
    // the one that is on screen at that time.
    fn show(&mut self, pictures: Vec<Picture>) {
        for picture in pictures {
            self.ever = true;
            match self.target {
                Some(target) if picture.pts < target => self.before = Some(picture),
                Some(target) => {
                    self.target = None;
                    if let Some(before) = self.before.take().filter(|_| picture.pts > target) {
                        self.push(before);
                    }
                    self.push(picture);
                }
                None => {
                    let now = Instant::now();
                    let late = {
                        let state = self.shared.lock();
                        state.landed && state.playing && picture.pts + LATE < state.clock.at(now)
                    };
                    if !late || self.drew_at.elapsed() > AT_LEAST_EVERY {
                        self.push(picture);
                    }
                }
            }
        }
    }

    fn push(&mut self, picture: Picture) {
        let Some(image) = draw(&picture, &self.stream) else {
            return;
        };
        self.drew_at = Instant::now();
        let mut state = self.shared.lock();
        if state.jump.is_some() {
            return;
        }
        state.drawn.push_back(Drawn {
            pts: picture.pts,
            image,
        });
    }

    // Lets the clock go once a jump's picture and sound are both ready, and lets it run on in silence where a file has
    // no sound for a while.
    fn land(&self) {
        let mut state = self.shared.lock();
        let now = state.clock.at(Instant::now());
        let soundless = self.sounds.is_empty()
            && self
                .pictures
                .back()
                .is_some_and(|last| last.pts > now + SOUNDLESS);
        if soundless && let Some(speaker) = &state.speaker {
            speaker.finish();
        }
        if state.landed || state.jump.is_some() || (state.drawn.is_empty() && !state.over) {
            return;
        }
        let ready = state
            .speaker
            .as_ref()
            .is_some_and(|speaker| speaker.waiting() >= SOUND_READY);
        let none = self.sound.is_none()
            || self.unheard >= MAX_UNHEARD
            || (self.drained && self.sounds.is_empty());
        if ready || none || soundless {
            state.landed = true;
            state.run();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_runs_waits_and_jumps() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut clock = Clock::default();
        assert_eq!(clock.at(at(500)), 0);
        clock.run(true, at(100));
        assert_eq!(clock.at(at(600)), 500_000);
        clock.run(false, at(600));
        assert_eq!(clock.at(at(5000)), 500_000);
        clock.set(2 * SECOND, at(5000));
        assert_eq!(clock.at(at(9000)), 2 * SECOND);
        clock.run(true, at(9000));
        clock.set(3 * SECOND, at(9100));
        assert_eq!(clock.at(at(9350)), 3_250_000);
    }

    #[test]
    fn the_clock_eases_toward_the_speakers_and_jumps_when_far_off() {
        let start = Instant::now();
        let mut clock = Clock::default();
        clock.run(true, start);
        clock.follow(10_000, start);
        assert_eq!(clock.at(start), 1000);
        clock.follow(SECOND, start);
        assert_eq!(clock.at(start), SECOND);
    }
}
