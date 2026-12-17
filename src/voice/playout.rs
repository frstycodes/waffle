// When each decoded frame of a remote picture goes on screen, after libwebrtc's VCMTiming: frames are
// shown on their RTP clock, not as they arrive, so network jitter and a keyframe's burst don't reach
// the screen. A frame's render time is its RTP time mapped to the local clock through the fastest
// transit seen (the earliest any frame could have been shown), plus a target delay: the jitter
// estimate, the decode time and libwebrtc's 10 ms render delay. A frame already late is shown at once.

use std::time::{Duration, Instant};

const VIDEO_CLOCK_HZ: f64 = 90_000.0;
const RENDER_DELAY: Duration = Duration::from_millis(10);
const MAX_DELAY: Duration = Duration::from_millis(500);
// The fastest transit forgets an old minimum this fast, so a clock drift or a route change catches up.
const DRIFT_PER_SEC: f64 = 0.002;
// Jitter counts at this many deviations, as libwebrtc's estimate does at ~3 standard deviations.
const JITTER_SPREAD: f64 = 3.0;
// A timestamp jump this large is a new stream, not a long frame.
const RESET_GAP: f64 = 5.0;

#[derive(Default)]
pub struct Playout {
    start: Option<(Instant, u32)>,
    // Seconds from a frame's RTP time (relative to `start`) to its arrival, at the fastest.
    fastest: f64,
    last: Option<(f64, f64)>,
    // Mean absolute deviation of inter-frame transit, seconds (RFC 3550's jitter on frames).
    jitter: f64,
    // Smoothed decode time, seconds.
    decode: f64,
}

impl Playout {
    // When a frame with RTP time `timestamp`, whole at `arrived`, should be shown.
    pub fn render_at(&mut self, timestamp: u32, arrived: Instant) -> Instant {
        let (start, start_ts) = *self.start.get_or_insert((arrived, timestamp));
        let media = f64::from(timestamp.wrapping_sub(start_ts) as i32) / VIDEO_CLOCK_HZ;
        let local = arrived.duration_since(start).as_secs_f64();
        if (local - media - self.fastest).abs() > RESET_GAP {
            *self = Self { decode: self.decode, ..Self::default() };
            return self.render_at(timestamp, arrived);
        }
        if let Some((last_media, last_local)) = self.last {
            let deviation = ((local - last_local) - (media - last_media)).abs();
            self.jitter += (deviation - self.jitter) / 16.0;
            self.fastest += (local - last_local) * DRIFT_PER_SEC;
        }
        self.fastest = self.fastest.min(local - media);
        self.last = Some((media, local));
        start + Duration::from_secs_f64((media + self.fastest).max(0.0)) + self.target()
    }

    pub fn decoded_in(&mut self, took: Duration) {
        self.decode += (took.as_secs_f64() - self.decode) / 16.0;
    }

    // Smoothed decode time and the current target delay, for the debug log.
    pub fn summary(&self) -> (Duration, Duration) {
        (Duration::from_secs_f64(self.decode), self.target())
    }

    fn target(&self) -> Duration {
        (Duration::from_secs_f64(self.jitter * JITTER_SPREAD + self.decode) + RENDER_DELAY).min(MAX_DELAY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(50);
    const TICKS: u32 = 4500;

    #[test]
    fn frames_that_arrive_in_a_burst_are_spread_back_out_on_their_clock() {
        let (start, mut playout) = (Instant::now(), Playout::default());
        let steady: Vec<Instant> = (0..10).map(|i| playout.render_at(i * TICKS, start + FRAME * i)).collect();
        // Frames 10..13 were held up and land together at frame 13's time.
        let burst: Vec<Instant> = (10..14).map(|i| playout.render_at(i * TICKS, start + FRAME * 13)).collect();
        for pair in burst.windows(2) {
            // A frame apart, give or take the target growing as the burst counts as jitter.
            let apart = (pair[1] - pair[0]).as_millis();
            assert!((40..=70).contains(&apart), "shown {apart} ms apart, not all at once");
        }
        assert!(burst[0] > steady[9], "in order");
        assert!(playout.target() > RENDER_DELAY, "the burst counts as jitter");
    }

    #[test]
    fn a_restarted_stream_starts_a_new_clock() {
        let (start, mut playout) = (Instant::now(), Playout::default());
        playout.render_at(0, start);
        let after = playout.render_at(3_000_000_000, start + FRAME);
        assert!(after <= start + FRAME + MAX_DELAY);
    }
}
