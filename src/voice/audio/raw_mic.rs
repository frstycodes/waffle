// Bypass System Audio Input Processing: a Windows "raw" capture stream, which skips the effects the system and the
// sound driver put on the microphone. Not verified on Windows.
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
};

use wasapi::{AudioClientProperties, DeviceEnumerator, Direction, SampleType, StreamMode, StreamOption, WaveFormat};

use super::SAMPLE_RATE;

static BYPASS: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    BYPASS.store(on, Ordering::Relaxed);
}

pub fn wanted() -> bool {
    BYPASS.load(Ordering::Relaxed)
}

// Capturing until it's dropped.
pub struct RawMic {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for RawMic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// `id` as cpal writes it ("wasapi:{…}"). Sends 48 kHz stereo, which Windows converts to. A device that has no raw mode
// is an error, and the caller opens it the usual way.
pub fn open(tx: Sender<Vec<f32>>, id: &str, broken: Arc<AtomicBool>) -> Result<RawMic, String> {
    let id = id.split_once(':').map_or(id, |(_, id)| id).to_owned();
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, opened) = mpsc::channel();
    let ended = stop.clone();
    let thread = thread::Builder::new()
        .name("waffle-raw-mic".into())
        .spawn(move || {
            let mut ready = Some(ready);
            let Err(error) = capture(&tx, &id, &ended, &mut ready) else { return };
            match ready {
                Some(ready) => drop(ready.send(Err(error))),
                None if !broken.swap(true, Ordering::Relaxed) => eprintln!("voice: raw input stream stopped: {error}"),
                None => {}
            }
        })
        .map_err(|e| e.to_string())?;
    let mic = RawMic { stop, thread: Some(thread) };
    opened.recv().map_err(|e| e.to_string())??;
    Ok(mic)
}

fn capture(tx: &Sender<Vec<f32>>, id: &str, stop: &AtomicBool, ready: &mut Option<Sender<Result<(), String>>>) -> Result<(), String> {
    let _ = wasapi::initialize_mta();
    let device = DeviceEnumerator::new().and_then(|all| all.get_device(id)).map_err(|e| e.to_string())?;
    let mut client = device.get_iaudioclient().map_err(|e| e.to_string())?;
    client.set_properties(AudioClientProperties::new().set_option(StreamOption::Raw)).map_err(|e| e.to_string())?;
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 2, None);
    client
        .initialize_client(&format, Direction::Capture, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 }, None)
        .map_err(|e| e.to_string())?;
    let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
    let source = client.get_audiocaptureclient().map_err(|e| e.to_string())?;
    client.start_stream().map_err(|e| e.to_string())?;
    if let Some(ready) = ready.take() {
        let _ = ready.send(Ok(()));
    }
    let mut bytes = VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        if event.wait_for_event(200).is_err() {
            continue;
        }
        source.read_from_device_to_deque(&mut bytes).map_err(|e| e.to_string())?;
        let whole = bytes.len() / 4 * 4;
        let samples: Vec<f32> = bytes.drain(..whole).collect::<Vec<u8>>().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        if !samples.is_empty() && tx.send(samples).is_err() {
            break;
        }
    }
    let _ = client.stop_stream();
    Ok(())
}
