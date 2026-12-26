// The keyboard in a list of rows: the whole list is one Tab stop, and the arrows move a ring through its rows.
use std::rc::Rc;

use gpui_kit::{App, Bounds, Div, ElementId, Entity, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Point, SharedString, Stateful, Styled, Window, canvas, prelude::FluentBuilder};

use super::control::{Ring, focus_ring, part};

type OnRow = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type OnRowMenu = Rc<dyn Fn(usize, Point<Pixels>, &mut Window, &mut App)>;
type OnRowKey = Rc<dyn Fn(usize, &KeyDownEvent, &mut Window, &mut App) -> bool>;

/// Makes a list one Tab stop: Up and Down move a ring through its rows, Home and End jump, Enter opens the row and
/// Shift+F10 its menu. Works with a virtualized list: `on_reveal` scrolls the row it lands on into view. Rows are known by
/// their key, so the ring follows its row when the list reorders.
// Keywords: roving, arrow keys, keyboard list, list navigation, tab stop, focus ring, listbox, accessible list
#[derive(Clone)]
pub struct Roving {
    keys: Rc<[SharedString]>,
    state: Entity<State>,
    focus: FocusHandle,
    // The row that has the ring: the one last landed on while the list has the keyboard.
    at: Option<usize>,
    ringed: bool,
    on_reveal: Option<OnRow>,
    on_open: Option<OnRow>,
    on_menu: Option<OnRowMenu>,
    on_key: Option<OnRowKey>,
}

struct State {
    focus: FocusHandle,
    at: Option<SharedString>,
    // The ringed row where it was last drawn, for its menu to open on.
    bounds: Option<Bounds<Pixels>>,
}

impl Roving {
    /// `keys` are the rows the arrows stop at, top to bottom; headings and other rows between them are left out, and
    /// every callback counts in `keys`.
    pub fn new(id: impl Into<ElementId>, keys: Vec<SharedString>, window: &mut Window, cx: &mut App) -> Self {
        let state = window.use_keyed_state(part(&id.into(), "roving"), cx, |_, cx| State { focus: cx.focus_handle().tab_stop(true), at: None, bounds: None });
        let (focus, at) = state.read_with(cx, |s, _| (s.focus.clone(), s.at.as_ref().and_then(|at| keys.iter().position(|k| k == at))));
        let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
        Self { keys: keys.into(), state, focus, at, ringed, on_reveal: None, on_open: None, on_menu: None, on_key: None }
    }

    /// Where the ring starts before any key moved it: the open channel, the chosen row.
    pub fn starting_at(mut self, row: Option<usize>) -> Self {
        self.at = self.at.or(row.filter(|&row| row < self.keys.len()));
        self
    }

    pub fn on_reveal(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_reveal = Some(Rc::new(f));
        self
    }

    pub fn on_open(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }

    /// Shift+F10 on a row; the point is where its menu opens.
    pub fn on_menu(mut self, f: impl Fn(usize, Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Rc::new(f));
        self
    }

    /// Hears a key before the list does (picking a row up to move it); true when it was used.
    pub fn on_key(mut self, f: impl Fn(usize, &KeyDownEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_key = Some(Rc::new(f));
        self
    }

    /// Where `key` stands in `keys`.
    pub fn place(&self, key: &str) -> Option<usize> {
        self.keys.iter().position(|k| k.as_ref() == key)
    }

    pub fn has_focus(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Row `index` of `keys`, with the ring while the keyboard is on it.
    pub fn row<E: Styled + ParentElement + FluentBuilder>(&self, index: usize, row: E) -> E {
        let here = self.ringed && self.at.unwrap_or(0) == index;
        let state = self.state.clone();
        row.when(here, |row| {
            let measure = canvas(move |bounds, _, cx| state.update(cx, |s, _| s.bounds = Some(bounds)), |_, _, _, _| {}).absolute().size_full();
            row.shadow(focus_ring(Ring::Inside)).child(measure)
        })
    }

    /// The element around the rows, made the Tab stop.
    pub fn list(self, list: Stateful<Div>) -> Stateful<Div> {
        let focus = self.focus.clone();
        // A press on a row is the pointer's: it doesn't move the keyboard here.
        list.track_focus(&focus).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()).on_key_down(move |event, window, cx| {
            if self.focus.is_focused(window) && self.key(event, window, cx) {
                cx.stop_propagation();
            }
        })
    }

    fn key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
        let Some(last) = self.keys.len().checked_sub(1) else { return false };
        // Read again: several presses can land before the next frame.
        let moved = self.state.read(cx).at.as_ref().and_then(|at| self.keys.iter().position(|k| k == at));
        let at = moved.or(self.at);
        let row = at.unwrap_or(0);
        if self.on_key.as_ref().is_some_and(|f| f(row, event, window, cx)) {
            return true;
        }
        let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if key == "f10" && modifiers.shift {
            let (Some(menu), Some(bounds)) = (&self.on_menu, self.state.read(cx).bounds) else { return false };
            menu(row, bounds.center(), window, cx);
            return true;
        }
        if modifiers.modified() {
            return false;
        }
        if key == "enter" {
            let Some(open) = &self.on_open else { return false };
            open(row, window, cx);
            return true;
        }
        let Some(next) = step(at, last, key) else { return false };
        self.state.update(cx, |s, cx| {
            s.at = Some(self.keys[next].clone());
            cx.notify();
        });
        if let Some(reveal) = &self.on_reveal {
            reveal(next, window, cx);
        }
        true
    }
}

// The row an arrow, Home or End goes to; the ends hold.
fn step(at: Option<usize>, last: usize, key: &str) -> Option<usize> {
    let row = at.unwrap_or(0).min(last);
    match key {
        "down" => Some((row + 1).min(last)),
        "up" => Some(row.saturating_sub(1)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn arrows_stop_at_the_ends() {
        assert_eq!(step(None, 4, "down"), Some(1));
        assert_eq!(step(Some(4), 4, "down"), Some(4));
        assert_eq!(step(Some(0), 4, "up"), Some(0));
        assert_eq!(step(Some(9), 4, "up"), Some(3), "a list that got shorter");
        assert_eq!((step(Some(2), 4, "home"), step(Some(2), 4, "end")), (Some(0), Some(4)));
        assert_eq!(step(Some(2), 4, "x"), None);
    }
}
