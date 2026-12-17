// Asks for lost video packets again, after libwebrtc's NackRequester (modules/video_coding/
// nack_requester.cc): a gap is NACKed as soon as it shows, then again once per round trip until the
// packet arrives or MAX_RETRIES runs out. A list that overflows is abandoned for a keyframe.
// Reordering isn't waited out before the first NACK (libwebrtc's reorder histogram, usually 0
// packets): a reordered packet costs one spare request.

use std::time::{Duration, Instant};

const MAX_RETRIES: u8 = 10;
const MAX_MISSING: usize = 1000;
// Older than this many packets behind the newest, a gap can't be resent any more.
const MAX_AGE: u16 = 10_000;
pub const DEFAULT_RTT: Duration = Duration::from_millis(100);

struct Missing {
    seq: u16,
    asked: Option<Instant>,
    retries: u8,
}

#[derive(Default)]
pub struct NackRequester {
    newest: Option<u16>,
    missing: Vec<Missing>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Requests {
    pub nack: Vec<u16>,
    // Too much lost to ask for: only a keyframe recovers the picture.
    pub keyframe: bool,
}

impl NackRequester {
    pub fn packet(&mut self, seq: u16, now: Instant, rtt: Duration) -> Requests {
        let mut keyframe = false;
        match self.newest {
            None => self.newest = Some(seq),
            Some(newest) if newer(seq, newest) => {
                let gap = seq.wrapping_sub(newest).wrapping_sub(1) as usize;
                if self.missing.len() + gap > MAX_MISSING {
                    self.missing.clear();
                    keyframe = true;
                } else {
                    self.missing.extend((1..=gap as u16).map(|i| Missing { seq: newest.wrapping_add(i), asked: None, retries: 0 }));
                }
                self.newest = Some(seq);
            }
            Some(_) => self.missing.retain(|m| m.seq != seq),
        }
        Requests { nack: self.due(now, rtt), keyframe }
    }

    fn due(&mut self, now: Instant, rtt: Duration) -> Vec<u16> {
        let newest = self.newest.unwrap_or_default();
        self.missing.retain(|m| m.retries < MAX_RETRIES && newest.wrapping_sub(m.seq) < MAX_AGE);
        self.missing
            .iter_mut()
            .filter(|m| m.asked.is_none_or(|at| now.duration_since(at) >= rtt))
            .map(|m| {
                m.asked = Some(now);
                m.retries += 1;
                m.seq
            })
            .collect()
    }
}

fn newer(a: u16, b: u16) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_is_asked_for_at_once_then_once_per_round_trip_until_it_arrives() {
        let (start, rtt) = (Instant::now(), Duration::from_millis(80));
        let mut nacks = NackRequester::default();
        assert_eq!(nacks.packet(65_534, start, rtt), Requests::default());
        assert_eq!(nacks.packet(1, start, rtt).nack, [65_535, 0], "wraps");
        assert!(nacks.packet(2, start + Duration::from_millis(40), rtt).nack.is_empty(), "not again within a round trip");
        assert_eq!(nacks.packet(3, start + rtt, rtt).nack, [65_535, 0]);
        assert!(nacks.packet(65_535, start + rtt, rtt).nack.is_empty(), "an arrival leaves the list");
        assert_eq!(nacks.packet(4, start + rtt * 2, rtt).nack, [0]);
    }

    #[test]
    fn retries_run_out_and_an_overflow_asks_for_a_keyframe() {
        let (start, rtt) = (Instant::now(), Duration::from_millis(10));
        let mut nacks = NackRequester::default();
        nacks.packet(0, start, rtt);
        let asked = (1..=20u32).filter(|&i| !nacks.packet(1 + i as u16, start + rtt * i, rtt).nack.is_empty()).count();
        assert_eq!(asked, usize::from(MAX_RETRIES), "asked with the gap, then once a round trip, then given up");
        let overflow = nacks.packet(5000, start, rtt);
        assert!(overflow.keyframe && overflow.nack.is_empty());
    }
}
