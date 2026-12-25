//! Which speaker the cues play on: the one chosen in settings, opened when something first plays, and again
//! when the choice changes, the device goes, or it couldn't be opened last time.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

static CHOSEN: Mutex<Option<String>> = Mutex::new(None);

// The output device's id, as the settings hold it; None is the system's own.
pub fn set_output(device: Option<String>) {
    if let Ok(mut chosen) = CHOSEN.lock() {
        *chosen = device;
    }
}

pub(super) fn chosen() -> Option<String> {
    CHOSEN.lock().ok().and_then(|c| c.clone())
}

pub(super) struct Output<S> {
    pub sink: S,
    device: Option<String>,
    // Set by the audio thread when the device stopped working.
    pub lost: Arc<AtomicBool>,
}

pub(super) struct Speaker<S, F: FnMut(Option<&str>, Arc<AtomicBool>) -> Option<S>> {
    open: F,
    output: Option<Output<S>>,
}

impl<S, F: FnMut(Option<&str>, Arc<AtomicBool>) -> Option<S>> Speaker<S, F> {
    pub fn new(open: F) -> Self {
        Self { open, output: None }
    }

    pub fn sink(&mut self, wanted: Option<String>) -> Option<&S> {
        let usable = self.output.as_ref().is_some_and(|o| o.device == wanted && !o.lost.load(Ordering::Relaxed));
        if !usable {
            // Closed first: a device open twice can refuse the second.
            self.output = None;
            let lost = Arc::new(AtomicBool::new(false));
            let sink = (self.open)(wanted.as_deref(), lost.clone())?;
            self.output = Some(Output { sink, device: wanted, lost });
        }
        self.output.as_ref().map(|o| &o.sink)
    }
}

// The device by its id, or the system's when it's unplugged.
pub(super) fn open(device: Option<&str>, lost: Arc<AtomicBool>) -> Option<rodio::MixerDeviceSink> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let chosen = device.and_then(|id| cpal::default_host().output_devices().ok()?.find(|d| d.id().is_ok_and(|have| have.to_string() == id)));
    let opened = chosen.and_then(|d| open_on(rodio::DeviceSinkBuilder::from_device(d).ok()?, lost.clone()));
    let mut sink = opened.or_else(|| open_on(rodio::DeviceSinkBuilder::from_default_device().ok()?, lost))?;
    sink.log_on_drop(false);
    Some(sink)
}

fn open_on(builder: rodio::DeviceSinkBuilder, lost: Arc<AtomicBool>) -> Option<rodio::MixerDeviceSink> {
    builder.with_error_callback(move |_| lost.store(true, Ordering::Relaxed)).open_stream().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_again_after_a_failure_a_change_or_a_lost_device() {
        let tries = std::cell::RefCell::new(Vec::new());
        let mut speaker = Speaker::new(|device: Option<&str>, lost: Arc<AtomicBool>| {
            tries.borrow_mut().push(device.map(str::to_owned));
            (tries.borrow().len() > 1).then_some(lost)
        });
        assert!(speaker.sink(None).is_none(), "no speaker yet");
        assert!(speaker.sink(None).is_some(), "plugged in since");
        assert!(speaker.sink(None).is_some());
        assert_eq!(tries.borrow().len(), 2, "kept open while it works");
        speaker.sink(Some("usb".into())).expect("switched").store(true, Ordering::Relaxed);
        speaker.sink(Some("usb".into()));
        assert_eq!(*tries.borrow(), [None, None, Some("usb".into()), Some("usb".into())]);
    }
}
