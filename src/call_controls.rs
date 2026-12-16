// Mute, Deafen and Disconnect outside the window, as Discord's desktop app has them: the macOS Dock menu,
// the Windows tray menu and the Windows taskbar thumbnail buttons. They follow Waffle's own call state and
// act through the same methods as the voice bar.
#[cfg(any(target_os = "macos", test))]
use gpui_kit::MenuItem;
use gpui_kit::{App, Context, actions};

use crate::Waffle;

actions!(call_controls, [ToggleMute, ToggleDeafen, Disconnect]);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct CallState {
    pub in_call: bool,
    pub muted: bool,
    pub deafened: bool,
}

pub fn init(cx: &mut App) {
    cx.on_action(|_: &ToggleMute, cx| act(cx, Waffle::toggle_mute));
    cx.on_action(|_: &ToggleDeafen, cx| act(cx, Waffle::toggle_deafen));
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
        let state = CallState { in_call: this.call.is_some(), muted: this.muted || this.deafened, deafened: this.deafened };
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
    crate::p2p::node::IN_CALL.store(state.in_call, std::sync::atomic::Ordering::Relaxed);
    // On Windows gpui's dock menu is the jump list, whose items launch a second process.
    #[cfg(target_os = "macos")]
    cx.set_dock_menu(dock_menu(state));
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
    vec![
        MenuItem::action("Mute", ToggleMute).checked(state.muted),
        MenuItem::action("Deafen", ToggleDeafen).checked(state.deafened),
        MenuItem::separator(),
        MenuItem::action("Disconnect", Disconnect),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_menu_shows_call_items_only_in_a_call() {
        assert!(dock_menu(CallState::default()).is_empty());
        let menu = dock_menu(CallState { in_call: true, muted: true, deafened: false });
        assert_eq!(menu.len(), 4);
        assert!(menu[0].is_checked() && !menu[1].is_checked());
    }
}
