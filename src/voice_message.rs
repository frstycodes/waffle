//! Recording a voice message: the microphone straight to an Opus file with the waveform Discord draws, kept in the
//! channel's composer until it's sent or thrown away.
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui_kit::{AppContext as _, Context, FocusHandle, Task, WeakEntity, Window};

use crate::{
    Waffle, attachments,
    audio::AudioPlayback,
    discord::{Channel, ChannelKind, perm},
    icons::Glyph,
    voice::{self, VoiceSettings},
};

mod ogg;
pub(crate) use ogg::file as ogg_file;
mod view;

const RATE: usize = 48_000;
const FRAME: usize = 960;
const BITRATE: i32 = 32_000;
// The most one packet may take, as Opus advises.
const PACKET_MAX: usize = 4_000;
const LONGEST: Duration = Duration::from_millis(1_199_500);
const SHORTEST: Duration = Duration::from_millis(500);
// The waveform Discord takes: at most this many levels, one byte each.
const WAVE_MAX: usize = 256;
// One level per tenth of a second, five frames.
const LEVEL_FRAMES: usize = 5;
const TICK: Duration = Duration::from_millis(100);
const RATES: [f32; 4] = [1., 1.5, 2., 0.75];
const FILE: &str = "voice-message.ogg";

/// A finished recording.
#[derive(Clone)]
struct Take {
    file: Arc<Vec<u8>>,
    length: Duration,
    waveform: Vec<u8>,
}

#[derive(Default)]
struct Heard {
    samples: usize,
    levels: Vec<u8>, // lint-allow(unbounded-growth): ten a second for at most twenty minutes
    failed: bool,
    take: Option<Take>,
}

// The microphone's thread. Dropping it stops the recording.
struct Recorder {
    stop: Arc<AtomicBool>,
    heard: Arc<Mutex<Heard>>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn length(samples: usize) -> Duration {
    Duration::from_secs_f64(samples as f64 / RATE as f64)
}

// How loud a stretch is as a byte, lifted so quiet speech still shows.
fn level(samples: &[f32]) -> u8 {
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32;
    ((mean.sqrt() * 2.).min(1.).powf(0.6) * 255.) as u8
}

// `levels` averaged down to what Discord takes.
fn waveform(levels: &[u8]) -> Vec<u8> {
    if levels.len() <= WAVE_MAX {
        return levels.to_vec();
    }
    let edge = |k: usize| k * levels.len() / WAVE_MAX;
    (0..WAVE_MAX)
        .map(|k| {
            let share = &levels[edge(k)..edge(k + 1)];
            (share.iter().map(|l| u32::from(*l)).sum::<u32>() / share.len().max(1) as u32) as u8
        })
        .collect()
}

impl Recorder {
    fn start(settings: VoiceSettings) -> Self {
        let recorder = Self { stop: Arc::default(), heard: Arc::default() };
        let (stop, heard) = (recorder.stop.clone(), recorder.heard.clone());
        let spawned = std::thread::Builder::new().name("waffle-voice-message".into()).spawn(move || {
            let take = record(&settings, &stop, &heard);
            if let Ok(mut heard) = heard.lock() {
                match take {
                    Ok(take) => heard.take = Some(take),
                    Err(error) => {
                        eprintln!("voice message: {error}");
                        heard.failed = true;
                    }
                }
            }
        });
        if spawned.is_err()
            && let Ok(mut heard) = recorder.heard.lock()
        {
            heard.failed = true;
        }
        recorder
    }
}

// Blocking, until `stop` or the longest a voice message may be.
fn record(settings: &VoiceSettings, stop: &AtomicBool, heard: &Mutex<Heard>) -> Result<Take, String> {
    let mut encoder = opus::Encoder::new(RATE as u32, opus::Channels::Mono, opus::Application::Voip).map_err(|e| e.to_string())?;
    encoder.set_bitrate(opus::Bitrate::Bits(BITRATE)).map_err(|e| e.to_string())?;
    let (mut packets, mut stretch, mut levels) = (Vec::new(), Vec::new(), Vec::new());
    let mut broken = None;
    voice::listen(settings, |sound| {
        if let Some(sound) = sound {
            let frame: Vec<f32> = sound.as_chunks::<2>().0.iter().map(|[l, r]| (l + r) / 2.).collect();
            match encoder.encode_vec_float(&frame, PACKET_MAX) {
                Ok(packet) => packets.push(packet),
                Err(error) => {
                    broken = Some(error.to_string());
                    return false;
                }
            }
            stretch.extend(frame);
            let full = stretch.len() >= FRAME * LEVEL_FRAMES;
            if full {
                levels.push(level(&stretch));
                stretch.clear();
            }
            if let Ok(mut heard) = heard.lock() {
                heard.samples = packets.len() * FRAME;
                if full {
                    heard.levels = levels.clone();
                }
            }
        }
        !stop.load(Ordering::Relaxed) && length(packets.len() * FRAME) < LONGEST
    })?;
    if let Some(error) = broken {
        return Err(error);
    }
    Ok(Take { length: length(packets.len() * FRAME), waveform: waveform(&levels), file: Arc::new(ogg::file(&packets, FRAME)) })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Recording,
    // Stop pressed; the file is on its way.
    Stopping,
    Held,
    Sending,
}

/// The recorder in a channel's composer. Its own entity: it redraws ten times a second while it runs.
pub(crate) struct VoiceNote {
    waffle: WeakEntity<Waffle>,
    pub(crate) channel_id: String,
    stage: Stage,
    recorder: Recorder,
    take: Option<Take>,
    // Send pressed while it was still recording.
    send_when_ready: bool,
    playback: Option<AudioPlayback>,
    rate: usize,
    focus: FocusHandle,
    _tick: Task<()>,
}

impl VoiceNote {
    fn new(waffle: WeakEntity<Waffle>, channel_id: String, recorder: Recorder, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        Self { waffle, channel_id, stage: Stage::Recording, recorder, take: None, send_when_ready: false, playback: None, rate: 0, focus: cx.focus_handle(), _tick: tick }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        match self.stage {
            Stage::Recording | Stage::Stopping => {
                let Some((failed, take)) = self.recorder.heard.lock().ok().map(|mut heard| (heard.failed, heard.take.take())) else { return };
                let (waffle, note) = (self.waffle.clone(), cx.entity_id());
                if failed {
                    waffle.update(cx, |waffle, cx| waffle.voice_note_failed(note, cx)).ok();
                    return;
                }
                if let Some(take) = take {
                    self.stage = Stage::Held;
                    let short = take.length < SHORTEST;
                    self.take = Some(take);
                    if short || self.send_when_ready {
                        // Out of this entity's own update, which the next step reads.
                        cx.defer(move |cx| {
                            waffle.update(cx, |waffle, cx| if short { waffle.discard_voice_note(cx) } else { waffle.send_voice_note(cx) }).ok();
                        });
                    }
                } else if self.stage == Stage::Recording && waffle.read_with(cx, |waffle, _| !waffle.shows_channel(&self.channel_id)).unwrap_or(false) {
                    self.stop(cx);
                    waffle.update(cx, |waffle, cx| waffle.voice_note_left(cx)).ok();
                }
                cx.notify();
            }
            Stage::Held if self.playback.as_ref().is_some_and(AudioPlayback::is_playing) => cx.notify(),
            Stage::Held | Stage::Sending => {}
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if self.stage == Stage::Recording {
            self.recorder.stop.store(true, Ordering::Relaxed);
            self.set_stage(Stage::Stopping, cx);
        }
    }

    fn set_stage(&mut self, stage: Stage, cx: &mut Context<Self>) {
        self.stage = stage;
        cx.notify();
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.playback.is_none() {
            let clip = self.take.as_ref().map(|take| crate::audio::decode(&take.file).and_then(AudioPlayback::open));
            match clip {
                Some(Ok(mut playback)) => {
                    playback.set_rate(RATES[self.rate]);
                    self.playback = Some(playback);
                }
                Some(Err(error)) => {
                    self.waffle.update(cx, |waffle, cx| waffle.show_failure(error, cx)).ok();
                    return;
                }
                None => return,
            }
        }
        if let Some(playback) = &mut self.playback {
            if playback.is_playing() { playback.pause() } else { playback.play() }
        }
        cx.notify();
    }

    fn next_rate(&mut self, cx: &mut Context<Self>) {
        self.rate = (self.rate + 1) % RATES.len();
        if let Some(playback) = &mut self.playback {
            playback.set_rate(RATES[self.rate]);
        }
        cx.notify();
    }
}

/// Starts a recording. Ctrl+Shift+D deafens on Windows and Linux.
pub(crate) const RECORD_KEY: &str = if cfg!(target_os = "macos") { "ctrl+shift+d" } else { "alt+r" };

impl Waffle {
    pub(crate) fn can_send_voice(&self, channel: &Channel) -> bool {
        channel.kind == ChannelKind::Dm || (self.can_attach(channel) && self.can_in(&channel.id, perm::SEND_VOICE_MESSAGES))
    }

    /// The + menu's Record Voice Message, and its keys in the box: false where one can't be sent.
    pub(crate) fn start_voice_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(channel) = self.compose_channel().cloned() else { return false };
        if !self.can_send_voice(&channel) || channel.kind == ChannelKind::Forum || crate::discord::is_unmade(&channel.id) || !self.pending_files.is_empty() || self.staged_sticker().is_some() || self.composer_guard().is_some() {
            return false;
        }
        if let Some(note) = &self.desk.voice_note {
            if note.read(cx).channel_id != channel.id {
                self.confirm("You have an unsent voice message", "Send or discard it before you record another one.", "Discard Unsent Voice Message", |this, window, cx| {
                    this.discard_voice_note(cx);
                    this.start_voice_note(window, cx);
                }, cx);
                self.set_dialog_instead("Return to Unsent Voice Message", |this, _, cx| this.return_to_voice_note(cx));
            }
            return true;
        }
        let recorder = Recorder::start(self.prefs.voice_settings());
        self.hold_voice_note(channel.id, recorder, window, cx);
        true
    }

    fn hold_voice_note(&mut self, channel_id: String, recorder: Recorder, window: &mut Window, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let note = cx.new(|cx| VoiceNote::new(waffle, channel_id, recorder, cx));
        note.read(cx).focus.clone().focus(window, cx);
        self.desk.voice_note = Some(note);
        self.redraw_main(cx);
    }

    // Whether `channel_id` is open: as the channel, or in the thread pane.
    fn shows_channel(&self, channel_id: &str) -> bool {
        [self.channel.as_ref(), self.thread_in_pane()].into_iter().flatten().any(|c| c.id == channel_id)
    }

    fn voice_note_failed(&mut self, note: gpui_kit::EntityId, cx: &mut Context<Self>) {
        self.desk.voice_note.take_if(|n| n.entity_id() == note);
        self.show_failure("Failed to start recording", cx);
        self.redraw_main(cx);
    }

    fn voice_note_left(&mut self, cx: &mut Context<Self>) {
        let action = crate::toast::ToastAction { glyph: Glyph::Mic, detail: Some("You have an unsent voice message".into()), label: "Return".into(), run: std::rc::Rc::new(|this, cx| this.return_to_voice_note(cx)) };
        self.show_toast_action("Voice message recording stopped.", action, cx);
    }

    fn return_to_voice_note(&mut self, cx: &mut Context<Self>) {
        let Some(channel_id) = self.desk.voice_note.as_ref().map(|n| n.read(cx).channel_id.clone()) else { return };
        let guild = self.guilds.iter().find(|g| g.channel(&channel_id).is_some()).map_or("@me", |g| g.id.as_str());
        let link = format!("https://discord.com/channels/{guild}/{channel_id}");
        let (main, this) = (self.main_window, cx.weak_entity());
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| this.update(cx, |this, cx| this.open_link(&link, window, cx))).ok();
        });
    }

    pub(crate) fn discard_voice_note(&mut self, cx: &mut Context<Self>) {
        self.desk.voice_note = None;
        self.redraw_main(cx);
    }

    /// Sends the recording, once it's written. It stays in the composer until Discord has it.
    pub(crate) fn send_voice_note(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(note)) = (self.client.clone(), self.desk.voice_note.clone()) else { return };
        if self.counting_down() {
            self.send_error = Some("Slowmode is on. Send it when the countdown ends.".into());
            return self.redraw_main(cx);
        }
        let ready = note.update(cx, |note, cx| {
            match note.stage {
                Stage::Recording => {
                    note.send_when_ready = true;
                    note.stop(cx);
                    return None;
                }
                Stage::Stopping | Stage::Sending => return None,
                Stage::Held => {}
            }
            note.playback = None;
            note.set_stage(Stage::Sending, cx);
            Some((note.channel_id.clone(), note.take.clone()?))
        });
        let Some((channel_id, take)) = ready else { return };
        let here = self.compose_channel().is_some_and(|c| c.id == channel_id);
        let (reply, ping) = (self.replying.take_if(|_| here), self.reply_ping);
        let nonce = crate::nonce();
        let bytes = take.file.clone();
        let saved = cx.background_spawn(async move { attachments::save_made(FILE, &bytes) });
        cx.spawn(async move |this, cx| {
            let sent = match saved.await {
                Ok(path) => {
                    let sent = client.post_voice(&channel_id, &path, take.length.as_secs_f64(), &take.waveform, &nonce, reply.as_ref().map(|r| (r.id.as_str(), ping))).await;
                    attachments::discard(&path);
                    sent
                }
                Err(error) => Err(error.into()),
            };
            this.update(cx, |this, cx| {
                match sent {
                    Ok(_) => {
                        this.desk.voice_note.take_if(|n| *n == note);
                        this.slowmode_sent(&channel_id, cx);
                    }
                    Err(error) => {
                        eprintln!("voice message: {}", error.text);
                        note.update(cx, |note, cx| note.set_stage(Stage::Held, cx));
                        if this.compose_channel().is_some_and(|c| c.id == channel_id) && this.replying.is_none() {
                            this.replying = reply;
                        }
                        this.show_failure("Couldn't send your voice message. Please try again.", cx);
                    }
                }
                this.redraw_main(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one send, then it ends
        .detach();
        self.redraw_main(cx);
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    /// The demo's recorder: made-up levels, no microphone. `held` shows it stopped.
    pub(crate) fn demo_voice_note(&mut self, held: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel_id) = self.compose_channel().map(|c| c.id.clone()) else { return };
        let levels: Vec<u8> = (0..184u32).map(|i| (40 + (i * 37 % 97) + (i / 6 * 53 % 110)) as u8).collect();
        let samples = levels.len() * FRAME * LEVEL_FRAMES;
        let heard = Heard { samples, levels: levels.clone(), ..Default::default() };
        self.hold_voice_note(channel_id, Recorder { stop: Arc::default(), heard: Arc::new(Mutex::new(heard)) }, window, cx);
        if let Some(note) = self.desk.voice_note.as_ref().filter(|_| held) {
            note.update(cx, |note, _| {
                note.stage = Stage::Held;
                note.take = Some(Take { file: Arc::default(), length: length(samples), waveform: waveform(&levels) });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_fits_what_discord_takes() {
        assert_eq!(waveform(&[1, 2, 3]), [1, 2, 3]);
        let long = waveform(&vec![90; 11_995]);
        assert_eq!((long.len(), long[0], long[255]), (WAVE_MAX, 90, 90));
    }

    #[test]
    fn silence_is_flat_and_speech_is_not() {
        assert_eq!(level(&[0.; 4800]), 0);
        assert!(level(&[0.05; 4800]) > 50);
        assert_eq!(level(&[1.; 4800]), 255);
        assert_eq!(level(&[]), 0);
    }
}
