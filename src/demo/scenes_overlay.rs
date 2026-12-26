// The in-game overlay over a pretend game: in Lounge with Hades II detected, locked or opened, and with a
// message toast, an incoming DM call or a pinned stream. And the smaller call dialogs: privacy codes, a capture
// device to share, a voice channel to stream a game in.
use super::*;

pub(super) const OVERLAY_SCENES: &[&str] = &[
    "game-overlay", "game-overlay-open", "game-overlay-toasts", "game-overlay-notices", "game-overlay-video", "privacy-code", "stream-privacy-code", "voice-privacy-code", "call-mic-switch", "sound-edit", "share-devices", "share-devices-empty",
    "stream-game", "stream-game-channels", "stream-game-none", "call-new-headset", "call-to-xbox", "call-to-playstation", "call-to-console", "call-no-camera", "call-verified", "game-overlay-menu",
];

// The invite dialog opened from inside a call, with one friend already being rung.
pub(crate) fn invite_from_call(waffle: &mut Waffle) {
    demo_call(waffle);
    waffle.dm_calls.insert("lounge".into(), vec!["41943040".into()]);
}

fn device(name: &str) -> crate::voice::Device {
    crate::voice::Device { id: name.into(), name: name.into(), default: false }
}

pub(super) fn demo_overlay_scene(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        "privacy-code" | "stream-privacy-code" => {
            demo_call(waffle);
            return waffle.demo_code("8388608", scene == "stream-privacy-code", cx);
        }
        "voice-privacy-code" => {
            demo_call(waffle);
            waffle.demo_code("8388608", false, cx);
            waffle.dialog = None;
            waffle.voice_popover = Some(crate::call::VoicePopover::Connection);
            return;
        }
        "call-to-xbox" | "call-to-playstation" | "call-to-console" | "call-new-headset" | "call-no-camera" | "call-verified" => {
            demo_call(waffle);
            waffle.stage_ui.devices.no_camera = scene == "call-no-camera";
            match scene {
                "call-verified" => waffle.demo_verified(),
                "call-new-headset" => waffle.demo_new_device(cx),
                "call-no-camera" => waffle.prefs.extras.panel_faces = true,
                _ => waffle.demo_console(scene, cx),
            }
            return;
        }
        "call-mic-switch" => {
            demo_call(waffle);
            waffle.stage_ui.devices.mic_off = true;
            return;
        }
        "sound-edit" => {
            demo_call(waffle);
            let emoji = Some(crate::discord::Emoji { id: None, name: "\u{1f986}".into(), animated: false });
            let sound = crate::discord::SoundboardSound { id: "s1".into(), name: "quack".into(), guild_id: "1".into(), volume: 0.6, emoji, available: true };
            return waffle.edit_soundboard_sound(&sound, window, cx);
        }
        "share-devices" | "share-devices-empty" => {
            demo_call(waffle);
            waffle.empty_share_picker(cx);
            let (cameras, sounds) = match scene {
                "share-devices" => (vec![device("Elgato HD60 X"), device("FaceTime HD Camera")], vec![device("Built-in Microphone"), device("Elgato HD60 X Audio")]),
                _ => Default::default(),
            };
            return waffle.demo_share_devices(cameras, sounds, cx);
        }
        // No call yet: the game's row over the user area, and the channel to stream it in.
        "stream-game" | "stream-game-channels" | "stream-game-none" => {
            demo_games(waffle, cx);
            waffle.update_prefs(cx, |p| (p.game_overlay.enabled, p.recent_voice) = (false, vec!["hub".into(), "lounge".into()]));
            if scene == "stream-game-none" {
                waffle.guilds.iter_mut().for_each(|g| g.channels.retain(|c| c.kind != ChannelKind::Voice));
            }
            if scene != "stream-game" {
                waffle.pick_stream_channel(window, cx);
            }
            return;
        }
        _ => {}
    }
    demo_call(waffle);
    demo_games(waffle, cx);
    waffle.update_prefs(cx, |p| p.game_overlay.pin_chat = scene == "game-overlay-toasts");
    // Enough of the call's chat to scroll back through.
    if scene == "game-overlay-open" {
        let people = [user("8388608", "Wren"), user("12582912", "moss lantern"), user("16777216", "toma reed")];
        let said = ["on my way", "who's carrying tonight", "give me ten minutes, I'm finishing a render that has been stuck at 97% for the better part of an hour", "ok"];
        let line = |n: usize| Message {
            id: (600 + n).to_string(),
            channel_id: "lounge".into(),
            guild_id: Some("1".into()),
            author: people[n % people.len()].clone(),
            content: said[n % said.len()].into(),
            timestamp: "2026-11-22T21:41:00Z".into(),
            ..Default::default()
        };
        waffle.feeds.insert("lounge".into(), Feed { messages: std::sync::Arc::new((0..40).map(line).collect()), loaded: true, ..Default::default() });
    }
    if scene == "game-overlay-video" {
        waffle.update_prefs(cx, |p| p.game_overlay.pin_video = true);
        if let Some(call) = waffle.call.as_mut() {
            call.watching.push(crate::Watching::new("12582912".into(), Some(demo_frame(1280, 720, 40)), None));
            call.cameras.insert("20971520".into(), demo_frame(640, 480, 120));
        }
    }
    if scene == "game-overlay-toasts" {
        waffle.ringing_in = waffle.dms.first().map(|d| d.id.clone());
    }
    // The overlay window opens after this frame; opening it waits a beat more.
    let (open, toast) = (matches!(scene, "game-overlay-open" | "game-overlay-menu"), scene == "game-overlay-toasts");
    let menu = scene == "game-overlay-menu";
    let notices = scene == "game-overlay-notices";
    cx.spawn_in(window, async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
        this.update(cx, |this, cx| {
            if open {
                this.toggle_game_overlay(cx);
            }
            if menu {
                this.demo_widget_menu(cx);
            }
            if notices {
                this.overlay_stream_started("12582912", cx);
                this.demo_playing_toast("8388608", cx);
            }
            if let Some(message) = toast.then(|| this.feeds.get("general").and_then(|f| f.messages.last().cloned())).flatten() {
                this.overlay_message(&message, cx);
            }
        })
        .ok();
    })
    .detach(); // lint-allow(detached-task): one-shot fixture step; ends after one timer and update, or when the view is gone
}
