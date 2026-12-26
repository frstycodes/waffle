use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use rodio::Source;

mod speaker;
pub use speaker::set_output;

// Waffle's sound cues (assets/sounds, made by tools/sound_cues.py), played where Discord plays its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Cue {
    Mute,
    Unmute,
    Deafen,
    Undeafen,
    UserJoin,
    UserLeave,
    UserMoved,
    Disconnect,
    StreamStarted,
    StreamEnded,
    StreamUserJoined,
    StreamUserLeft,
    Message,
    Mention,
    PttStart,
    PttStop,
    CallCalling,
    CallRinging,
    ActivityLaunch,
    ActivityEnd,
    ActivityUserJoin,
    ActivityUserLeft,
    DragTick,
    StageInvite,
    StageWaiting,
    CameraOn,
    CameraOff,
    MessageHere,
    ArrowLeft,
    ArrowDown,
    ArrowUp,
    ArrowRight,
}

// Waffle winter (assets/sounds/christmas, made by tools/winter_cues.py), played in place of the plain cues it covers
// while it's on; Settings sets it from Appearance > Christmas, and out of season it stays off, as the winter look does.
static WINTER: AtomicBool = AtomicBool::new(false);

pub fn set_winter(pref: bool) {
    WINTER.store(pref && crate::winter::in_season(chrono::Local::now().date_naive()), Ordering::Relaxed);
}

impl Cue {
    fn bytes(self) -> &'static [u8] {
        if WINTER.load(Ordering::Relaxed)
            && let Some(winter) = self.winter()
        {
            return winter;
        }
        self.plain()
    }

    // Push-to-talk fires many times a minute and the drag tick many times a second, so they stay plain.
    fn winter(self) -> Option<&'static [u8]> {
        Some(match self {
            Cue::Mute => include_bytes!("../assets/sounds/christmas/mute.mp3"),
            Cue::Unmute => include_bytes!("../assets/sounds/christmas/unmute.mp3"),
            Cue::Deafen => include_bytes!("../assets/sounds/christmas/deafen.mp3"),
            Cue::Undeafen => include_bytes!("../assets/sounds/christmas/undeafen.mp3"),
            Cue::UserJoin => include_bytes!("../assets/sounds/christmas/user_join.mp3"),
            Cue::UserLeave => include_bytes!("../assets/sounds/christmas/user_leave.mp3"),
            Cue::UserMoved => include_bytes!("../assets/sounds/christmas/user_moved.mp3"),
            Cue::Disconnect => include_bytes!("../assets/sounds/christmas/disconnect.mp3"),
            Cue::StreamStarted => include_bytes!("../assets/sounds/christmas/stream_started.mp3"),
            Cue::StreamEnded => include_bytes!("../assets/sounds/christmas/stream_ended.mp3"),
            Cue::StreamUserJoined => include_bytes!("../assets/sounds/christmas/stream_user_joined.mp3"),
            Cue::StreamUserLeft => include_bytes!("../assets/sounds/christmas/stream_user_left.mp3"),
            Cue::Message => include_bytes!("../assets/sounds/christmas/message.mp3"),
            Cue::Mention => include_bytes!("../assets/sounds/christmas/mention.mp3"),
            Cue::CallCalling => include_bytes!("../assets/sounds/christmas/call_calling.mp3"),
            Cue::CallRinging => include_bytes!("../assets/sounds/christmas/call_ringing.mp3"),
            Cue::ActivityLaunch => include_bytes!("../assets/sounds/christmas/activity_launch.mp3"),
            Cue::ActivityEnd => include_bytes!("../assets/sounds/christmas/activity_end.mp3"),
            Cue::ActivityUserJoin => include_bytes!("../assets/sounds/christmas/activity_user_join.mp3"),
            Cue::ActivityUserLeft => include_bytes!("../assets/sounds/christmas/activity_user_left.mp3"),
            Cue::PttStart | Cue::PttStop | Cue::DragTick | Cue::StageInvite | Cue::StageWaiting | Cue::CameraOn | Cue::CameraOff | Cue::MessageHere | Cue::ArrowLeft | Cue::ArrowDown | Cue::ArrowUp | Cue::ArrowRight => return None,
        })
    }

    fn plain(self) -> &'static [u8] {
        match self {
            Cue::Mute => include_bytes!("../assets/sounds/mute.mp3"),
            Cue::Unmute => include_bytes!("../assets/sounds/unmute.mp3"),
            Cue::Deafen => include_bytes!("../assets/sounds/deafen.mp3"),
            Cue::Undeafen => include_bytes!("../assets/sounds/undeafen.mp3"),
            Cue::UserJoin => include_bytes!("../assets/sounds/user_join.mp3"),
            Cue::UserLeave => include_bytes!("../assets/sounds/user_leave.mp3"),
            Cue::UserMoved => include_bytes!("../assets/sounds/user_moved.mp3"),
            Cue::Disconnect => include_bytes!("../assets/sounds/disconnect.mp3"),
            Cue::StreamStarted => include_bytes!("../assets/sounds/stream_started.mp3"),
            Cue::StreamEnded => include_bytes!("../assets/sounds/stream_ended.mp3"),
            Cue::StreamUserJoined => include_bytes!("../assets/sounds/stream_user_joined.mp3"),
            Cue::StreamUserLeft => include_bytes!("../assets/sounds/stream_user_left.mp3"),
            Cue::Message => include_bytes!("../assets/sounds/message.mp3"),
            Cue::Mention => include_bytes!("../assets/sounds/mention.mp3"),
            Cue::PttStart => include_bytes!("../assets/sounds/ptt_start.mp3"),
            Cue::PttStop => include_bytes!("../assets/sounds/ptt_stop.mp3"),
            Cue::CallCalling => include_bytes!("../assets/sounds/call_calling.mp3"),
            Cue::CallRinging => include_bytes!("../assets/sounds/call_ringing.mp3"),
            Cue::ActivityLaunch => include_bytes!("../assets/sounds/activity_launch.mp3"),
            Cue::ActivityEnd => include_bytes!("../assets/sounds/activity_end.mp3"),
            Cue::ActivityUserJoin => include_bytes!("../assets/sounds/activity_user_join.mp3"),
            Cue::ActivityUserLeft => include_bytes!("../assets/sounds/activity_user_left.mp3"),
            Cue::DragTick => include_bytes!("../assets/sounds/drag_tick.mp3"),
            Cue::StageInvite => include_bytes!("../assets/sounds/stage_invite.mp3"),
            Cue::StageWaiting => include_bytes!("../assets/sounds/stage_waiting.mp3"),
            Cue::CameraOn => include_bytes!("../assets/sounds/camera_on.mp3"),
            Cue::CameraOff => include_bytes!("../assets/sounds/camera_off.mp3"),
            Cue::MessageHere => include_bytes!("../assets/sounds/message_here.mp3"),
            Cue::ArrowLeft => include_bytes!("../assets/sounds/arrow_left.mp3"),
            Cue::ArrowDown => include_bytes!("../assets/sounds/arrow_down.mp3"),
            Cue::ArrowUp => include_bytes!("../assets/sounds/arrow_up.mp3"),
            Cue::ArrowRight => include_bytes!("../assets/sounds/arrow_right.mp3"),
        }
    }
}

static SILENCED: std::sync::Mutex<Vec<Cue>> = std::sync::Mutex::new(Vec::new());

// The cues turned off in Settings; `play` skips them, `preview` doesn't.
pub fn silence(cues: &[Cue]) {
    if let Ok(mut silenced) = SILENCED.lock() {
        *silenced = cues.to_vec();
    }
}

// "Disable All Notification Sounds", and Streamer Mode's own: every cue, whatever its switch says.
static MUTED: AtomicBool = AtomicBool::new(false);

pub fn set_muted(muted: bool) {
    if !MUTED.swap(muted, Ordering::Relaxed) && muted {
        stop_ring();
    }
}

// How loud the cues are, 0..=1 as f32 bits; soundboard sounds have their own.
static VOLUME: AtomicU32 = AtomicU32::new(0x3f80_0000);

pub fn set_volume(volume: f32) {
    VOLUME.store(volume.clamp(0., 1.).to_bits(), Ordering::Relaxed);
}

fn silenced(cue: Cue) -> bool {
    MUTED.load(Ordering::Relaxed) || SILENCED.lock().is_ok_and(|s| s.contains(&cue))
}

pub fn play(cue: Cue) {
    if silenced(cue) {
        return;
    }
    preview(cue);
}

// A dragged item's drop target moved from `old` to `new`: tick, unless one ticked under TICK_EVERY ago, so a
// fast drag across a long list stays a run of ticks, not a buzz.
pub fn drag_tick<T: PartialEq>(old: T, new: T) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if old == new || silenced(Cue::DragTick) {
        return;
    }
    let now = Instant::now();
    let Ok(mut last) = LAST.lock() else { return };
    if !tick_due(*last, now) {
        return;
    }
    *last = Some(now);
    // A percent either way each time, so repeats don't grate.
    let jitter = rand::Rng::gen_range(&mut rand::thread_rng(), 0.99..=1.01);
    request(Request::Cue(Cue::DragTick, None, jitter));
}

const TICK_EVERY: Duration = Duration::from_millis(25);

fn tick_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.duration_since(at) >= TICK_EVERY)
}

pub fn preview(cue: Cue) {
    send(cue, None);
}

// The ringtone playing now, if any; setting its flag ends the loop.
static RINGING: std::sync::Mutex<Option<Arc<AtomicBool>>> = std::sync::Mutex::new(None);

// Loops a ringtone until `stop_ring`, replacing any ringing already.
pub fn ring(cue: Cue) {
    stop_ring();
    if silenced(cue) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    if let Ok(mut ringing) = RINGING.lock() {
        *ringing = Some(stop.clone());
    }
    send(cue, Some(stop));
}

pub fn stop_ring() {
    if let Some(stop) = RINGING.lock().ok().and_then(|mut ringing| ringing.take()) {
        stop.store(true, Ordering::Relaxed);
    }
}

// The loop a stage plays while it waits to start: its own slot, so a ringtone beside it keeps its loop.
pub fn set_music(on: bool) {
    static PLAYING: std::sync::Mutex<Option<Arc<AtomicBool>>> = std::sync::Mutex::new(None);
    let Ok(mut playing) = PLAYING.lock() else { return };
    match (on, playing.is_some()) {
        (true, false) => {
            let stop = Arc::new(AtomicBool::new(false));
            *playing = Some(stop.clone());
            send(Cue::StageWaiting, Some(stop));
        }
        (false, true) => {
            if let Some(stop) = playing.take() {
                stop.store(true, Ordering::Relaxed);
            }
        }
        _ => {}
    }
}

// A soundboard sound as fetched (mp3 or ogg) at a gain of 0..=1; playing a key again restarts it.
pub fn play_clip(key: String, bytes: bytes::Bytes, volume: f32) {
    request(Request::Clip { key, bytes, volume });
}

pub fn stop_clips() {
    request(Request::StopClips);
}

pub fn stop_clip(key: String) {
    request(Request::StopClip(key));
}

// A sound a picture keeps time with: when it was first heard, and how loud it should be now.
#[derive(Default)]
pub struct Score {
    started: std::sync::OnceLock<Instant>,
    muted: AtomicBool,
    over: AtomicBool,
}

impl Score {
    // None until the audio device has asked for its first sample.
    pub fn started(&self) -> Option<Instant> {
        self.started.get().copied()
    }

    pub fn mute(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
    }

    // Fades it out and ends it.
    pub fn end(&self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

// How often a score's level is looked at, and how much of the way to a new one it goes each time.
const SCORE_STEP: Duration = Duration::from_millis(5);
const SCORE_FADE: f32 = 0.1;

// Plays a score from `from` into it.
pub fn play_score(bytes: &'static [u8], from: Duration, muted: bool) -> Arc<Score> {
    let score = Arc::new(Score { muted: AtomicBool::new(muted), ..Default::default() });
    request(Request::Score { bytes, from, score: score.clone() });
    score
}

// How long a clip plays: from its header when it says, else by decoding it.
pub fn clip_length(bytes: &bytes::Bytes) -> Option<Duration> {
    let source = clip_source(bytes.clone())?;
    if let Some(length) = source.total_duration() {
        return Some(length);
    }
    let per_second = source.sample_rate().get() as f32 * f32::from(source.channels().get());
    Some(Duration::from_secs_f32(source.count() as f32 / per_second))
}

// rodio reads mp3 and Ogg Vorbis but not Ogg Opus, which Discord keeps some uploaded sounds as; libopus,
// linked for voice, decodes those.
fn clip_source(bytes: bytes::Bytes) -> Option<Box<dyn Source + Send>> {
    if let Some(samples) = ogg_opus(&bytes) {
        let (channels, rate) = (std::num::NonZero::new(2)?, std::num::NonZero::new(OPUS_RATE)?);
        return Some(Box::new(rodio::buffer::SamplesBuffer::new(channels, rate, samples)));
    }
    let decoder = rodio::Decoder::try_from(std::io::Cursor::new(bytes)).ok()?;
    Some(Box::new(decoder))
}

const OPUS_RATE: u32 = 48_000;

// An Ogg Opus file as interleaved stereo at 48kHz, its pre-skip dropped; None for anything else.
fn ogg_opus(bytes: &[u8]) -> Option<Vec<f32>> {
    let packets = ogg_packets(bytes);
    let head = packets.first().filter(|p| p.starts_with(b"OpusHead"))?;
    let pre_skip = usize::from(u16::from_le_bytes([*head.get(10)?, *head.get(11)?]));
    let mut decoder = opus::Decoder::new(OPUS_RATE, opus::Channels::Stereo).ok()?;
    // 120ms, Opus's longest packet, in stereo.
    let mut frame = vec![0f32; 5760 * 2];
    let mut out = Vec::new();
    for packet in packets.iter().skip(2) {
        let Ok(n) = decoder.decode_float(packet, &mut frame, false) else { continue };
        out.extend_from_slice(&frame[..n * 2]);
    }
    out.drain(..(pre_skip * 2).min(out.len()));
    Some(out)
}

// The packets of an Ogg stream's pages, in order (one logical stream assumed, as a sound file has).
fn ogg_packets(mut bytes: &[u8]) -> Vec<Vec<u8>> {
    let (mut packets, mut packet) = (Vec::new(), Vec::new());
    while bytes.starts_with(b"OggS") && bytes.len() >= 27 {
        let segments = usize::from(bytes[26]);
        let Some(table) = bytes.get(27..27 + segments) else { break };
        let mut body = &bytes[27 + segments..];
        for &lace in table {
            let Some(chunk) = body.get(..usize::from(lace)) else { return packets };
            packet.extend_from_slice(chunk);
            body = &body[chunk.len()..];
            // A lacing value under 255 ends the packet; 255 continues it into the next segment.
            if lace < 255 {
                packets.push(std::mem::take(&mut packet));
            }
        }
        bytes = body;
    }
    packets
}

fn send(cue: Cue, looping: Option<Arc<AtomicBool>>) {
    request(Request::Cue(cue, looping, 1.));
}

enum Request {
    // A cue sent with a stop flag loops until the flag is set; the last field is its playback speed.
    Cue(Cue, Option<Arc<AtomicBool>>, f32),
    Clip { key: String, bytes: bytes::Bytes, volume: f32 },
    Score { bytes: &'static [u8], from: Duration, score: Arc<Score> },
    StopClips,
    StopClip(String),
}

// One audio thread owns the output device for the life of the app; every sound is queued to it.
fn request(request: Request) {
    static PLAYER: std::sync::OnceLock<std::sync::mpsc::Sender<Request>> = std::sync::OnceLock::new();
    let player = PLAYER.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::channel::<Request>();
        std::thread::spawn(move || {
            let mut speaker = speaker::Speaker::new(speaker::open);
            let mut clips: std::collections::HashMap<String, Arc<AtomicBool>> = std::collections::HashMap::new();
            for request in receive {
                let playing = matches!(request, Request::Cue(..) | Request::Clip { .. } | Request::Score { .. });
                let sink = playing.then(|| speaker.sink(speaker::chosen())).flatten();
                match request {
                    Request::Cue(cue, looping, speed) => {
                        let Some(sink) = sink else { continue };
                        let Ok(sound) = rodio::Decoder::try_from(std::io::Cursor::new(cue.bytes())) else { continue };
                        let sound = sound.amplify(f32::from_bits(VOLUME.load(Ordering::Relaxed)));
                        match looping {
                            None => sink.mixer().add(sound.speed(speed)),
                            Some(stop) => sink.mixer().add(sound.buffered().repeat_infinite().stoppable().periodic_access(Duration::from_millis(50), stopper(stop))),
                        }
                    }
                    Request::Clip { key, bytes, volume } => {
                        let Some(sink) = sink else { continue };
                        let bytes_len = bytes.len();
                        let Some(sound) = clip_source(bytes) else {
                            eprintln!("soundboard: can't decode a {}-byte clip", bytes_len);
                            continue;
                        };
                        let stop = Arc::new(AtomicBool::new(false));
                        if let Some(old) = clips.insert(key, stop.clone()) {
                            old.store(true, Ordering::Relaxed);
                        }
                        sink.mixer().add(sound.amplify(volume).stoppable().periodic_access(Duration::from_millis(20), stopper(stop)));
                    }
                    Request::Score { bytes, from, score } => {
                        let Some(sink) = sink else { continue };
                        let Some(sound) = clip_source(bytes::Bytes::from_static(bytes)) else { continue };
                        let mut level = f32::from(!score.muted.load(Ordering::Relaxed));
                        sink.mixer().add(sound.skip_duration(from).amplify(level).stoppable().periodic_access(SCORE_STEP, move |s| {
                            score.started.get_or_init(Instant::now);
                            let over = score.over.load(Ordering::Relaxed);
                            let to = f32::from(!(over || score.muted.load(Ordering::Relaxed)));
                            level += (to - level) * SCORE_FADE;
                            s.inner_mut().set_factor(level);
                            if over && level < 0.001 {
                                s.stop();
                            }
                        }));
                    }
                    Request::StopClip(key) => {
                        if let Some(stop) = clips.remove(&key) {
                            stop.store(true, Ordering::Relaxed);
                        }
                    }
                    Request::StopClips => {
                        for (_, stop) in clips.drain() {
                            stop.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
        });
        send
    });
    let _ = player.send(request);
}

fn stopper<S: Source>(stop: Arc<AtomicBool>) -> impl FnMut(&mut rodio::source::Stoppable<S>) {
    move |s| {
        if stop.load(Ordering::Relaxed) {
            s.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    // ffmpeg -f lavfi -i sine=d=0.2 -ac 1 -c:a libopus: a mono Ogg Opus file, as Discord serves some sounds.
    const OPUS: &[u8] = include_bytes!("../assets/sounds/test_opus.ogg");

    #[test]
    fn ogg_opus_decodes_to_stereo_at_its_length() {
        let samples = super::ogg_opus(OPUS).expect("decodes");
        let secs = samples.len() as f32 / 2. / super::OPUS_RATE as f32;
        assert!((secs - 0.2).abs() < 0.03, "{secs}s");
        assert!(samples.iter().any(|s| s.abs() > 0.1), "silent");
        let length = super::clip_length(&bytes::Bytes::from_static(OPUS)).expect("measured");
        assert!((length.as_secs_f32() - 0.2).abs() < 0.03);
    }

    #[test]
    fn drag_ticks_wait_out_the_throttle() {
        let now = std::time::Instant::now();
        assert!(super::tick_due(None, now));
        assert!(!super::tick_due(Some(now), now + super::TICK_EVERY / 2));
        assert!(super::tick_due(Some(now), now + super::TICK_EVERY));
    }

    #[test]
    fn winter_covers_all_but_the_rapid_cues_and_decodes() {
        use super::Cue;
        for cue in [Cue::Mute, Cue::UserJoin, Cue::CallCalling, Cue::CallRinging] {
            let winter = cue.winter().expect("has a winter sound");
            assert_ne!(winter, cue.plain(), "{cue:?}");
            assert!(rodio::Decoder::try_from(std::io::Cursor::new(winter)).is_ok(), "{cue:?} decodes");
        }
        for cue in [Cue::PttStart, Cue::PttStop, Cue::DragTick] {
            assert!(cue.winter().is_none(), "{cue:?} stays plain");
        }
    }

    #[test]
    fn non_opus_isnt_taken_for_opus() {
        assert!(super::ogg_opus(include_bytes!("../assets/sounds/mute.mp3")).is_none());
    }
}

// The cue for someone's voice state changing, seen from our call. Others arriving or going sound as
// a join or a leave, from or to another channel too. Our own come from the call: a join when it
// connects, or a move when it switched channels in the same server (see `connected_cue`).
pub(crate) fn member_cue(mine: bool, was_here: bool, is_here: bool) -> Option<Cue> {
    match (mine, was_here, is_here) {
        (true, ..) => None,
        (false, false, true) => Some(Cue::UserJoin),
        (false, true, false) => Some(Cue::UserLeave),
        _ => None,
    }
}

pub(crate) fn connected_cue(switched: bool) -> Cue {
    if switched { Cue::UserMoved } else { Cue::UserJoin }
}

// Discord's join, leave and viewer cues stay quiet once this many were already there.
pub(crate) const CUES_UP_TO: usize = 25;

// Discord's cue when the viewer count of the stream we're in changes.
pub(crate) fn viewer_cue(before: usize, after: usize) -> Option<Cue> {
    match () {
        _ if before > CUES_UP_TO => None,
        _ if after > before => Some(Cue::StreamUserJoined),
        _ if after < before => Some(Cue::StreamUserLeft),
        _ => None,
    }
}

#[cfg(test)]
mod viewer_tests {
    use super::*;

    #[test]
    fn viewer_cues() {
        assert_eq!(viewer_cue(0, 1), Some(Cue::StreamUserJoined));
        assert_eq!(viewer_cue(2, 1), Some(Cue::StreamUserLeft));
        assert_eq!(viewer_cue(1, 1), None);
        assert_eq!(viewer_cue(30, 31), None);
    }

    // A channel hop is one move for us, and a join or leave for whoever we're in the call with.
    #[test]
    fn voice_state_cues() {
        assert_eq!(member_cue(false, false, true), Some(Cue::UserJoin), "someone hops in from another channel");
        assert_eq!(member_cue(false, true, false), Some(Cue::UserLeave), "someone hops out to another channel");
        assert_eq!(member_cue(false, true, true), None);
        assert_eq!(member_cue(true, true, false), None, "our own hop sounds once, from the call");
        assert_eq!(connected_cue(true), Cue::UserMoved);
        assert_eq!(connected_cue(false), Cue::UserJoin);
    }
}
