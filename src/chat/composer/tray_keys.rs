// The files waiting in the composer, by keyboard: Up in an empty box or Tab reaches them, the arrows move between them,
// and a key acts on the one you're on.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum TrayKey {
    Remove,
    Clear,
    Modify,
    // Another card, by its place.
    To(usize),
    Leave,
}

fn tray_key(combo: &str, at: usize, count: usize) -> Option<TrayKey> {
    Some(match combo {
        "delete" | "backspace" | "d" => TrayKey::Remove,
        "secondary+backspace" | "ctrl+backspace" => TrayKey::Clear,
        "e" => TrayKey::Modify,
        "left" => TrayKey::To(at.saturating_sub(1)),
        "right" => TrayKey::To((at + 1).min(count.saturating_sub(1))),
        "home" => TrayKey::To(0),
        "end" => TrayKey::To(count.saturating_sub(1)),
        "down" => TrayKey::Leave,
        _ => return None,
    })
}

impl Waffle {
    /// The focus of the tray's card at `index`.
    pub(super) fn tray_focus(&self, index: usize, cx: &App) -> gpui_kit::FocusHandle {
        let mut cards = self.desk.tray.borrow_mut();
        while cards.len() <= index {
            cards.push(cx.focus_handle().tab_index(0).tab_stop(true));
        }
        cards[index].clone()
    }

    /// Up in a box with only files in it: false when there are none.
    pub(super) fn enter_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let empty = self.composer.read(cx).value().is_empty() && self.composer.focus_handle(cx).is_focused(window);
        if !empty || self.pending_files.is_empty() {
            return false;
        }
        self.tray_focus(0, cx).focus(window, cx);
        true
    }

    pub(super) fn on_tray_key(&mut self, at: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // One of the card's own buttons has the keyboard.
        if !self.tray_focus(at, cx).is_focused(window) {
            return;
        }
        let count = self.pending_files.len();
        match tray_key(&crate::feed_keys::combo(&event.keystroke), at, count) {
            Some(TrayKey::Remove) => {
                self.remove_file(at, cx);
                self.focus_tray_card(at.min(count.saturating_sub(2)), window, cx);
            }
            Some(TrayKey::Clear) => {
                self.clear_files(cx);
                self.focus_tray_card(0, window, cx);
            }
            Some(TrayKey::Modify) => self.open_modify_pending(at, window, cx),
            Some(TrayKey::To(index)) => self.focus_tray_card(index, window, cx),
            Some(TrayKey::Leave) => self.composer.update(cx, |state, cx| state.focus(window, cx)),
            // Typing goes on in the box.
            None => {
                let Some(text) = crate::feed_keys::typed(&event.keystroke) else { return };
                self.composer.update(cx, |state, cx| {
                    state.focus(window, cx);
                    state.insert(text, window, cx);
                });
            }
        }
        cx.stop_propagation();
    }

    // The card at `index`, or the box once no files are left.
    fn focus_tray_card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.pending_files.is_empty() {
            true => self.composer.update(cx, |state, cx| state.focus(window, cx)),
            false => self.tray_focus(index, cx).focus(window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_stop_at_the_ends() {
        assert_eq!(tray_key("left", 0, 3), Some(TrayKey::To(0)));
        assert_eq!(tray_key("right", 1, 3), Some(TrayKey::To(2)));
        assert_eq!(tray_key("right", 2, 3), Some(TrayKey::To(2)));
    }

    #[test]
    fn one_goes_with_backspace_and_all_with_the_command_key() {
        assert_eq!(tray_key("backspace", 0, 2), Some(TrayKey::Remove));
        assert_eq!(tray_key("d", 0, 2), Some(TrayKey::Remove));
        assert_eq!(tray_key("secondary+backspace", 0, 2), Some(TrayKey::Clear));
        assert_eq!(tray_key("h", 0, 2), None);
    }
}
