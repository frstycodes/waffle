// How many bits our Go Live spends: the most it may send, and what is going out right now.
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use super::{GoLiveOptions, VoiceSession, media};

const MEASURED_OVER: Duration = Duration::from_secs(1);

impl GoLiveOptions {
    // The most this stream sends, bits a second.
    pub fn bitrate(&self) -> u32 {
        let (width, height) = media::go_live_size(self.resolution);
        media::video_bitrate(width, height, self.fps)
    }
}

// Counts what a send loop queues, a second at a time.
pub(super) struct SentMeter {
    since: Instant,
    bytes: usize,
}

impl SentMeter {
    pub(super) fn new(now: Instant) -> Self {
        Self { since: now, bytes: 0 }
    }

    pub(super) fn add(&mut self, bytes: usize) {
        self.bytes += bytes;
    }

    // Bits a second over the stretch that just ended, once a second.
    pub(super) fn rate(&mut self, now: Instant) -> Option<u32> {
        let over = now.duration_since(self.since);
        if over < MEASURED_OVER {
            return None;
        }
        let rate = (self.bytes as f64 * 8. / over.as_secs_f64()) as u32;
        *self = Self::new(now);
        Some(rate)
    }
}

impl VoiceSession {
    // What our Go Live's picture sends now, bits a second; 0 while it isn't sending.
    pub fn stream_bitrate(&self) -> u32 {
        self.shared.stream_bitrate.load(Ordering::Relaxed)
    }

    // Turns watched streams down by this percent while people talk; 0 leaves them alone.
    pub fn set_stream_attenuation(&self, strength: u8) {
        self.shared.stream_attenuation.store(strength, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_says_a_second_at_a_time() {
        let start = Instant::now();
        let mut sent = SentMeter::new(start);
        sent.add(125_000);
        assert_eq!(sent.rate(start + Duration::from_millis(500)), None);
        assert_eq!(sent.rate(start + Duration::from_secs(1)), Some(1_000_000));
        assert_eq!(sent.rate(start + Duration::from_secs(2)), Some(0), "paused");
    }
}
