// The call's ping, measured as Discord's desktop engine does: a small unencrypted packet on the media
// socket, which the voice server answers at once. The voice gateway's heartbeat goes over TCP, TLS and
// the gateway's own queue, so it reads higher than what the audio sees; it only stands in while the
// server has never answered a UDP ping.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use super::{PINGS_KEPT, media::Link};

const REQUEST_MAGIC: [u8; 4] = 0x1337_CAFE_u32.to_be_bytes();
const REPLY_MAGIC: [u8; 4] = 0x1337_F00D_u32.to_be_bytes();
const PACKET_LEN: usize = 8;
// As often as Discord's desktop client pings.
const EVERY: Duration = Duration::from_secs(5);
// This many unanswered in a row count as a ping of TIMEOUT_MS, as in Discord.
const MISSES_SHOWN: u32 = 3;
const TIMEOUT_MS: u32 = 4000;

#[derive(Default)]
pub struct Pings {
    kept: VecDeque<u32>,
    // The server answers UDP pings, so heartbeats no longer count.
    udp: bool,
}

impl Pings {
    pub(super) fn heartbeat(&mut self, sent_ms: i64) {
        if !self.udp {
            self.push((chrono::Utc::now().timestamp_millis() - sent_ms).clamp(0, u32::MAX as i64) as u32);
        }
    }

    fn answered(&mut self, rtt: Duration) {
        if !self.udp {
            self.udp = true;
            self.kept.clear();
        }
        self.push((rtt.as_secs_f64() * 1000.).round() as u32);
    }

    fn timed_out(&mut self) {
        if self.udp {
            self.push(TIMEOUT_MS);
        }
    }

    fn push(&mut self, ms: u32) {
        self.kept.push_back(ms);
        if self.kept.len() > PINGS_KEPT {
            self.kept.pop_front();
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub(super) fn last(&self) -> u32 {
        self.kept.back().copied().unwrap_or(0)
    }

    pub(super) fn stats(&self) -> (u32, u32, u32, Vec<u32>) {
        (self.last(), median(self.kept.iter().copied()), mean(self.kept.iter().copied()), self.kept.iter().copied().collect())
    }
}

// Sends a connection's pings and times the answers; owned by its receive loop.
#[derive(Default)]
pub struct Prober {
    sequence: u32,
    sent: Option<Instant>,
    waiting: bool,
    missed: u32,
}

impl Prober {
    pub fn tick(&mut self, link: &Link) {
        let Some((packet, timed_out)) = self.due(Instant::now()) else { return };
        if timed_out && let Ok(mut pings) = link.counters.pings.lock() {
            pings.timed_out();
        }
        let _ = link.socket.send(&packet);
    }

    // Whether the packet was a ping reply, which nothing else should read.
    pub fn receive(&mut self, link: &Link, packet: &[u8]) -> bool {
        let Some(sequence) = reply(packet) else { return false };
        if let Some(rtt) = self.answer(sequence, Instant::now()) {
            if super::debug() {
                eprintln!("[{:?}] udp ping answered after {rtt:?}", link.role);
            }
            link.rtt.set(rtt);
            if let Ok(mut pings) = link.counters.pings.lock() {
                pings.answered(rtt);
            }
        }
        true
    }

    // The next ping once it's due, and whether the ones before it went unanswered long enough to show.
    fn due(&mut self, now: Instant) -> Option<([u8; PACKET_LEN], bool)> {
        if self.sent.is_some_and(|at| now.duration_since(at) < EVERY) {
            return None;
        }
        if self.waiting {
            self.missed += 1;
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.sent = Some(now);
        self.waiting = true;
        Some((request(self.sequence), self.missed >= MISSES_SHOWN))
    }

    fn answer(&mut self, sequence: u32, now: Instant) -> Option<Duration> {
        if !self.waiting || sequence != self.sequence {
            return None;
        }
        self.waiting = false;
        self.missed = 0;
        self.sent.map(|at| now.duration_since(at))
    }
}

fn request(sequence: u32) -> [u8; PACKET_LEN] {
    let mut packet = [0u8; PACKET_LEN];
    packet[..4].copy_from_slice(&REQUEST_MAGIC);
    packet[4..].copy_from_slice(&sequence.to_be_bytes());
    packet
}

fn reply(packet: &[u8]) -> Option<u32> {
    let sequence = packet.strip_prefix(&REPLY_MAGIC)?.first_chunk::<4>()?;
    Some(u32::from_be_bytes(*sequence))
}

// The arithmetic mean, rounded like Discord's `toFixed(0)`: its connection card's "Average ping".
fn mean(values: impl Iterator<Item = u32>) -> u32 {
    let (sum, count) = values.fold((0u64, 0u64), |(sum, count), v| (sum + v as u64, count + 1));
    if count == 0 {
        return 0;
    }
    (sum as f64 / count as f64).round() as u32
}

fn median(values: impl Iterator<Item = u32>) -> u32 {
    let mut sorted: Vec<u32> = values.collect();
    sorted.sort_unstable();
    match sorted.len() {
        0 => 0,
        n if n % 2 == 1 => sorted[n / 2],
        n => (sorted[n / 2 - 1] + sorted[n / 2]) / 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echoed(packet: [u8; PACKET_LEN]) -> [u8; PACKET_LEN] {
        let mut back = packet;
        back[..4].copy_from_slice(&REPLY_MAGIC);
        back
    }

    #[test]
    fn a_reply_times_the_ping_it_answers() {
        let (mut prober, start) = (Prober::default(), Instant::now());
        let (first, _) = prober.due(start).expect("the first ping goes out at once");
        assert_eq!(first[..4], [0x13, 0x37, 0xca, 0xfe]);
        assert_eq!(reply(&first), None, "our own request is no reply");
        assert!(prober.due(start + Duration::from_secs(4)).is_none());
        let sequence = reply(&echoed(first)).unwrap();
        assert_eq!(prober.answer(sequence, start + Duration::from_millis(31)), Some(Duration::from_millis(31)));
        assert_eq!(prober.answer(sequence, start + Duration::from_millis(40)), None, "a duplicate");
        prober.due(start + EVERY).unwrap();
        assert_eq!(prober.answer(sequence, start + EVERY), None, "a late answer to an older ping");
        assert!(!super::super::rtp::is_rtcp(&echoed(first)));
        assert_eq!(reply(&REPLY_MAGIC), None, "cut short");
    }

    #[test]
    fn three_unanswered_in_a_row_show_and_an_answer_clears_them() {
        let (mut prober, start) = (Prober::default(), Instant::now());
        let shown: Vec<bool> = (0..5).map(|i| prober.due(start + EVERY * i).unwrap().1).collect();
        assert_eq!(shown, [false, false, false, true, true]);
        prober.answer(prober.sequence, start + EVERY * 4).unwrap();
        assert!(!prober.due(start + EVERY * 5).unwrap().1);
    }

    #[test]
    fn heartbeats_count_only_until_udp_answers() {
        let mut pings = Pings::default();
        let now = chrono::Utc::now().timestamp_millis();
        pings.timed_out();
        assert!(pings.is_empty(), "a server that never answers UDP pings hasn't timed out");
        pings.heartbeat(now - 90);
        assert!((90..110).contains(&pings.last()));
        pings.answered(Duration::from_micros(30_600));
        pings.heartbeat(now - 90);
        assert_eq!(pings.stats(), (31, 31, 31, vec![31]));
        (0..PINGS_KEPT + 5).for_each(|_| pings.answered(Duration::from_millis(40)));
        assert_eq!(pings.stats().3.len(), PINGS_KEPT);
    }

    #[test]
    fn median_and_mean() {
        assert_eq!(median([40, 300, 45, 50].into_iter()), 47, "two middles average; one spike doesn't move it");
        assert_eq!(median([40, 300, 45].into_iter()), 45);
        assert_eq!(median(std::iter::empty()), 0);
        assert_eq!(mean([40, 300, 45, 50].into_iter()), 109, "the mean follows a spike; the median doesn't");
        assert_eq!(mean([40, 45].into_iter()), 43, "rounded to a whole ms like toFixed(0)");
        assert_eq!(mean(std::iter::empty()), 0);
    }
}
