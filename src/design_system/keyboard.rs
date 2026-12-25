// The keyboard in a list: one Tab stop, a ring the arrows move, and rows picked up and moved by key.
use gpui_kit::SharedString;

use super::*;
use crate::sortable::{Board, Place};

const ROWS: [&str; 5] = ["general", "announcements", "game-night", "clips", "off-topic"];

pub(super) struct Rows {
    board: Board,
    order: Vec<String>,
    opened: Option<String>,
}

impl Default for Rows {
    fn default() -> Self {
        Self { board: Board::default(), order: ROWS.map(String::from).to_vec(), opened: None }
    }
}

impl Rows {
    // A row that was put down goes where the board says.
    fn settle(&mut self, cx: &App) {
        let Some(done) = self.board.finish(cx) else { return };
        let Some((target, place)) = done.hint.and_then(|h| Some((h.target?, h.place))) else { return };
        self.order.retain(|k| *k != done.dragged);
        let at = self.order.iter().position(|k| *k == target).unwrap_or(0) + usize::from(place == Place::After);
        self.order.insert(at, done.dragged);
    }
}

impl DesignSystem {
    pub(super) fn keyboard_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Frame> {
        self.rows.settle(cx);
        let this = cx.entity().downgrade();
        let (opener, keyed) = (this.clone(), this);
        let order = self.rows.order.clone();
        let roving = ui::Roving::new("ds-roving", order.iter().map(|k| SharedString::from(k.clone())).collect(), window, cx)
            .starting_at(Some(0))
            .on_open(move |i, _, cx| {
                opener
                    .update(cx, |this, cx| {
                        this.rows.opened = this.rows.order.get(i).cloned();
                        cx.notify();
                    })
                    .ok();
            })
            .on_key(move |i, event, _, cx| {
                keyed
                    .update(cx, |this, cx| {
                        let rows = &mut this.rows;
                        let used = rows.order.get(i).cloned().is_some_and(|key| rows.board.on_key(&event.keystroke, "ds-rows", &key, &rows.order));
                        if used {
                            cx.notify();
                        }
                        used
                    })
                    .unwrap_or(false)
            });
        let list = self.rows.board.list("ds-rows", order.clone(), window, cx);
        let rows = order.iter().enumerate().map(|(i, name)| {
            let picked_up = self.rows.board.dragged() == Some(name);
            let row = ui::Item::new(SharedString::from(format!("ds-roving-{name}")), name.clone(), cx).height(ui::RowHeight::Dense).control(|c| c.toggled(picked_up, cx));
            list.item(name, roving.row(i, div().relative().squircle(ui::RADIUS_SM).child(row)))
        });
        let column = ui::col().w_64().children(rows).id("ds-roving-list");
        let said = self.rows.opened.as_ref().map_or_else(|| "Enter opens a row".to_owned(), |name| format!("Opened #{name}"));
        let content = ui::col().gap_3().child(roving.clone().list(column)).child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(said));
        let lede = "One Tab stop. Up and Down move the ring, Home and End jump, Enter opens. Cmd+D (Ctrl+D) picks a row up, the arrows move it, Space drops it and Esc puts it back.";
        let tile = |picked: bool| div().relative().w_24().h_16().squircle(ui::RADIUS_MD).bg(palette::selected(cx)).children(picked.then(|| ui::picked_edge(ui::RADIUS_MD)));
        let picked = row().gap_2().child(tile(false)).child(tile(true)).child(tile(false));
        vec![
            (Kind::Variants, section("Roving / Keyboard list", lede, cx).child(board(cx).child(content)).into_any_element()),
            (Kind::Variants, section("Picked edge", "Where the arrows are in a grid of pictures, which have no fill to wash.", cx).child(board(cx).child(picked)).into_any_element()),
        ]
    }
}
