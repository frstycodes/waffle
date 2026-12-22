// RTCP sender reports for our audio and the round-trip time the server's receiver reports give back.
// libwebrtc sends a sender report about once a second per outgoing stream; the server echoes its
// timestamp in the receiver reports about that stream (LSR, plus how long it held it, DLSR), and the
// difference is the round trip, which paces NACKs. Video's sender reports come from the interceptor
// chain (feedback.rs), since our video already goes through it; audio is sent straight to the socket.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rtcp::{
    payload_feedbacks::{full_intra_request::FullIntraRequest, picture_loss_indication::PictureLossIndication},
    receiver_report::ReceiverReport,
    reception_report::ReceptionReport,
    sender_report::SenderReport,
};

use super::{
    Role,
    feedback::{Feedback, send_rtcp},
    issues,
    media::Link,
};

const INTERVAL: Duration = Duration::from_secs(1);
const AUDIO_CLOCK_HZ: u64 = 48_000;
// Seconds from NTP's epoch (1900) to Unix's.
const NTP_UNIX_OFFSET: u64 = 2_208_988_800;
// A round trip longer than this is a stale or garbled report, not a network.
const RTT_MAX: Duration = Duration::from_secs(5);

// What we've sent of our audio, for its sender report.
#[derive(Default)]
pub struct AudioSent {
    packets: AtomicU32,
    octets: AtomicU32,
    // The RTP timestamp of the latest packet and when it went out.
    latest: Mutex<Option<(u32, Instant)>>,
}

impl AudioSent {
    pub fn sent(&self, timestamp: u32, payload_len: usize) {
        self.packets.fetch_add(1, Ordering::Relaxed);
        self.octets.fetch_add(payload_len as u32, Ordering::Relaxed);
        if let Ok(mut latest) = self.latest.lock() {
            *latest = Some((timestamp, Instant::now()));
        }
    }

    fn report(&self, ssrc: u32, now: SystemTime) -> Option<SenderReport> {
        let (timestamp, at) = (*self.latest.lock().ok()?)?;
        // The RTP clock carried on to now, so the report's two clocks name the same instant.
        let rtp_time = timestamp.wrapping_add((at.elapsed().as_micros() as u64 * AUDIO_CLOCK_HZ / 1_000_000) as u32);
        Some(SenderReport {
            ssrc,
            ntp_time: ntp(now),
            rtp_time,
            packet_count: self.packets.load(Ordering::Relaxed),
            octet_count: self.octets.load(Ordering::Relaxed),
            ..Default::default()
        })
    }
}

// The latest round trip to the server, in ms; 0 until a report carries one.
#[derive(Default)]
pub struct Rtt(AtomicU32);

impl Rtt {
    pub fn get(&self) -> Option<Duration> {
        Some(self.0.load(Ordering::Relaxed)).filter(|&ms| ms > 0).map(|ms| Duration::from_millis(u64::from(ms)))
    }

    // Reads the round trip from a receiver report about one of our streams.
    pub fn record(&self, report: &ReceptionReport, now: SystemTime) {
        if let Some(rtt) = round_trip(report, now) {
            self.set(rtt);
        }
    }

    // A round trip timed some other way: a viewer's connection sends no stream to get reports about.
    pub fn set(&self, rtt: Duration) {
        self.0.store(rtt.as_millis().max(1) as u32, Ordering::Relaxed);
    }
}

// Sends our audio's sender report once per INTERVAL; called from each link's receive loop.
pub struct SenderReports {
    sent_at: Instant,
}

impl Default for SenderReports {
    fn default() -> Self {
        Self { sent_at: Instant::now() }
    }
}

impl SenderReports {
    pub fn tick(&mut self, link: &Link) {
        if self.sent_at.elapsed() < INTERVAL {
            return;
        }
        self.sent_at = Instant::now();
        if let Some(report) = link.audio_sent.report(link.ssrc, SystemTime::now()) {
            send_rtcp(link, &report);
        }
    }
}

fn ntp(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    ((since.as_secs() + NTP_UNIX_OFFSET) << 32) | ((u64::from(since.subsec_nanos()) << 32) / 1_000_000_000)
}

// RFC 3550 §6.4.1: now − LSR − DLSR, all in the middle 32 bits of NTP time (1/65536 s).
fn round_trip(report: &ReceptionReport, now: SystemTime) -> Option<Duration> {
    if report.last_sender_report == 0 {
        return None;
    }
    let middle = (ntp(now) >> 16) as u32;
    let units = middle.wrapping_sub(report.last_sender_report).wrapping_sub(report.delay);
    Some(Duration::from_micros(u64::from(units) * 1_000_000 / 65_536)).filter(|rtt| *rtt < RTT_MAX)
}

// Keyframe requests from viewers, NACKs (the responder resends what they name) and the server's
// loss reports about what we send.
pub fn handle_rtcp(link: &Link, feedback: &Feedback, packet: &[u8]) {
    let Some(rtcp) = link.cipher.open_rtcp(packet) else { return };
    for packet in feedback.rtcp_in(rtcp.into()) {
        // Which feedback the server sends about what we send (transport-cc, REMB?), to build rate control on.
        if super::debug() && !(packet.as_any().is::<ReceiverReport>() || packet.as_any().is::<SenderReport>()) {
            eprintln!("[{:?}] rtcp in: {:?}", link.role, packet.header());
        }
        let packet = packet.as_any();
        if packet.is::<PictureLossIndication>() || packet.is::<FullIntraRequest>() {
            link.keyframe.store(true, Ordering::Relaxed);
            if super::debug() {
                eprintln!("[{:?}] viewer asked for a keyframe", link.role);
            }
        }
        let reports = match (packet.downcast_ref::<ReceiverReport>(), packet.downcast_ref::<SenderReport>()) {
            (Some(receiver), _) => &receiver.reports,
            (_, Some(sender)) => &sender.reports,
            _ => continue,
        };
        let now = SystemTime::now();
        for report in reports.iter().filter(|r| r.ssrc == link.ssrc || (link.video_ssrc != 0 && r.ssrc == link.video_ssrc)) {
            link.rtt.record(report, now);
        }
        // What the server says we lose of our video (2004 past 10% of a stream's).
        if link.video_ssrc != 0
            && let Some(loss) = reported_loss(reports, link.video_ssrc)
        {
            link.video_loss.record(loss);
            if link.role == Role::Broadcast {
                link.shared.issue(&link.my_id, issues::STREAM_SEND_HIGH_PACKET_LOSS, loss > issues::LOSS_LINE);
            }
        }
        if let Some(loss) = reported_loss(reports, link.ssrc) {
            if super::debug() {
                eprintln!("[{:?}] server reports {loss:.1}% loss of our audio, round trip {:?}", link.role, link.rtt.get());
            }
            link.counters.outbound_loss.store(loss.to_bits(), Ordering::Relaxed);
        }
    }
}

// RTCP's fraction-lost byte for `ssrc`, as a percentage.
fn reported_loss(reports: &[ReceptionReport], ssrc: u32) -> Option<f32> {
    reports.iter().find(|r| r.ssrc == ssrc).map(|r| f32::from(r.fraction_lost) / 256.0 * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_now_less_the_echoed_send_time_and_the_hold() {
        let sent = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let lsr = (ntp(sent) >> 16) as u32;
        let report = |delay_ms: u64| ReceptionReport { last_sender_report: lsr, delay: (delay_ms * 65_536 / 1000) as u32, ..Default::default() };
        let rtt = round_trip(&report(20), sent + Duration::from_millis(100)).unwrap();
        assert!((79..=81).contains(&rtt.as_millis()), "{rtt:?}");
        assert_eq!(round_trip(&ReceptionReport::default(), sent), None, "no sender report echoed yet");
        assert_eq!(round_trip(&report(0), sent + Duration::from_secs(30)), None, "a stale echo is no round trip");
    }
}
