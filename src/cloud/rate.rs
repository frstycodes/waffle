// A transfer speed for the card, smoothed so the number holds still long enough to read.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

// The smoothing's time constant: a burst moves the number over about this long.
const SMOOTHING: f64 = 2.0;
// Below this, or with nothing moved for STALLED, the transfer reads as stalled and the speed goes away.
const SHOWN_FROM: f64 = 1024.;
const STALLED: Duration = Duration::from_secs(3);
// Samples kept for the details card's line: about half a minute at the card's tick.
const HISTORY: usize = 90;

#[derive(Default)]
pub struct Rate {
    last: Option<(u64, Instant)>,
    moved: Option<Instant>,
    per_sec: f64,
    shown: Option<String>,
    history: VecDeque<f32>,
}

impl Rate {
    /// Already running at `per_sec`, for demo scenes.
    pub fn at(per_sec: f64) -> Self {
        let wobble = (0..HISTORY).map(|i| (per_sec * (0.75 + 0.15 * (i as f64 / 9.).sin() + 0.1 * ((i * 7919 % 13) as f64 / 13.))) as f32);
        let mut rate = Self { per_sec, history: wobble.collect(), ..Self::default() };
        rate.shown = label(per_sec);
        rate
    }

    /// Takes the counter's running `total` at `now`; true when the label the card draws changed.
    pub fn sample(&mut self, total: u64, now: Instant) -> bool {
        if let Some((was, at)) = self.last {
            let dt = now.saturating_duration_since(at).max(Duration::from_millis(1)).as_secs_f64();
            let current = total.saturating_sub(was) as f64 / dt;
            self.per_sec += (current - self.per_sec) * (1. - (-dt / SMOOTHING).exp());
            if total > was {
                self.moved = Some(now);
            }
            if self.moved.is_none_or(|m| now.saturating_duration_since(m) >= STALLED) {
                self.per_sec = 0.;
            }
        }
        self.last = Some((total, now));
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(self.per_sec as f32);
        let shown = label(self.per_sec);
        std::mem::replace(&mut self.shown, shown) != self.shown
    }

    /// The recent speeds, oldest first.
    pub fn history(&self) -> Vec<f32> {
        self.history.iter().copied().collect()
    }

    pub fn per_sec(&self) -> f64 {
        self.per_sec
    }

    /// "2.4 MB/s", or None while nothing moves.
    pub fn label(&self) -> Option<&str> {
        self.shown.as_deref()
    }
}

fn label(per_sec: f64) -> Option<String> {
    // One decimal, unlike a file's size: a second one would flicker, and redraw the card, on every sample.
    const UNITS: [(f64, &str); 3] = [((1 << 30) as f64, "GB"), ((1 << 20) as f64, "MB"), ((1 << 10) as f64, "KB")];
    let (size, unit) = UNITS.into_iter().find(|(size, _)| per_sec >= *size).unwrap_or((1., "bytes"));
    (per_sec >= SHOWN_FROM).then(|| format!("{:.1} {unit}/s", per_sec / size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_stream_settles_on_its_speed_and_a_stall_clears_it() {
        let (mut rate, start) = (Rate::default(), Instant::now());
        let mb = 3 << 20;
        for s in 0..=20u64 {
            rate.sample(s * mb, start + Duration::from_secs(s));
        }
        assert_eq!(rate.label(), Some("3.0 MB/s"));
        for s in 21..=23u64 {
            rate.sample(20 * mb, start + Duration::from_secs(s));
        }
        assert_eq!(rate.label(), None);
    }
}
