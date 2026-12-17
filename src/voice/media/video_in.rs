use super::*;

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
    units: SyncSender<Unit>,
    // A frame was lost before reaching the decoder, which then waits for a keyframe.
    lost: Arc<AtomicBool>,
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
        let (units, queued) = std_mpsc::sync_channel(DECODE_QUEUE);
        let lost = Arc::new(AtomicBool::new(false));
        let (l, u, flag) = (link.clone(), user.clone(), lost.clone());
        spawn("waffle-video-decode", move || decode_loop(&l, &u, ssrc, decoder, &queued, &flag))?;
        let loss = (link.role == Role::Watch).then(|| (issues::LossMeter::default(), link.shared.clone()));
        let stream = feedback.receive_video(ssrc);
        Ok(Self { user, ssrc, link: link.clone(), stream, nacks: NackRequester::default(), frames: FrameAssembler::default(), units, lost, rotation: (0, None), extension_ids: Vec::new(), loss })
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
            self.lost.store(true, Ordering::Relaxed);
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
            let complete = frame.is_ok();
            let queued = frame.is_ok_and(|(unit, timestamp)| self.units.try_send(Unit { unit, rotation: self.rotation.0, timestamp, arrived: now }).is_ok());
            if !queued {
                if super::super::debug() {
                    let why = if complete { "decoder behind" } else { "frame incomplete" };
                    eprintln!("voice: video ssrc {} dropped a frame: {why}", self.ssrc);
                }
                self.lost.store(true, Ordering::Relaxed);
            }
        }
    }
}

// Ends when the receive loop drops its `VideoIn`. DAVE encrypts whole encoded frames, so
// decryption happens after reassembly.
// A whole encoded frame on its way to the decoder.
struct Unit {
    unit: Vec<u8>,
    rotation: u8,
    timestamp: u32,
    arrived: Instant,
}

fn decode_loop(link: &Link, user: &str, ssrc: u32, mut decoder: VideoDecoder, units: &Receiver<Unit>, lost: &AtomicBool) {
    let source = link.role.video_source();
    let mut last_request: Option<Instant> = None;
    let mut size = (0, 0);
    // A keyframe can't help while DAVE has no key for this sender; asking then is wasted.
    let mut undecryptable = false;
    let mut playout = Playout::default();
    let mut decoded = 0u32;
    let (mut bytes, mut since) = (0usize, Instant::now());
    loop {
        let unit = match units.recv_timeout(POLL) {
            Ok(unit) => Some(unit),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if lost.swap(false, Ordering::Relaxed) {
            decoder.frame_lost();
        }
        if let Some(Unit { unit, rotation, timestamp, arrived }) = unit {
            bytes += unit.len();
            let opened = dave_open(link, user, MediaType::VIDEO, unit);
            undecryptable = opened.is_none();
            match opened {
                Some(unit) => {
                    let started = Instant::now();
                    if let Some(frame) = decoder.decode(&unit) {
                        playout.decoded_in(started.elapsed());
                        decoded = decoded.wrapping_add(1);
                        if super::super::debug() && decoded.is_multiple_of(100) {
                            let (decode, delay) = playout.summary();
                            let secs = since.elapsed().as_secs_f64();
                            let (kbps, fps) = (bytes as f64 * 8.0 / 1000.0 / secs, 100.0 / secs);
                            eprintln!("voice: video ssrc {ssrc} {}x{} at {kbps:.0} kbps, {fps:.1} fps, decode {decode:?}, playout delay {delay:?}", frame.width, frame.height);
                            (bytes, since) = (0, Instant::now());
                        }
                        let frame = frame.rotated(rotation);
                        // Held to its render time; a late frame goes out at once.
                        let wait = playout.render_at(timestamp, arrived).saturating_duration_since(Instant::now());
                        if !wait.is_zero() {
                            thread::sleep(wait);
                        }
                        if super::super::debug() && std::mem::replace(&mut size, (frame.width, frame.height)) != size {
                            eprintln!("voice: video ssrc {ssrc} decodes at {}x{}, turned {rotation}", frame.width, frame.height);
                        }
                        link.shared.publish_frame(user, source, Arc::new(frame));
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
        if decoder.awaiting_keyframe() && !undecryptable && last_request.is_none_or(|at| at.elapsed() >= KEYFRAME_REQUEST_GAP) {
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
    use super::newer_rotation;

    #[test]
    fn a_late_packet_keeps_the_current_orientation() {
        let upright = newer_rotation((0, None), 0b01, 1000);
        assert_eq!(upright, (1, Some(1000)));
        assert_eq!(newer_rotation(upright, 0b00, 900), upright, "a retransmission from before the turn");
        assert_eq!(newer_rotation(upright, 0b00, 1100), (0, Some(1100)));
        assert_eq!(newer_rotation((1, Some(u32::MAX - 10)), 0b10, 5), (2, Some(5)), "across the timestamp wrap");
    }
}
