// Sending a video frame's packets over time, on a thread of its own as libwebrtc's pacer does: a keyframe
// takes several frames' worth of time to go out, and the next pictures are captured and encoded meanwhile.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use interceptor::{Attributes, RTPWriter};
use rtp::packet::Packet;

// libwebrtc's kDefaultPaceMultiplier and kMaxExpectedQueueLength.
pub(super) const PACING_FACTOR: f64 = 2.5;
const LONGEST_QUEUE: Duration = Duration::from_secs(2);
// Bursts shorter than this go out unpaced.
const PACING_SLACK: Duration = Duration::from_millis(5);

#[derive(Default)]
struct Queue {
    bitrate: AtomicU32,
    bytes: AtomicUsize,
    closed: AtomicBool,
}

impl Queue {
    // How long this many bytes take: PACING_FACTOR times the bitrate, or faster when more is waiting
    // than would go out in LONGEST_QUEUE.
    fn time(&self, bytes: usize) -> Duration {
        let paced = f64::from(self.bitrate.load(Ordering::Relaxed).max(1)) * PACING_FACTOR;
        let draining = self.bytes.load(Ordering::Relaxed) as f64 * 8. / LONGEST_QUEUE.as_secs_f64();
        Duration::from_secs_f64(bytes as f64 * 8. / paced.max(draining))
    }
}

// Packets on their way out, in order. Dropping it drops what hasn't left.
pub(super) struct Pacer {
    queue: Arc<Queue>,
    packets: Option<Sender<(Packet, usize)>>,
    thread: Option<JoinHandle<()>>,
}

impl Pacer {
    pub(super) fn new(writer: Arc<dyn RTPWriter + Send + Sync>, bitrate: u32) -> Result<Self, String> {
        let queue = Arc::new(Queue { bitrate: AtomicU32::new(bitrate), ..Default::default() });
        let (tx, rx) = channel();
        let sending = queue.clone();
        let thread = thread::Builder::new().name("waffle-video-pacer".into()).spawn(move || send(&*writer, &rx, &sending)).map_err(|e| e.to_string())?;
        Ok(Self { queue, packets: Some(tx), thread: Some(thread) })
    }

    pub(super) fn set_bitrate(&self, bitrate: u32) {
        self.queue.bitrate.store(bitrate, Ordering::Relaxed);
    }

    // How far behind real time the queued packets are.
    pub(super) fn backlog(&self) -> Duration {
        self.queue.time(self.queue.bytes.load(Ordering::Relaxed))
    }

    // How long `bytes` more take to go out.
    pub(super) fn takes(&self, bytes: usize) -> Duration {
        self.queue.time(bytes)
    }

    // `bytes` is the packet's size on the wire.
    pub(super) fn send(&self, packet: Packet, bytes: usize) {
        self.queue.bytes.fetch_add(bytes, Ordering::Relaxed);
        if let Some(packets) = &self.packets {
            let _ = packets.send((packet, bytes));
        }
    }
}

impl Drop for Pacer {
    fn drop(&mut self) {
        self.queue.closed.store(true, Ordering::Relaxed);
        self.packets = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn send(writer: &(dyn RTPWriter + Send + Sync), packets: &Receiver<(Packet, usize)>, queue: &Queue) {
    let mut next = Instant::now();
    for (packet, bytes) in packets {
        let now = Instant::now();
        if next > now + PACING_SLACK {
            thread::sleep(next - now);
        }
        if queue.closed.load(Ordering::Relaxed) {
            return;
        }
        next = next.max(now) + queue.time(bytes);
        super::feedback::run(writer.write(&packet, &Attributes::new())).ok();
        queue.bytes.fetch_sub(bytes, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Wire(Mutex<Vec<(u16, Instant)>>);

    #[async_trait::async_trait]
    impl RTPWriter for Wire {
        async fn write(&self, packet: &Packet, _: &Attributes) -> Result<usize, interceptor::Error> {
            self.0.lock().unwrap().push((packet.header.sequence_number, Instant::now()));
            Ok(0)
        }
    }

    fn packet(sequence_number: u16) -> Packet {
        Packet { header: rtp::header::Header { sequence_number, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn a_keyframe_goes_out_over_time_and_in_order_without_holding_the_caller() {
        let wire = Arc::new(Wire::default());
        // 25 kB at 2.5 x 1 Mbps: 80 ms.
        let pacer = Pacer::new(wire.clone(), 1_000_000).unwrap();
        let start = Instant::now();
        (0..25).for_each(|i| pacer.send(packet(i), 1000));
        assert!(start.elapsed() < Duration::from_millis(40), "queueing doesn't wait");
        assert!(pacer.backlog() > Duration::from_millis(40), "what waits is counted");
        while pacer.backlog() > Duration::ZERO {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
        let sent = wire.0.lock().unwrap();
        assert!(sent.iter().map(|(i, _)| *i).eq(0..25));
        assert!(sent[24].1 - start >= Duration::from_millis(60), "{:?}", sent[24].1 - start);
    }

    #[test]
    fn a_queue_too_long_drains_faster() {
        let queue = Queue { bitrate: AtomicU32::new(1_000_000), ..Default::default() };
        queue.bytes.store(10_000_000, Ordering::Relaxed);
        assert_eq!(queue.time(10_000_000), LONGEST_QUEUE);
    }
}
