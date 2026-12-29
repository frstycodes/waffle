// Settings pages in the states a fresh account never shows: Streamer Mode, silenced sounds, keybinds of every kind.
use super::*;
use crate::{
    hotkeys::{Action, Keybind},
    settings::Page,
};

pub(super) fn settings_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    if scene.starts_with("streamer-mode") {
        waffle.prefs.streamer_mode.enabled = true;
        crate::streamer_mode::set(&waffle.prefs.streamer_mode);
    }
    match scene {
        "settings-username" | "settings-username-taken" => {
            waffle.open_settings(Page::Account, window, cx);
            waffle.demo_username(scene, window, cx);
        }
        "streamer-mode-settings" => waffle.demo_setting("streamer-mode", window, cx),
        "streamer-mode-account" => waffle.open_settings(Page::Account, window, cx),
        "notifications-silent" => {
            waffle.prefs.all_sounds_off = true;
            waffle.demo_setting("all-sounds-off", window, cx);
        }
        // Off, a built-in shortcut's keys, a mouse button, and a voice channel to switch to.
        "keybinds-kinds" => {
            let built_in = if cfg!(target_os = "macos") { "shift+cmd+m" } else { "ctrl+shift+m" };
            waffle.prefs.keybinds = vec![
                Keybind { enabled: false, ..Keybind::new(Action::PushToTalkPriority, Some("mouse4".into())) },
                Keybind::new(Action::ToggleMute, Some(built_in.into())),
                Keybind { channel: Some("lounge".into()), ..Keybind::new(Action::SwitchToVoiceChannel, Some("alt+v".into())) },
                Keybind::new(Action::Unassigned, None),
            ];
            waffle.open_settings(Page::Keybinds, window, cx);
        }
        "settings-clips" | "settings-clips-off" | "settings-clips-library" => {
            // The library is higher up with the clipping rows folded away.
            let on = scene == "settings-clips";
            let folder = std::path::PathBuf::from(if scene != "settings-clips-off" { "testdata" } else { "testdata/none" });
            waffle.prefs.extras.clips = crate::clips::ClipPrefs { enabled: on, folder: Some(folder), ..Default::default() };
            waffle.open_settings(Page::Clips, window, cx);
        }
        "settings-gear-menu" => waffle.open_settings_menu(demo_at(300., 780.), cx),
        "settings-nav-menu" => {
            waffle.open_settings(Page::Account, window, cx);
            waffle.demo_nav_menu(Page::VoiceVideo, demo_at(180., 300.), cx);
        }
        "settings-connections" | "settings-standing" | "settings-emails" | "settings-privacy" | "settings-apps" | "settings-app-leave" => {
            let page = match scene {
                "settings-connections" => Page::Connections,
                "settings-standing" => Page::Account,
                "settings-emails" => Page::Notifications,
                "settings-privacy" => Page::ContentSocial,
                _ => Page::AuthorizedApps,
            };
            waffle.my_account.email = Some("kiwi@example.com".into());
            waffle.my_account.email_verified = Some(false);
            waffle.my_account.phone = Some("+15550100123".into());
            waffle.open_settings(page, window, cx);
            waffle.demo_account_lists();
            if scene == "settings-app-leave" {
                waffle.ask_deauthorize("1300000000000000002".into(), "Kettle".into(), cx);
            }
        }
        "dm-safety" | "dm-safety-account" => {
            super::scenes_people::demo_dm_start(waffle, "dm-empty", window, cx);
            waffle.demo_dm_safety(if scene == "dm-safety" { 3 } else { 4 });
        }
        "settings-diagnostics" => waffle.demo_setting("debug-logging", window, cx),
        "settings-chat-bar" => waffle.demo_setting("picker-format", window, cx),
        "settings-activity" => waffle.open_settings(Page::ActivityPrivacy, window, cx),
        _ => {}
    }
}
