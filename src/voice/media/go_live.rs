// Our Go Live's capture, video and sound on its connection. `Shared::share` says what to show: a change
// swaps the capture and encoder under the same SSRCs, sequence numbers and clock, as Discord's client does.

use super::{super::share::Share, *};

struct ScreenFeed {
    video: Feed<Picture>,
    sound: Option<Receiver<Vec<f32>>>,
}

pub(super) fn start(link: &Arc<Link>, feedback: &Arc<Feedback>, share: Share, stop: &Arc<AtomicBool>) -> Result<(), String> {
    let ScreenFeed { video, sound } = start_capture(share).inspect_err(|_| link.shared.issue(&link.my_id, issues::SCREENSHARE_OS_ERROR, true))?;
    let (videos, video_changes) = std_mpsc::channel();
    let (sounds, sound_changes) = std_mpsc::channel();
    let _ = sounds.send(sound);
    let (l, f, s) = (link.clone(), feedback.clone(), stop.clone());
    spawn("waffle-golive-send", move || video_send_loop(&l, &f, video, &video_changes, &s))?;
    let (l, s) = (link.clone(), stop.clone());
    spawn("waffle-golive-audio", move || sound_loop(&l, &sound_changes, &s))?;
    let (l, s) = (link.clone(), stop.clone());
    spawn("waffle-golive-control", move || follow_share(&l, share, &videos, &sounds, &s))
}

// The old capture runs until the new one is up, so a source that can't be captured changes nothing.
fn follow_share(link: &Link, mut live: Share, videos: &std_mpsc::Sender<Feed<Picture>>, sounds: &std_mpsc::Sender<Option<Receiver<Vec<f32>>>>, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let Some(want) = link.shared.share().filter(|want| *want != live) else {
            thread::sleep(POLL);
            continue;
        };
        let ScreenFeed { video, sound } = match start_capture(want) {
            Ok(feed) => feed,
            Err(error) => {
                link.shared.keep_share(want, live, error);
                thread::sleep(POLL);
                continue;
            }
        };
        if want.options != live.options {
            let ssrcs = Ssrcs { audio: link.ssrc, video: link.video_ssrc, rtx: link.rtx_ssrc };
            let op = super::super::announce_video(&ssrcs, VideoKind::Screen(want.options), true);
            let _ = link.ws.unbounded_send(WsMessage::Text(op.to_string()));
        }
        live = want;
        // The sound first: the video loop drops the old capture, which ends the old sound.
        let _ = sounds.send(sound);
        if videos.send(video).is_err() {
            return;
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn start_capture(Share { source, options }: Share) -> Result<ScreenFeed, String> {
    let (width, height) = go_live_size(options.resolution);
    let captured = super::super::capture::start(source, options.fps, width, height, options.audio)?;
    let video = Feed {
        frames: captured.frames,
        covered: captured.covered,
        fps: options.fps,
        bitrate: video_bitrate(width, height, options.fps),
        shares_app: matches!(source, ShareSource::App(_) | ShareSource::Window(_)),
        _device: Box::new(captured.capture),
    };
    Ok(ScreenFeed { video, sound: options.audio.then_some(captured.audio) })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn start_capture(_share: Share) -> Result<ScreenFeed, String> {
    Err("Screen sharing is only implemented on macOS and Windows".into())
}

// The stream's sound: not gated by mic mute or voice detection, music-tuned Opus. `changes` brings each
// capture's sound, None for a stream without any.
fn sound_loop(link: &Link, changes: &Receiver<Option<Receiver<Vec<f32>>>>, stop: &AtomicBool) {
    let failed = |on| link.shared.issue(&link.my_id, issues::SOUNDSHARE_FAILED, on);
    let mut encoder = match Encoder::new(SAMPLE_RATE, Channels::Stereo, Application::Audio) {
        Ok(encoder) => encoder,
        Err(e) => {
            failed(true);
            return eprintln!("voice: opus encoder: {e}");
        }
    };
    let _ = encoder.set_bitrate(opus::Bitrate::Bits(STREAM_AUDIO_BITRATE));
    let mut out = RtpOut { sequence: rand::random(), timestamp: rand::random() };
    let mut pending: Vec<f32> = Vec::with_capacity(FRAME_LEN * 2);
    let mut opus_buf = [0u8; 4000];
    let mut sound: Option<Receiver<Vec<f32>>> = None;
    let (mut on, mut lost) = (false, false);
    let mut last_sent = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match changes.try_iter().last() {
            Some(next) => {
                sound = next;
                lost = false;
                pending.clear();
                failed(false);
                if sound.is_some() != on {
                    on = !on;
                    // Not verified: speaking flag 2 (soundshare) marks this SSRC as stream audio.
                    let op = json!({ "op": 5, "d": { "speaking": if on { 2 } else { 0 }, "delay": 0, "ssrc": link.ssrc } });
                    let _ = link.ws.unbounded_send(WsMessage::Text(op.to_string()));
                    for _ in 0..if on { 0 } else { SILENCE_FRAMES } {
                        if let Some(packet) = seal(link, &mut out, &OPUS_SILENCE_PACKET) {
                            let _ = link.socket.send(&packet);
                        }
                    }
                }
            }
            // The capture's sound ended while the stream goes on (Discord's 1001).
            None if lost => {
                lost = false;
                failed(true);
            }
            None => {}
        }
        let Some(chunks) = &sound else {
            thread::sleep(POLL);
            continue;
        };
        match chunks.recv_timeout(POLL) {
            Ok(chunk) => pending.extend(chunk),
            Err(RecvTimeoutError::Timeout) => continue,
            // Either replaced, with the next one already in `changes`, or lost.
            Err(RecvTimeoutError::Disconnected) => {
                (sound, lost) = (None, true);
                continue;
            }
        }
        while pending.len() >= FRAME_LEN {
            let frame: Vec<f32> = pending.drain(..FRAME_LEN).collect();
            let Ok(n) = encoder.encode_float(&frame, &mut opus_buf) else { continue };
            // The clock runs on through a stretch without sound.
            let quiet = last_sent.elapsed();
            if quiet > QUIET_AFTER {
                out.timestamp = out.timestamp.wrapping_add((quiet.as_millis() * u128::from(SAMPLE_RATE) / 1000) as u32);
            }
            if let Some(packet) = seal(link, &mut out, &opus_buf[..n]) {
                let _ = link.socket.send(&packet);
                last_sent = Instant::now();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(to: &UdpSocket) -> Arc<Link> {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.connect(to.local_addr().unwrap()).unwrap();
        let (shared, _) = crate::voice::tests::shared();
        let (ws, _) = futures::channel::mpsc::unbounded();
        let dave = super::super::super::dave::Dave::new(1, 2, ws.clone()).unwrap();
        Arc::new(Link {
            socket,
            ssrc: 1,
            video_ssrc: 2,
            rtx_ssrc: 3,
            cipher: Cipher::new(rtp::MODES[0], &[7; 32]).unwrap(),
            dave: dave.session(),
            e2ee: Arc::default(),
            events: shared.events.clone(),
            shared: Arc::new(shared),
            role: Role::Broadcast,
            share: None,
            my_id: "me".into(),
            ws,
            nonce: Default::default(),
            keyframe: AtomicBool::new(true),
            sink_want: AtomicU8::new(100),
            keyframe_every: AtomicU64::new(0),
            counters: Arc::default(),
            video_loss: Default::default(),
            audio_sent: Default::default(),
            rtt: Default::default(),
            connection: connection_id(),
        })
    }

    fn feed(width: u32, height: u32) -> Feed<Picture> {
        let (tx, frames) = std_mpsc::sync_channel(1);
        let bgra = vec![90; (width * height * 4) as usize];
        tx.send(Picture::Pixels(Arc::new(VideoFrame { width, height, bgra }))).unwrap();
        // The device holds the sender, as a capture does: dropping the feed ends its frames.
        Feed { frames, covered: Arc::default(), fps: 30, bitrate: 1_000_000, shares_app: true, _device: Box::new(tx) }
    }

    // Decodes what arrives, checking it's one unbroken RTP stream.
    struct Viewer {
        socket: UdpSocket,
        link: Arc<Link>,
        assembler: FrameAssembler,
        decoder: VideoDecoder,
        last: Option<(u16, u32)>,
    }

    impl Viewer {
        fn new(socket: UdpSocket, link: Arc<Link>) -> Self {
            Self { socket, link, assembler: FrameAssembler::default(), decoder: VideoDecoder::new().unwrap(), last: None }
        }

        fn sees(&mut self, width: u32) -> bool {
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut buf = [0u8; 2000];
            while Instant::now() < deadline {
                let n = self.socket.recv(&mut buf).expect("the stream keeps sending");
                let Some(packet) = self.link.cipher.open(&buf[..n]).filter(|p| p.header.ssrc == self.link.video_ssrc) else { continue };
                let (sequence, timestamp) = (packet.header.sequence_number, packet.header.timestamp);
                if let Some((before, clock)) = self.last.replace((sequence, timestamp)) {
                    assert_eq!(sequence, before.wrapping_add(1), "no sequence jump");
                    assert!(timestamp >= clock, "the clock never goes back");
                }
                self.assembler.push(packet, Instant::now());
                while let Some(Ok((unit, _))) = self.assembler.pop(Instant::now(), MIN_RESEND_WAIT) {
                    if self.decoder.decode(&unit).is_some_and(|frame| frame.width == width) {
                        return true;
                    }
                }
            }
            false
        }
    }

    #[test]
    fn a_new_feed_continues_the_same_rtp_stream_at_its_own_size() {
        let viewer = UdpSocket::bind("127.0.0.1:0").unwrap();
        viewer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let link = link(&viewer);
        let feedback = Feedback::new(&link).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let (changes, changed) = std_mpsc::channel();
        let (l, s) = (link.clone(), stop.clone());
        let sender = thread::spawn(move || video_send_loop(&l, &feedback, feed(320, 180), &changed, &s));

        let mut viewer = Viewer::new(viewer, link);
        assert!(viewer.sees(320));
        assert!(changes.send(feed(640, 360)).is_ok());
        assert!(viewer.sees(640), "the viewer's decoder follows the new source");
        stop.store(true, Ordering::Relaxed);
        sender.join().unwrap();
    }

    // Needs the Screen Recording permission for the terminal running it.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn a_running_share_changes_quality_and_survives_a_missing_window() {
        use crate::voice::{GoLiveOptions, screens};
        let screen = ShareSource::Screen(screens().expect("screens")[0].id);
        let share = |source, resolution| Share { source, options: GoLiveOptions { resolution, fps: 15, audio: false } };
        let width = |resolution| start_capture(share(screen, resolution)).unwrap().video.frames.recv_timeout(Duration::from_secs(5)).unwrap().preview().unwrap().width;
        let (small, large) = (width(480), width(720));
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let link = link(&socket);
        let feedback = Feedback::new(&link).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        link.shared.set_share(share(screen, 480));
        start(&link, &feedback, share(screen, 480), &stop).unwrap();
        let mut viewer = Viewer::new(socket, link.clone());
        assert!(viewer.sees(small));
        link.shared.set_share(share(screen, 720));
        assert!(viewer.sees(large));
        link.shared.set_share(share(ShareSource::Window(u32::MAX), 480));
        let deadline = Instant::now() + Duration::from_secs(5);
        while link.shared.share() != Some(share(screen, 720)) {
            assert!(Instant::now() < deadline, "the missing window is given up on");
            thread::sleep(POLL);
        }
        assert!(viewer.sees(large), "the stream goes on");
        stop.store(true, Ordering::Relaxed);
    }
}
