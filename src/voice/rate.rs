// Video bitrate that follows what the network carries: back off when the server reports loss or the
// pacer's queue grows, climb back toward the ceiling when reports are clean.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use super::ladder::BITRATE_MIN;

const BACK_OFF: f64 = 0.85;
const CLIMB: f64 = 0.05;
// Percent of packets lost in a report interval: above LOSS_HIGH is congestion, under LOSS_LOW is clean.
const LOSS_HIGH: f32 = 10.;
const LOSS_LOW: f32 = 2.;
// Receiver reports come every 1 to 5 s; a queue this deep in the pacer says the link is behind sooner.
// Chosen by reasoning, not measured: a keyframe alone should not fill it.
const BACKLOG_HIGH: Duration = Duration::from_millis(250);
const BACKLOG_GAP: Duration = Duration::from_millis(500);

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
}

impl Controller {
    fn new(ceiling: u32) -> Self {
        Self { ceiling, target: ceiling, seen: 0, backed_off: None }
    }

    fn step(&mut self, now: Instant, report: Option<(u32, f32)>, backlog: Duration) -> u32 {
        let congested = backlog > BACKLOG_HIGH;
        if congested && self.backed_off.is_none_or(|at| now.duration_since(at) >= BACKLOG_GAP) {
            self.backed_off = Some(now);
            self.target = self.scaled(BACK_OFF);
        }
        let Some((count, loss)) = report.filter(|(count, _)| *count != self.seen) else { return self.target };
        self.seen = count;
        if loss > LOSS_HIGH {
            self.target = self.scaled(BACK_OFF);
        } else if loss < LOSS_LOW && !congested {
            self.target = self.scaled(1. + CLIMB);
        }
        self.target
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

    // The bitrate to hand the encoder and pacer, when it moved over 5% (or reached the ceiling).
    pub(super) fn next(&mut self, now: Instant, report: &LossReport, backlog: Duration) -> Option<u32> {
        let target = self.controller.step(now, report.latest(), backlog);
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
        c.step(Instant::now(), Some((count, loss)), Duration::ZERO)
    }

    #[test]
    fn heavy_loss_backs_off_once_per_report() {
        let mut c = Controller::new(CEILING);
        assert_eq!(step(&mut c, 1, 20.), 1_700_000);
        assert_eq!(step(&mut c, 1, 20.), 1_700_000);
        assert_eq!(step(&mut c, 2, 20.), 1_445_000);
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
        assert_eq!(c.step(start, None, deep), 1_700_000);
        assert_eq!(c.step(start + BACKLOG_GAP / 2, None, deep), 1_700_000);
        assert_eq!(c.step(start + BACKLOG_GAP, None, deep), 1_445_000);
    }

    #[test]
    fn no_climbing_while_the_queue_is_deep() {
        let mut c = Controller::new(CEILING);
        c.target = 1_000_000;
        let now = Instant::now();
        c.backed_off = Some(now);
        assert_eq!(c.step(now, Some((1, 0.)), BACKLOG_HIGH * 2), 1_000_000);
    }

    #[test]
    fn small_moves_stay_with_the_controller() {
        let report = LossReport::default();
        let mut rate = AdaptiveRate::new(CEILING);
        let now = Instant::now();
        assert_eq!(rate.next(now, &report, Duration::ZERO), None);
        report.record(20.);
        assert_eq!(rate.next(now, &report, Duration::ZERO), Some(1_700_000));
        report.record(0.);
        assert_eq!(rate.next(now, &report, Duration::ZERO), None);
        report.record(0.);
        assert_eq!(rate.next(now, &report, Duration::ZERO), Some(1_874_250));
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
