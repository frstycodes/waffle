// Video bitrate that follows what the network carries: back off when the server reports loss, the pacer's
// queue grows or packets take longer to get through (a router queueing them, which adds lag for a whole
// connection long before it loses any), climb back toward the ceiling when reports are clean.

use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use super::{ladder::BITRATE_MIN, pacer::PACING_FACTOR};

const BACK_OFF: f64 = 0.85;
const CLIMB: f64 = 0.05;
// Percent of packets lost in a report interval: above LOSS_HIGH is congestion, under LOSS_LOW is clean.
const LOSS_HIGH: f32 = 10.;
const LOSS_LOW: f32 = 2.;
// Receiver reports come every 1 to 5 s; a queue this deep in the pacer says the link is behind sooner.
// Chosen by reasoning, not measured. One large frame (a keyframe) fills it by itself on any link, so that
// is given the time it needs to go out before the queue counts against the link.
const BACKLOG_HIGH: Duration = Duration::from_millis(250);
// This much over the quickest recent round trip is a queue on the way; half of it is no time to climb.
// Chosen by reasoning, not measured: libwebrtc estimates the queue from per-packet arrival times instead.
const DELAY_HIGH: Duration = Duration::from_millis(100);
// Reports the quickest round trip is remembered for, so a longer route becomes the new normal.
const DELAY_WINDOW: usize = 60;
const BACKLOG_GAP: Duration = Duration::from_millis(500);
const LARGE_FRAME: Duration = Duration::from_millis(125);
const LONGEST_EXCUSE: Duration = Duration::from_secs(1);

// The server's latest loss report on our video, written by the RTCP thread and read by the send loop.
// Packed as report count (high half) and loss percent as f32 bits (low half) so a read can't tear.
#[derive(Default)]
pub(super) struct LossReport(AtomicU64);

impl LossReport {
    // Only the RTCP thread records, so load-then-store doesn't race.
    pub(super) fn record(&self, loss: f32) {
        let count = (self.0.load(Ordering::Relaxed) >> 32) as u32;
        self.0.store((u64::from(count.wrapping_add(1)) << 32) | u64::from(loss.to_bits()), Ordering::Relaxed);
    }

    // The report count and its loss, once the server has sent one.
    fn latest(&self) -> Option<(u32, f32)> {
        let packed = self.0.load(Ordering::Relaxed);
        let count = (packed >> 32) as u32;
        (count != 0).then(|| (count, f32::from_bits(packed as u32)))
    }
}

// Additive increase, multiplicative decrease on the bitrate between a floor and the ceiling.
struct Controller {
    ceiling: u32,
    target: u32,
    seen: u32,
    backed_off: Option<Instant>,
    trips: VecDeque<Duration>,
    // A large frame is going out until then.
    excused: Option<Instant>,
}

impl Controller {
    fn new(ceiling: u32) -> Self {
        Self { ceiling, target: ceiling, seen: 0, backed_off: None, trips: VecDeque::new(), excused: None }
    }

    fn step(&mut self, now: Instant, report: Option<(u32, f32)>, backlog: Duration, rtt: Option<Duration>) -> u32 {
        let congested = backlog > BACKLOG_HIGH;
        let excused = self.excused.is_some_and(|until| now < until);
        if congested && !excused && self.backed_off.is_none_or(|at| now.duration_since(at) >= BACKLOG_GAP) {
            self.backed_off = Some(now);
            self.target = self.scaled(BACK_OFF);
        }
        let Some((count, loss)) = report.filter(|(count, _)| *count != self.seen) else { return self.target };
        self.seen = count;
        let queued = rtt.map_or(Duration::ZERO, |rtt| self.queued(rtt));
        if loss > LOSS_HIGH || queued > DELAY_HIGH {
            // What was lost is what the link has no room for, so it comes off along with the usual step.
            self.target = self.scaled(BACK_OFF * (1. - f64::from(loss) / 100.));
        } else if loss < LOSS_LOW && !congested && queued < DELAY_HIGH / 2 {
            self.target = self.scaled(1. + CLIMB);
        }
        self.target
    }

    // A frame that takes `alone` to go out joined the queue, now `backlog` long. The frames after it keep
    // arriving while it drains, at the pacer's rate over the bitrate. One excuse at a time, so large frames
    // back to back still count.
    fn frame_queued(&mut self, now: Instant, alone: Duration, backlog: Duration) {
        if alone >= LARGE_FRAME && self.excused.is_none_or(|until| now >= until) {
            let drains = backlog.mul_f64(PACING_FACTOR / (PACING_FACTOR - 1.));
            self.excused = Some(now + drains.min(LONGEST_EXCUSE));
        }
    }

    // How much of a round trip is waiting in queues.
    fn queued(&mut self, rtt: Duration) -> Duration {
        self.trips.push_back(rtt);
        if self.trips.len() > DELAY_WINDOW {
            self.trips.pop_front();
        }
        rtt - self.trips.iter().min().copied().unwrap_or(rtt)
    }

    fn scaled(&self, factor: f64) -> u32 {
        ((f64::from(self.target) * factor) as u32).clamp(BITRATE_MIN.min(self.ceiling), self.ceiling)
    }
}

// A controller plus the bitrate the encoder was last given, so it hears only of changes worth making.
pub(super) struct AdaptiveRate {
    controller: Controller,
    applied: u32,
}

impl AdaptiveRate {
    pub(super) fn new(ceiling: u32) -> Self {
        Self { controller: Controller::new(ceiling), applied: ceiling }
    }

    pub(super) fn queued(&mut self, now: Instant, alone: Duration, backlog: Duration) {
        self.controller.frame_queued(now, alone, backlog);
    }

    // The bitrate to hand the encoder and pacer, when it moved over 5% (or reached the ceiling).
    pub(super) fn next(&mut self, now: Instant, report: &LossReport, backlog: Duration, rtt: Option<Duration>) -> Option<u32> {
        let target = self.controller.step(now, report.latest(), backlog, rtt);
        let moved = target.abs_diff(self.applied) * 20 > self.applied || (target == self.controller.ceiling && target != self.applied);
        if !moved {
            return None;
        }
        self.applied = target;
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CEILING: u32 = 2_000_000;

    fn step(c: &mut Controller, count: u32, loss: f32) -> u32 {
        c.step(Instant::now(), Some((count, loss)), Duration::ZERO, None)
    }

    #[test]
    fn heavy_loss_backs_off_once_per_report() {
        let mut c = Controller::new(CEILING);
        assert_eq!(step(&mut c, 1, 20.), 1_360_000);
        assert_eq!(step(&mut c, 1, 20.), 1_360_000);
        assert_eq!(step(&mut c, 2, 20.), 924_800);
    }

    #[test]
    fn clean_reports_climb_to_the_ceiling_and_stop() {
        let mut c = Controller::new(CEILING);
        c.target = 1_000_000;
        assert_eq!(step(&mut c, 1, 0.), 1_050_000);
        for count in 2..100 {
            step(&mut c, count, 0.);
        }
        assert_eq!(c.target, CEILING);
    }

    #[test]
    fn middling_loss_holds() {
        let mut c = Controller::new(CEILING);
        c.target = 1_000_000;
        assert_eq!(step(&mut c, 1, 5.), 1_000_000);
    }

    #[test]
    fn never_drops_under_the_floor() {
        let mut c = Controller::new(CEILING);
        for count in 1..100 {
            step(&mut c, count, 50.);
        }
        assert_eq!(c.target, BITRATE_MIN);
    }

    #[test]
    fn a_ceiling_under_the_floor_wins() {
        let mut c = Controller::new(BITRATE_MIN / 2);
        assert_eq!(step(&mut c, 1, 50.), BITRATE_MIN / 2);
    }

    #[test]
    fn backlog_backs_off_at_once_but_not_faster_than_the_gap() {
        let mut c = Controller::new(CEILING);
        let start = Instant::now();
        let deep = BACKLOG_HIGH * 2;
        assert_eq!(c.step(start, None, deep, None), 1_700_000);
        assert_eq!(c.step(start + BACKLOG_GAP / 2, None, deep, None), 1_700_000);
        assert_eq!(c.step(start + BACKLOG_GAP, None, deep, None), 1_445_000);
    }

    #[test]
    fn one_large_frame_is_given_time_to_go_out() {
        let mut c = Controller::new(CEILING);
        let (start, deep) = (Instant::now(), BACKLOG_HIGH * 2);
        c.frame_queued(start, deep, deep);
        assert_eq!(c.step(start + deep, None, deep, None), CEILING);
        c.frame_queued(start + deep, deep, deep);
        assert_eq!(c.step(start + LONGEST_EXCUSE, None, deep, None), 1_700_000, "another one doesn't extend it");
        let mut c = Controller::new(CEILING);
        c.frame_queued(start, LARGE_FRAME / 2, deep);
        assert_eq!(c.step(start, None, deep, None), 1_700_000, "many small frames are a link that's behind");
    }

    #[test]
    fn no_climbing_while_the_queue_is_deep() {
        let mut c = Controller::new(CEILING);
        c.target = 1_000_000;
        let now = Instant::now();
        c.backed_off = Some(now);
        assert_eq!(c.step(now, Some((1, 0.)), BACKLOG_HIGH * 2, None), 1_000_000);
    }

    #[test]
    fn a_growing_round_trip_backs_off_before_anything_is_lost() {
        let mut c = Controller::new(CEILING);
        let mut trip = |count, ms| c.step(Instant::now(), Some((count, 0.)), Duration::ZERO, Some(Duration::from_millis(ms)));
        assert_eq!(trip(1, 40), CEILING);
        assert_eq!(trip(2, 200), 1_700_000);
        assert_eq!(trip(3, 100), 1_700_000, "no climbing while some of the queue is left");
        assert_eq!(trip(4, 45), 1_785_000);
        // A longer route for good: backs off at first, then it is the new normal.
        let settled = (5..200).map(|count| trip(count, 200)).last().unwrap();
        assert_eq!(settled, CEILING);
    }

    #[test]
    fn small_moves_stay_with_the_controller() {
        let report = LossReport::default();
        let mut rate = AdaptiveRate::new(CEILING);
        let now = Instant::now();
        assert_eq!(rate.next(now, &report, Duration::ZERO, None), None);
        report.record(20.);
        assert_eq!(rate.next(now, &report, Duration::ZERO, None), Some(1_360_000));
        report.record(0.);
        assert_eq!(rate.next(now, &report, Duration::ZERO, None), None);
        report.record(0.);
        assert_eq!(rate.next(now, &report, Duration::ZERO, None), Some(1_499_400));
    }

    #[test]
    fn loss_report_is_unknown_until_recorded() {
        let report = LossReport::default();
        assert_eq!(report.latest(), None);
        report.record(2.5);
        report.record(7.5);
        assert_eq!(report.latest(), Some((2, 7.5)));
    }
}
