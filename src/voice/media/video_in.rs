use super::*;

// One remote picture. Packets are reassembled on the receive thread and frames decoded on their
// own, so a slow decode never holds up the socket (or everyone's audio, on the voice connection).
pub(super) struct VideoIn {
    pub(super) user: String,
    pub(super) ssrc: u32,
    nacks: RemoteVideo,
    frames: FrameAssembler,
    units: SyncSender<Vec<u8>>,
    // A frame was lost before reaching the decoder, which then waits for a keyframe.
    lost: Arc<AtomicBool>,
    // The sender's latest video-orientation (CVO) quarter turns, which the decoder applies.
    rotation: Arc<AtomicU8>,
    extensions_logged: bool,
    // A watched stream's loss after retransmissions, for 2003; None for cameras, which Discord doesn't check.
    loss: Option<(issues::LossMeter, Arc<Shared>)>,
}

impl VideoIn {
    pub(super) fn start(link: &Arc<Link>, feedback: &Arc<Feedback>, user: String, ssrc: u32) -> Result<Self, String> {
        let decoder = VideoDecoder::new()?;
        let (units, queued) = std_mpsc::sync_channel(DECODE_QUEUE);
        let lost = Arc::new(AtomicBool::new(false));
        let rotation = Arc::new(AtomicU8::new(0));
        let (l, u, flag, turns) = (link.clone(), user.clone(), lost.clone(), rotation.clone());
        spawn("waffle-video-decode", move || decode_loop(&l, &u, ssrc, decoder, &queued, &flag, &turns))?;
        let loss = (link.role == Role::Watch).then(|| (issues::LossMeter::default(), link.shared.clone()));
        Ok(Self { user, ssrc, nacks: feedback.receive_video(ssrc), frames: FrameAssembler::default(), units, lost, rotation, extensions_logged: false, loss })
    }

    pub(super) fn receive(&mut self, packet: Packet) {
        let Some(packet) = self.nacks.arrived(packet) else { return };
        // libwebrtc sends CVO on a keyframe's last packet and on every frame while it isn't 0°.
        if let Some(&cvo) = packet.header.get_extension(rtp::VIDEO_ORIENTATION_ID).as_deref().and_then(<[u8]>::first) {
            self.rotation.store(cvo & 0b11, Ordering::Relaxed);
        }
        // Checks the unverified CVO id once per picture.
        if packet.header.extension && !std::mem::replace(&mut self.extensions_logged, true) && super::super::debug() {
            eprintln!("voice: video ssrc {} header extensions {:?}", self.ssrc, packet.header.extensions);
        }
        let now = Instant::now();
        if let Some((meter, shared)) = &mut self.loss
            && let Some(loss) = meter.packet(packet.header.sequence_number, now)
        {
            shared.issue(&self.user, issues::STREAM_VIEW_HIGH_PACKET_LOSS, loss > issues::LOSS_LINE);
        }
        self.frames.push(packet, now);
        while let Some(frame) = self.frames.pop(now) {
            // A full queue means the decoder is behind: dropping a frame and catching up on the next
            // keyframe beats falling further behind.
            let queued = frame.is_ok_and(|unit| self.units.try_send(unit).is_ok());
            if !queued {
                self.lost.store(true, Ordering::Relaxed);
            }
        }
    }
}

// Ends when the receive loop drops its `VideoIn`. DAVE encrypts whole encoded frames, so
// decryption happens after reassembly.
fn decode_loop(link: &Link, user: &str, ssrc: u32, mut decoder: VideoDecoder, units: &Receiver<Vec<u8>>, lost: &AtomicBool, rotation: &AtomicU8) {
    let source = link.role.video_source();
    let mut last_request: Option<Instant> = None;
    loop {
        let unit = match units.recv_timeout(POLL) {
            Ok(unit) => Some(unit),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if lost.swap(false, Ordering::Relaxed) {
            decoder.frame_lost();
        }
        if let Some(unit) = unit {
            match dave_open(link, user, MediaType::VIDEO, unit) {
                Some(unit) => {
                    if let Some(frame) = decoder.decode(&unit) {
                        link.shared.publish_frame(user, source, Arc::new(frame.rotated(rotation.load(Ordering::Relaxed))));
                    }
                }
                None => decoder.frame_lost(),
            }
        }
        if decoder.awaiting_keyframe() && last_request.is_none_or(|at| at.elapsed() >= KEYFRAME_REQUEST_GAP) {
            last_request = Some(Instant::now());
            feedback::send_rtcp(link, &PictureLossIndication { sender_ssrc: link.feedback_ssrc(), media_ssrc: ssrc });
            if super::super::debug() {
                eprintln!("[{:?}] video: requested keyframe for ssrc {ssrc}", link.role);
            }
        }
    }
}
