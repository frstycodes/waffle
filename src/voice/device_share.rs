// Sharing a capture device: its picture as a camera's is taken, and the sound of the audio device that goes with it.
use std::{
    sync::{
        Arc, Mutex,
        atomic::AtomicBool,
        mpsc::{self, Receiver, sync_channel},
    },
    thread,
};

use super::{audio, camera, video::Picture};

// Frames waiting for the send loop, which takes the newest.
const FRAME_QUEUE: usize = 3;

pub(super) struct Shared {
    pub frames: Receiver<Picture>,
    pub sound: Option<Receiver<Vec<f32>>>,
    // Keeps both devices open.
    pub devices: Box<dyn std::any::Any + Send>,
}

struct Held {
    _camera: Mutex<camera::CameraCapture>,
    _sound: Option<mpsc::Sender<()>>,
}

// A device's id as `ShareSource::Device` carries it; 0 is no device.
pub fn key(id: &str) -> u32 {
    let hash = id.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    hash.max(1)
}

fn named(key_wanted: u32, devices: Vec<audio::Device>) -> Option<String> {
    devices.into_iter().map(|d| d.id).find(|id| key(id) == key_wanted)
}

pub(super) fn start(video: u32, sound: u32, max: (u32, u32)) -> Result<Shared, String> {
    let id = named(video, camera::cameras()).ok_or("That capture device is no longer connected")?;
    // Before the picture, so a device that can't be heard says so instead of streaming in silence.
    let sound = (sound != 0).then(|| listen(sound)).transpose()?;
    let (tx, frames) = sync_channel(FRAME_QUEUE);
    // The device stopping by itself ends the frames, as a closed window does.
    let feed = Arc::new(Mutex::new(Some(tx)));
    let end = feed.clone();
    let on_frame = move |frame| {
        if let Some(tx) = feed.lock().ok().as_ref().and_then(|tx| tx.as_ref()) {
            let _ = tx.try_send(Picture::Pixels(Arc::new(frame)));
        }
    };
    let on_end = move |error: String| {
        eprintln!("voice: shared device: {error}");
        if let Ok(mut tx) = end.lock() {
            *tx = None;
        }
    };
    let camera = camera::start(&id, max, &|| true, on_frame, on_end).map_err(|error| camera::plain(&error))?;
    let (stop, sound) = sound.unzip();
    Ok(Shared { frames, sound, devices: Box::new(Held { _camera: Mutex::new(camera), _sound: stop }) })
}

// The device's sound until the sender is dropped. It never falls back to another device: that would share your
// microphone in place of a console that was unplugged.
fn listen(sound: u32) -> Result<(mpsc::Sender<()>, Receiver<Vec<f32>>), String> {
    let id = named(sound, audio::input_devices()).ok_or("That audio device is no longer connected")?;
    let (tx, chunks) = mpsc::channel();
    let (stop, stopped) = mpsc::channel::<()>();
    let (opened, ready) = mpsc::channel();
    // The stream isn't Send: it lives and ends on its own thread.
    thread::Builder::new()
        .name("waffle-device-sound".into())
        .spawn(move || match audio::open_exactly(tx, &id, Arc::new(AtomicBool::new(false))) {
            Ok(_stream) => {
                let _ = opened.send(Ok(()));
                let _ = stopped.recv();
            }
            Err(error) => drop(opened.send(Err(error))),
        })
        .map_err(|e| e.to_string())?;
    ready.recv().map_err(|_| "Couldn't open that audio device".to_owned())??;
    Ok((stop, chunks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_found_by_key_and_none_is_zero() {
        let device = |id: &str| audio::Device { id: id.into(), name: id.into(), default: false };
        assert_eq!(named(key("b"), vec![device("a"), device("b")]).as_deref(), Some("b"));
        assert_eq!(named(key("c"), vec![device("a"), device("b")]), None);
        assert_ne!(key(""), 0);
    }
}
