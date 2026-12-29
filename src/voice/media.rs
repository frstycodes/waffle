// Media over UDP: mic → processing → Opus → DAVE → AEAD → socket and the reverse into the mixer;
// H.264 video received and decoded into frames; our camera and Go Live sent as H.264. Runs on
// plain threads: cpal, Opus, OpenH264, capture callbacks and blocking UDP are all synchronous.

use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    io::ErrorKind,
    net::UdpSocket,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering},
        mpsc::{self as std_mpsc, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use ::rtp::{
    codecs::h264::H264Payloader,
    header::Header,
    packet::Packet,
    packetizer::Payloader,
};
use bytes::Bytes;
use davey::{Codec, DaveSession, MediaType, OPUS_SILENCE_PACKET};
use futures::channel::mpsc::UnboundedSender;
use opus::{Application, Channels, Encoder};
use rtcp::{
    payload_feedbacks::picture_loss_indication::PictureLossIndication,
    transport_feedbacks::transport_layer_nack::{TransportLayerNack, nack_pairs_from_sequence_numbers},
};
use serde_json::json;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use video_in::VideoIn;

use super::{
    InputMode, MicLevel, QOS_TOS, Role, ShareSource, Shared, Ssrcs, VideoKind, VideoSource, VoiceEvent,
    audio::{AudioSettings, FRAME_LEN, FRAME_SAMPLES, Mixer, SAMPLE_RATE},
    dsp::MicUse,
    feedback::{self, Feedback, Remote},
    nack::{self, NackRequester},
    playout::Playout,
    issues,
    rtp::{self, Cipher},
    vad::{Gate, InputWatch, PreRoll},
    video::{self, FrameAssembler, Picture, VideoDecoder, VideoEncoder, VideoFrame},
};

mod cadence;
mod camera_out;
mod go_live;
#[cfg(test)]
mod test_link;
mod video_in;

const DAVE_MARKER: [u8; 2] = [0xfa, 0xfa];
const SILENCE_FRAMES: u8 = 5;
// Discord's, for a call and for a channel that names none.
pub const BITRATE: i32 = 64_000;
// Discord's `packetLossRate`.
const EXPECTED_LOSS_PERCENT: i32 = 30;
const QUIET_AFTER: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_millis(100);
const CAMERA_POLL: Duration = Duration::from_millis(200);
// While a picture waits for a keyframe it asks again this often (libwebrtc's max_wait_for_keyframe).
const KEYFRAME_REQUEST_GAP: Duration = Duration::from_millis(200);
// A frame with a gap waits this long at least for resends, and no longer than a sender keeps them.
const MIN_RESEND_WAIT: Duration = Duration::from_millis(300);
const MAX_RESEND_WAIT: Duration = Duration::from_secs(1);
// The fewest keyframes we send while streaming, however many viewers ask.
const KEYFRAME_MIN_GAP: Duration = Duration::from_millis(500);
const RECV_BUFFER: usize = 4 << 20;
// Frames waiting for a picture's decoder, two seconds at 60 fps: a dropped frame costs a keyframe, so
// a slow moment is waited out, not dropped. They're still encoded, so small.
const DECODE_QUEUE: usize = 120;
// The access unit delimiter and filler NAL types. The H.264 payloader drops them, so they are taken
// out before DAVE encrypts the frame: a viewer must reassemble exactly the bytes that were sealed.
const UNSENT_NAL_TYPES: [u8; 2] = [9, 12];
// A silence frame this often while not talking keeps the UDP path (NAT mapping) open.
const KEEPALIVE: Duration = Duration::from_secs(5);
// Mic level events go out every this many 20 ms frames (25 per second).
const LEVEL_EVERY: u32 = 2;
pub const CAMERA_SIZE: (u32, u32) = (1280, 720);
pub const CAMERA_FPS: u32 = 30;
const CAMERA_QUIET_AFTER: Duration = Duration::from_secs(15);
// `GoLiveOptions::resolution == 0` (source size) is still capped here.
const SOURCE_SIZE_CAP: (u32, u32) = (3840, 2160);
const VIDEO_MTU: usize = 1200;
const VIDEO_CLOCK_HZ: u128 = 90_000;
const STREAM_AUDIO_BITRATE: i32 = 128_000;

// 16:9 bounds for a Go Live height.
pub fn go_live_size(resolution: u32) -> (u32, u32) {
    match resolution {
        0 => SOURCE_SIZE_CAP,
        height => ((height * 16 / 9) & !1, height),
    }
}

// Roughly 0.09 bits per pixel, which keeps screen text sharp in H.264 baseline.
pub fn video_bitrate(width: u32, height: u32, fps: u32) -> u32 {
    ((width as f64 * height as f64 * fps as f64 * 0.09) as u32).clamp(300_000, 8_000_000)
}

pub struct Link {
    pub socket: UdpSocket,
    pub ssrc: u32,
    // Our outgoing video SSRCs, from the voice ready payload.
    pub video_ssrc: u32,
    pub rtx_ssrc: u32,
    pub cipher: Cipher,
    pub dave: Arc<Mutex<DaveSession>>,
    pub e2ee: Arc<AtomicBool>,
    pub shared: Arc<Shared>,
    pub role: Role,
    // What a Broadcast connection starts out sharing; None on the others.
    pub share: Option<super::share::Share>,
    pub my_id: String,
    pub events: UnboundedSender<VoiceEvent>,
    pub ws: UnboundedSender<WsMessage>,
    // One nonce counter for every packet sealed with this key (RTP and RTCP): a repeat breaks AES-GCM.
    pub nonce: AtomicU32,
    // Set when a viewer asks for a keyframe (or when sending starts).
    pub keyframe: AtomicBool,
    // The server's keyframe interval in ms (op 4 / op 14), 0 for none: a keyframe at least this often.
    pub keyframe_every: AtomicU64,
    // What the server last asked of our camera (op 15's want, 100 = full), which sets its size and bitrate.
    pub sink_want: AtomicU8,
    pub counters: Arc<Counters>,
    // The server's reports on our video, which the send loop's bitrate follows.
    pub video_loss: super::rate::LossReport,
    pub audio_sent: super::reports::AudioSent,
    // The round trip to the server, from its reports on what we send; NACKs are paced by it.
    pub rtt: super::reports::Rtt,
    // Where our outgoing video is, for a camera's send loop to carry on from the last one's.
    pub video_out: VideoClock,
    // From `connection_id`: tags this connection's tracks in the shared mixer.
    pub connection: u32,
}

// One RTP stream's sequence numbers and clock. They belong to its SSRC, not to a send loop: a camera switched
// mid-call starts another loop, and libwebrtc's receivers drop a stream that jumps back as old packets.
pub struct VideoClock {
    started: Instant,
    sequence: AtomicU16,
}

impl Default for VideoClock {
    fn default() -> Self {
        Self { started: Instant::now(), sequence: AtomicU16::new(rand::random()) }
    }
}

impl VideoClock {
    fn next_sequence(&self) -> u16 {
        self.sequence.fetch_add(1, Ordering::Relaxed)
    }

    fn timestamp(&self, taken: Instant) -> u32 {
        (taken.duration_since(self.started).as_micros() * VIDEO_CLOCK_HZ / 1_000_000) as u32
    }
}

// Why media didn't start: our Go Live's source can't be captured, or anything else.
#[derive(Debug)]
pub enum StartError {
    Capture(String),
    Media(String),
}

impl From<String> for StartError {
    fn from(error: String) -> Self {
        Self::Media(error)
    }
}

static CONNECTIONS: AtomicU32 = AtomicU32::new(1);

pub fn connection_id() -> u32 {
    CONNECTIONS.fetch_add(1, Ordering::Relaxed)
}

impl Link {
    pub(super) fn next_nonce(&self) -> u32 {
        self.nonce.fetch_add(1, Ordering::Relaxed)
    }

    // Mixer tracks are shared by the voice connection and every stream watched, whose SSRCs may collide.
    fn mix_key(&self, ssrc: u32) -> u64 {
        (u64::from(self.connection) << 32) | u64::from(ssrc)
    }

    // The sender of our video feedback (PLI, NACK). Discord's client uses its own video SSRC
    // (`RemoteUser::CreateVideoReceiveStream` takes `LocalUser::VideoSsrc()`, read in
    // discord_voice.node 0.0.422); the audio SSRC stands in if the server gave us none.
    pub(super) fn feedback_ssrc(&self) -> u32 {
        if self.video_ssrc == 0 { self.ssrc } else { self.video_ssrc }
    }
}

// Loss of what we send, as the server's RTCP reports give it. Incoming loss isn't counted: gaps in
// other people's audio mix network loss with reordering and decryption failures, and it's our own
// audio reaching the call that matters.
pub struct Counters {
    // Percent, as f32 bits; NaN until the server has reported.
    pub(super) outbound_loss: AtomicU32,
    pub(super) pings: Mutex<super::ping::Pings>,
}

impl Default for Counters {
    fn default() -> Self {
        Self { outbound_loss: AtomicU32::new(f32::NAN.to_bits()), pings: Mutex::default() }
    }
}

impl Counters {
    // The server's latest report on our audio, if it has sent one.
    pub fn outbound_loss(&self) -> Option<f32> {
        Some(f32::from_bits(self.outbound_loss.load(Ordering::Relaxed))).filter(|loss| !loss.is_nan())
    }
}

pub type Users = Arc<Mutex<HashMap<u32, String>>>;

pub fn map_ssrc(users: &Users, ssrc: u32, user_id: &str) {
    if let Ok(mut users) = users.lock() {
        users.insert(ssrc, user_id.to_owned());
    }
}

pub struct Media {
    stop: Arc<AtomicBool>,
    link: Arc<Link>,
    users: Users,
    // Audio devices; dropping it stops them. A screen capture belongs to its send loop.
    _devices: Devices,
}

impl Drop for Media {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// Binds a UDP socket to the voice server and asks it for our public address.
pub fn discover(ip: &str, port: u16, ssrc: u32) -> Result<(UdpSocket, (String, u16)), String> {
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    // A keyframe arrives as hundreds of packets at once, more than a default receive buffer holds
    // (Windows' is 64 KB, from memory; macOS's is 768 KB). The OS caps it at its own maximum.
    if let Err(e) = socket2::SockRef::from(&socket).set_recv_buffer_size(RECV_BUFFER) {
        eprintln!("voice: udp receive buffer: {e}");
    }
    socket.connect((ip, port)).map_err(|e| e.to_string())?;
    socket.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 128];
    for _ in 0..3 {
        socket.send(&rtp::discovery_request(ssrc)).map_err(|e| e.to_string())?;
        let Ok(n) = socket.recv(&mut buf) else { continue };
        if let Some(address) = rtp::discovery_response(&buf[..n]) {
            return Ok((socket, address));
        }
    }
    Err("IP discovery got no answer".into())
}

impl Media {
    // `users` (SSRC → user id) is filled by the gateway, often before media starts.
    pub fn start(link: Link, users: Users) -> Result<Self, StartError> {
        let stop = Arc::new(AtomicBool::new(false));
        let rx_socket = link.socket.try_clone().map_err(|e| e.to_string())?;
        rx_socket.set_read_timeout(Some(POLL)).map_err(|e| e.to_string())?;
        let link = Arc::new(link);
        let feedback = Feedback::new(&link)?;

        let devices: Devices = match link.role {
            Role::Broadcast => {
                go_live::start(&link, &feedback, link.share.ok_or_else(|| StartError::Capture("Nothing to share".into()))?, &stop)?;
                let (l, f, s) = (link.clone(), feedback.clone(), stop.clone());
                spawn("waffle-golive-rtcp", move || rtcp_loop(&l, &f, &rx_socket, &s))?;
                Box::new(())
            }
            Role::Voice => {
                let shared = &link.shared;
                let tos = if shared.qos { QOS_TOS } else { 0 };
                if let Err(e) = socket2::SockRef::from(&link.socket).set_tos_v4(tos) {
                    eprintln!("voice: quality of service: {e}");
                }
                let (engine, pcm) = super::audio::start(shared.audio.clone(), shared.mixer.clone(), true, super::audio::FirstOpen::Retried)?;
                let (l, s) = (link.clone(), stop.clone());
                spawn("waffle-voice-send", move || {
                    super::raise_priority();
                    send_loop(&l, pcm, &s);
                    l.shared.self_speaking.store(false, Ordering::Relaxed);
                    let _ = l.events.unbounded_send(VoiceEvent::Speaking { user_id: l.my_id.clone(), speaking: false });
                })?;
                let (l, f, s) = (link.clone(), feedback.clone(), stop.clone());
                spawn("waffle-camera-control", move || camera_out::camera_loop(&l, &f, &s))?;
                let (l, f, s, u) = (link.clone(), feedback, stop.clone(), users.clone());
                spawn("waffle-voice-recv", move || {
                    super::raise_priority();
                    recv_loop(&l, &f, &rx_socket, &s, &u);
                })?;
                Box::new(engine)
            }
            // Plays through the voice connection's mixer and speakers, so echo cancellation
            // sees everything that is played.
            Role::Watch => {
                let (l, f, s, u) = (link.clone(), feedback, stop.clone(), users.clone());
                spawn("waffle-watch-recv", move || recv_loop(&l, &f, &rx_socket, &s, &u))?;
                Box::new(())
            }
        };
        Ok(Self { stop, link, users, _devices: devices })
    }

    // Op 15 from the server: the want for our video SSRC, else for anyone.
    pub fn set_sink_wants(&self, d: &serde_json::Value) {
        let want = d[self.link.video_ssrc.to_string()].as_u64().or(d["any"].as_u64()).unwrap_or(100);
        self.link.sink_want.store(want.min(100) as u8, Ordering::Relaxed);
    }

    pub fn set_keyframe_interval(&self, ms: u64) {
        self.link.keyframe_every.store(ms, Ordering::Relaxed);
    }

    pub fn user_left(&self, user_id: &str) {
        let Ok(mut users) = self.users.lock() else { return };
        users.retain(|&ssrc, user| {
            let keep = user != user_id;
            if !keep {
                self.link.shared.mixer.remove(self.link.mix_key(ssrc));
            }
            keep
        });
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new().name(name.into()).spawn(f).map(|_| ()).map_err(|e| e.to_string())
}

fn send_loop(link: &Link, pcm: Receiver<Vec<f32>>, stop: &AtomicBool) {
    let mut encoder = match Encoder::new(SAMPLE_RATE, Channels::Stereo, Application::Voip) {
        Ok(encoder) => encoder,
        Err(e) => return eprintln!("voice: opus encoder: {e}"),
    };
    let mut bitrate = 0;
    // Discord negotiates useinbandfec=1; Opus only adds the FEC copy when it expects loss.
    let _ = encoder.set_inband_fec(true);
    let _ = encoder.set_packet_loss_perc(EXPECTED_LOSS_PERCENT);
    let mut out = RtpOut { sequence: rand::random(), timestamp: rand::random() };
    let mut pending: Vec<f32> = Vec::with_capacity(FRAME_LEN * 2);
    let mut frame = [0f32; FRAME_LEN];
    let mut opus_buf = [0u8; 4000];
    let (mut speaking, mut silence_left, mut priority) = (false, 0u8, false);
    let mut gate = Gate::default();
    let mut pre_roll = PreRoll::<FRAME_LEN>::default();
    let mut watch = InputWatch::default();
    let mut last_sent = Instant::now();
    let mut frames = 0u32;
    let mut failed = (false, false);

    while !stop.load(Ordering::Relaxed) {
        note_devices(link, &mut failed);
        let channel_bitrate = link.shared.voice_bitrate.load(Ordering::Relaxed);
        if bitrate != channel_bitrate {
            bitrate = channel_bitrate;
            let _ = encoder.set_bitrate(opus::Bitrate::Bits(bitrate));
        }
        match pcm.recv_timeout(POLL) {
            Ok(chunk) => pending.extend(chunk),
            // A microphone that went away delivers nothing at all.
            Err(RecvTimeoutError::Timeout) => {
                let detected = (0..POLL.as_millis() / 20).fold(None, |_, _| watch.update(super::audio::SILENCE_DB));
                link.shared.note_input(detected);
                silence_left = 0;
                pending.clear();
                pre_roll.clear();
                // The clock runs on through what the microphone didn't deliver.
                out.timestamp = out.timestamp.wrapping_add(POLL.as_millis() as u32 * (SAMPLE_RATE / 1000));
                let silence = match std::mem::take(&mut speaking) {
                    true => {
                        tell_speaking(link, false);
                        SILENCE_FRAMES
                    }
                    false => u8::from(last_sent.elapsed() >= KEEPALIVE),
                };
                for _ in 0..silence {
                    send_opus(link, &mut out, &OPUS_SILENCE_PACKET);
                    last_sent = Instant::now();
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while pending.len() >= FRAME_LEN {
            frame.copy_from_slice(&pending[..FRAME_LEN]);
            pending.drain(..FRAME_LEN);
            let audio = &link.shared.audio;
            let may_transmit = link.shared.may_transmit();
            let mic = audio.process_mic(&mut frame, if may_transmit { MicUse::Sending } else { MicUse::Watching });
            let detected = watch.update(mic.raw_db);
            link.shared.note_input(detected);
            let held = link.shared.talk_key_held.load(Ordering::Relaxed);
            let open = gate.update(link.shared.input_mode().held_for(audio.processor.latency()), audio.processor.gain(), &mic.blocks, held);
            frames = frames.wrapping_add(1);
            if frames.is_multiple_of(LEVEL_EVERY) {
                let _ = link.events.unbounded_send(VoiceEvent::InputLevel { db: mic.db, gate_open: open });
            }
            let wants = may_transmit && open;

            let first = link.shared.priority_held.load(Ordering::Relaxed);
            if wants && speaking && first != priority {
                tell_speaking(link, true);
            }
            priority = first;
            if wants != speaking {
                speaking = wants;
                silence_left = if speaking { 0 } else { SILENCE_FRAMES };
                tell_speaking(link, speaking);
                if speaking {
                    send_pre_roll(link, &mut out, &mut encoder, &mut pre_roll, &mut opus_buf);
                }
            }
            if speaking {
                super::clips::sound(super::clips::Lane::Mic, &frame);
            }
            let opus: &[u8] = if speaking {
                match encoder.encode_float(&frame, &mut opus_buf) {
                    Ok(n) => &opus_buf[..n],
                    Err(e) => {
                        eprintln!("voice: opus encode: {e}");
                        &OPUS_SILENCE_PACKET
                    }
                }
            } else if silence_left > 0 || last_sent.elapsed() >= KEEPALIVE {
                silence_left = silence_left.saturating_sub(1);
                pre_roll.clear();
                &OPUS_SILENCE_PACKET
            } else {
                // Only unsent, unmuted voice-activity audio may lead a later onset: never what came
                // before an unmute or a push-to-talk press.
                let voice_activity = matches!(link.shared.input_mode(), InputMode::VoiceActivity { .. });
                if voice_activity && link.shared.may_transmit() {
                    pre_roll.push(&frame);
                } else {
                    pre_roll.clear();
                }
                out.timestamp = out.timestamp.wrapping_add(FRAME_SAMPLES as u32);
                continue;
            };
            if let Some(packet) = seal(link, &mut out, opus) {
                let _ = link.socket.send(&packet);
                last_sent = Instant::now();
            }
        }
    }
}

// Tells the server, the UI and attenuation that we started or stopped talking.
fn tell_speaking(link: &Link, speaking: bool) {
    link.shared.self_speaking.store(speaking, Ordering::Relaxed);
    // Discord's voice activity says its lead-in (5 frames); push to talk has none.
    let delay = if matches!(link.shared.input_mode(), InputMode::VoiceActivity { .. }) { 5 } else { 0 };
    let priority = speaking && link.shared.priority_held.load(Ordering::Relaxed);
    let flags = u64::from(speaking) | if priority { super::PRIORITY_SPEAKING } else { 0 };
    let op = json!({ "op": 5, "d": { "speaking": flags, "delay": delay, "ssrc": link.ssrc } });
    let _ = link.ws.unbounded_send(WsMessage::Text(op.to_string()));
    let _ = link.events.unbounded_send(VoiceEvent::Speaking { user_id: link.my_id.clone(), speaking });
}

fn send_opus(link: &Link, out: &mut RtpOut, opus: &[u8]) {
    if let Some(packet) = seal(link, out, opus) {
        let _ = link.socket.send(&packet);
    }
}

// Raises and clears the microphone's and the speaker's issue as they fail and come back.
fn note_devices(link: &Link, failed: &mut (bool, bool)) {
    let audio = &link.shared.audio;
    let now = (audio.failure(true).is_some(), audio.failure(false).is_some());
    if now != std::mem::replace(failed, now) {
        link.shared.issue(&link.my_id, issues::MICROPHONE_FAILED, now.0);
        link.shared.issue(&link.my_id, issues::SPEAKER_FAILED, now.1);
    }
}

// At a voice onset, sends the frames that led up to it (Discord's leading blocks) with their own
// timestamps, just behind the current frame. The pre-roll only ever holds the unsent frames right
// before this one, so timestamps never repeat or go backwards.
fn send_pre_roll(link: &Link, out: &mut RtpOut, encoder: &mut Encoder, pre_roll: &mut PreRoll<FRAME_LEN>, opus_buf: &mut [u8]) {
    let behind = pre_roll.len() as u32 * FRAME_SAMPLES as u32;
    let current = out.timestamp;
    out.timestamp = current.wrapping_sub(behind);
    for frame in pre_roll.drain() {
        if let Ok(n) = encoder.encode_float(frame, opus_buf)
            && let Some(packet) = seal(link, out, &opus_buf[..n])
        {
            let _ = link.socket.send(&packet);
        }
    }
    out.timestamp = current;
}

// The mic test: the same mic chain and voice-activity gate as a call, played straight back.
pub fn mic_test_loop(
    audio: &AudioSettings,
    mixer: &Mixer,
    pcm: &Receiver<Vec<f32>>,
    mode: InputMode,
    levels: &UnboundedSender<MicLevel>,
    stop: &AtomicBool,
) {
    let mut pending: Vec<f32> = Vec::with_capacity(FRAME_LEN * 2);
    let mut frame = [0f32; FRAME_LEN];
    let mut gate = Gate::default();
    let mut watch = InputWatch::default();
    let mut frames = 0u32;
    while !stop.load(Ordering::Relaxed) {
        match pcm.recv_timeout(POLL) {
            Ok(chunk) => pending.extend(chunk),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while pending.len() >= FRAME_LEN {
            frame.copy_from_slice(&pending[..FRAME_LEN]);
            pending.drain(..FRAME_LEN);
            let mic = audio.process_mic(&mut frame, MicUse::Sending);
            let input_detected = watch.update(mic.raw_db);
            let speaking = gate.update(mode, audio.processor.gain(), &mic.blocks, false);
            // Only what a call would send: silence while the voice gate is closed.
            mixer.push(0, &frame, if speaking { 1.0 } else { 0.0 });
            frames = frames.wrapping_add(1);
            if frames.is_multiple_of(LEVEL_EVERY) && levels.unbounded_send(MicLevel { db: mic.db, speaking, input_detected }).is_err() {
                return;
            }
        }
    }
}

struct RtpOut {
    sequence: u16,
    timestamp: u32,
}

// With E2EE in force a frame that can't be DAVE-encrypted yet is dropped, never sent in the clear.
fn seal(link: &Link, out: &mut RtpOut, opus: &[u8]) -> Option<Vec<u8>> {
    let payload = if link.e2ee.load(Ordering::Relaxed) {
        let mut dave = link.dave.lock().ok()?;
        dave.encrypt_opus(opus).ok()?.into_owned()
    } else {
        opus.to_vec()
    };
    let header = rtp::header(rtp::OPUS_PAYLOAD_TYPE, false, out.sequence, out.timestamp, link.ssrc);
    let packet = link.cipher.seal(&header, &payload, link.next_nonce())?;
    link.audio_sent.sent(out.timestamp, payload.len());
    out.sequence = out.sequence.wrapping_add(1);
    out.timestamp = out.timestamp.wrapping_add(FRAME_SAMPLES as u32);
    Some(packet)
}

// Audio goes into the speaker's jitter buffer in the mixer, which decodes it as the device plays.
// Video is reassembled here and decoded on a thread per picture (`VideoIn`).
fn recv_loop(link: &Arc<Link>, feedback: &Arc<Feedback>, socket: &UdpSocket, stop: &AtomicBool, users: &Mutex<HashMap<u32, String>>) {
    let mut videos: HashMap<u32, VideoIn> = HashMap::new();
    let mut tracks: HashSet<u64> = HashSet::new();
    let mut heard: HashMap<String, Instant> = HashMap::new();
    let mut buf = [0u8; 2048];
    let mut twcc = feedback::Twcc::new(link);
    let mut sender_reports = super::reports::SenderReports::default();
    let mut prober = super::ping::Prober::default();
    let mut audio_streams: HashMap<u32, feedback::Remote> = HashMap::new();
    let speaking_events = link.role == Role::Voice;

    while !stop.load(Ordering::Relaxed) {
        sender_reports.tick(link);
        prober.tick(link);
        match socket.recv(&mut buf) {
            Ok(n) if prober.receive(link, &buf[..n]) => {}
            Ok(n) if rtp::is_rtcp(&buf[..n]) => super::reports::handle_rtcp(link, feedback, &buf[..n]),
            Ok(n) => {
                let Some((user, packet)) = open(link, users, &mut twcc, &buf[..n]) else { continue };
                let ssrc = packet.header.ssrc;
                match packet.header.payload_type {
                    rtp::OPUS_PAYLOAD_TYPE => {
                        // Through the interceptor chain for the receiver report on this stream.
                        let Some(packet) = audio_streams.entry(ssrc).or_insert_with(|| feedback.receive_audio(ssrc)).arrived(packet) else { continue };
                        let Some(opus) = dave_open(link, &user, MediaType::AUDIO, packet.payload.to_vec()) else { continue };
                        // Closing silence frames still go to the buffer: they mark a talkspurt's end.
                        if opus != OPUS_SILENCE_PACKET && heard.insert(user.clone(), Instant::now()).is_none() && speaking_events {
                            let _ = link.events.unbounded_send(VoiceEvent::Speaking { user_id: user.clone(), speaking: true });
                        }
                        let gain = match link.role {
                            Role::Watch => link.shared.stream_gain(&user),
                            _ => link.shared.listening_gain(&user),
                        };
                        let key = link.mix_key(ssrc);
                        tracks.insert(key);
                        link.shared.mixer.receive(key, packet.header.sequence_number, packet.header.timestamp, opus, gain);
                        link.shared.mixer.clip(key, link.role == Role::Voice && super::clips::allows(&user));
                    }
                    rtp::H264_PAYLOAD_TYPE => {
                        let video = match videos.entry(ssrc) {
                            Entry::Occupied(e) => e.into_mut(),
                            Entry::Vacant(_) => {
                                // Someone who reconnected sends on a new SSRC. The old picture would
                                // otherwise go on taking the retransmissions meant for this one.
                                videos.retain(|_, old| old.user != user);
                                match VideoIn::start(link, feedback, user, ssrc) {
                                    Ok(video) => videos.entry(ssrc).insert_entry(video).into_mut(),
                                    Err(err) => {
                                        eprintln!("voice: h264 decoder: {err}");
                                        continue;
                                    }
                                }
                            }
                        };
                        video.receive(packet);
                    }
                    // Each user sends one picture per connection, so the user names the stream a
                    // retransmission belongs to.
                    rtp::H264_RTX_PAYLOAD_TYPE => {
                        if let Some(video) = videos.values_mut().find(|v| v.user == user)
                            && let Some(original) = feedback::unwrap_rtx(&packet, video.ssrc)
                        {
                            video.receive(original);
                        }
                    }
                    _ => {}
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            // A connected UDP socket reports ICMP errors (port unreachable) on the next receive. The
            // link can recover, and ending the call is the gateway's call, not this thread's.
            Err(e) => socket_error(link, &e),
        }
        heard.retain(|user, at| {
            let talking = at.elapsed() < QUIET_AFTER;
            if !talking && speaking_events {
                let _ = link.events.unbounded_send(VoiceEvent::Speaking { user_id: user.clone(), speaking: false });
            }
            talking
        });
        if speaking_events {
            link.shared.others_speaking.store(!heard.is_empty(), Ordering::Relaxed);
        }
    }
    // Nobody is heard on a connection that ended; the next one says who is.
    if speaking_events {
        link.shared.others_speaking.store(false, Ordering::Relaxed);
        for user_id in heard.into_keys() {
            let _ = link.events.unbounded_send(VoiceEvent::Speaking { user_id, speaking: false });
        }
    }
    // Left in the mixer, a track would be decoded forever, and watching the same stream again
    // would land in its stale jitter buffer.
    for key in tracks {
        link.shared.mixer.remove(key);
    }
}

fn socket_error(link: &Link, e: &std::io::Error) {
    if super::debug() {
        eprintln!("[{:?}] udp receive: {e}", link.role);
    }
    thread::sleep(POLL);
}

type Devices = Box<dyn std::any::Any + Send>;

// A video source: its frames, how to encode them, and what keeps the device delivering them.
struct Feed<T> {
    frames: Receiver<T>,
    // What it shows is out of sight; the stream pauses meanwhile.
    covered: Arc<AtomicBool>,
    fps: u32,
    bitrate: u32,
    // Sharing an app or a window, Discord pauses the stream while it can't be seen, and when its
    // capture ends.
    shares_app: bool,
    _device: Devices,
}

// Encodes frames as they come (camera or screen) and sends them on our video SSRC, through the
// responder so viewers' NACKs can be answered. A feed from `changes` takes over in the same RTP stream.
// Ends when `stop` is set or the camera is dropped.
fn video_send_loop<T: Into<Picture>>(link: &Arc<Link>, feedback: &Feedback, mut feed: Feed<T>, changes: &Receiver<Feed<T>>, stop: &AtomicBool) {
    let content = if link.role == Role::Broadcast { video::Content::Screen } else { video::Content::Camera };
    let mut encoder = match VideoEncoder::new(feed.fps, feed.bitrate, content) {
        Ok(encoder) => encoder,
        Err(e) => return eprintln!("voice: h264 encoder: {e}"),
    };
    let pacer = match super::pacer::Pacer::new(feedback.send_video(link), feed.bitrate) {
        Ok(pacer) => pacer,
        Err(e) => return eprintln!("voice: video pacer: {e}"),
    };
    let mut payloader = H264Payloader::default();
    let mut fed = Instant::now();
    // Discord's viewers flag a stream under half its frame rate (error 2002, "stream-view-low-fps"),
    // so a still screen repeats its last frame at the full rate, as Discord's own capturer does; an
    // unchanged frame encodes to a few bytes.
    let mut interval = frame_interval(feed.fps);
    let mut spoke = Instant::now();
    let mut asked = super::ladder::Asked::default();
    let mut last: Option<Picture> = None;
    let streaming = link.role == Role::Broadcast;
    let cadence_of = |interval: Duration| cadence::Cadence::new(if streaming { interval } else { Duration::ZERO }, interval);
    let mut cadence = cadence_of(interval);
    // Discord's checks on what we send: frames encoded per second against its line (2005 for a stream,
    // 2013 under 10 for a camera), and a source that never delivers a first frame (2011).
    let (low_code, mut low_line) = if streaming { (issues::STREAM_SEND_LOW_FPS, issues::low_fps_line(feed.fps)) } else { (issues::CAMERA_SEND_LOW_FPS, 10.) };
    let mut rate = issues::RateMeter::new(Instant::now());
    // A camera's issues are told under "camera:{id}", apart from the stream's.
    let who = if streaming { link.my_id.clone() } else { format!("camera:{}", link.my_id) };
    let raise = |code, on| link.shared.issue(&who, code, on);
    let pause = |on: bool| {
        if link.shared.pause_stream(on) {
            // Viewers need a keyframe to pick the picture back up.
            link.keyframe.store(!on, Ordering::Relaxed);
        }
    };
    let _clipping = streaming.then(super::clips::Live::start);
    let mut last_keyframe: Option<Instant> = None;
    let mut adapt = super::rate::AdaptiveRate::new(feed.bitrate);
    let mut sent = super::stream_rate::SentMeter::new(Instant::now());
    while !stop.load(Ordering::Relaxed) {
        if let Some(bits) = sent.rate(Instant::now()).filter(|_| streaming) {
            link.shared.stream_bitrate.store(bits, Ordering::Relaxed);
        }
        if let Some(next) = changes.try_iter().last() {
            match VideoEncoder::new(next.fps, next.bitrate, content) {
                Ok(rebuilt) => encoder = rebuilt,
                Err(e) => {
                    eprintln!("voice: h264 encoder: {e}");
                    encoder.set_bitrate(next.bitrate);
                }
            }
            pacer.set_bitrate(next.bitrate);
            adapt = super::rate::AdaptiveRate::new(next.bitrate);
            (interval, low_line) = (frame_interval(next.fps), issues::low_fps_line(next.fps));
            (fed, last, last_keyframe) = (Instant::now(), None, None);
            (cadence, rate) = (cadence_of(interval), issues::RateMeter::new(fed));
            link.keyframe.store(true, Ordering::Relaxed);
            raise(issues::SCREENSHARE_OS_ERROR, false);
            // Drops the old capture.
            feed = next;
        }
        // Every viewer's request forces one, and each is the largest frame there is: answering them
        // all would flood the link and lose more packets, which brings more requests.
        let every = link.keyframe_every.load(Ordering::Relaxed);
        if every > 0 && last_keyframe.is_some_and(|at| at.elapsed() >= Duration::from_millis(every)) {
            link.keyframe.store(true, Ordering::Relaxed);
        }
        link.keyframe.fetch_or(streaming && super::clips::keyframe_due(Instant::now()), Ordering::Relaxed);
        let keyframe_due = link.keyframe.load(Ordering::Relaxed) && last_keyframe.is_none_or(|at| at.elapsed() >= KEYFRAME_MIN_GAP);
        // ScreenCaptureKit only delivers frames when the screen changes; repeating the last one
        // keeps the stream alive and lets keyframe requests be answered on a still screen.
        let next = cadence.frame(&feed.frames).map(Into::into);
        // Viewers play frames by this time: the picture's, not when its encoding or sending ended.
        let taken = Instant::now();
        match next {
            Ok(_) => cadence.took_new(taken, interval),
            Err(_) => cadence.repeated(taken, interval),
        }
        let frame = match next {
            // Our own Go Live comes back to the UI as its self-view, as the camera's does.
            Ok(frame) if streaming => {
                pause(false);
                if let Some(preview) = frame.preview() {
                    link.shared.publish_frame(&link.my_id, VideoSource::GoLive, preview);
                }
                frame
            }
            Ok(frame) => frame,
            Err(RecvTimeoutError::Timeout) if feed.shares_app && feed.covered.load(Ordering::Relaxed) => {
                pause(true);
                rate = issues::RateMeter::new(taken);
                continue;
            }
            Err(RecvTimeoutError::Timeout) => match &last {
                Some(frame) => {
                    if streaming {
                        pause(false);
                    }
                    frame.clone()
                }
                None => {
                    raise(issues::SENDER_READY_TIMEOUT, fed.elapsed() >= issues::READY_TIMEOUT);
                    continue;
                }
            },
            // The capture ended under a stream that goes on, until another source is picked. A whole
            // screen's only ends when the OS stops it (Discord's 3004).
            Err(RecvTimeoutError::Disconnected) if streaming => {
                match feed.shares_app {
                    true => pause(true),
                    false => raise(issues::SCREENSHARE_OS_ERROR, true),
                }
                rate = issues::RateMeter::new(taken);
                thread::sleep(POLL);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return clear_send_issues(link, &who, low_code),
        };
        if last.is_none() {
            raise(issues::SENDER_READY_TIMEOUT, false);
        }
        if keyframe_due {
            link.keyframe.store(false, Ordering::Relaxed);
            last_keyframe = Some(Instant::now());
            encoder.force_keyframe();
        }
        // A camera sends what the server asks (its ladder rung's size and bitrate; nothing at want 0), and
        // drops to the rung's quiet rate after 15 s without speaking, or at once when muted, as Discord's.
        let frame = match streaming {
            true => frame,
            false => {
                let want = link.sink_want.load(Ordering::Relaxed);
                if let Some(next) = asked.change(want) {
                    match VideoEncoder::new(feed.fps, next.bitrate(), content) {
                        Ok(rebuilt) => encoder = rebuilt,
                        Err(e) => {
                            eprintln!("voice: h264 encoder: {e}");
                            encoder.set_bitrate(next.bitrate());
                        }
                    }
                    pacer.set_bitrate(next.bitrate());
                    adapt = super::rate::AdaptiveRate::new(next.bitrate());
                }
                let rung = asked.rung();
                if link.shared.self_speaking.load(Ordering::Relaxed) {
                    spoke = Instant::now();
                }
                let quiet = link.shared.muted.load(Ordering::Relaxed) || spoke.elapsed() >= CAMERA_QUIET_AFTER;
                interval = frame_interval(if quiet { rung.quiet_fps.min(feed.fps) } else { feed.fps });
                // Nobody watches: nothing is sent, and that's no low frame rate. Whoever comes back needs a keyframe.
                if want == 0 {
                    last = Some(frame);
                    rate = issues::RateMeter::new(taken);
                    raise(low_code, false);
                    link.keyframe.store(true, Ordering::Relaxed);
                    continue;
                }
                match frame {
                    Picture::Pixels(pixels) if pixels.width > rung.width => Picture::Pixels(Arc::new(pixels.fit(rung.width, rung.height))),
                    frame => frame,
                }
            }
        };
        if let Some(target) = adapt.next(Instant::now(), &link.video_loss, pacer.backlog(), link.rtt.get()) {
            encoder.set_bitrate(target);
            pacer.set_bitrate(target);
        }
        let unit = encoder.encode_picture(&frame);
        last = Some(frame);
        let Some(unit) = unit else { continue };
        if streaming {
            super::clips::video(&unit, taken);
        }
        rate.frame();
        if let Some(sent) = rate.rate(Instant::now()) {
            raise(low_code, sent < low_line);
        }
        let Some(sealed) = dave_seal_video(link, &video::without_nal_types(&unit, &UNSENT_NAL_TYPES)) else {
            // Viewers never get this frame, and the ones after it build on it.
            link.keyframe.store(true, Ordering::Relaxed);
            continue;
        };
        let timestamp = link.video_out.timestamp(taken);
        let Ok(payloads) = payloader.payload(VIDEO_MTU, &Bytes::from(sealed)) else { continue };
        let last_index = payloads.len().saturating_sub(1);
        let mut frame_bytes = 0;
        for (i, payload) in payloads.into_iter().enumerate() {
            let header = Header { version: 2, marker: i == last_index, payload_type: rtp::H264_PAYLOAD_TYPE, sequence_number: link.video_out.next_sequence(), timestamp, ssrc: link.video_ssrc, ..Default::default() };
            let bytes = rtp::HEADER_LEN + payload.len();
            frame_bytes += bytes;
            pacer.send(Packet { header, payload }, bytes);
        }
        sent.add(frame_bytes);
        adapt.queued(Instant::now(), pacer.takes(frame_bytes), pacer.backlog());
    }
    if streaming {
        link.shared.stream_bitrate.store(0, Ordering::Relaxed);
    }
    clear_send_issues(link, &who, low_code);
}

fn frame_interval(fps: u32) -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(fps.max(1)))
}

// What a send loop raised goes with it.
fn clear_send_issues(link: &Link, who: &str, low_code: u16) {
    for code in [low_code, issues::SENDER_READY_TIMEOUT] {
        link.shared.issue(who, code, false);
    }
}

// Same rule as audio: under E2EE a frame that can't be DAVE-encrypted yet is dropped.
fn dave_seal_video(link: &Link, unit: &[u8]) -> Option<Vec<u8>> {
    if !link.e2ee.load(Ordering::Relaxed) {
        return Some(unit.to_vec());
    }
    let mut dave = link.dave.lock().ok()?;
    let sealed = dave.encrypt(MediaType::VIDEO, Codec::H264, unit);
    if let Err(e) = &sealed
        && super::debug()
    {
        eprintln!("[{:?}] dave encrypt: {e:?}", link.role);
    }
    Some(sealed.ok()?.into_owned())
}

// The broadcast socket only carries RTCP back to us: keyframe requests, NACKs and loss reports.
fn rtcp_loop(link: &Link, feedback: &Feedback, socket: &UdpSocket, stop: &AtomicBool) {
    let mut buf = [0u8; 1500];
    let mut sender_reports = super::reports::SenderReports::default();
    let mut prober = super::ping::Prober::default();
    while !stop.load(Ordering::Relaxed) {
        sender_reports.tick(link);
        prober.tick(link);
        match socket.recv(&mut buf) {
            Ok(n) if prober.receive(link, &buf[..n]) => {}
            Ok(n) if rtp::is_rtcp(&buf[..n]) => super::reports::handle_rtcp(link, feedback, &buf[..n]),
            Ok(_) => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => socket_error(link, &e),
        }
    }
}

fn open(link: &Link, users: &Mutex<HashMap<u32, String>>, twcc: &mut feedback::Twcc, packet: &[u8]) -> Option<(String, Packet)> {
    let Some(received) = link.cipher.open(packet) else {
        if super::debug() {
            eprintln!("[{:?}] udp: {} bytes failed transport decryption", link.role, packet.len());
        }
        return None;
    };
    twcc.arrived(link, &received.header);
    let user = users.lock().ok()?.get(&received.header.ssrc).cloned();
    if user.is_none() && super::debug() {
        eprintln!("[{:?}] udp: unmapped ssrc {} pt {}", link.role, received.header.ssrc, received.header.payload_type);
    }
    Some((user?, received))
}

// With E2EE in force only DAVE frames (and Opus silence) are accepted.
fn dave_open(link: &Link, user: &str, media: MediaType, data: Vec<u8>) -> Option<Vec<u8>> {
    if data.ends_with(&DAVE_MARKER) {
        let id = user.parse().ok()?;
        let result = link.dave.lock().ok()?.decrypt(id, media, &data);
        if let Err(e) = &result
            && super::debug()
        {
            eprintln!("[{:?}] dave decrypt for {user}: {e:?}", link.role);
        }
        return result.ok();
    }
    let allowed = !link.e2ee.load(Ordering::Relaxed) || data == OPUS_SILENCE_PACKET;
    allowed.then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus::Decoder;

    #[test]
    fn outbound_loss_is_unknown_until_reported() {
        let counters = Counters::default();
        assert_eq!(counters.outbound_loss(), None);
        counters.outbound_loss.store(2.5f32.to_bits(), Ordering::Relaxed);
        assert_eq!(counters.outbound_loss(), Some(2.5));
    }

    #[test]
    fn a_microphone_lost_mid_word_ends_the_talkspurt() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        server.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let test_link::Rig { link, mut events, .. } = test_link::link(&server, Role::Voice);
        link.shared.set_input_mode(InputMode::PushToTalk { release_delay_ms: 0 });
        link.shared.set_talk_key(true);
        let (mic, pcm) = std_mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (l, s) = (link.clone(), stop.clone());
        let sender = thread::spawn(move || send_loop(&l, pcm, &s));
        mic.send(vec![0.2; FRAME_LEN * 2]).unwrap();
        let mut said = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while said.len() < 2 && Instant::now() < deadline {
            match events.try_recv() {
                Ok(VoiceEvent::Speaking { speaking, .. }) => said.push(speaking),
                Ok(_) => {}
                Err(_) => thread::sleep(Duration::from_millis(5)),
            }
        }
        assert_eq!(said, [true, false], "nothing more came from the microphone");
        assert!(!link.shared.self_speaking.load(Ordering::Relaxed));
        // Two frames of voice, then the silence that marks its end.
        let mut buf = [0u8; 2048];
        for _ in 0..2 + SILENCE_FRAMES {
            server.recv(&mut buf).unwrap();
        }
        stop.store(true, Ordering::Relaxed);
        sender.join().unwrap();
    }

    #[test]
    fn a_new_send_loop_carries_the_video_stream_on() {
        let clock = VideoClock::default();
        let first = clock.next_sequence();
        assert_eq!(clock.next_sequence(), first.wrapping_add(1));
        let now = Instant::now();
        assert_eq!(clock.timestamp(now + Duration::from_secs(1)).wrapping_sub(clock.timestamp(now)), 90_000);
    }

    #[test]
    fn go_live_sizes_and_bitrates() {
        assert_eq!(go_live_size(720), (1280, 720));
        assert_eq!(go_live_size(1080), (1920, 1080));
        assert_eq!(go_live_size(480), (852, 480));
        assert_eq!(go_live_size(0), SOURCE_SIZE_CAP);
        assert_eq!(video_bitrate(1280, 720, 30), 2_488_320);
        assert_eq!(video_bitrate(16, 16, 1), 300_000);
    }

    #[test]
    fn opus_round_trip_at_discord_frame_size() {
        let mut encoder = Encoder::new(SAMPLE_RATE, Channels::Stereo, Application::Voip).unwrap();
        let mut decoder = Decoder::new(SAMPLE_RATE, Channels::Stereo).unwrap();
        let tone: Vec<f32> = (0..FRAME_LEN).map(|i| ((i / 2) as f32 * 0.05).sin() * 0.5).collect();
        let mut packet = [0u8; 4000];
        let n = encoder.encode_float(&tone, &mut packet).unwrap();
        let mut pcm = vec![0f32; FRAME_LEN];
        assert_eq!(decoder.decode_float(&packet[..n], &mut pcm, false).unwrap(), FRAME_SAMPLES);
    }
}
