// Menu rows that hold several actions side by side: the quick reactions atop a message's menu and the tiles under
// them. The keyboard goes along one with Left and Right.
use super::*;

// A quick reaction's cell, its emoji, and a row of tiles with the gap under it.
const QUICK_CELL: f32 = 38.;
const QUICK_FACE: f32 = 20.;
pub(super) const TILE_ROW: f32 = 60.;

#[derive(Clone)]
pub struct Tile {
    name: &'static str,
    item: Item,
}

/// `item` as a tile called `name`; its own label, with its keys, is the tooltip.
pub fn tile(name: &'static str, item: Item) -> Tile {
    Tile { name, item }
}

impl Tile {
    pub(super) fn is_named(&self, text: &str) -> bool {
        self.name.to_lowercase().starts_with(text)
    }

    fn tip(&self) -> String {
        match self.item.shortcut {
            Some(keys) => format!("{} ({})", self.item.label, crate::feed_keys::platform_combo(keys).split('+').map(|key| crate::settings::key_name(key).to_string()).collect::<Vec<_>>().join(" ")),
            None => self.item.label.to_string(),
        }
    }
}

impl Entry {
    // How many actions the row holds side by side; none for a row that is one thing.
    pub(super) fn cells(&self) -> usize {
        match self {
            Entry::Emojis { quick, .. } => quick.len() + 1,
            Entry::Tiles(tiles) => tiles.len(),
            _ => 0,
        }
    }

    pub(super) fn cell_act(&self, cell: usize) -> Option<Act> {
        match self {
            Entry::Emojis { quick, more } => Some(quick.get(cell).map_or(more, |(_, act)| act).clone()),
            Entry::Tiles(tiles) => tiles.get(cell)?.item.act.clone(),
            _ => None,
        }
    }

    /// Whether the row's label holds `text`, which is lowercase.
    pub fn says(&self, text: &str) -> bool {
        matches!(self, Entry::Item(item) if item.label.to_lowercase().contains(text))
    }

    // The entry as a test writes it down.
    #[cfg(test)]
    pub(crate) fn outline(&self) -> String {
        match self {
            Entry::Item(item) if item.sub.is_empty() => item.label.to_string(),
            Entry::Item(item) => format!("{} {{{}}}", item.label, item.sub.iter().map(Entry::outline).collect::<Vec<_>>().join(", ")),
            Entry::Separator => "-".into(),
            Entry::Tiles(tiles) => format!("[{}]", tiles.iter().map(|t| t.name).collect::<Vec<_>>().join(" ")),
            _ => "…".into(),
        }
    }
}

impl Waffle {
    // The cell of `entry` the keyboard is on, when its row is the keyboard's.
    pub(super) fn cell_at(&self, entry: &Entry, here: bool) -> Option<usize> {
        let menu = self.menu.as_ref().filter(|_| here)?;
        Some(menu.cell.min(entry.cells().saturating_sub(1)))
    }

    pub(super) fn run_menu_cell(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        self.shut_menu(window, cx);
        act(self, window, cx);
    }

    pub(super) fn menu_tiles(&self, tiles: &[Tile], row: usize, cursor: Option<usize>, cx: &mut Context<Self>) -> Div {
        let cells = tiles.iter().enumerate().filter_map(|(i, tile)| {
            let act = tile.item.act.clone()?;
            let Some(Lead::Glyph(glyph)) = tile.item.lead else { return None };
            Some(
                ui::DropdownMenuTile::new(("menu-tile", i), glyph, tile.name, cx)
                    .tooltip(ui::Tooltip::text(tile.tip()))
                    .highlighted(cursor == Some(i))
                    .when(cursor == Some(i), |tile| tile.shadow(vec![keyboard_ring(cx)]))
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        if *hovered {
                            this.hover_menu_row(&[row], Vec::new(), window.mouse_position(), cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.run_menu_cell(act.clone(), window, cx))),
            )
        });
        ui::row().items_start().h(px(TILE_ROW)).flex_none().pt_0p5().px_0p5().pb_1().gap_1().children(cells)
    }

    pub(super) fn quick_reactions(&self, quick: &[(Emoji, Act)], more: Act, cursor: Option<usize>, cx: &mut Context<Self>) -> Div {
        let (fill, press, muted, strong) = (palette::selected(cx), palette::press(cx), palette::muted(cx), palette::strong(cx));
        let ring = keyboard_ring(cx);
        let cell = &|i: usize| {
            ui::pressable(div().id(("menu-emoji", i)), 0.97)
                .flex_1()
                .h(px(QUICK_CELL))
                .squircle(RADIUS_SM)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(fill)
                .text_color(muted)
                .when(cursor == Some(i), |d| d.shadow(vec![ring.clone()]))
                .hover(move |s| s.bg(press).text_color(strong))
        };
        let faces: Vec<_> = quick
            .iter()
            .enumerate()
            .map(|(i, (emoji, act))| {
                let act = act.clone();
                cell(i).child(emoji_face(emoji, QUICK_FACE)).on_click(cx.listener(move |this, _, window, cx| this.run_menu_cell(act.clone(), window, cx)))
            })
            .collect();
        let picker = cell(quick.len()).child(Icon::new(Glyph::Emoji).size(ui::ICON_LG)).on_click(cx.listener(move |this, _, window, cx| this.run_menu_cell(more.clone(), window, cx)));
        ui::row().items_stretch().h(px(EMOJI_ROW)).flex_none().pt_0p5().px_0p5().pb_1().gap_1().children(faces).child(picker)
    }
}

// Where the keyboard is: a 2px accent ring inside the row.
fn keyboard_ring(cx: &App) -> gpui_kit::BoxShadow {
    ui::shadow(palette::accent_ink(cx), 0., 0., 0., 2., true)
}
