// The last stretch of our own stream, kept in memory so a clip of it can be saved after the fact: the video as it was
// encoded for the viewers, and the sound in lanes that are mixed when the clip is written. Nothing is kept unless
// Clips is on and we're live, and nobody's voice is unless they allow it in their own settings.
use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use super::{audio::SAMPLE_RATE, video::nal_units};

#[cfg(target_os = "macos")]
mod file;
#[cfg(target_os = "macos")]
pub use file::write;

/// Whether this system can write a clip to a file (`file`).
pub const SUPPORTED: bool = cfg!(target_os = "macos");

#[cfg(not(target_os = "macos"))]
pub fn write(_: &Taken, _: &std::path::Path) -> Result<(), String> {
    Err("clips can't be saved on this system yet".into())
}

// Discord's bits in a person's voice flags.
pub const CLIPS_ENABLED: u64 = 1;
pub const ALLOW_VOICE_RECORDING: u64 = 2;

// The encoder makes keyframes only when asked, and a clip can start on nothing else.
const KEYFRAME_EVERY: Duration = Duration::from_secs(4);
// Sound this far from where its lane left off is a gap, or a device's clock drifting, and is placed by its own time.
const LANE_SLACK: Duration = Duration::from_millis(60);
const SPS: u8 = 7;
const PPS: u8 = 8;
const IDR: u8 = 5;

// Where a clip's sound comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    // What the shared screen or app plays.
    Stream,
    // Everyone else in the call who allows it.
    Voices,
    Mic,
}

const LANES: usize = 3;

#[derive(Clone)]
struct Unit {
    at: Instant,
    keyframe: bool,
    // Annex-B, as the encoder made it.
    bytes: Arc<[u8]>,
}

#[derive(Clone)]
struct Sound {
    // When its first sample was heard.
    at: Instant,
    // Interleaved 48 kHz stereo.
    pcm: Arc<[i16]>,
}

impl Sound {
    fn ends(&self) -> Instant {
        self.at + length_of(self.pcm.len())
    }
}

fn length_of(samples: usize) -> Duration {
    Duration::from_secs_f64(samples as f64 / 2. / f64::from(SAMPLE_RATE))
}

#[derive(Default)]
struct Buffer {
    length: Duration,
    units: VecDeque<Unit>,
    sounds: [VecDeque<Sound>; LANES],
    // The parameter sets the kept units were encoded with; a file holds one pair.
    sets: Option<(Vec<u8>, Vec<u8>)>,
    asked: Option<Instant>,
}

impl Buffer {
    fn video(&mut self, unit: &[u8], at: Instant) {
        let nals = nal_units(unit);
        let of = |kind: u8| nals.iter().find(|nal| nal.first().is_some_and(|h| h & 0x1f == kind)).map(|nal| nal.to_vec());
        let keyframe = of(IDR).is_some();
        if keyframe && let (Some(sps), Some(pps)) = (of(SPS), of(PPS)) {
            // Another size or source: what came before can't share a file with it.
            if self.sets.as_ref().is_some_and(|sets| *sets != (sps.clone(), pps.clone())) {
                self.units.clear();
            }
            self.sets = Some((sps, pps));
        }
        if self.units.is_empty() && !keyframe {
            return;
        }
        self.units.push_back(Unit { at, keyframe, bytes: unit.into() });
        self.prune(at);
    }

    // Where a clip taken now starts: its first picture, or the length ago when a stream that stood still (its window
    // hidden) has had that picture up for longer.
    fn starts(&self, now: Instant) -> Option<Instant> {
        let first = self.units.front()?.at;
        let earliest = now.checked_sub(self.length + KEYFRAME_EVERY * 2);
        Some(earliest.map_or(first, |earliest| first.max(earliest)))
    }

    // Everything before the last keyframe that still leaves the whole length.
    fn prune(&mut self, now: Instant) {
        if let Some(cutoff) = now.checked_sub(self.length)
            && let Some(start) = self.units.iter().rposition(|unit| unit.keyframe && unit.at <= cutoff)
        {
            self.units.drain(..start);
        }
        let Some(first) = self.starts(now) else { return };
        for lane in &mut self.sounds {
            while lane.front().is_some_and(|sound| sound.ends() < first) {
                lane.pop_front();
            }
        }
    }

    fn sound(&mut self, lane: Lane, stereo: &[f32], now: Instant) {
        // Before the first picture there's nothing to put it with.
        if self.units.is_empty() {
            return;
        }
        let kept = &mut self.sounds[lane as usize];
        let mut at = now.checked_sub(length_of(stereo.len())).unwrap_or(now);
        if let Some(ends) = kept.back().map(Sound::ends)
            && (if ends > at { ends - at } else { at - ends }) < LANE_SLACK
        {
            at = ends;
        }
        kept.push_back(Sound { at, pcm: stereo.iter().map(|s| (s.clamp(-1., 1.) * f32::from(i16::MAX)) as i16).collect() });
        self.prune(now);
    }

    fn keyframe_due(&mut self, now: Instant) -> bool {
        let due = self.asked.is_none_or(|at| now.duration_since(at) >= KEYFRAME_EVERY);
        if due {
            self.asked = Some(now);
        }
        due
    }

    fn taken(&self, now: Instant) -> Option<Taken> {
        let (sps, pps) = self.sets.clone()?;
        let starts = self.starts(now)?;
        let units = self.units.iter().map(|unit| Unit { at: unit.at.max(starts), ..unit.clone() }).collect();
        Some(Taken { units, sounds: self.sounds.clone(), sps, pps, ends: now })
    }
}

/// What was in memory when a clip was asked for, to be written to a file.
pub struct Taken {
    units: Vec<Unit>,
    sounds: [VecDeque<Sound>; LANES],
    sps: Vec<u8>,
    pps: Vec<u8>,
    ends: Instant,
}

impl Taken {
    #[cfg(test)]
    pub fn length(&self) -> Duration {
        self.units.first().map_or(Duration::ZERO, |first| self.ends.duration_since(first.at))
    }

    // The lanes added up, from the first picture to the end.
    fn mix(&self) -> Vec<i16> {
        let Some(start) = self.units.first().map(|unit| unit.at) else { return Vec::new() };
        let frame_at = |at: Instant| (at.duration_since(start).as_secs_f64() * f64::from(SAMPLE_RATE)).round() as usize;
        let mut mix = vec![0i32; frame_at(self.ends) * 2];
        for sound in self.sounds.iter().flatten() {
            // One that began before the picture gives only its later part.
            let early = (start.saturating_duration_since(sound.at).as_secs_f64() * f64::from(SAMPLE_RATE)).round() as usize * 2;
            let from = frame_at(sound.at) * 2;
            for (into, s) in mix.iter_mut().skip(from).zip(sound.pcm.iter().skip(early)) {
                *into += i32::from(*s);
            }
        }
        mix.into_iter().map(|s| s.clamp(i16::MIN.into(), i16::MAX.into()) as i16).collect()
    }
}

// One call streams at a time, and the sound comes from threads that share nothing else with the stream.
static BUFFER: LazyLock<Mutex<Buffer>> = LazyLock::new(Mutex::default);
static ON: AtomicBool = AtomicBool::new(false);
static LIVE: AtomicBool = AtomicBool::new(false);
// The people whose voices may be kept.
static ALLOWED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Keeps the last `length` of the stream from here on, or nothing with None.
pub fn set(length: Option<Duration>) {
    let Ok(mut buffer) = BUFFER.lock() else { return };
    ON.store(length.is_some(), Ordering::Relaxed);
    match length {
        Some(length) => buffer.length = length,
        None => *buffer = Buffer::default(),
    }
}

pub fn recording() -> bool {
    ON.load(Ordering::Relaxed) && LIVE.load(Ordering::Relaxed)
}

/// Held while our stream is sent.
pub(super) struct Live;

impl Live {
    pub(super) fn start() -> Self {
        live(true);
        Self
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        live(false);
    }
}

// Our stream started or ended: another's pictures never run on from the last one's.
fn live(on: bool) {
    LIVE.store(on, Ordering::Relaxed);
    if let Ok(mut buffer) = BUFFER.lock() {
        *buffer = Buffer { length: buffer.length, ..Buffer::default() };
    }
}

/// Someone's voice flags, as the voice server tells them. True for the first person in `channel` with Clips on.
pub(super) fn note_flags(user_id: &str, flags: u64, channel: &str) -> bool {
    static TOLD: Mutex<String> = Mutex::new(String::new());
    let Ok(mut allowed) = ALLOWED.lock() else { return false };
    match flags & ALLOW_VOICE_RECORDING != 0 {
        true => _ = allowed.insert(user_id.to_owned()),
        false => _ = allowed.remove(user_id),
    }
    flags & CLIPS_ENABLED != 0 && TOLD.lock().is_ok_and(|mut told| *told != channel && { channel.clone_into(&mut told); true })
}

/// Another call: consent is told anew in each.
pub(super) fn forget_flags() {
    if let Ok(mut allowed) = ALLOWED.lock() {
        allowed.clear();
    }
}

pub(super) fn allows(user_id: &str) -> bool {
    ALLOWED.lock().is_ok_and(|allowed| allowed.contains(user_id))
}

pub(super) fn video(unit: &[u8], at: Instant) {
    if recording() && let Ok(mut buffer) = BUFFER.lock() {
        buffer.video(unit, at);
    }
}

pub(super) fn sound(lane: Lane, stereo: &[f32]) {
    if recording() && let Ok(mut buffer) = BUFFER.lock() {
        buffer.sound(lane, stereo, Instant::now());
    }
}

/// Whether the encoder should make a keyframe now, for a clip to start on.
pub(super) fn keyframe_due(now: Instant) -> bool {
    recording() && BUFFER.lock().is_ok_and(|mut buffer| buffer.keyframe_due(now))
}

// What our own voice state says of Clips, as Discord's bits.
static OWN_FLAGS: AtomicU64 = AtomicU64::new(ALLOW_VOICE_RECORDING);

/// Says whether we have Clips on and let others keep our voice; true when that changed what we told before.
pub fn set_own_flags(enabled: bool, allow: bool) -> bool {
    let flags = if enabled { CLIPS_ENABLED } else { 0 } | if allow { ALLOW_VOICE_RECORDING } else { 0 };
    OWN_FLAGS.swap(flags, Ordering::Relaxed) != flags
}

pub(super) fn own_flags() -> u64 {
    OWN_FLAGS.load(Ordering::Relaxed)
}

/// What's in memory now; None when there's nothing yet.
pub fn take() -> Option<Taken> {
    if !recording() {
        return None;
    }
    BUFFER.lock().ok()?.taken(Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: [u8; 4] = [0, 0, 0, 1];

    fn unit(kinds: &[u8], set: u8) -> Vec<u8> {
        kinds.iter().flat_map(|kind| START.into_iter().chain([*kind, set, 1])).collect()
    }

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    fn filled(length: f64, until: usize) -> (Buffer, Instant) {
        let start = Instant::now();
        let mut buffer = Buffer { length: secs(length), ..Default::default() };
        for i in 0..=until {
            // A keyframe every fourth second, one picture a second.
            buffer.video(&if i % 4 == 0 { unit(&[SPS, PPS, IDR], 9) } else { unit(&[1], 0) }, start + secs(i as f64));
        }
        (buffer, start)
    }

    #[test]
    fn it_keeps_the_whole_length_from_a_keyframe_and_no_more() {
        let (buffer, start) = filled(10., 31);
        let first = buffer.units.front().unwrap();
        assert!(first.keyframe);
        assert_eq!(first.at, start + secs(20.), "the last keyframe at or before 21 s");
    }

    #[test]
    fn a_stream_that_stands_still_keeps_no_more_than_the_length() {
        let (mut buffer, start) = filled(10., 0);
        for i in 1..=120 {
            buffer.sound(Lane::Stream, &vec![0.; 96_000], start + secs(f64::from(i)));
        }
        let taken = buffer.taken(start + secs(120.)).unwrap();
        assert!(taken.length() <= secs(18.) && buffer.sounds[0].len() <= 19, "{:?}", taken.length());
    }

    #[test]
    fn a_stream_that_changes_size_starts_over() {
        let (mut buffer, start) = filled(30., 6);
        buffer.video(&unit(&[SPS, PPS, IDR], 5), start + secs(7.));
        assert_eq!(buffer.units.len(), 1);
    }

    #[test]
    fn nothing_is_kept_before_a_keyframe() {
        let mut buffer = Buffer { length: secs(30.), ..Default::default() };
        let now = Instant::now();
        buffer.sound(Lane::Mic, &[0.5; 960], now);
        buffer.video(&unit(&[1], 0), now);
        assert!(buffer.units.is_empty() && buffer.sounds[Lane::Mic as usize].is_empty() && buffer.taken(now).is_none());
    }

    #[test]
    fn lanes_add_up_where_they_were_heard() {
        let (mut buffer, start) = filled(30., 0);
        // 10 ms from half a second in, in two lanes, and a little late in the second one's next piece.
        buffer.sound(Lane::Stream, &[0.25; 960], start + secs(0.51));
        buffer.sound(Lane::Mic, &[0.25; 960], start + secs(0.51));
        buffer.sound(Lane::Mic, &[0.25; 960], start + secs(0.55));
        let mix = buffer.taken(start + secs(1.)).unwrap().mix();
        assert_eq!(mix.len(), 96_000);
        let level = |at: f64| (f32::from(mix[(at * 48_000.) as usize * 2]) / f32::from(i16::MAX) * 100.).round();
        assert_eq!((level(0.49), level(0.505), level(0.515), level(0.53)), (0., 50., 25., 0.), "a late piece carries straight on");
    }

    #[test]
    fn keyframes_are_asked_for_only_so_often() {
        let (mut buffer, start) = filled(30., 0);
        assert!(buffer.keyframe_due(start));
        assert!(!buffer.keyframe_due(start + secs(3.)));
        assert!(buffer.keyframe_due(start + secs(4.)));
    }

    #[test]
    fn a_voice_is_kept_only_while_its_owner_allows_it() {
        assert!(!allows("clips-test"), "unknown is no");
        assert!(note_flags("clips-test", CLIPS_ENABLED | ALLOW_VOICE_RECORDING, "c"));
        assert!(allows("clips-test"));
        assert!(!note_flags("clips-test", CLIPS_ENABLED, "c"), "said once a channel");
        assert!(!allows("clips-test"));
    }
}
