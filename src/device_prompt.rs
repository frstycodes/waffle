//! "New Audio Device Detected": a headset plugged in during a call, offered in place of the devices in use.
use std::time::{Duration, Instant};

use gpui_kit::{AppContext, Context};

use crate::{
    Waffle,
    pick_card::PickCard,
    voice::{self, Device},
};

// How often a call looks at the devices there are.
const EVERY: Duration = Duration::from_secs(5);
const SWITCH_EVERY: Duration = Duration::from_secs(2);
const CAMERAS_EVERY: Duration = Duration::from_secs(10);
// What a device with both a mic and sound can take over.
const TAKES: [&str; 3] = ["Switch both input and output", "Switch input only", "Switch output only"];

// The devices as last seen in this call, inputs then outputs; None before the first look.
#[derive(Default)]
pub(crate) struct DeviceWatch {
    looked: Option<Instant>,
    seen: Option<(Vec<Device>, Vec<Device>)>,
    // The microphone in use is muted at its own switch, or in the system's settings.
    pub(crate) mic_off: bool,
    switch_looked: Option<Instant>,
    // Nothing to turn on: no camera is plugged in.
    pub(crate) no_camera: bool,
    cameras_looked: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
struct Found {
    name: String,
    input: Option<String>,
    output: Option<String>,
}

// The first device that wasn't there before and isn't used already: chosen, or the system default we follow.
fn found(before: &(Vec<Device>, Vec<Device>), now: &(Vec<Device>, Vec<Device>), chosen: (Option<&str>, Option<&str>), quiet: &[String]) -> Option<Found> {
    let fresh = |before: &[Device], now: &[Device], chosen: Option<&str>| -> Vec<Device> {
        let used = |d: &Device| chosen.map_or(d.default, |id| id == d.id);
        now.iter().filter(|d| !before.iter().any(|b| b.id == d.id) && !used(d) && !quiet.contains(&d.name)).cloned().collect()
    };
    let (inputs, outputs) = (fresh(&before.0, &now.0, chosen.0), fresh(&before.1, &now.1, chosen.1));
    let name = outputs.first().or(inputs.first())?.name.clone();
    let id = |devices: Vec<Device>| devices.into_iter().find(|d| d.name == name).map(|d| d.id);
    Some(Found { input: id(inputs), output: id(outputs), name })
}

impl Found {
    // The devices to switch to for a choice of `TAKES`.
    fn taking(&self, choice: usize) -> (Option<String>, Option<String>) {
        match choice {
            1 => (self.input.clone(), None),
            2 => (None, self.output.clone()),
            _ => (self.input.clone(), self.output.clone()),
        }
    }
}

impl Waffle {
    // Runs each second of a call; every few, sees whether there's a camera at all, for its button.
    pub(crate) fn tend_cameras(&mut self, cx: &mut Context<Self>) {
        if self.stage_ui.devices.cameras_looked.is_some_and(|at| at.elapsed() < CAMERAS_EVERY) {
            return;
        }
        self.stage_ui.devices.cameras_looked = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let none = cx.background_spawn(async { voice::cameras().is_empty() }).await;
            _ = this.update(cx, |this, cx| {
                if std::mem::replace(&mut this.stage_ui.devices.no_camera, none) != none {
                    cx.notify(); // lint-allow(global-notify): the camera button is in the voice panel, the stage and the call's own window
                }
            });
        })
        .detach(); // lint-allow(detached-task): one look at the camera list, then it ends, holding a WeakEntity
    }

    // Runs each second of a call: a microphone muted at its own switch is said in the voice panel.
    pub(crate) fn tend_mic_switch(&mut self, cx: &mut Context<Self>) {
        if self.stage_ui.devices.switch_looked.is_some_and(|at| at.elapsed() < SWITCH_EVERY) {
            return;
        }
        self.stage_ui.devices.switch_looked = Some(Instant::now());
        let id = self.prefs.input_device.clone();
        cx.spawn(async move |this, cx| {
            let off = cx.background_spawn(async move { voice::mic_switched_off(id.as_deref()) }).await;
            _ = this.update(cx, |this, cx| {
                if std::mem::replace(&mut this.stage_ui.devices.mic_off, off) != off {
                    this.redraw(crate::part::Column::Nav, cx);
                }
            });
        })
        .detach(); // lint-allow(detached-task): one question to the audio system, holding a WeakEntity
    }

    // Runs each second of a call; every few, looks for a device that has just appeared.
    pub(crate) fn tend_devices(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.device_suggestions || self.stage_ui.devices.looked.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        self.stage_ui.devices.looked = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let now = cx.background_spawn(async { (voice::input_devices(), voice::output_devices()) }).await;
            this.update(cx, |this, cx| {
                if this.call.is_none() {
                    return;
                }
                let Some(before) = this.stage_ui.devices.seen.replace(now.clone()) else { return };
                let chosen = (this.prefs.input_device.as_deref(), this.prefs.output_device.as_deref());
                if let Some(device) = found(&before, &now, chosen, &this.prefs.quiet_devices).filter(|_| this.dialog_title().is_none()) {
                    this.ask_device(device, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one look at the device list, then it ends, holding a WeakEntity
    }

    fn ask_device(&mut self, device: Found, cx: &mut Context<Self>) {
        let kind = match (&device.input, &device.output) {
            (Some(_), None) => "input",
            (None, Some(_)) => "output",
            _ => "audio",
        };
        let body = format!("Waffle has detected a new {kind} device named {}! Do you want to switch to it?", device.name);
        let name = device.name.clone();
        // A headset's mic is often the worse one, so its sound can be taken alone, or the mic without it.
        let split = device.input.is_some() && device.output.is_some();
        let card = split.then(|| cx.new(|_| PickCard::new(TAKES.map(Into::into).into())));
        let picked = card.clone();
        self.confirm("New Audio Device Detected", body, "Switch Device", move |this, _, cx| {
            let (input, output) = device.taking(picked.as_ref().map_or(0, |card| card.read(cx).chosen));
            this.update_prefs(cx, |p| {
                p.input_device = input.or(p.input_device.take());
                p.output_device = output.or(p.output_device.take());
            });
        }, cx);
        self.set_dialog_plain();
        self.set_dialog_cancel("Don\u{2019}t Switch");
        if let Some(card) = card {
            self.set_dialog_view(card.into());
        }
        self.set_dialog_check(format!("Don\u{2019}t suggest {name} again"), move |this, cx| this.update_prefs(cx, |p| p.quiet_devices.push(name.clone())));
    }
}

impl Waffle {
    #[cfg(debug_assertions)]
    pub(crate) fn demo_new_device(&mut self, cx: &mut Context<Self>) {
        self.ask_device(Found { name: "Arctis Nova 7".into(), input: Some("in".into()), output: Some("out".into()) }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, default: bool) -> Device {
        Device { id: id.into(), name: name.into(), default }
    }

    #[test]
    fn a_headset_offers_its_mic_and_sound_together() {
        let before = (vec![device("mic", "Built-in", true)], vec![device("out", "Built-in", true)]);
        let mut now = before.clone();
        now.0.push(device("hs-in", "Headset", false));
        now.1.push(device("hs-out", "Headset", false));
        let asked = found(&before, &now, (None, None), &[]);
        assert_eq!(asked, Some(Found { name: "Headset".into(), input: Some("hs-in".into()), output: Some("hs-out".into()) }));
        let device = asked.expect("a headset was found");
        assert_eq!(device.taking(1), (Some("hs-in".into()), None));
        assert_eq!(device.taking(2), (None, Some("hs-out".into())));
        assert_eq!(found(&before, &now, (None, None), &["Headset".into()]), None, "told not to suggest it");
        assert_eq!(found(&now, &now, (None, None), &[]), None);
    }

    #[test]
    fn a_device_already_in_use_is_not_offered() {
        let before = (Vec::new(), vec![device("out", "Built-in", true)]);
        let now = (Vec::new(), vec![device("out", "Built-in", false), device("hs", "Headset", true)]);
        assert_eq!(found(&before, &now, (None, None), &[]), None, "we follow the system's default");
        assert!(found(&before, &now, (None, Some("out")), &[]).is_some(), "but not past a chosen one");
    }
}
