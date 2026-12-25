// A custom keybind on a built-in shortcut's keys wins: the built-in one stops working while it does.
use std::sync::{Mutex, PoisonError};

use gpui_kit::{App, Keystroke};

use super::SHORTCUTS;

static TAKEN: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());

pub(super) fn init(cx: &mut App) {
    // Ahead of key bindings and key handlers both, since some shortcuts are the one and some the other.
    cx.intercept_keystrokes(|event, _, cx| {
        if TAKEN.lock().unwrap_or_else(PoisonError::into_inner).contains(&pressed(&event.keystroke)) {
            cx.stop_propagation();
        }
    })
    // lint-allow(detached-task): a key listener that lives as long as the process
    .detach();
}

// The keys of every keybind at work, in saved form.
pub(crate) fn shadow<'a>(keys: impl Iterator<Item = &'a str>) {
    *TAKEN.lock().unwrap_or_else(PoisonError::into_inner) = keys.filter(|k| is_built_in(k)).map(chord).collect();
}

pub(crate) fn is_built_in(keys: &str) -> bool {
    let secondary = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    let mine = chord(keys);
    SHORTCUTS.iter().flat_map(|s| s.keys).any(|k| chord(&k.combo.replace("secondary", secondary)) == mine)
}

// Keys in no particular order: a keybind keeps the order they were pressed in.
fn chord(keys: &str) -> Vec<String> {
    let mut keys: Vec<String> = keys.split('+').map(str::to_lowercase).collect();
    keys.sort_unstable();
    keys
}

fn pressed(keystroke: &Keystroke) -> Vec<String> {
    let m = keystroke.modifiers;
    let mods = [(m.control, "ctrl"), (m.alt, "alt"), (m.shift, "shift"), (m.platform, "cmd")];
    let mut keys: Vec<String> = mods.into_iter().filter(|(on, _)| *on).map(|(_, name)| name.to_owned()).chain([keystroke.key.to_lowercase()]).collect();
    keys.sort_unstable();
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keybind_on_built_in_keys_is_found_whatever_their_order() {
        let mute = if cfg!(target_os = "macos") { "m+cmd+shift" } else { "m+ctrl+shift" };
        assert!(is_built_in(mute));
        assert!(is_built_in("shift+pageup"));
        assert!(!is_built_in("="));
        assert!(!is_built_in("shift+`"));
    }

    #[test]
    fn a_press_matches_the_keybind_it_was_recorded_as() {
        let press = Keystroke::parse("shift-pageup").unwrap();
        assert_eq!(pressed(&press), chord("pageup+shift"));
    }
}
