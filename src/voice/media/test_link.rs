// A connection for the tests: encrypted, but sending to a socket of theirs.

use super::*;

pub(super) struct Rig {
    pub(super) link: Arc<Link>,
    pub(super) events: futures::channel::mpsc::UnboundedReceiver<VoiceEvent>,
}

pub(super) fn link(to: &UdpSocket, role: Role) -> Rig {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.connect(to.local_addr().unwrap()).unwrap();
    let (shared, events) = crate::voice::tests::shared();
    let (ws, _) = futures::channel::mpsc::unbounded();
    let dave = super::super::dave::Dave::new(1, 2, ws.clone()).unwrap();
    let link = Arc::new(Link {
        socket,
        ssrc: 1,
        video_ssrc: 2,
        rtx_ssrc: 3,
        cipher: Cipher::new(rtp::MODES[0], &[7; 32]).unwrap(),
        dave: dave.session(),
        e2ee: Arc::default(),
        events: shared.events.clone(),
        shared: Arc::new(shared),
        role,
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
        video_out: Default::default(),
        connection: connection_id(),
    });
    Rig { link, events }
}
