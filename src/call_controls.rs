// Camera, Mute, Deafen and Disconnect outside the window, as Discord's desktop app has them: the macOS Dock menu,
// its menu bar item, the Windows tray icon and the Windows taskbar thumbnail buttons. They follow Waffle's own call state and
// act through the same methods as the voice bar.
#[cfg(any(target_os = "macos", test))]
use gpui_kit::MenuItem;
use gpui_kit::{App, Context, actions};

use crate::Waffle;

#[cfg(target_os = "macos")]
mod menu_bar;

actions!(call_controls, [ToggleMute, ToggleDeafen, ToggleCamera, Disconnect]);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct CallState {
    pub in_call: bool,
    pub muted: bool,
    pub deafened: bool,
    pub camera: bool,
    // The camera can be turned on (or off) now.
    pub camera_ready: bool,
    // What holds the mic shut against you, in Discord's words; Mute can't be used then.
    pub mic_held: Option<&'static str>,
    // A moderator deafened you.
    pub ears_held: bool,
    // The macOS menu bar item is on.
    pub menu_bar: bool,
}

#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
fn mic_held(suppressed: bool, server_muted: bool) -> Option<&'static str> {
    match (suppressed, server_muted) {
        (true, _) => Some("Suppressed"),
        (false, true) => Some("Server Muted"),
        (false, false) => None,
    }
}

#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub(crate) fn deafen_label(state: CallState) -> &'static str {
    if state.ears_held { "Server Deafened" } else { "Deafen" }
}

pub fn init(cx: &mut App) {
    cx.on_action(|_: &ToggleMute, cx| act(cx, Waffle::toggle_mute));
    cx.on_action(|_: &ToggleDeafen, cx| act(cx, Waffle::toggle_deafen));
    cx.on_action(|_: &ToggleCamera, cx| act(cx, Waffle::toggle_camera));
    cx.on_action(|_: &Disconnect, cx| act(cx, Waffle::leave_voice));
}

pub fn act(cx: &mut App, act: fn(&mut Waffle, &mut Context<Waffle>)) {
    let Some(main) = cx.try_global::<crate::restart::Main>().and_then(|m| m.0.upgrade()) else { return };
    main.update(cx, act);
}

// Pushes the call state to the OS whenever a Waffle redraw changed it; most redraws don't, and cost a compare.
pub fn watch(cx: &mut Context<Waffle>) {
    let mut shown = None;
    cx.observe_self(move |this, cx| {
        // Unmuting while deafened undeafens, so deafened reads as muted too, as on the voice bar.
        let voice = this.my_voice_state();
        let mic_held = voice.as_ref().and_then(|v| mic_held(v.suppress, v.server_muted));
        let ears_held = voice.is_some_and(|v| v.server_deafened);
        let state = CallState { mic_held, ears_held, menu_bar: this.prefs.extras.menu_bar, in_call: this.call.is_some(), muted: this.muted || this.deafened, deafened: this.deafened, camera: this.call.as_ref().is_some_and(|c| c.camera_on), camera_ready: this.camera_ready() };
        if shown.replace(state) == Some(state) {
            return;
        }
        show(state, cx);
    })
    // lint-allow(detached-task): observes the main Waffle entity and ends when it is dropped
    .detach();
}

#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn show(state: CallState, cx: &mut App) {
    // On Windows gpui's dock menu is the jump list, whose items launch a second process.
    #[cfg(target_os = "macos")]
    {
        cx.set_dock_menu(dock_menu(state));
        menu_bar::show(state.menu_bar, state, cx);
    }
    #[cfg(target_os = "windows")]
    {
        crate::tray::set_call_state(state);
        crate::thumbbar::set_call_state(state);
    }
}

// macOS's Dock menu, above the window list. Empty outside a call.
#[cfg(any(target_os = "macos", test))]
fn dock_menu(state: CallState) -> Vec<MenuItem> {
    if !state.in_call {
        return Vec::new();
    }
    let mut menu = vec![
        MenuItem::action("Mute", ToggleMute).checked(state.muted),
        MenuItem::action("Deafen", ToggleDeafen).checked(state.deafened),
    ];
    if state.camera_ready {
        menu.push(MenuItem::action("Camera", ToggleCamera).checked(state.camera));
    }
    menu.extend([MenuItem::separator(), MenuItem::action("Disconnect", Disconnect)]);
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_audience_outranks_a_server_mute() {
        assert_eq!(mic_held(true, true), Some("Suppressed"));
        assert_eq!(mic_held(false, true), Some("Server Muted"));
        assert_eq!(mic_held(false, false), None);
    }

    #[test]
    fn dock_menu_shows_call_items_only_in_a_call() {
        assert!(dock_menu(CallState::default()).is_empty());
        let menu = dock_menu(CallState { in_call: true, muted: true, ..CallState::default() });
        assert_eq!(menu.len(), 4, "no camera where it can't go on");
        assert!(menu[0].is_checked() && !menu[1].is_checked());
        let menu = dock_menu(CallState { in_call: true, camera: true, camera_ready: true, ..CallState::default() });
        assert!(menu.len() == 5 && menu[2].is_checked());
    }
}
