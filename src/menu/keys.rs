// The keyboard in an open menu, and the cards' scrolling, which follows it.
use gpui_kit::{Context, KeyDownEvent, ScrollHandle, Window};

use super::{Entry, Item, OpenMenu, level_at, step};
use crate::Waffle;

// How far an arrow moves a slider, in what the row reads (5%).
const SLIDER_STEP: f32 = 0.05;

impl OpenMenu {
    // The scroll of the card that `path` opens. A card opened in another's place starts at its top.
    pub(super) fn scroll(&self, path: &[usize]) -> ScrollHandle {
        let mut scrolls = self.scrolls.borrow_mut();
        let depth = path.len();
        if scrolls.get(depth).is_none_or(|(at, _)| at != path) {
            scrolls.truncate(depth);
            scrolls.push((path.to_vec(), ScrollHandle::new()));
        }
        scrolls.get(depth).map(|(_, scroll)| scroll.clone()).unwrap_or_default()
    }
}

impl Waffle {
    // Arrows, Home, End and a row's first letter move through the deepest open card; Left and Right also turn a slider.
    // Right or Enter opens a submenu, Left or Escape closes it, Enter or Space runs a row, Escape closes the menu.
    pub(super) fn on_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else { return };
        let top = (menu.build)(self, cx);
        let (mut sub, cursor) = (menu.sub.clone(), menu.cursor);
        let level = level_at(&top, &sub);
        let has_sub = |i: usize| matches!(level.get(i), Some(Entry::Item(item)) if !item.sub.is_empty() && !item.disabled);
        // A space typed into the search field is text, not a pick.
        let typing = top.iter().chain(level).any(|e| e.search().is_some());
        // With something typed, the first match is the one Enter runs, and Left moves through the text.
        let typed = level.iter().find_map(Entry::search).is_some_and(|input| !input.read(cx).value().is_empty());
        let cursor = cursor.or_else(|| step(level, None, true).filter(|_| typed && event.keystroke.key == "enter"));
        let key = event.keystroke.key.as_str();
        if let ("left" | "right", Some(Entry::Slider { value, scale, on_set, .. })) = (key, cursor.and_then(|i| level.get(i))) {
            let by = SLIDER_STEP / scale;
            let (value, on_set) = ((value + if key == "right" { by } else { -by }).clamp(0., 1.), on_set.clone());
            cx.stop_propagation();
            on_set(self, value, cx);
            return cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
        }
        if let ("left" | "right" | "enter" | "space", Some(entry)) = (key, cursor.and_then(|i| level.get(i)).filter(|e| e.cells() > 0)) {
            let (last, cell) = (entry.cells() - 1, menu.cell.min(entry.cells() - 1));
            let act = entry.cell_act(cell).filter(|_| matches!(key, "enter" | "space"));
            cx.stop_propagation();
            if let Some(act) = act {
                return self.run_menu_cell(act, window, cx);
            }
            if let Some(menu) = &mut self.menu {
                menu.cell = if key == "right" { (cell + 1).min(last) } else { cell.saturating_sub(1) };
            }
            return cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
        }
        let mut cell = None;
        let next_cursor = match (key, cursor) {
            ("space", _) if typing => return,
            ("left", _) if typed => return,
            ("home" | "end", _) if typing => return,
            ("left", None) if typing => return,
            ("down", _) => step(level, cursor, true),
            ("up", _) => step(level, cursor, false),
            ("home", _) => step(level, None, true),
            ("end", _) => step(level, None, false),
            ("right" | "enter" | "space", Some(i)) if has_sub(i) => {
                sub.push(i);
                step(level_at(&top, &sub), None, true)
            }
            ("left" | "escape", _) if !sub.is_empty() => sub.pop(),
            ("enter" | "space", Some(i)) => {
                sub.push(i);
                cx.stop_propagation();
                return self.run_menu_item(&sub, window, cx);
            }
            ("escape", _) => {
                cx.stop_propagation();
                return self.shut_menu(window, cx);
            }
            _ if typing => return,
            _ => match crate::feed_keys::typed(&event.keystroke).and_then(|text| lettered(level, cursor, &text)) {
                Some((row, at)) => {
                    cell = Some(at);
                    Some(row)
                }
                None => return,
            },
        };
        if let Some(menu) = &mut self.menu {
            menu.sub = sub;
            menu.cursor = next_cursor;
            menu.cell = cell.unwrap_or(menu.cell);
            if let Some(row) = next_cursor {
                menu.scroll(&menu.sub).scroll_to_item(row);
            }
        }
        cx.stop_propagation();
        cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
    }

    /// The open card's search changed what it lists: the first match is the one Enter runs.
    pub(crate) fn menu_typed(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = &self.menu else { return };
        let top = (menu.build)(self, cx);
        let level = level_at(&top, &menu.sub);
        let typed = level.iter().find_map(Entry::search).is_some_and(|input| !input.read(cx).value().is_empty());
        let first = step(level, None, true).filter(|_| typed);
        if let Some(menu) = &mut self.menu {
            menu.cursor = first;
        }
        self.redraw_overlays(cx);
    }

    // Escape as a focused search field reports it, before it can keep the key for itself.
    pub(super) fn on_menu_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.menu.as_mut().and_then(|m| m.sub.pop().map(|row| (m, row))) {
            Some((menu, row)) => {
                menu.cursor = Some(row);
                cx.notify(); // lint-allow(global-notify): the menu and its dialogs are drawn by the root, over the columns
            }
            None => self.shut_menu(window, cx),
        }
    }
}

// The next row after `from` whose label starts with `text`, wrapping, and which of its cells that is.
fn lettered(entries: &[Entry], from: Option<usize>, text: &str) -> Option<(usize, usize)> {
    let (n, text) = (entries.len(), text.to_lowercase());
    let first = from.map_or(0, |i| i + 1);
    (0..n).map(|k| (first + k) % n).find_map(|i| match &entries[i] {
        Entry::Item(Item { label, disabled: false, .. }) if label.to_lowercase().starts_with(&text) => Some((i, 0)),
        Entry::Tiles(tiles) => Some((i, tiles.iter().position(|tile| tile.is_named(&text))?)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::item;

    #[test]
    fn a_letter_goes_to_the_next_row_that_starts_with_it() {
        let row = |label: &'static str| item(label, |_, _, _| {});
        let entries = vec![row("Mute").entry(), Entry::Separator, row("Mark as read").entry(), row("Move").disabled().entry(), row("Leave").entry()];
        assert_eq!(lettered(&entries, None, "m"), Some((0, 0)));
        assert_eq!(lettered(&entries, Some(0), "M"), Some((2, 0)));
        assert_eq!(lettered(&entries, Some(2), "m"), Some((0, 0)), "past the disabled row, round to the first");
        assert_eq!(lettered(&entries, None, "x"), None);
        assert_eq!(lettered(&[], None, "x"), None);
        let tiles = [Entry::Tiles(vec![crate::menu::tile("Reply", row("Reply")), crate::menu::tile("Thread", row("Create Thread"))])];
        assert_eq!(lettered(&tiles, None, "t"), Some((0, 1)), "a tile answers to the name it shows");
    }
}
