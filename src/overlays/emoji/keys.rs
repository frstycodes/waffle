// The emoji picker's keyboard, and what a right-click on one of its emoji offers.
use gpui_kit::Div;

use super::super::grid_nav::{GridCursor, grid_keys, step};
use super::{wire_tag, *};
use crate::menu::{Entry, item};

pub(super) const COLUMNS: usize = 9;
// Why another server's emoji can't be used here, in Discord's words.

// What the keys act on: the cells as drawn, the picked one, and the grid's scroll.
#[derive(Clone)]
pub(super) struct EmojiGrid {
    pub(super) cells: std::rc::Rc<Vec<Vec<Emoji>>>,
    pub(super) cursor: Entity<GridCursor>,
    pub(super) scroll: gpui_kit::ListState,
}

impl EmojiGrid {
    pub(super) fn picked(&self, cx: &App) -> Option<&Emoji> {
        let (section, cell) = self.cursor.read(cx).at()?;
        self.cells.get(section)?.get(cell)
    }

    fn reveal(&self, (section, cell): (usize, usize)) {
        let sizes: Vec<usize> = self.cells.iter().map(Vec::len).collect();
        let line = super::lines::head_line(&sizes, section) + 1 + cell / COLUMNS;
        // The line above too, so the head kept at the top doesn't cover it.
        self.scroll.scroll_to_reveal_item(line - 1);
        self.scroll.scroll_to_reveal_item(line);
    }
}

impl Waffle {
    // The arrows move the picked cell while the search field keeps the keyboard; Enter picks it, with Shift leaving the
    // picker open.
    pub(super) fn emoji_keys(&self, content: Div, grid: EmojiGrid, cx: &mut Context<Self>) -> Div {
        let sizes: Vec<usize> = grid.cells.iter().map(Vec::len).collect();
        let on_key = move |this: &mut Self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>| {
            if key == "enter" {
                let Some(emoji) = grid.picked(cx).cloned() else { return false };
                this.choose_emoji(emoji, shift, window, cx);
                return true;
            }
            let Some(to) = step(&sizes, COLUMNS, grid.cursor.read(cx).at(), key) else { return false };
            grid.reveal(to);
            let emoji = grid.cells[to.0][to.1].clone();
            if grid.cursor.update(cx, |cursor, _| cursor.pick(to)) {
                this.name_picked_emoji(&emoji, window, cx);
                this.redraw_emoji_picker(cx);
            }
            true
        };
        grid_keys(content, on_key, cx)
    }

    // The empty search field names the picked emoji.
    pub(super) fn name_picked_emoji(&self, emoji: &Emoji, window: &mut Window, cx: &mut Context<Self>) {
        let name = crate::message_menu::shortcode(emoji);
        self.emoji_search.update(cx, |state, cx| state.set_placeholder(name, window, cx));
    }

    // A pick; `stay` keeps the picker open for the next one where several make sense.
    pub(super) fn choose_emoji(&mut self, emoji: Emoji, stay: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.emoji_usable_here()(&emoji) {
            return self.show_failure(self.locked_emoji_reason(), cx);
        }
        let again = match &self.emoji_picker {
            Some(EmojiTarget::Composer) => Some(EmojiTarget::Composer),
            Some(EmojiTarget::Edit) => Some(EmojiTarget::Edit),
            Some(EmojiTarget::ForwardNote) => Some(EmojiTarget::ForwardNote),
            Some(EmojiTarget::VoiceStatus) => Some(EmojiTarget::VoiceStatus),
            Some(EmojiTarget::Reaction(message)) => Some(EmojiTarget::Reaction(message.clone())),
            _ => None,
        };
        self.pick_emoji(emoji, window, cx);
        if let Some(again) = again.filter(|_| stay) {
            self.emoji_picker = Some(again);
            self.emoji_search.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    // A right-click on an emoji in the picker. Empty opens no menu.
    pub(super) fn emoji_entries(&self, emoji: &Emoji) -> Vec<Entry> {
        let mut entries: Vec<Entry> = crate::expression_favorites::Favorite::emoji(emoji).map(|favorite| self.favorite_entry(favorite)).into_iter().collect();
        let copied = emoji.clone();
        match &emoji.id {
            None => entries.push(item("Copy Emoji", move |this, _, cx| this.copy_text(copied.name.clone(), cx)).icon(Glyph::Copy).entry()),
            Some(id) if self.developer_mode => {
                let id = id.clone();
                // Shift takes the whole tag a message is written with.
                entries.push(item("Copy Emoji ID", move |this, window, cx| this.copy_text(if window.modifiers().shift { wire_tag(&copied) } else { id.clone() }, cx)).icon(Glyph::Copy).entry());
            }
            Some(_) => {}
        }
        if let Some(url) = emoji.url() {
            entries.push(item("Copy Emoji Image Link", move |this, _, cx| this.copy_text(url.clone(), cx)).icon(Glyph::Link).entry());
        }
        entries
    }
}
