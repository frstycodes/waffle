// The picker's Devices tab: cameras and capture cards, and the audio device whose sound goes with the picture.
use super::*;
use crate::voice::{Device, device_key};

// The select's trigger, which its list opens under.
const SELECT_HEIGHT: f32 = 40.;
const NO_SOUND: &str = "None";

#[derive(Default)]
pub(super) struct Devices {
    cameras: Option<Vec<Device>>,
    sounds: Vec<Device>,
    // The audio device by its key; 0 for none.
    sound: u32,
    choosing: bool,
}

impl Devices {
    fn sound_name(&self) -> Option<&str> {
        self.sounds.iter().find(|d| device_key(&d.id) == self.sound).map(|d| d.name.as_str())
    }
}

// A capture card's sound comes under the same name as its picture, or one that holds it.
fn matching_sound(camera: &str, sounds: &[Device]) -> u32 {
    let camera = camera.to_lowercase();
    let same = |d: &&Device| {
        let name = d.name.to_lowercase();
        name.contains(&camera) || camera.contains(&name)
    };
    sounds.iter().find(same).map_or(0, |d| device_key(&d.id))
}

impl Waffle {
    pub(super) fn list_capture_devices(&mut self, cx: &mut Context<Self>) {
        let listing = cx.background_spawn(async { (voice::cameras(), voice::input_devices()) });
        cx.spawn(async move |this, cx| {
            let (cameras, sounds) = listing.await;
            _ = this.update(cx, |this, cx| this.show_capture_devices(cameras, sounds, cx));
        })
        .detach(); // lint-allow(detached-task): one listing of the devices, holding a WeakEntity
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_share_devices(&mut self, cameras: Vec<Device>, sounds: Vec<Device>, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.share_picker {
            picker.tab = ShareTab::Devices;
        }
        let first = cameras.first().map(|c| (ShareSource::Device { camera: device_key(&c.id), sound: matching_sound(&c.name, &sounds) }, c.name.clone()));
        self.show_capture_devices(cameras, sounds, cx);
        if let Some((source, name)) = first {
            self.pick_share(source, name, cx);
        }
    }

    fn show_capture_devices(&mut self, cameras: Vec<Device>, sounds: Vec<Device>, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.share_picker else { return };
        (picker.devices.cameras, picker.devices.sounds) = (Some(cameras), sounds);
        cx.notify(); // lint-allow(global-notify): the share picker is an overlay, which only follows the app
    }

    pub(super) fn device_sources(&self, picker: &SharePicker, cx: &mut Context<Self>) -> AnyElement {
        let muted = palette::muted(cx);
        let note = |text: &'static str| ui::row().py_8().justify_center().text_color(muted).child(text).into_any_element();
        let Some(cameras) = &picker.devices.cameras else { return note("Finding devices…") };
        if cameras.is_empty() {
            return note("You don't have any Capture Devices available.");
        }
        let tiles = cameras
            .iter()
            .map(|camera| {
                let key = device_key(&camera.id);
                // The one picked keeps the sound chosen for it; another takes its own.
                let picked = matches!(self.share_choice, Some(ShareSource::Device { camera, .. }) if camera == key);
                let sound = if picked { picker.devices.sound } else { matching_sound(&camera.name, &picker.devices.sounds) };
                self.share_tile(picker, ShareSource::Device { camera: key, sound }, camera.name.clone(), cx)
            })
            .collect();
        source_grid(tiles)
    }

    // Under the devices, once one is picked: whose sound viewers hear.
    pub(super) fn device_sound(&self, picker: &SharePicker, cx: &mut Context<Self>) -> Option<Div> {
        if picker.tab != ShareTab::Devices || !matches!(self.share_choice, Some(ShareSource::Device { .. })) {
            return None;
        }
        let devices = &picker.devices;
        let trigger = ui::Select::new("share-device-sound", None, devices.sound_name().unwrap_or(NO_SOUND).to_owned(), devices.choosing, cx).on_click(cx.listener(|this, _, _, cx| this.choose_device_sound(None, cx)));
        let list = devices.choosing.then(|| {
            let none = (String::from("0"), NO_SOUND.to_owned());
            let options: Vec<(String, String)> = std::iter::once(none).chain(devices.sounds.iter().map(|d| (device_key(&d.id).to_string(), d.name.clone()))).collect();
            let (pick, close) = (cx.weak_entity(), cx.weak_entity());
            let on_choose = move |key: String, _: &mut Window, cx: &mut gpui_kit::App| _ = pick.update(cx, |this, cx| this.choose_device_sound(Some(key.parse().unwrap_or(0)), cx));
            let on_dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                _ = close.update(cx, |this, cx| {
                    if this.share_picker.as_ref().is_some_and(|p| p.devices.choosing) {
                        this.choose_device_sound(None, cx);
                    }
                })
            };
            ui::Select::options("share-device-sound-list", &options, &devices.sound.to_string(), SELECT_HEIGHT, on_choose, on_dismiss, cx)
        });
        let field = ui::Field::new("Audio Device", cx).child(div().relative().w_full().child(trigger).children(list));
        Some(ui::col().gap_1p5().child(field).child(div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("Pick your video device and the matching audio device.")))
    }

    // An audio device picked for the shared one; None opens or closes the list.
    fn choose_device_sound(&mut self, key: Option<u32>, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.share_picker else { return };
        picker.devices.choosing = key.is_none() && !picker.devices.choosing;
        if let Some(key) = key {
            picker.devices.sound = key;
            if let Some(ShareSource::Device { sound, .. }) = &mut self.share_choice {
                *sound = key;
            }
        }
        cx.notify(); // lint-allow(global-notify): the share picker is an overlay, which only follows the app
    }

    pub(super) fn device_audio_hint(&self) -> String {
        match self.share_picker.as_ref().and_then(|p| p.devices.sound_name()) {
            Some(name) => format!("Viewers hear {name}"),
            None => "Viewers hear nothing until you pick an audio device".into(),
        }
    }
}

// The sound that goes with a device as it's picked.
pub(super) fn picked(picker: &mut SharePicker, source: ShareSource) {
    if let ShareSource::Device { sound, .. } = source {
        picker.devices.sound = sound;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_card_brings_its_own_sound() {
        let device = |name: &str| Device { id: name.into(), name: name.into(), default: false };
        let sounds = [device("Built-in Microphone"), device("Elgato HD60 X Audio")];
        assert_eq!(matching_sound("Elgato HD60 X", &sounds), device_key("Elgato HD60 X Audio"));
        assert_eq!(matching_sound("FaceTime HD Camera", &sounds), 0, "a webcam doesn't share your mic");
    }
}
