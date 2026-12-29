// Audio devices: listing, live-switchable capture/playback streams, volumes, the mixer, and the
// mic chain (volume → echo/noise/gain processing → level) shared by calls and the mic test.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use cpal::{
    ErrorKind, SampleFormat, StreamConfig, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use sonora_agc2::limiter::Limiter;

#[cfg(windows)]
mod raw_mic;

use super::{
    dsp::{BLOCKS_PER_FRAME, Block, I16_SCALE, MicUse, Processor},
    jitter::{JitterBuffer, JitterStats},
    resample::Resampler,
    taps::Taps,
};

pub const SAMPLE_RATE: u32 = 48_000;
pub const FRAME_SAMPLES: usize = 960;
// Interleaved stereo samples in one 20 ms frame.
pub const FRAME_LEN: usize = FRAME_SAMPLES * 2;
// Backlog cap for PCM pushed directly (the mic test): beyond ~200 ms is dropped from the front.
const MAX_QUEUE: usize = FRAME_LEN * 10;
// How often the audio thread checks for a device change.
const DEVICE_POLL: Duration = Duration::from_millis(200);
// How often a stream that died or couldn't open is tried again, and a better device looked for.
const DEVICE_RETRY: Duration = Duration::from_secs(1);
pub const MAX_VOLUME: f32 = 2.0;
// Discord's per-user slider goes to 400%; the global input and output sliders stop at MAX_VOLUME.
pub const MAX_USER_VOLUME: f32 = 4.0;
pub const SILENCE_DB: f32 = -100.0;

// A volume slider's value (0..=MAX_VOLUME, shown as 0..200%) as the gain samples are scaled by. Ears
// hear loudness logarithmically, so a linear gain stays loud until the slider's last few percent.
// Discord's curve: below 100% the gain is the value to the power 2.8 (50% ≈ -17 dB); above it, each
// further 100% adds 6 dB, so 200% is about 2x. Continuous at 100% = 1.
pub fn volume_gain(volume: f32) -> f32 {
    slider_curve(volume.clamp(0.0, MAX_VOLUME))
}

// A per-user slider's value (0..=MAX_USER_VOLUME) as its gain; the same curve, with the higher cap.
pub fn user_volume_gain(volume: f32) -> f32 {
    slider_curve(volume.clamp(0.0, MAX_USER_VOLUME))
}

fn slider_curve(volume: f32) -> f32 {
    if volume <= 1.0 { volume.powf(2.8) } else { 10f32.powf((volume - 1.0) * 6.0 / 20.0) }
}

// Windows only: the microphone as it comes, without the system's own effects.
pub fn set_raw_input(on: bool) {
    #[cfg(windows)]
    raw_mic::set(on);
    #[cfg(not(windows))]
    let _ = on;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub default: bool,
}

pub fn input_devices() -> Vec<Device> {
    list_devices(true)
}

pub fn output_devices() -> Vec<Device> {
    list_devices(false)
}

fn list_devices(input: bool) -> Vec<Device> {
    let host = cpal::default_host();
    let default = default_device(&host, input).and_then(|d| d.id().ok()).map(|id| id.to_string());
    all_devices(&host, input)
        .into_iter()
        .filter_map(|d| {
            let id = d.id().ok()?.to_string();
            let name = d.description().ok()?.name().to_owned();
            Some(Device { default: Some(&id) == default.as_ref(), id, name })
        })
        .collect()
}

fn default_device(host: &cpal::Host, input: bool) -> Option<cpal::Device> {
    if input { host.default_input_device() } else { host.default_output_device() }
}

fn all_devices(host: &cpal::Host, input: bool) -> Vec<cpal::Device> {
    let devices = if input { host.input_devices().map(Iterator::collect) } else { host.output_devices().map(Iterator::collect) };
    devices.unwrap_or_default()
}

// The chosen device, or the system default when none is chosen or it has gone away.
fn find_device(input: bool, id: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let chosen = id.and_then(|id| all_devices(&host, input).into_iter().find(|d| d.id().is_ok_and(|d| d.to_string() == id)));
    chosen.or_else(|| default_device(&host, input))
}

// Live audio settings, shared by the session (which changes them) and the audio threads.
pub struct AudioSettings {
    pub input_device: Mutex<Option<String>>,
    pub output_device: Mutex<Option<String>>,
    input_volume: AtomicU32,
    output_volume: AtomicU32,
    // Why the microphone or the speaker isn't open, while it isn't, as a sentence to show.
    input_failure: Mutex<Option<String>>,
    output_failure: Mutex<Option<String>>,
    pub processor: Processor,
}

impl AudioSettings {
    pub fn new(input_device: Option<String>, output_device: Option<String>, input_volume: f32, output_volume: f32, processor: Processor) -> Self {
        Self {
            input_device: Mutex::new(input_device),
            output_device: Mutex::new(output_device),
            input_volume: AtomicU32::new(volume_gain(input_volume).to_bits()),
            output_volume: AtomicU32::new(volume_gain(output_volume).to_bits()),
            input_failure: Mutex::default(),
            output_failure: Mutex::default(),
            processor,
        }
    }

    fn failure_of(&self, input: bool) -> &Mutex<Option<String>> {
        if input { &self.input_failure } else { &self.output_failure }
    }

    pub fn failure(&self, input: bool) -> Option<String> {
        self.failure_of(input).lock().ok()?.clone()
    }

    fn note_line(&self, line: &Line) {
        let failure = line.failing.then_some(match (line.missing, line.input) {
            (true, true) => NO_MICROPHONE,
            (true, false) => NO_SPEAKER,
            (false, true) => "Your microphone couldn't be opened",
            (false, false) => "Your speaker couldn't be opened",
        });
        if let Ok(mut current) = self.failure_of(line.input).lock()
            && current.as_deref() != failure
        {
            *current = failure.map(str::to_owned);
        }
    }

    // Slider values (0..=MAX_VOLUME); stored as the gain they play at.
    pub fn set_input_volume(&self, volume: f32) {
        self.input_volume.store(volume_gain(volume).to_bits(), Ordering::Relaxed);
    }

    pub fn set_output_volume(&self, volume: f32) {
        self.output_volume.store(volume_gain(volume).to_bits(), Ordering::Relaxed);
    }

    fn input_volume(&self) -> f32 {
        f32::from_bits(self.input_volume.load(Ordering::Relaxed))
    }

    fn output_volume(&self) -> f32 {
        f32::from_bits(self.output_volume.load(Ordering::Relaxed))
    }

    // The mic chain for one 20 ms frame, in place.
    pub fn process_mic(&self, frame: &mut [f32; FRAME_LEN], mic_use: MicUse) -> Mic {
        let raw_db = level_db(frame);
        let volume = self.input_volume();
        if volume != 1.0 {
            frame.iter_mut().for_each(|s| *s = (*s * volume).clamp(-1.0, 1.0));
        }
        let blocks = self.processor.capture(frame, mic_use);
        Mic { db: level_db(frame), raw_db, blocks }
    }
}

pub struct Mic {
    // dBFS after processing, and as captured.
    pub db: f32,
    pub raw_db: f32,
    // Voice-activity analysis of each 10 ms block.
    pub blocks: [Block; BLOCKS_PER_FRAME],
}

pub fn level_db(frame: &[f32]) -> f32 {
    let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len().max(1) as f32).sqrt();
    (20.0 * rms.log10()).max(SILENCE_DB)
}

// Mixes every remote speaker into the output device. One track per source key (an SSRC tagged
// with its connection): network audio waits in the track's jitter buffer and is decoded as the
// device asks for it; directly pushed PCM (the mic test) is queued as is.
#[derive(Default)]
pub struct Mixer(Mutex<HashMap<u64, Track>>);

struct Track {
    jitter: Option<JitterBuffer>,
    pcm: VecDeque<f32>,
    // The listener's volume for this speaker, applied to network audio as it plays.
    gain: f32,
    // Whether a clip of our stream may have it (`clips`).
    clipped: bool,
    // Arrival clock origin for the jitter buffer.
    created: Instant,
    frame: Vec<f32>,
    // `WAFFLE_VOICE_RECV_TAPS=<dir>`: what this speaker sent, as decoded, written when they leave.
    // Allocates on the output callback; debug only.
    taps: Option<Taps>,
}

impl Default for Track {
    fn default() -> Self {
        Self { jitter: None, pcm: VecDeque::new(), gain: 1.0, clipped: false, created: Instant::now(), frame: vec![0.0; FRAME_LEN], taps: None }
    }
}

impl Mixer {
    // `gain` is the listener's volume for this speaker (0 = locally muted).
    pub fn push(&self, key: u64, stereo: &[f32], gain: f32) {
        let Ok(mut tracks) = self.0.lock() else { return };
        let queue = &mut tracks.entry(key).or_default().pcm;
        queue.extend(stereo.iter().map(|s| s * gain));
        let excess = queue.len().saturating_sub(MAX_QUEUE);
        queue.drain(..excess);
    }

    // An Opus packet off the network, played once the speaker's jitter buffer reaches it.
    pub fn receive(&self, key: u64, sequence: u16, timestamp: u32, opus: Vec<u8>, gain: f32) {
        let Ok(mut tracks) = self.0.lock() else { return };
        let track = tracks.entry(key).or_default();
        track.gain = gain;
        if track.jitter.is_none() {
            track.jitter = JitterBuffer::new();
            track.taps = std::env::var_os("WAFFLE_VOICE_RECV_TAPS").map(|dir| Taps::new(std::path::Path::new(&dir).join(format!("{key:x}"))));
        }
        let arrival = track.created.elapsed();
        if let Some(jitter) = &mut track.jitter {
            jitter.insert(sequence, timestamp, opus, arrival);
        }
    }

    pub fn playout_stats(&self) -> Vec<(u64, JitterStats)> {
        let Ok(tracks) = self.0.lock() else { return Vec::new() };
        tracks.iter().filter_map(|(&key, t)| Some((key, t.jitter.as_ref()?.stats()))).collect()
    }

    pub fn remove(&self, key: u64) {
        if let Ok(mut tracks) = self.0.lock() {
            tracks.remove(&key);
        }
    }

    // Whether what `key` says may be in a clip: its owner allows it.
    pub fn clip(&self, key: u64, allowed: bool) {
        if let Ok(mut tracks) = self.0.lock()
            && let Some(track) = tracks.get_mut(&key)
        {
            track.clipped = allowed;
        }
    }

    // Interleaved 48 kHz stereo, over full scale where loud speakers add up (`Playback` limits it).
    fn fill(&self, out: &mut [f32]) {
        out.fill(0.0);
        let Ok(mut tracks) = self.0.lock() else { return };
        let clipping = super::clips::recording();
        let mut clip = [0.0; FRAME_LEN];
        for (frame, kept) in out.as_chunks_mut::<2>().0.iter_mut().zip(clip.as_chunks_mut::<2>().0) {
            for track in tracks.values_mut() {
                track.refill();
                let heard = [track.pcm.pop_front().unwrap_or(0.0), track.pcm.pop_front().unwrap_or(0.0)];
                frame[0] += heard[0];
                frame[1] += heard[1];
                if clipping && track.clipped {
                    kept[0] += heard[0];
                    kept[1] += heard[1];
                }
            }
        }
        drop(tracks);
        if clipping {
            super::clips::sound(super::clips::Lane::Voices, &clip[..out.len()]);
        }
    }
}

impl Track {
    // Decodes the next 20 ms from the jitter buffer once the queued audio runs out.
    fn refill(&mut self) {
        if !self.pcm.is_empty() {
            return;
        }
        let Some(jitter) = &mut self.jitter else { return };
        jitter.pull(&mut self.frame);
        if let Some(taps) = &mut self.taps {
            let left: Vec<f32> = self.frame.iter().step_by(2).copied().collect();
            taps.record("received", &left);
        }
        let gain = self.gain;
        let len = jitter.pulled();
        self.pcm.extend(self.frame[..len].iter().map(|s| s * gain));
    }
}

// Keeps the cpal streams on their own thread (cpal streams are not Send on every host) and
// reopens a stream when its chosen device changes or its device goes away. Dropping it stops audio.
pub struct Engine {
    stop: mpsc::Sender<()>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

// What a device that can't be opened at the start means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FirstOpen {
    // Nothing starts: the mic test is about these devices.
    Required,
    // It's tried again until it opens, as one lost later is. A call works without a microphone.
    Retried,
}

// Starts playback of `mixer`, and capture when `capture` is set. Captured audio arrives raw
// (before volume and processing) as interleaved 48 kHz stereo chunks.
pub fn start(settings: Arc<AudioSettings>, mixer: Arc<Mixer>, capture: bool, first: FirstOpen) -> Result<(Engine, mpsc::Receiver<Vec<f32>>), String> {
    let (pcm_tx, pcm_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (stop, stop_rx) = mpsc::channel::<()>();
    thread::Builder::new()
        .name("waffle-audio".into())
        .spawn(move || run_engine(&settings, &mixer, capture.then_some(pcm_tx), first, &ready_tx, &stop_rx))
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())??;
    Ok((Engine { stop }, pcm_rx))
}

// One direction's stream, kept open on the device it should be on.
struct Line {
    input: bool,
    want: Option<String>,
    // The device it was opened on, which is the default one when the chosen one is missing.
    on: Option<String>,
    stream: Option<Held>,
    // Set by the stream's error callback once it can't go on.
    broken: Arc<AtomicBool>,
    checked: Instant,
    // It couldn't be opened, which is logged once and not on every retry; `missing` when there is no such device.
    failing: bool,
    missing: bool,
}

const NO_MICROPHONE: &str = "No microphone found";
const NO_SPEAKER: &str = "No speaker found";

// A running stream, which stops when it's dropped.
pub type Held = Box<dyn std::any::Any>;
type Opened = Result<(Held, Option<String>), String>;

impl Line {
    fn open(input: bool, want: Option<String>, open: &impl Fn(Option<&str>, Arc<AtomicBool>) -> Opened) -> Result<Self, String> {
        let broken = Arc::new(AtomicBool::new(false));
        let (stream, on) = open(want.as_deref(), broken.clone())?;
        Ok(Self { input, want, on, stream: Some(stream), broken, checked: Instant::now(), failing: false, missing: false })
    }

    // As `open`, but a device that can't be opened leaves the line closed, for `keep` to try again.
    fn open_or_wait(input: bool, want: Option<String>, open: &impl Fn(Option<&str>, Arc<AtomicBool>) -> Opened) -> Self {
        Self::open(input, want.clone(), open).unwrap_or_else(|e| {
            let mut line = Self { input, want, on: None, stream: None, broken: Arc::default(), checked: Instant::now(), failing: false, missing: false };
            line.failed(&e, false);
            line
        })
    }

    fn failed(&mut self, error: &str, moved: bool) {
        if !std::mem::replace(&mut self.failing, true) || moved {
            eprintln!("voice: opening the {} failed: {error}", if self.input { "microphone" } else { "speaker" });
        }
        self.missing = error == if self.input { NO_MICROPHONE } else { NO_SPEAKER };
    }

    fn keep(&mut self, want: Option<String>, open: &impl Fn(Option<&str>, Arc<AtomicBool>) -> Opened) {
        if self.want == want {
            if self.checked.elapsed() < DEVICE_RETRY {
                return;
            }
            self.checked = Instant::now();
            let dead = self.stream.is_none() || self.broken.load(Ordering::Relaxed);
            if !dead && !self.misplaced() {
                return;
            }
        }
        // Closed before the new one opens: the old one may hold the device.
        self.stream = None;
        match Self::open(self.input, want.clone(), open) {
            Ok(line) => *self = line,
            Err(e) => {
                self.failed(&e, self.want != want);
                (self.want, self.checked) = (want, Instant::now());
            }
        }
    }

    // Whether it runs on a stand-in for the chosen device that is back, or a default that has moved.
    fn misplaced(&self) -> bool {
        match &self.want {
            Some(want) => self.on.as_ref() != Some(want) && device_id(find_device(self.input, Some(want))).as_ref() == Some(want),
            // macOS moves a default output by itself and cpal reports a moved default on Windows; a
            // microphone on macOS stays where it was opened.
            None => cfg!(target_os = "macos") && self.input && device_id(default_device(&cpal::default_host(), true)).is_some_and(|now| Some(now) != self.on),
        }
    }
}

fn device_id(device: Option<cpal::Device>) -> Option<String> {
    device.and_then(|d| d.id().ok()).map(|id| id.to_string())
}

// Whether a stream reporting this has stopped and must be opened again, as cpal describes its errors.
fn is_fatal(kind: ErrorKind) -> bool {
    !matches!(kind, ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied)
}

fn on_error(what: &'static str, broken: Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |e| {
        if is_fatal(e.kind()) && !broken.swap(true, Ordering::Relaxed) {
            eprintln!("voice: {what} stream stopped: {e}");
        }
    }
}

fn run_engine(
    settings: &Arc<AudioSettings>,
    mixer: &Arc<Mixer>,
    pcm_tx: Option<mpsc::Sender<Vec<f32>>>,
    first: FirstOpen,
    ready: &mpsc::Sender<Result<(), String>>,
    stop: &mpsc::Receiver<()>,
) {
    let choice = |device: &Mutex<Option<String>>| device.lock().map(|d| d.clone()).unwrap_or_default();
    let speaker = |id: Option<&str>, broken| open_output(settings.clone(), mixer.clone(), id, broken);
    let microphone = pcm_tx.map(|tx| move |id: Option<&str>, broken| open_input(tx.clone(), id, broken));
    let (mut output, mut input) = match first {
        FirstOpen::Retried => (
            Line::open_or_wait(false, choice(&settings.output_device), &speaker),
            microphone.as_ref().map(|open| Line::open_or_wait(true, choice(&settings.input_device), open)),
        ),
        FirstOpen::Required => {
            let opened = Line::open(false, choice(&settings.output_device), &speaker)
                .and_then(|output| Ok((output, microphone.as_ref().map(|open| Line::open(true, choice(&settings.input_device), open)).transpose()?)));
            match opened {
                Ok(lines) => lines,
                Err(e) => return drop(ready.send(Err(e))),
            }
        }
    };
    let _ = ready.send(Ok(()));
    #[cfg(windows)]
    let mut raw = raw_mic::wanted();
    loop {
        settings.note_line(&output);
        if let Some(input) = &input {
            settings.note_line(input);
        }
        if stop.recv_timeout(DEVICE_POLL) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
        output.keep(choice(&settings.output_device), &speaker);
        if let (Some(input), Some(open)) = (&mut input, &microphone) {
            #[cfg(windows)]
            if std::mem::replace(&mut raw, raw_mic::wanted()) != raw {
                input.broken.store(true, Ordering::Relaxed);
            }
            input.keep(choice(&settings.input_device), open);
        }
    }
}

fn open_output(settings: Arc<AudioSettings>, mixer: Arc<Mixer>, id: Option<&str>, broken: Arc<AtomicBool>) -> Opened {
    let output = find_device(false, id).ok_or(NO_SPEAKER)?;
    let config = pick_config(output.supported_output_configs().map_err(|e| e.to_string())?, output.default_output_config().ok())?;
    let mut playback = Playback::new(config.sample_rate, config.channels as usize);
    let stream = output
        .build_output_stream(
            config,
            move |data: &mut [f32], _: &_| playback.fill(&settings, &mixer, data),
            on_error("output", broken),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Box::new(stream), device_id(Some(output))))
}

// The speaker side of the output callback: mixes 10 ms blocks at output volume, hands each one to
// echo cancellation as exactly what is about to be played, and converts it to the device's format.
pub struct Playback {
    channels: usize,
    to_device: Resampler,
    pending: VecDeque<f32>,
    chunk: [f32; FRAME_LEN / 2],
    limiter: Limiter,
}

impl Playback {
    pub fn new(device_rate: u32, channels: usize) -> Self {
        Self { channels: channels.max(1), to_device: Resampler::new(SAMPLE_RATE, device_rate), pending: VecDeque::new(), chunk: [0.0; FRAME_LEN / 2], limiter: Limiter::new(FRAME_SAMPLES / 2) }
    }

    pub fn fill(&mut self, settings: &AudioSettings, mixer: &Mixer, data: &mut [f32]) {
        let frames = data.len() / self.channels;
        while self.pending.len() < frames * 2 {
            mixer.fill(&mut self.chunk);
            let volume = settings.output_volume();
            limit(&mut self.limiter, &mut self.chunk, volume);
            settings.processor.render(&self.chunk);
            self.pending.extend(self.to_device.process(&self.chunk));
        }
        for frame in data.chunks_mut(self.channels) {
            let (l, r) = (self.pending.pop_front().unwrap_or(0.0), self.pending.pop_front().unwrap_or(0.0));
            match frame {
                [mono] => *mono = (l + r) * 0.5,
                [left, right, rest @ ..] => {
                    (*left, *right) = (l, r);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

// Applies `volume` and brings what is over full scale down with libwebrtc's limiter, which it runs on its own
// mix: cutting the peaks off instead is heard as distortion.
fn limit(limiter: &mut Limiter, chunk: &mut [f32; FRAME_LEN / 2], volume: f32) {
    let (mut left, mut right) = ([0.0; FRAME_SAMPLES / 2], [0.0; FRAME_SAMPLES / 2]);
    let pairs = chunk.as_chunks::<2>().0;
    for ((l, r), pair) in left.iter_mut().zip(&mut right).zip(pairs) {
        (*l, *r) = (pair[0] * volume * I16_SCALE, pair[1] * volume * I16_SCALE);
    }
    limiter.process(&mut [&mut left, &mut right]);
    for ((l, r), pair) in left.iter().zip(&right).zip(chunk.as_chunks_mut::<2>().0) {
        *pair = [l / I16_SCALE, r / I16_SCALE];
    }
}

fn open_input(pcm_tx: mpsc::Sender<Vec<f32>>, id: Option<&str>, broken: Arc<AtomicBool>) -> Opened {
    let input = find_device(true, id).ok_or(NO_MICROPHONE)?;
    #[cfg(windows)]
    if let Some(on) = device_id(Some(input.clone())).filter(|_| raw_mic::wanted()) {
        match raw_mic::open(pcm_tx.clone(), &on, broken.clone()) {
            Ok(mic) => return Ok((Box::new(mic), Some(on))),
            Err(error) => eprintln!("voice: this microphone can't be read raw: {error}"),
        }
    }
    let config = pick_config(input.supported_input_configs().map_err(|e| e.to_string())?, input.default_input_config().ok())?;
    let channels = config.channels as usize;
    let mut from_device = Resampler::new(config.sample_rate, SAMPLE_RATE);
    let stream = input
        .build_input_stream(
            config,
            move |data: &[f32], _: &_| {
                let _ = pcm_tx.send(from_device.process(&to_stereo(data, channels)));
            },
            on_error("input", broken),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Box::new(stream), device_id(Some(input))))
}

// `id` itself, and nothing in its place when it's gone: what a shared capture device sounds like.
pub fn open_exactly(pcm_tx: mpsc::Sender<Vec<f32>>, id: &str, broken: Arc<AtomicBool>) -> Result<Held, String> {
    let (stream, on) = open_input(pcm_tx, Some(id), broken)?;
    if on.as_deref() != Some(id) {
        return Err("That audio device is no longer connected".into());
    }
    Ok(stream)
}

// 48 kHz when the device offers it; otherwise its default rate, resampled. Bluetooth headsets
// in call mode (AirPods: 16/24 kHz) are the usual reason.
fn pick_config(
    ranges: impl Iterator<Item = cpal::SupportedStreamConfigRange>,
    default: Option<SupportedStreamConfig>,
) -> Result<StreamConfig, String> {
    let native = ranges
        .filter(|r| r.sample_format() == SampleFormat::F32)
        .filter_map(|r| r.try_with_sample_rate(SAMPLE_RATE))
        .min_by_key(|c: &SupportedStreamConfig| c.channels().abs_diff(2));
    native
        .or(default.filter(|c| c.sample_format() == SampleFormat::F32))
        .map(|c| c.config())
        .ok_or_else(|| "Audio device has no float mode".into())
}

pub fn to_stereo(data: &[f32], channels: usize) -> Vec<f32> {
    match channels {
        0 => Vec::new(),
        1 => data.iter().flat_map(|&s| [s, s]).collect(),
        n => data.chunks_exact(n).flat_map(|f| [f[0], f[1]]).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_conversion() {
        assert_eq!(to_stereo(&[0.1, 0.2], 1), [0.1, 0.1, 0.2, 0.2]);
        assert_eq!(to_stereo(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], 3), [0.1, 0.2, 0.4, 0.5]);
    }

    #[test]
    fn a_call_starts_without_a_microphone_and_keeps_looking_for_one() {
        let tries = std::cell::Cell::new(0);
        let none = |_: Option<&str>, _: Arc<AtomicBool>| -> Opened {
            tries.set(tries.get() + 1);
            Err(NO_MICROPHONE.into())
        };
        let mut line = Line::open_or_wait(true, None, &none);
        assert!(line.failing && line.stream.is_none());
        let settings = AudioSettings::new(None, None, 1.0, 1.0, Processor::new(false, super::super::NoiseSuppression::Off, false));
        settings.note_line(&line);
        assert_eq!(settings.failure(true).as_deref(), Some("No microphone found"));
        assert_eq!(settings.failure(false), None);
        line.keep(None, &none);
        assert_eq!(tries.get(), 1, "not on every poll");
        line.checked = Instant::now().checked_sub(DEVICE_RETRY).unwrap();
        line.keep(None, &none);
        assert_eq!(tries.get(), 2);
        line.failing = false;
        settings.note_line(&line);
        assert_eq!(settings.failure(true), None, "cleared once one opens");
    }

    #[test]
    fn a_loud_mix_is_turned_down_and_a_normal_one_left_alone() {
        let mut limiter = Limiter::new(FRAME_SAMPLES / 2);
        let mut out = [0.0; FRAME_LEN / 2];
        let sine = |gain: f32| std::array::from_fn(|i| gain * ((i / 2) as f32 * 0.1).sin());
        for _ in 0..20 {
            out = sine(0.5);
            limit(&mut limiter, &mut out, 1.0);
        }
        assert!(out.iter().zip(sine(0.5)).all(|(a, b): (&f32, f32)| (a - b).abs() < 0.01), "a normal level passes as it is");
        for _ in 0..20 {
            out = sine(1.0);
            limit(&mut limiter, &mut out, 4.0);
        }
        let flat = out.iter().filter(|s| s.abs() > 0.999).count();
        assert!(level_db(&out) > -6.0 && flat < FRAME_LEN / 40, "loud but not cut off (hard clipping holds most samples there): {} dB, {flat} samples at the limit", level_db(&out));
    }

    #[test]
    fn mixer_sums_caps_and_applies_user_gain() {
        let mixer = Mixer::default();
        mixer.push(1, &[0.5, -0.5, 0.9, 0.9], 1.0);
        mixer.push(2, &[0.5, -0.5], 0.5);
        mixer.push(3, &[1.0, 1.0], 0.0);
        let mut out = [9.0; 4];
        mixer.fill(&mut out);
        assert_eq!(out, [0.75, -0.75, 0.9, 0.9], "user 2 at half volume, user 3 locally muted");

        mixer.push(4, &vec![1.0; MAX_QUEUE + 100], 1.0);
        assert_eq!(mixer.0.lock().unwrap()[&4].pcm.len(), MAX_QUEUE);
        mixer.remove(4);
        assert!(!mixer.0.lock().unwrap().contains_key(&4));
    }

    #[test]
    fn mic_chain_applies_volume_and_reports_level() {
        // A slider at 2^(-1/2.8) ≈ 78% plays at half gain.
        let settings = AudioSettings::new(None, None, 0.5f32.powf(1.0 / 2.8), 1.0, Processor::new(false, crate::voice::NoiseSuppression::Off, false));
        let mut frame = [0.2; FRAME_LEN];
        let mic = settings.process_mic(&mut frame, MicUse::Sending);
        let db = mic.db;
        assert!((mic.raw_db - level_db(&[0.2; 4])).abs() < 1e-4, "raw level is before the volume");
        assert!(frame.iter().all(|&s| (s - 0.1).abs() < 1e-5));
        assert!((db - -20.0).abs() < 0.01, "0.1 RMS is -20 dBFS, got {db}");
        assert_eq!(level_db(&[0.0; 4]), SILENCE_DB);
    }

    #[test]
    fn volume_sliders_follow_loudness() {
        assert_eq!(volume_gain(0.0), 0.0);
        assert_eq!(volume_gain(1.0), 1.0);
        let half_db = 20.0 * volume_gain(0.5).log10();
        assert!((-18.0..-16.0).contains(&half_db), "50% is well quieter, got {half_db} dB");
        assert!(volume_gain(0.1) < 0.002, "10% is near silent");
        assert!((volume_gain(MAX_VOLUME) - 2.0).abs() < 0.01, "200% is about double");
        assert_eq!(volume_gain(MAX_USER_VOLUME), volume_gain(MAX_VOLUME), "global sliders stop at 200%");
        assert!((user_volume_gain(MAX_USER_VOLUME) - 10f32.powf(0.9)).abs() < 0.01, "400% is about 8x");
        assert_eq!(user_volume_gain(1.5), volume_gain(1.5), "same curve below the global cap");
        assert!(volume_gain(1.01) > 1.0 && volume_gain(0.99) < 1.0, "monotonic through 100%");
    }
}
