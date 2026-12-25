// The keyboard beyond the arrows in the rail and the channel list: Left and Right fold a folder or a category, and ⌘D
// (Ctrl+D) carries a row to another place (sortable.rs).
use gpui_kit::KeyDownEvent;

use super::list_nav::{CATEGORY_LIST, reveal_offset};
use super::*;

// Whether an arrow key opens (Some(true)) or folds away what it's pressed on.
fn fold_key(event: &KeyDownEvent) -> Option<bool> {
    match event.keystroke.key.as_str() {
        _ if event.keystroke.modifiers.modified() => None,
        "right" => Some(true),
        "left" => Some(false),
        _ => None,
    }
}

// The list a channel or category is carried in, and its rows; None for one that isn't sorted there.
fn carried_in(sections: &[(Section, Vec<Channel>)], key: &str) -> Option<(SharedString, Vec<String>)> {
    let categories = || sections.iter().filter_map(|(s, _)| if let Section::Category(c) = s { Some(c.id.clone()) } else { None });
    if categories().any(|c| c == key) {
        return Some((CATEGORY_LIST.into(), categories().collect()));
    }
    let (section, channels) = sections.iter().find(|(_, channels)| channels.iter().any(|c| c.id == key))?;
    let category = match section {
        Section::Pinned | Section::ActiveNow => return None,
        Section::Uncategorised => None,
        Section::Category(category) => Some(&**category),
    };
    Some((channel_list(category), channels.iter().map(|c| c.id.clone()).collect()))
}

impl Waffle {
    pub(super) fn rail_key(&mut self, key: &str, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if let (Some(folder), Some(open), None) = (key.strip_prefix("folder-"), fold_key(event), self.rail_board.dragged()) {
            if self.open_folders.contains(folder) != open {
                self.toggle_folder(folder, cx);
            }
            return true;
        }
        let list = self.rail_list_of(key);
        let order = match list == RAIL_LIST {
            true => self.rail_entries().iter().map(|e| crate::channel_menu::rail_key(e, &self.guilds)).collect(),
            false => self.folders.iter().find(|f| f.guild_ids.iter().any(|g| g == key)).map(|f| f.guild_ids.clone()).unwrap_or_default(),
        };
        let used = self.rail_board.on_key(&event.keystroke, list, key, &order);
        self.carried(used, rail_board, self.rail_scroll.clone(), cx)
    }

    pub(super) fn channel_key(&mut self, key: &str, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(guild) = self.guild() else { return false };
        let category = guild.channels.iter().any(|c| c.id == key && c.kind == ChannelKind::Category);
        if let (true, Some(open), None) = (category, fold_key(event), self.channel_board.dragged()) {
            if self.folded.contains(key) == open {
                self.toggle_category(key, cx);
            }
            return true;
        }
        if !self.can_arrange_channels(&guild.id) {
            return false;
        }
        let Some((list, order)) = carried_in(&self.sidebar_sections(guild), key) else { return false };
        let used = self.channel_board.on_key(&event.keystroke, list, key, &order);
        self.carried(used, channel_board, self.channels_scroll.clone(), cx)
    }

    // Pinned conversations have an order of their own; the rest follow the clock.
    pub(super) fn dm_key(&mut self, key: &str, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let pinned: Vec<String> = self.dm_sections().0.into_iter().map(|c| c.id).collect();
        let used = self.dm_board.on_key(&event.keystroke, super::dm_drag::PINNED, key, &pinned);
        self.carried(used, super::dm_drag::dm_board, self.channels_scroll.clone(), cx)
    }

    // Shows a carried row's move, keeping the place it would land in view.
    fn carried(&mut self, used: bool, board: fn(&mut Waffle) -> &mut Board, scroll: gpui_kit::ScrollHandle, cx: &mut Context<Self>) -> bool {
        if used {
            let board = board(self);
            if let Some(slot) = board.hint().and_then(|h| board.slot(h.target.as_deref()?)) {
                let (at, shown) = (scroll.offset(), scroll.bounds());
                let top = f32::from(slot.top() - shown.top() - at.y);
                if let Some(to) = reveal_offset(top, f32::from(slot.size.height), -f32::from(at.y), f32::from(shown.size.height)) {
                    // lint-allow(raw-px): the offset is where the row sits in the list
                    scroll.set_offset(point(at.x, px(-to)));
                }
            }
            self.finish_sorts(cx);
            self.redraw(crate::part::Column::Nav, cx);
            self.redraw(crate::part::Column::Rail, cx);
        }
        used
    }

    // A row the keyboard was carrying goes back once the list loses it.
    pub(super) fn put_back(&mut self, keys: &ui::Roving, board: fn(&mut Waffle) -> &mut Board, window: &Window, cx: &App) {
        if !keys.has_focus(window) && !cx.has_active_drag() {
            board(self).put_back();
        }
    }

    pub(super) fn toggle_category(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.folded.remove(id) {
            self.folded.insert(id.to_owned());
        }
        self.folds_changed(cx);
        self.redraw(crate::part::Column::Nav, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str, kind: u8) -> Channel {
        crate::discord::parse_channel(&serde_json::json!({ "id": id, "type": kind }), "g").unwrap()
    }

    #[test]
    fn a_row_is_carried_among_its_own_kind() {
        let sections = vec![
            (Section::Pinned, vec![channel("pin", 0)]),
            (Section::Uncategorised, vec![channel("loose", 0)]),
            (Section::Category(Box::new(channel("one", 4))), vec![channel("a", 0), channel("b", 0)]),
            (Section::Category(Box::new(channel("two", 4))), Vec::new()),
        ];
        let rows = |key: &str| carried_in(&sections, key).map(|(list, order)| (list.to_string(), order.join(" ")));
        assert_eq!(rows("b"), Some(("category-one".into(), "a b".into())));
        assert_eq!(rows("loose"), Some(("channels".into(), "loose".into())));
        assert_eq!(rows("two"), Some((CATEGORY_LIST.to_string(), "one two".into())));
        assert_eq!(rows("pin"), None, "pinned channels keep the server's order");
    }
}
