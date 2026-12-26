// Microphone processing in Discord's order (docs/discord-audio.md): echo cancellation (AEC3) and
// the Standard suppressor (WebRTC NS) from `sonora`, then the Krisp-tier suppressor (DeepFilterNet3,
// RNNoise while it loads or if it can't keep up), then automatic gain (AGC2 with Discord's
// config). Each 10 ms block is also analysed for voice activity: RNNoise's speech probability
// (Advanced Voice Activity, Discord's Krisp VAD slot) and WebRTC's GMM VAD (automatic sensitivity
// without it).
//
// Real-time: `render` runs on the output device callback and only copies a block into a bounded,
// preallocated channel. `capture` runs on the voice send thread with preallocated buffers.
// DeepFilterNet's tract graph allocates its own tensors every hop, so it runs on a worker thread of
// its own, never on a device callback.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use df::tract::{DfParams, DfTract, RuntimeParams};
use earshot::{VoiceActivityDetector, VoiceActivityProfile};
use ndarray::{ArrayView2, ArrayViewMut2};
use nnnoiseless::DenoiseState;
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{AdaptiveDigital, EchoCanceller, GainController2, MaxProcessingRate, Pipeline},
};

pub mod recent;
use recent::Recent;

use super::{
    audio::{FRAME_LEN, SAMPLE_RATE, SILENCE_DB, level_db},
    taps::Taps,
};

// Mono samples in one 10 ms block: one RNNoise frame, one DeepFilterNet hop, one WebRTC block.
pub const BLOCK: usize = SAMPLE_RATE as usize / 100;
// 10 ms blocks in one 20 ms Opus frame.
pub const BLOCKS_PER_FRAME: usize = FRAME_LEN / 2 / BLOCK;

// Who hears the cleaned mic. Muted (by us, deafened, the server or a stage), nothing is sent and only
// the voice gate reads it, for the "you're muted" hint; RNNoise, which runs anyway for the gate's
// speech probability, stands in for DeepFilterNet, which costs about a third of a core.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MicUse {
    Sending,
    Watching,
}
const _: () = assert!(BLOCK == DenoiseState::FRAME_SIZE, "a 10 ms block is one RNNoise frame");
// RNNoise and the WebRTC VAD work on 16-bit sample values.
pub const I16_SCALE: f32 = 32768.0;
// Played audio waiting for the echo canceller: 500 ms, after which the oldest is dropped.
const RENDER_QUEUE_BLOCKS: usize = 50;
// Discord reports KRISP_CPU_OVERUSE when its suppressor averages over 8 ms per 10 ms frame across
// more than 50 frames; past that we fall back to RNNoise, as Discord falls back to Standard.
const OVERRUN_PER_BLOCK: Duration = Duration::from_millis(8);
const OVERRUN_WINDOW: u32 = 100;
// Slow windows in a row before giving up: one alone is another app's burst of work.
const OVERRUN_WINDOWS: u32 = 3;
// How long RNNoise stands in before DeepFilterNet gets another try, doubling each time it falls behind.
const RETRY_AFTER: Duration = Duration::from_secs(60);
const LONGEST_RETRY: Duration = Duration::from_secs(16 * 60);

// Measured from microphone to output: 8 ms, and 38 ms with DeepFilterNet.
const CHAIN_LATENCY: Duration = Duration::from_millis(10);
const NEURAL_LATENCY: Duration = Duration::from_millis(40);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoiseSuppression {
    // DeepFilterNet3: Discord's Krisp slot.
    #[default]
    Advanced,
    // WebRTC's spectral noise suppressor.
    Standard,
    Off,
}

// What one 10 ms block of processed mic audio holds, for the voice-activity gate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    // dBFS after processing.
    pub db: f32,
    // RNNoise's speech probability, 0..=1.
    pub speech: f32,
    // WebRTC's VAD in its very aggressive mode, on the processed audio.
    pub vad: bool,
    // DeepFilterNet cleaned it.
    pub cleaned: bool,
}

impl Default for Block {
    fn default() -> Self {
        Self { db: SILENCE_DB, speech: 0.0, vad: false, cleaned: false }
    }
}

pub struct Processor {
    state: Mutex<State>,
    // Read every frame by the UI, so not behind `state`, which capture holds while it runs the model.
    degraded: Arc<AtomicBool>,
    render_tx: SyncSender<[f32; BLOCK]>,
    echo: AtomicBool,
    noise: AtomicU8,
    gain: AtomicBool,
}

struct State {
    render_rx: Receiver<[f32; BLOCK]>,
    // AEC3 and, when chosen, the Standard suppressor.
    front: AudioProcessing,
    // AGC2 alone, so it runs after the neural suppressor.
    back: AudioProcessing,
    neural: Neural,
    // The last frame was for sending.
    sending: bool,
    vad: Box<VoiceActivityDetector>,
    mono: [f32; BLOCK],
    out: [f32; BLOCK],
    scaled: [f32; BLOCK],
    pcm: [i16; BLOCK],
    taps: Option<Taps>,
    recent: Recent,
}

impl Processor {
    pub fn new(echo: bool, noise: NoiseSuppression, gain: bool) -> Self {
        let mono = StreamConfig::new(SAMPLE_RATE, 1);
        let front = AudioProcessing::builder().config(front_config(echo, noise)).capture_config(mono).render_config(mono).build();
        let back = AudioProcessing::builder().config(back_config(gain)).capture_config(mono).render_config(mono).build();
        let (render_tx, render_rx) = sync_channel(RENDER_QUEUE_BLOCKS);
        let degraded = Arc::new(AtomicBool::new(false));
        let mut neural = Neural::new(degraded.clone());
        if noise == NoiseSuppression::Advanced {
            neural.load();
        }
        let state = State {
            render_rx,
            front,
            back,
            neural,
            sending: false,
            vad: Box::new(VoiceActivityDetector::new(VoiceActivityProfile::VERY_AGGRESSIVE)),
            mono: [0.0; BLOCK],
            out: [0.0; BLOCK],
            scaled: [0.0; BLOCK],
            pcm: [0; BLOCK],
            taps: Taps::from_env(),
            recent: Recent::default(),
        };
        Self { state: Mutex::new(state), degraded, render_tx, echo: AtomicBool::new(echo), noise: AtomicU8::new(noise as u8), gain: AtomicBool::new(gain) }
    }

    pub fn set(&self, echo: Option<bool>, noise: Option<NoiseSuppression>, gain: Option<bool>) {
        let update = |flag: &AtomicBool, value: Option<bool>| value.map(|v| flag.store(v, Ordering::Relaxed));
        update(&self.echo, echo);
        update(&self.gain, gain);
        if let Some(noise) = noise {
            self.noise.store(noise as u8, Ordering::Relaxed);
        }
        if let Ok(mut state) = self.state.lock() {
            if noise == Some(NoiseSuppression::Advanced) {
                state.neural.try_again();
            }
            state.front.apply_config(front_config(self.echo(), self.noise()));
            state.back.apply_config(back_config(self.gain()));
        }
    }

    // Records every stage from here on (see taps.rs), written when the processor drops.
    #[cfg(test)]
    pub fn tap(&self, taps: Taps) {
        if let Ok(mut state) = self.state.lock() {
            state.taps = Some(taps);
        }
    }

    // How far the chain's output runs behind the microphone.
    pub fn latency(&self) -> Duration {
        if self.noise() == NoiseSuppression::Advanced && !self.degraded() { NEURAL_LATENCY } else { CHAIN_LATENCY }
    }

    pub fn gain(&self) -> bool {
        self.gain.load(Ordering::Relaxed)
    }

    // True while RNNoise stands in for a DeepFilterNet that fell behind real time.
    pub fn degraded(&self) -> bool {
        self.degraded.load(Ordering::Relaxed)
    }

    // What is about to be played, as interleaved 48 kHz stereo (whole 10 ms blocks). Called from the
    // output device callback: no locks, no allocation; a full queue drops the block.
    pub fn render(&self, stereo: &[f32]) {
        if !self.echo() {
            return;
        }
        for block in stereo.as_chunks::<{ BLOCK * 2 }>().0 {
            let mut mono = [0.0; BLOCK];
            fold(block, &mut mono);
            let _ = self.render_tx.try_send(mono);
        }
    }

    // Cleans one 20 ms mic frame in place (interleaved 48 kHz stereo) and analyses each 10 ms block.
    pub fn capture(&self, frame: &mut [f32; FRAME_LEN], mic_use: MicUse) -> [Block; BLOCKS_PER_FRAME] {
        let mut blocks = [Block::default(); BLOCKS_PER_FRAME];
        let (echo, noise, gain) = (self.echo(), self.noise(), self.gain());
        let Ok(mut state) = self.state.lock() else { return blocks };
        let state = &mut *state;
        state.drain_render(echo);
        let sending = mic_use == MicUse::Sending;
        if std::mem::replace(&mut state.sending, sending) && !sending {
            state.neural.forget();
        }
        for (stereo, block) in frame.as_chunks_mut::<{ BLOCK * 2 }>().0.iter_mut().zip(&mut blocks) {
            fold(stereo, &mut state.mono);
            let touched = state.process(echo, noise, gain, mic_use, block);
            if touched {
                stereo.as_chunks_mut::<2>().0.iter_mut().zip(&state.mono).for_each(|(pair, &s)| *pair = [s, s]);
            }
            block.db = level_db(&state.mono);
        }
        blocks
    }

    fn echo(&self) -> bool {
        self.echo.load(Ordering::Relaxed)
    }

    fn noise(&self) -> NoiseSuppression {
        match self.noise.load(Ordering::Relaxed) {
            0 => NoiseSuppression::Advanced,
            1 => NoiseSuppression::Standard,
            _ => NoiseSuppression::Off,
        }
    }

    #[cfg(test)]
    pub fn wait_for_model(&self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.state.lock().is_ok_and(|s| !s.neural.ready()) {
            assert!(Instant::now() < deadline, "DeepFilterNet did not load");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl State {
    fn drain_render(&mut self, echo: bool) {
        loop {
            match self.render_rx.try_recv() {
                Ok(block) if echo => _ = self.front.process_render_f32(&[&block], &mut [&mut self.out]),
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return,
            }
        }
    }

    // One 10 ms block of `self.mono` through the chain; false when nothing changed the audio.
    fn process(&mut self, echo: bool, noise: NoiseSuppression, gain: bool, mic_use: MicUse, block: &mut Block) -> bool {
        tap(&mut self.taps, "1-mic", &self.mono);
        self.recent.record("1-mic", &self.mono);
        if (echo || noise == NoiseSuppression::Standard) && self.front.process_capture_f32(&[&self.mono], &mut [&mut self.out]).is_ok() {
            self.mono = self.out;
        }
        tap(&mut self.taps, "2-front", &self.mono);
        // Speech probability comes from the echo-cancelled signal, before any suppression.
        self.mono.iter().zip(&mut self.scaled).for_each(|(s, dst)| *dst = s * I16_SCALE);
        block.speech = self.neural.rnnoise.process_frame(&mut self.out, &self.scaled);
        if noise == NoiseSuppression::Advanced {
            block.cleaned = mic_use == MicUse::Sending && self.neural.denoise(&self.mono, &mut self.out);
            if !block.cleaned {
                self.out.iter_mut().for_each(|s| *s /= I16_SCALE);
            }
            self.mono.iter_mut().zip(&self.out).for_each(|(dst, s)| *dst = s.clamp(-1.0, 1.0));
        }
        tap(&mut self.taps, "3-denoise", &self.mono);
        if gain && self.back.process_capture_f32(&[&self.mono], &mut [&mut self.out]).is_ok() {
            self.mono = self.out;
        }
        tap(&mut self.taps, "4-agc", &self.mono);
        self.recent.record("4-agc", &self.mono);
        self.mono.iter().zip(&mut self.pcm).for_each(|(s, dst)| *dst = (s * I16_SCALE).clamp(-I16_SCALE, I16_SCALE - 1.0) as i16);
        block.vad = self.vad.predict_48khz(&self.pcm).unwrap_or(false);
        echo || noise != NoiseSuppression::Off || gain
    }
}

fn tap(taps: &mut Option<Taps>, stage: &'static str, block: &[f32; BLOCK]) {
    if let Some(taps) = taps {
        taps.record(stage, block);
    }
}

// The Krisp-tier suppressor. DeepFilterNet's tract graph is not `Send`, so it lives on a worker
// thread of its own, which loads the model (it takes a moment to optimise) and then cleans one block
// per request. RNNoise covers until it is ready, and for a while once it falls behind real time.
struct Neural {
    rnnoise: Box<DenoiseState<'static>>,
    dfn: Option<Worker>,
    overrun: Overrun,
    degraded: Arc<AtomicBool>,
    retry_at: Option<Instant>,
    retry_after: Duration,
}

struct Worker {
    ready: Arc<AtomicBool>,
    requests: SyncSender<[f32; BLOCK]>,
    replies: Receiver<Option<[f32; BLOCK]>>,
}

impl Neural {
    fn new(degraded: Arc<AtomicBool>) -> Self {
        Self { rnnoise: DenoiseState::new(), dfn: None, overrun: Overrun::default(), degraded, retry_at: None, retry_after: RETRY_AFTER }
    }

    fn try_again(&mut self) {
        (self.retry_at, self.retry_after) = (None, RETRY_AFTER);
        self.degraded.store(false, Ordering::Relaxed);
    }

    fn give_up(&mut self) {
        self.dfn = None;
        self.overrun = Overrun::default();
        self.degraded.store(true, Ordering::Relaxed);
        self.retry_at = Some(Instant::now() + self.retry_after);
        self.retry_after = (self.retry_after * 2).min(LONGEST_RETRY);
    }

    fn load(&mut self) {
        if self.dfn.is_some() || self.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let ready = Arc::new(AtomicBool::new(false));
        let (requests, inbox) = sync_channel(1);
        let (outbox, replies) = sync_channel(1);
        let flag = ready.clone();
        let spawned = thread::Builder::new().name("waffle-deepfilternet".into()).spawn(move || run_worker(&flag, &inbox, &outbox));
        if spawned.is_ok() {
            self.dfn = Some(Worker { ready, requests, replies });
        }
    }

    #[cfg(test)]
    fn ready(&self) -> bool {
        self.dfn.as_ref().is_some_and(|w| w.ready.load(Ordering::Acquire))
    }

    // Pushes out what DeepFilterNet still holds, which is skipped while muted: it would otherwise go out
    // after the next unmute.
    fn forget(&mut self) {
        let Some(worker) = self.dfn.as_ref().filter(|w| w.ready.load(Ordering::Acquire)) else { return };
        for _ in 0..NEURAL_LATENCY.as_millis() / 10 {
            if worker.requests.send([0.0; BLOCK]).is_err() || worker.replies.recv().is_err() {
                return;
            }
        }
    }

    // DeepFilterNet into `out` (true), or false when RNNoise's output, already in `out` at 16-bit
    // scale, stands in.
    fn denoise(&mut self, mono: &[f32; BLOCK], out: &mut [f32; BLOCK]) -> bool {
        self.load();
        let Some(worker) = &self.dfn else { return false };
        if !worker.ready.load(Ordering::Acquire) {
            return false;
        }
        let started = Instant::now();
        let enhanced = worker.requests.send(*mono).ok().and_then(|()| worker.replies.recv().ok().flatten());
        let Some(enhanced) = enhanced else {
            self.give_up();
            return false;
        };
        // Tests measure DeepFilterNet itself; on a loaded test machine the switch would make them
        // measure RNNoise instead. `overrun_trips_only_on_a_slow_average` covers the check.
        if !cfg!(test) && self.overrun.record(started.elapsed()) {
            eprintln!("voice: DeepFilterNet can't keep up on this CPU; switching to RNNoise");
            self.give_up();
        } else {
            self.degraded.store(false, Ordering::Relaxed);
        }
        *out = enhanced;
        true
    }
}

// Owns the model; ends when the processor drops its side of the channels.
fn run_worker(ready: &AtomicBool, inbox: &Receiver<[f32; BLOCK]>, outbox: &SyncSender<Option<[f32; BLOCK]>>) {
    super::raise_priority();
    let mut model = match DfTract::new(DfParams::default(), &dfn_params()) {
        Ok(model) => model,
        Err(e) => return eprintln!("voice: DeepFilterNet failed to load, using RNNoise: {e:?}"),
    };
    ready.store(true, Ordering::Release);
    for noisy in inbox {
        let mut enhanced = [0.0; BLOCK];
        let processed = match (ArrayView2::from_shape((1, BLOCK), &noisy[..]), ArrayViewMut2::from_shape((1, BLOCK), &mut enhanced[..])) {
            (Ok(noisy), Ok(clean)) => model.process(noisy, clean).is_ok(),
            _ => false,
        };
        if outbox.send(processed.then_some(enhanced)).is_err() {
            return;
        }
    }
}

// libDF switches stages per 10 ms hop on its own SNR estimate: below `min_db_thresh` it outputs a
// zero mask, above the max thresholds it skips one or both stages. Those hard switches muted quiet
// syllables and warbled at the boundaries. -15/35/35 keeps both stages on (-20/40/40 measured the
// same): PESQ +0.35..0.55 and STOI +0.03..0.04 on every chain_check mix.
fn dfn_params() -> RuntimeParams {
    let mut params = RuntimeParams::default_with_ch(1);
    (params.min_db_thresh, params.max_db_erb_thresh, params.max_db_df_thresh) = (-15.0, 35.0, 35.0);
    // Tuning overrides for the offline chain check (chain_check.rs).
    if cfg!(test) {
        let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<f32>().ok());
        params.atten_lim_db = env("DFN_ATTEN_DB").unwrap_or(params.atten_lim_db);
        params.min_db_thresh = env("DFN_MIN_DB").unwrap_or(params.min_db_thresh);
        params.max_db_erb_thresh = env("DFN_MAX_ERB_DB").unwrap_or(params.max_db_erb_thresh);
        params.max_db_df_thresh = env("DFN_MAX_DF_DB").unwrap_or(params.max_db_df_thresh);
        if let Some(beta) = env("DFN_POST_FILTER") {
            (params.post_filter, params.post_filter_beta) = (beta > 0.0, beta);
        }
    }
    params
}

// Average suppressor time per 10 ms block over a window, as Discord's CPU-overuse check does.
#[derive(Default)]
struct Overrun {
    spent: Duration,
    blocks: u32,
    slow: u32,
}

impl Overrun {
    fn record(&mut self, spent: Duration) -> bool {
        self.spent += spent;
        self.blocks += 1;
        if self.blocks < OVERRUN_WINDOW {
            return false;
        }
        let over = self.spent / self.blocks > OVERRUN_PER_BLOCK;
        *self = Self { slow: if over { self.slow + 1 } else { 0 }, ..Self::default() };
        self.slow >= OVERRUN_WINDOWS
    }
}

fn front_config(echo: bool, noise: NoiseSuppression) -> Config {
    Config {
        echo_canceller: echo.then(EchoCanceller::default),
        noise_suppression: (noise == NoiseSuppression::Standard).then(sonora::config::NoiseSuppression::default),
        pipeline: full_band(),
        ..Default::default()
    }
}

// Discord's AGC2 (MediaEngineStore `eQ`): adaptive digital only, 5 dB headroom, 50 dB max gain,
// 15 dB initial, 6 dB/s, -50 dBFS max output noise. `AdaptiveDigital::default()` is exactly that.
fn back_config(gain: bool) -> Config {
    Config {
        gain_controller2: gain.then(|| GainController2 { adaptive_digital: Some(AdaptiveDigital::default()), ..Default::default() }),
        pipeline: full_band(),
        ..Default::default()
    }
}

// sonora defaults to 32 kHz internally: every block went 48 -> 32 -> 48 kHz, losing all above
// 16 kHz before the neural suppressor (trained on full band) saw it. Discord's APM runs at 48 kHz.
fn full_band() -> Pipeline {
    // APM_32K: the old rate, for before/after runs of the offline chain check.
    let rate = if cfg!(test) && std::env::var_os("APM_32K").is_some() { MaxProcessingRate::Rate32kHz } else { MaxProcessingRate::Rate48kHz };
    Pipeline { maximum_internal_processing_rate: rate, ..Default::default() }
}

fn fold(stereo: &[f32; BLOCK * 2], mono: &mut [f32; BLOCK]) {
    stereo.as_chunks::<2>().0.iter().zip(mono).for_each(|([l, r], dst)| *dst = (l + r) * 0.5);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::fixtures::{Noise, rms, scaled_to, speech};

    // Runs mono audio through a processor in 20 ms frames.
    fn run(processor: &Processor, mono: &[f32]) -> (Vec<f32>, Vec<Block>) {
        let (mut out, mut blocks) = (Vec::with_capacity(mono.len()), Vec::new());
        for chunk in mono.as_chunks::<{ FRAME_LEN / 2 }>().0 {
            let mut frame = [0.0; FRAME_LEN];
            frame.as_chunks_mut::<2>().0.iter_mut().zip(chunk).for_each(|(pair, &s)| *pair = [s, s]);
            blocks.extend(processor.capture(&mut frame, MicUse::Sending));
            out.extend(frame.as_chunks::<2>().0.iter().map(|[l, _]| *l));
        }
        (out, blocks)
    }

    // SNR of `output` against `clean`, after finding the processing delay (on one second) and the
    // best gain (on everything after the first second, which lets adaptation settle).
    fn snr_db(clean: &[f32], output: &[f32]) -> f32 {
        const MAX_DELAY: usize = 2400;
        let rate = SAMPLE_RATE as usize;
        let len = clean.len().min(output.len()) - rate - MAX_DELAY;
        let dot = |delay: usize, n: usize| -> f32 { clean[rate..rate + n].iter().zip(&output[rate + delay..]).map(|(a, b)| a * b).sum() };
        let delay = (0..MAX_DELAY).max_by(|&a, &b| dot(a, rate).total_cmp(&dot(b, rate))).unwrap_or(0);
        let (c, o) = (&clean[rate..rate + len], &output[rate + delay..rate + delay + len]);
        let gain = dot(delay, len) / c.iter().map(|a| a * a).sum::<f32>();
        let error: f32 = c.iter().zip(o).map(|(a, b)| (b - gain * a).powi(2)).sum();
        let signal: f32 = c.iter().map(|a| (gain * a).powi(2)).sum();
        10.0 * (signal / error).log10()
    }

    #[test]
    fn deep_filter_net_removes_noise_from_speech() {
        let clean = scaled_to(speech(6.0), 0.1);
        let mut noise = Noise(7);
        let noisy: Vec<f32> = clean.iter().map(|s| s + noise.next(0.1 * 3f32.sqrt())).collect();
        let before = snr_db(&clean, &noisy);

        let processor = Processor::new(false, NoiseSuppression::Advanced, false);
        processor.wait_for_model();
        let (enhanced, _) = run(&processor, &noisy);
        let after = snr_db(&clean, &enhanced);
        println!("DeepFilterNet: SNR {before:.1} dB -> {after:.1} dB");
        assert!(before.abs() < 1.0, "fixture is mixed at 0 dB SNR: {before}");
        assert!(after - before > 6.0, "DeepFilterNet improves SNR by more than 6 dB: {before:.1} -> {after:.1}");
    }

    #[test]
    fn suppressors_quiet_steady_noise_and_off_leaves_audio_alone() {
        let mut noise = Noise(1);
        let white: Vec<f32> = (0..SAMPLE_RATE as usize * 2).map(|_| noise.next(0.05)).collect();
        let tail = |s: &[f32]| rms(&s[s.len() - SAMPLE_RATE as usize / 2..]);
        for mode in [NoiseSuppression::Standard, NoiseSuppression::Advanced] {
            let processor = Processor::new(false, mode, false);
            if mode == NoiseSuppression::Advanced {
                processor.wait_for_model();
            }
            let (out, _) = run(&processor, &white);
            let ratio = tail(&out) / tail(&white);
            assert!(ratio < 0.5, "{mode:?} attenuates white noise: {ratio}");
        }

        let mut untouched = [0.25; FRAME_LEN];
        Processor::new(false, NoiseSuppression::Off, false).capture(&mut untouched, MicUse::Sending);
        assert!(untouched.iter().all(|&s| s == 0.25), "all processing off leaves audio alone");

        let switched = Processor::new(false, NoiseSuppression::Off, false);
        switched.set(None, Some(NoiseSuppression::Standard), None);
        assert_eq!(switched.noise(), NoiseSuppression::Standard, "switches live");
    }

    #[test]
    fn a_muted_mic_skips_deep_filter_net_for_rnnoise() {
        let noisy: Vec<[f32; FRAME_LEN]> = {
            let mut noise = Noise(3);
            (0..25).map(|_| std::array::from_fn(|_| noise.next(0.05))).collect()
        };
        let run = |processor: &Processor, mic_use: MicUse| -> Vec<f32> {
            noisy.iter().flat_map(|frame| {
                let mut frame = *frame;
                processor.capture(&mut frame, mic_use);
                frame
            }).collect()
        };
        let muted = Processor::new(false, NoiseSuppression::Advanced, false);
        muted.wait_for_model();
        let rnnoise = Processor::new(false, NoiseSuppression::Advanced, false);
        rnnoise.wait_for_model();
        if let Ok(mut state) = rnnoise.state.lock() {
            state.neural.dfn = None;
        }
        let sending = Processor::new(false, NoiseSuppression::Advanced, false);
        sending.wait_for_model();
        let watched = run(&muted, MicUse::Watching);
        assert_eq!(watched, run(&rnnoise, MicUse::Sending), "muted, RNNoise stands in");
        assert_ne!(watched, run(&sending, MicUse::Sending), "sending uses DeepFilterNet");
    }

    #[test]
    fn analysis_tells_speech_from_silence() {
        let processor = Processor::new(false, NoiseSuppression::Off, false);
        let (_, silent) = run(&processor, &vec![0.0; SAMPLE_RATE as usize]);
        assert!(silent.iter().all(|b| !b.vad && b.speech < 0.1 && b.db == SILENCE_DB));
        let (_, voiced) = run(&processor, &scaled_to(speech(3.0), 0.1));
        let heard = |f: fn(&Block) -> bool| voiced.iter().filter(|b| f(b)).count() as f32 / voiced.len() as f32;
        assert!(heard(|b| b.vad) > 0.3, "WebRTC VAD hears the syllables");
        assert!(voiced.iter().any(|b| b.speech > 0.5), "RNNoise gives speech a high probability");
    }

    #[test]
    fn agc_matches_discords_config() {
        let discord = AdaptiveDigital {
            headroom_db: 5.0,
            max_gain_db: 50.0,
            initial_gain_db: 15.0,
            max_gain_change_db_per_second: 6.0,
            max_output_noise_level_dbfs: -50.0,
        };
        let config = back_config(true).gain_controller2.unwrap();
        assert_eq!(config.adaptive_digital, Some(discord));
        assert!(!config.input_volume_controller, "Discord: enableAnalog false");
    }

    #[test]
    fn overrun_trips_only_on_a_slow_average() {
        let mut meter = Overrun::default();
        assert!(!(0..OVERRUN_WINDOW).any(|_| meter.record(Duration::from_millis(3))));
        let mut window = |ms| (0..OVERRUN_WINDOW).map(|_| meter.record(Duration::from_millis(ms))).last();
        assert_eq!([9, 9, 3, 9, 9, 9].map(&mut window), [false, false, false, false, false, true].map(Some));
    }

    // Per-frame cost of the full chain; run with `--ignored --nocapture` to see the numbers.
    #[test]
    #[ignore = "timing benchmark"]
    fn bench_per_frame_cost() {
        let mut noise = Noise(3);
        let audio: Vec<f32> = scaled_to(speech(10.0), 0.1).iter().map(|s| s + noise.next(0.05)).collect();
        for (label, echo, mode, gain) in [
            ("off", false, NoiseSuppression::Off, false),
            ("standard + AEC + AGC", true, NoiseSuppression::Standard, true),
            ("deepfilternet", false, NoiseSuppression::Advanced, false),
            ("deepfilternet + AEC + AGC", true, NoiseSuppression::Advanced, true),
        ] {
            let loading = Instant::now();
            let processor = Processor::new(echo, mode, gain);
            if mode == NoiseSuppression::Advanced {
                processor.wait_for_model();
                println!("{label}: model ready after {:?}", loading.elapsed());
            }
            let frames = audio.len() / (FRAME_LEN / 2);
            let started = Instant::now();
            run(&processor, &audio);
            let per_frame = started.elapsed() / frames as u32;
            println!("{label}: {per_frame:?} per 20 ms frame ({:.1}% of real time)", per_frame.as_secs_f64() / 0.020 * 100.0);
        }
    }
}
