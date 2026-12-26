// Where a video's sound waits to be heard, and the clock the picture follows: how far into it the speakers are.
use std::{
    collections::VecDeque,
    num::{NonZeroU16, NonZeroU32},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use rodio::Source;

use super::demux::{Micros, SECOND};

// Frames handed to the mixer at a time: 5 ms at 48 kHz.
const SPAN: usize = 256;
// Packets this close to where the last one ended follow on from it; files round their times.
const NEAR: Micros = 50_000;
const CHANNELS: NonZeroU16 = NonZeroU16::new(2).expect("two");

pub struct Speaker {
    rate: NonZeroU32,
    queue: Mutex<Queue>,
    playing: AtomicBool,
    closed: AtomicBool,
    volume: AtomicU32,
}

#[derive(Default)]
struct Queue {
    pieces: VecDeque<Piece>,
    // Frames waiting.
    waiting: u64,
    // The time `heard` counts from, and frames heard since.
    from: Micros,
    heard: u64,
    // Frames put in since `from`.
    put: u64,
    // No more is coming, for now at least: silence from here on is time passing.
    over: bool,
}

enum Piece {
    Samples(Vec<f32>, usize),
    Silence(u64),
}

impl Speaker {
    pub fn new(rate: u32, from: Micros, volume: f32, playing: bool) -> Arc<Self> {
        Arc::new(Self {
            rate: NonZeroU32::new(rate).unwrap_or(NonZeroU32::MIN),
            queue: Mutex::new(Queue {
                from,
                ..Default::default()
            }),
            playing: AtomicBool::new(playing),
            closed: AtomicBool::new(false),
            volume: AtomicU32::new(volume.to_bits()),
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate.get()
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn time(&self, frames: u64) -> Micros {
        (u128::from(frames) * SECOND as u128 / u128::from(self.rate.get())) as Micros
    }

    fn frames(&self, time: Micros) -> u64 {
        (time.max(0) as u128 * u128::from(self.rate.get()) / SECOND as u128) as u64
    }

    // Adds what's heard from `pts` on, with silence for a gap before it and without what's already past.
    pub fn put(&self, pts: Micros, mut samples: Vec<f32>) {
        let mut queue = self.lock();
        queue.over = false;
        let ends = queue.from + self.time(queue.put);
        if pts > ends + NEAR {
            let gap = self.frames(pts - ends);
            queue.pieces.push_back(Piece::Silence(gap));
            (queue.waiting, queue.put) = (queue.waiting + gap, queue.put + gap);
        } else if pts < ends - NEAR || (queue.put == 0 && pts < ends) {
            let past = (self.frames(ends - pts) as usize * 2).min(samples.len());
            samples.drain(..past);
        }
        let frames = samples.len() as u64 / 2;
        if frames > 0 {
            queue.pieces.push_back(Piece::Samples(samples, 0));
            (queue.waiting, queue.put) = (queue.waiting + frames, queue.put + frames);
        }
    }

    // Forgets everything waiting and starts over at `from`.
    pub fn restart(&self, from: Micros) {
        *self.lock() = Queue {
            from,
            ..Default::default()
        };
    }

    pub fn finish(&self) {
        self.lock().over = true;
    }

    pub fn waiting(&self) -> Micros {
        self.time(self.lock().waiting)
    }

    // Everything there is has been heard.
    pub fn is_done(&self) -> bool {
        let queue = self.lock();
        queue.over && queue.waiting == 0
    }

    pub fn position(&self) -> Micros {
        let queue = self.lock();
        queue.from + self.time(queue.heard)
    }

    pub fn play(&self, on: bool) {
        self.playing.store(on, Ordering::Relaxed);
    }

    pub fn volume(&self, volume: f32) {
        self.volume.store(volume.to_bits(), Ordering::Relaxed);
    }

    // Takes it off the mixer.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    // The next span's samples; silence that doesn't count while paused or run dry.
    fn take(&self, into: &mut Vec<f32>) {
        into.clear();
        if self.playing.load(Ordering::Relaxed) {
            let mut queue = self.lock();
            let over = queue.over;
            while into.len() < SPAN * 2 {
                let wanted = SPAN * 2 - into.len();
                match queue.pieces.front_mut() {
                    Some(Piece::Samples(samples, at)) => {
                        let n = wanted.min(samples.len() - *at);
                        into.extend_from_slice(&samples[*at..*at + n]);
                        *at += n;
                        if *at + 1 >= samples.len() {
                            queue.pieces.pop_front();
                        }
                    }
                    Some(Piece::Silence(frames)) => {
                        let n = (wanted as u64 / 2).min(*frames);
                        into.resize(into.len() + n as usize * 2, 0.);
                        *frames -= n;
                        if *frames == 0 {
                            queue.pieces.pop_front();
                        }
                    }
                    None if over => {
                        into.resize(SPAN * 2, 0.);
                        let frames = wanted as u64 / 2;
                        (queue.waiting, queue.put) = (queue.waiting + frames, queue.put + frames);
                    }
                    None => break,
                }
            }
            let frames = into.len() as u64 / 2;
            queue.heard += frames;
            queue.waiting = queue.waiting.saturating_sub(frames);
        }
        into.resize(SPAN * 2, 0.);
    }
}

// The end the mixer pulls from.
pub struct Feed {
    speaker: Arc<Speaker>,
    span: Vec<f32>,
    at: usize,
    // Moves to the volume asked for over a span, so changing it doesn't click.
    volume: f32,
    step: f32,
}

impl Feed {
    pub fn new(speaker: Arc<Speaker>) -> Self {
        let volume = f32::from_bits(speaker.volume.load(Ordering::Relaxed));
        Self {
            speaker,
            span: Vec::new(),
            at: 0,
            volume,
            step: 0.,
        }
    }
}

impl Iterator for Feed {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at >= self.span.len() {
            if self.speaker.closed.load(Ordering::Relaxed) {
                return None;
            }
            self.speaker.take(&mut self.span);
            self.at = 0;
            let wanted = f32::from_bits(self.speaker.volume.load(Ordering::Relaxed));
            self.step = (wanted - self.volume) / self.span.len() as f32;
        }
        let sample = self.span[self.at];
        self.at += 1;
        self.volume += self.step;
        Some(sample * self.volume)
    }
}

impl Source for Feed {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        CHANNELS
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.speaker.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(feed: &mut Feed, spans: usize) -> Vec<f32> {
        feed.take(spans * SPAN * 2).collect()
    }

    #[test]
    fn the_clock_only_moves_for_what_was_heard() {
        let speaker = Speaker::new(48_000, SECOND, 1., false);
        let mut feed = Feed::new(speaker.clone());
        speaker.put(SECOND, vec![0.5; 48_000]);
        assert_eq!(pull(&mut feed, 1)[0], 0., "paused");
        assert_eq!(speaker.position(), SECOND);
        speaker.play(true);
        assert_eq!(pull(&mut feed, 1)[0], 0.5);
        assert_eq!(speaker.position(), SECOND + speaker.time(SPAN as u64));
        pull(&mut feed, 200);
        assert_eq!(speaker.position(), SECOND + SECOND / 2, "run dry: it waits");
        speaker.finish();
        pull(&mut feed, 1);
        assert!(
            speaker.is_done() && speaker.position() > SECOND + SECOND / 2,
            "over: time goes on in silence"
        );
        let later = speaker.position() + SECOND;
        speaker.put(later, vec![0.5; 2]);
        assert_eq!(
            speaker.waiting(),
            SECOND + speaker.time(1),
            "sound that comes back lands on its time"
        );
        speaker.close();
        assert_eq!(feed.next(), None);
    }

    #[test]
    fn gaps_are_silent_and_overlaps_are_cut() {
        let speaker = Speaker::new(1000, 0, 1., true);
        speaker.put(100_000, vec![1.; 200]);
        assert_eq!(speaker.waiting(), 200_000);
        speaker.put(100_000, vec![1.; 400]);
        assert_eq!(
            speaker.waiting(),
            300_000,
            "the first half was already there"
        );
        let mut feed = Feed::new(speaker.clone());
        let heard = pull(&mut feed, 1);
        assert_eq!((heard[199], heard[200]), (0., 1.));
        speaker.restart(5 * SECOND);
        assert_eq!((speaker.position(), speaker.waiting()), (5 * SECOND, 0));
    }

    #[test]
    fn a_track_that_starts_before_the_seek_lands_on_it() {
        let speaker = Speaker::new(1000, 100_000, 1., true);
        speaker.put(90_000, vec![1.; 40]);
        assert_eq!(speaker.waiting(), 10_000);
    }
}
