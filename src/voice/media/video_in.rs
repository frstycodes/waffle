use super::*;
use crate::voice::video::Decoded;

// The longest a decoder that has fallen behind goes without showing a picture.
const LONGEST_SKIP: Duration = Duration::from_millis(100);
// A stream nobody can see still shows a picture this often, so it doesn't look stalled when looked at again.
const UNSEEN_REFRESH: Duration = Duration::from_secs(1);

// One remote picture. Packets are reassembled on the receive thread and frames decoded on their
// own, so a slow decode never holds up the socket (or everyone's audio, on the voice connection).
pub(super) struct VideoIn {
    pub(super) user: String,
    pub(super) ssrc: u32,
    link: Arc<Link>,
    // Feeds this stream's receiver report.
    stream: Remote,
    nacks: NackRequester,
    frames: FrameAssembler,
    units: Outbox,
    // The sender's video-orientation (CVO) quarter turns and the RTP timestamp that carried them, so a
    // late retransmission can't put back an orientation the phone has already left.
    rotation: (u8, Option<u32>),
    extension_ids: Vec<u8>,
    // A watched stream's loss after retransmissions, for 2003; None for cameras, which Discord doesn't check.
    loss: Option<(issues::LossMeter, Arc<Shared>)>,
}

impl VideoIn {
    pub(super) fn start(link: &Arc<Link>, feedback: &Arc<Feedback>, user: String, ssrc: u32) -> Result<Self, String> {
        let decoder = VideoDecoder::new()?;
        let (units, queued) = decode_queue(DECODE_QUEUE);
        let (l, u) = (link.clone(), user.clone());
        spawn("waffle-video-decode", move || decode_loop(&l, &u, ssrc, decoder, queued))?;
        let loss = (link.role == Role::Watch).then(|| (issues::LossMeter::default(), link.shared.clone()));
        let stream = feedback.receive_video(ssrc);
        Ok(Self { user, ssrc, link: link.clone(), stream, nacks: NackRequester::default(), frames: FrameAssembler::default(), units, rotation: (0, None), extension_ids: Vec::new(), loss })
    }

    pub(super) fn receive(&mut self, packet: Packet) {
        let Some(packet) = self.stream.arrived(packet) else { return };
        let now = Instant::now();
        let rtt = self.link.rtt.get().unwrap_or(nack::DEFAULT_RTT);
        let asks = self.nacks.packet(packet.header.sequence_number, now, rtt);
        if !asks.nack.is_empty() {
            let nacks = nack_pairs_from_sequence_numbers(&asks.nack);
            feedback::send_rtcp(&self.link, &TransportLayerNack { sender_ssrc: self.link.feedback_ssrc(), media_ssrc: self.ssrc, nacks });
        }
        if asks.keyframe {
            self.units.lose();
        }
        // libwebrtc sends CVO on a keyframe's last packet and on every frame while it isn't 0°.
        if let Some(&cvo) = packet.header.get_extension(rtp::VIDEO_ORIENTATION_ID).as_deref().and_then(<[u8]>::first) {
            let was = self.rotation.0;
            self.rotation = newer_rotation(self.rotation, cvo, packet.header.timestamp);
            if self.rotation.0 != was && super::super::debug() {
                eprintln!("voice: video ssrc {} orientation {} quarter turns", self.ssrc, self.rotation.0);
            }
        }
        // Logs each header extension id the first time a stream carries it, to check the CVO id against.
        if super::super::debug() && packet.header.extensions.iter().any(|e| !self.extension_ids.contains(&e.id)) {
            eprintln!("voice: video ssrc {} header extensions {:?}", self.ssrc, packet.header.extensions);
            self.extension_ids.extend(packet.header.extensions.iter().map(|e| e.id));
            self.extension_ids.sort_unstable();
            self.extension_ids.dedup();
        }
        if let Some((meter, shared)) = &mut self.loss
            && let Some(loss) = meter.packet(packet.header.sequence_number, now)
        {
            shared.issue(&self.user, issues::STREAM_VIEW_HIGH_PACKET_LOSS, loss > issues::LOSS_LINE);
        }
        self.frames.push(packet, now);
        while let Some(frame) = self.frames.pop(now, resend_wait(rtt)) {
            // A full queue means the decoder is far behind: dropping a frame and catching up on the
            // next keyframe beats falling further behind.
            let why = match frame {
                Ok((unit, timestamp)) => {
                    if self.units.push(Unit { unit, rotation: self.rotation.0, timestamp, arrived: now, lost_before: false }) {
                        continue;
                    }
                    "decoder behind"
                }
                Err(_) => {
                    self.units.lose();
                    "frame incomplete"
                }
            };
            if super::super::debug() {
                eprintln!("voice: video ssrc {} dropped a frame: {why}", self.ssrc);
            }
        }
    }
}

// A whole encoded frame on its way to the decoder.
struct Unit {
    unit: Vec<u8>,
    rotation: u8,
    timestamp: u32,
    arrived: Instant,
    // Frames between the unit queued before this one and this one never made it: the decoder has to start again.
    lost_before: bool,
}

// The receive thread's end of the decode queue. A loss travels with the next unit queued, so the good units
// already waiting are still shown; `lost` tells the decoder of one that no unit has followed yet.
struct Outbox {
    units: SyncSender<Unit>,
    lost: Arc<AtomicBool>,
    pending: bool,
}

struct Inbox {
    units: Receiver<Unit>,
    // Taken from the queue early, to know whether anything waits behind the unit being decoded.
    next: Option<Unit>,
    lost: Arc<AtomicBool>,
}

enum Arrival {
    Unit(Unit),
    // The stream broke after the last unit, and nothing has come since.
    Lost,
    Nothing,
    Closed,
}

fn decode_queue(depth: usize) -> (Outbox, Inbox) {
    let (sender, units) = std_mpsc::sync_channel(depth);
    let lost = Arc::new(AtomicBool::new(false));
    (Outbox { units: sender, lost: lost.clone(), pending: false }, Inbox { units, next: None, lost })
}

impl Outbox {
    fn lose(&mut self) {
        self.pending = true;
        self.lost.store(true, Ordering::Release);
    }

    // Whether it was queued. Without room it's a loss of its own.
    fn push(&mut self, mut unit: Unit) -> bool {
        unit.lost_before = self.pending;
        // Cleared ahead of the send: once the unit is queued it carries the mark alone.
        self.lost.store(false, Ordering::Release);
        let queued = self.units.try_send(unit).is_ok();
        self.pending = false;
        if !queued {
            self.lose();
        }
        queued
    }
}

impl Inbox {
    fn next(&mut self, wait: Duration) -> Arrival {
        // The picture is gone from the call: what's still queued isn't worth decoding.
        if Arc::strong_count(&self.lost) == 1 {
            return Arrival::Closed;
        }
        if let Some(unit) = self.next.take() {
            return Arrival::Unit(unit);
        }
        match self.units.recv_timeout(wait) {
            Ok(unit) => Arrival::Unit(unit),
            Err(RecvTimeoutError::Disconnected) => Arrival::Closed,
            Err(RecvTimeoutError::Timeout) if self.lost.load(Ordering::Acquire) => {
                // Units queued between the timeout and the loss come before it.
                self.units.try_recv().map_or(Arrival::Lost, Arrival::Unit)
            }
            Err(RecvTimeoutError::Timeout) => Arrival::Nothing,
        }
    }

    fn waiting(&mut self) -> bool {
        self.next = self.next.take().or_else(|| self.units.try_recv().ok());
        self.next.is_some()
    }
}

// Ends when the receive loop drops its `VideoIn`. DAVE encrypts whole encoded frames, so
// decryption happens after reassembly.
fn decode_loop(link: &Link, user: &str, ssrc: u32, mut decoder: VideoDecoder, mut units: Inbox) {
    let source = link.role.video_source();
    let mut last_request: Option<Instant> = None;
    let mut size = (0, 0);
    // A keyframe can't help while DAVE has no key for this sender; asking then is wasted.
    let mut undecryptable = false;
    let mut playout = Playout::default();
    let mut decoded = 0u32;
    let (mut bytes, mut since) = (0usize, Instant::now());
    let mut turns = 0;
    let mut shown_at: Option<Instant> = None;
    let mut show = |frame: VideoFrame, turns: u8| {
        let frame = frame.rotated(turns);
        if super::super::debug() && std::mem::replace(&mut size, (frame.width, frame.height)) != size {
            eprintln!("voice: video ssrc {ssrc} decodes at {}x{}, turned {turns}", frame.width, frame.height);
        }
        link.shared.publish_frame(user, source, Arc::new(frame));
    };
    loop {
        let unit = match units.next(POLL) {
            Arrival::Unit(unit) => Some(unit),
            Arrival::Lost => {
                decoder.frame_lost();
                None
            }
            Arrival::Nothing => None,
            Arrival::Closed => return,
        };
        let seen = link.role != Role::Watch || !link.shared.stream_unseen(user);
        if let Some(Unit { unit, rotation, timestamp, arrived, lost_before }) = unit {
            if lost_before {
                decoder.frame_lost();
            }
            bytes += unit.len();
            let opened = dave_open(link, user, MediaType::VIDEO, unit);
            undecryptable = opened.is_none();
            match opened {
                Some(unit) => {
                    let due = playout.render_at(timestamp, arrived);
                    let started = Instant::now();
                    let since_shown = shown_at.map_or(Duration::MAX, |at| at.elapsed());
                    // Late with another behind it: catching up beats showing it, but never for so long that
                    // a decoder that can't keep up shows nothing.
                    let superseded = started >= due && since_shown < LONGEST_SKIP && units.waiting();
                    let shown = if seen { !superseded } else { since_shown >= UNSEEN_REFRESH };
                    let result = decoder.decode(&unit, shown);
                    if !matches!(result, Decoded::Nothing) {
                        turns = rotation;
                        playout.decoded_in(started.elapsed());
                        decoded = decoded.wrapping_add(1);
                        if super::super::debug() && decoded.is_multiple_of(100) {
                            let (decode, delay) = playout.summary();
                            let secs = since.elapsed().as_secs_f64();
                            let (kbps, fps) = (bytes as f64 * 8.0 / 1000.0 / secs, 100.0 / secs);
                            eprintln!("voice: video ssrc {ssrc} at {kbps:.0} kbps, {fps:.1} fps, decode {decode:?}, playout delay {delay:?}");
                            (bytes, since) = (0, Instant::now());
                        }
                    }
                    if let Decoded::Frame(frame) = result {
                        // Held to its render time; a late frame goes out at once.
                        let wait = due.saturating_duration_since(Instant::now());
                        if !wait.is_zero() {
                            thread::sleep(wait);
                        }
                        show(frame, turns);
                        shown_at = Some(Instant::now());
                    }
                }
                None => {
                    if super::super::debug() {
                        eprintln!("voice: video ssrc {ssrc} dropped a frame: DAVE couldn't open it");
                    }
                    decoder.frame_lost();
                }
            }
        }
        // A picture held back is the newest there is once nothing follows it, or the stream is looked at again:
        // a still screen sends no other for a while.
        if seen && !units.waiting() && let Some(frame) = decoder.held() {
            show(frame, turns);
            shown_at = Some(Instant::now());
        }
        let broken = decoder.awaiting_keyframe() || units.lost.load(Ordering::Acquire);
        if broken && !undecryptable && last_request.is_none_or(|at| at.elapsed() >= KEYFRAME_REQUEST_GAP) {
            last_request = Some(Instant::now());
            feedback::send_rtcp(link, &PictureLossIndication { sender_ssrc: link.feedback_ssrc(), media_ssrc: ssrc });
            if super::super::debug() {
                eprintln!("[{:?}] video: requested keyframe for ssrc {ssrc}", link.role);
            }
        }
    }
}

// How long a frame with a gap waits for its resends: about three NACK rounds, within the second
// of history a sender keeps for them.
fn resend_wait(rtt: Duration) -> Duration {
    (rtt * 3).clamp(MIN_RESEND_WAIT, MAX_RESEND_WAIT)
}

// A CVO byte from an older picture than the one last read (a retransmission, a reordered packet) is
// ignored; RTP timestamps wrap, so "older" is a signed difference.
fn newer_rotation(current: (u8, Option<u32>), cvo: u8, timestamp: u32) -> (u8, Option<u32>) {
    match current.1 {
        Some(seen) if (timestamp.wrapping_sub(seen) as i32) < 0 => current,
        _ => (cvo & 0b11, Some(timestamp)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_WAIT: Duration = Duration::ZERO;

    fn unit(n: u8) -> Unit {
        Unit { unit: vec![n], rotation: 0, timestamp: 0, arrived: Instant::now(), lost_before: false }
    }

    // Each unit in the queue with its loss mark, then `None` once the queue ends in a loss.
    fn drain(inbox: &mut Inbox) -> Vec<Option<(u8, bool)>> {
        let mut got = Vec::new();
        loop {
            match inbox.next(NO_WAIT) {
                Arrival::Unit(unit) => got.push(Some((unit.unit[0], unit.lost_before))),
                Arrival::Lost => {
                    got.push(None);
                    return got;
                }
                Arrival::Nothing | Arrival::Closed => return got,
            }
        }
    }

    #[test]
    fn a_loss_marks_the_next_unit_and_spares_those_already_queued() {
        let (mut outbox, mut inbox) = decode_queue(8);
        assert!(outbox.push(unit(1)) && outbox.push(unit(2)));
        outbox.lose();
        assert!(outbox.push(unit(3)) && outbox.push(unit(4)));
        assert_eq!(drain(&mut inbox), [Some((1, false)), Some((2, false)), Some((3, true)), Some((4, false))]);
    }

    #[test]
    fn a_full_queue_keeps_what_it_holds_and_marks_the_next_unit_that_fits() {
        let (mut outbox, mut inbox) = decode_queue(2);
        assert!(outbox.push(unit(1)) && outbox.push(unit(2)));
        assert!(!outbox.push(unit(3)) && !outbox.push(unit(4)), "no room");
        assert!(inbox.lost.load(Ordering::Acquire), "a keyframe can be asked for while the backlog is worked off");
        assert!(matches!(inbox.next(NO_WAIT), Arrival::Unit(Unit { lost_before: false, .. })));
        assert!(outbox.push(unit(5)));
        assert_eq!(drain(&mut inbox), [Some((2, false)), Some((5, true))]);
    }

    #[test]
    fn a_loss_with_nothing_after_it_is_told_once_the_queue_is_empty() {
        let (mut outbox, mut inbox) = decode_queue(8);
        assert!(outbox.push(unit(1)));
        outbox.lose();
        assert_eq!(drain(&mut inbox), [Some((1, false)), None]);
        assert!(outbox.push(unit(2)));
        assert_eq!(drain(&mut inbox), [Some((2, true))]);
    }

    #[test]
    fn a_picture_that_left_the_call_drops_its_backlog() {
        let (mut outbox, mut inbox) = decode_queue(8);
        assert!(outbox.push(unit(1)));
        drop(outbox);
        assert!(matches!(inbox.next(NO_WAIT), Arrival::Closed));
    }

    #[test]
    fn a_late_packet_keeps_the_current_orientation() {
        let upright = newer_rotation((0, None), 0b01, 1000);
        assert_eq!(upright, (1, Some(1000)));
        assert_eq!(newer_rotation(upright, 0b00, 900), upright, "a retransmission from before the turn");
        assert_eq!(newer_rotation(upright, 0b00, 1100), (0, Some(1100)));
        assert_eq!(newer_rotation((1, Some(u32::MAX - 10)), 0b10, 5), (2, Some(5)), "across the timestamp wrap");
    }
}
