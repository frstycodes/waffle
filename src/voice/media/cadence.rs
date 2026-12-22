// When the send loop takes a captured frame: evenly, the newest one there is, and the last one again when
// nothing new comes.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Cadence {
    // The least time between two new frames. A capture may run faster than the stream (Windows', see
    // capture_windows.rs), and its extra frames only replace the one waiting.
    gate: Duration,
    next: Instant,
    repeat_at: Instant,
}

impl Cadence {
    pub(super) fn new(gate: Duration, repeat: Duration) -> Self {
        let now = Instant::now();
        Self { gate, next: now, repeat_at: now + repeat }
    }

    // The newest frame once one is due, or Timeout when it's time to repeat the last.
    pub(super) fn frame<T>(&self, frames: &Receiver<T>) -> Result<T, RecvTimeoutError> {
        let mut newest = frames.recv_timeout(self.repeat_at.saturating_duration_since(Instant::now()))?;
        thread::sleep(self.next.saturating_duration_since(Instant::now()));
        while let Ok(newer) = frames.try_recv() {
            newest = newer;
        }
        Ok(newest)
    }

    pub(super) fn took_new(&mut self, now: Instant, repeat: Duration) {
        // From when it was due, not when it was taken, so one late frame doesn't delay the rest.
        self.next = (self.next + self.gate).max(now);
        // Three quarters of a frame's grace: a repeat sent just before a late frame would only delay it.
        self.repeat_at = now + repeat * 7 / 4;
    }

    pub(super) fn repeated(&mut self, now: Instant, repeat: Duration) {
        self.repeat_at = (self.repeat_at + repeat).max(now);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::*;

    const FRAME: Duration = Duration::from_millis(40);

    #[test]
    fn a_faster_capture_is_thinned_evenly_and_its_newest_frame_wins() {
        let (tx, rx) = sync_channel(3);
        let mut cadence = Cadence::new(FRAME, FRAME);
        tx.send(1).unwrap();
        assert_eq!(cadence.frame(&rx), Ok(1));
        let start = Instant::now();
        cadence.took_new(start, FRAME);
        cadence.next = start + FRAME;
        tx.send(2).unwrap();
        tx.send(3).unwrap();
        assert_eq!(cadence.frame(&rx), Ok(3), "the last picture before a screen goes still is never lost");
        assert!(start.elapsed() >= FRAME);
    }

    #[test]
    fn a_still_screen_repeats_at_the_frame_rate_after_a_short_grace() {
        let (_tx, rx) = sync_channel::<u8>(1);
        let mut cadence = Cadence::new(FRAME, FRAME);
        let now = Instant::now();
        cadence.took_new(now, FRAME);
        assert_eq!(cadence.repeat_at, now + FRAME * 7 / 4);
        assert_eq!(cadence.frame(&rx), Err(RecvTimeoutError::Timeout));
        cadence.repeated(now + FRAME * 7 / 4, FRAME);
        assert_eq!(cadence.repeat_at, now + FRAME * 11 / 4);
    }
}
