// Dragging DMs, as a sortable list: within Pinned a DM reorders, carried into Pinned it pins at the opening, and
// carried into Direct messages it unpins, its slot opening where it falls by recency rather than under the pointer.
use gpui_kit::{AnyElement, Context, Div, DragMoveEvent, InteractiveElement, SharedString, Stateful, Window, prelude::*, point, px};

use super::DRAGGED_ROW_OPACITY;
use crate::{
    Waffle,
    discord::{Channel, channel_flag},
    drag::{DmDrag, Look, RowDrag},
    icons::Glyph,
    palette,
    part::Column,
    sortable::{Board, Finished, Hint, List, Place},
    ui,
};

pub(super) const PINNED: &str = "dm-pinned";
const REST: &str = "dm-rest";

pub(super) fn dm_board(waffle: &mut Waffle) -> &mut Board {
    &mut waffle.dm_board
}

impl Waffle {
    // The two DM lists, positioned for the drag in progress.
    pub(super) fn dm_lists(&self, pinned: &[Channel], rest: &[Channel], window: &mut Window, cx: &mut Context<Self>) -> (List, List) {
        let ids = |dms: &[Channel]| dms.iter().map(|c| c.id.clone()).collect();
        (self.dm_board.list(PINNED, ids(pinned), window, cx), self.dm_board.list(REST, ids(rest), window, cx))
    }

    // How far Direct messages moves while a DM crosses between the sections: down to make room in Pinned for one
    // carried in, up to close the room one carried out leaves. Items slide only within their own list, so without
    // this the opening in Pinned would run over the section below.
    pub(super) fn dm_rest_shift(&self, pinned: &[Channel], window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let target = match (self.dm_board.dragged(), self.dm_board.hint()) {
            (Some(moved), Some(hint)) => {
                let room = self.dm_board.slot(moved).map_or(0., |b| f32::from(b.size.height) + super::row_gap());
                match (hint.list == PINNED, self.settings_for("@me").pinned(moved)) {
                    (true, false) if !pinned.is_empty() => room,
                    (false, true) => -room,
                    _ => 0.,
                }
            }
            _ => 0.,
        };
        let id = SharedString::from(format!("dm-rest-shift-{}", self.dm_board.generation()));
        gpui_kit::base::spring(id, target.round(), gpui_kit::base::Spring::new(crate::sortable::SLIDE), window, cx)
    }

    // "Pin" or "Unpin" beside the carried DM while it's aimed at the other section.
    pub(super) fn dm_drag_tag(&self, cx: &mut Context<Self>) {
        let Some(moved) = self.dm_board.dragged() else { return };
        let was_pinned = self.settings_for("@me").pinned(moved);
        let tag = self.dm_board.hint().and_then(|hint| match (hint.list == PINNED, was_pinned) {
            (true, false) => Some(SharedString::from("Pin")),
            (false, true) => Some(SharedString::from("Unpin")),
            _ => None,
        });
        self.drag_motion.set_tag(tag, cx);
    }

    // `look` is the row as the ghost redraws it.
    pub(super) fn dm_draggable(&self, row: Stateful<Div>, channel: &Channel, look: Look, pinned: bool, height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let size = point(px(self.channels_width - 16.), px(height));
        let ghost = crate::drag::pick_up(cx.weak_entity(), channel.id.clone().into(), look, size, 1.05, 0., true);
        let row = row
            .when(self.drag_motion.row(&channel.id) == RowDrag::Hole, |r| r.opacity(DRAGGED_ROW_OPACITY))
            .children(self.drag_motion.spot(&channel.id))
            .on_drag(DmDrag, Board::lift(cx.weak_entity(), dm_board, channel.id.clone(), ghost));
        match pinned {
            true => Board::target(row, dm_board, PINNED, channel.id.clone(), |_: &DmDrag| false, cx),
            false => self.unpin_target(row, cx),
        }
    }

    // The Pinned head: dropping on it puts the DM first.
    pub(super) fn pinned_head<E: InteractiveElement>(&self, head: E, cx: &mut Context<Self>) -> E {
        Board::head::<_, DmDrag, _>(head, dm_board, PINNED, cx)
    }

    // Anywhere in Direct messages (its head or a row): the carried DM goes back where it falls by recency, so no
    // single row is the target.
    pub(super) fn unpin_target<E: InteractiveElement>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.on_drag_move(cx.listener(|this, e: &DragMoveEvent<DmDrag>, _, cx| {
            let y = e.event.position.y;
            if y < e.bounds.top() || y >= e.bounds.bottom() {
                return;
            }
            let Some(moved) = this.dm_board.dragged().map(str::to_owned) else { return };
            let hint = this.unpin_hint(&moved);
            this.dm_board.aim(hint, cx);
        }))
    }

    fn unpin_hint(&self, moved: &str) -> Hint {
        let (_, rest) = self.dm_sections();
        let rank = |id: &str| self.dms.iter().position(|c| c.id == id);
        let after_it = rest.iter().find(|c| rank(&c.id) > rank(moved));
        let (target, place) = match (after_it, rest.last()) {
            (Some(next), _) => (Some(next.id.clone()), Place::Before),
            (None, Some(last)) => (Some(last.id.clone()), Place::After),
            (None, None) => (None, Place::Into),
        };
        Hint { list: REST.into(), target, place }
    }

    // While a DM is carried and nothing is pinned yet: the place to drop it to pin it.
    pub(super) fn pin_drop_zone(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.dm_board.dragged()?;
        let aimed = self.dm_board.hint().is_some_and(|h| h.list == PINNED);
        let (accent, wash) = (palette::accent_mark(), palette::accent_soft(cx));
        let zone = ui::drop_zone(false, Glyph::Pin, "Drop here to pin", cx).id("dm-pin-zone").when(aimed, |z| z.border_color(accent).bg(wash));
        Some(Board::head::<_, DmDrag, _>(zone, dm_board, PINNED, cx).into_any_element())
    }

    pub(crate) fn finish_dm_sort(&mut self, done: Finished, cx: &mut Context<Self>) {
        let Some(hint) = done.hint else { return };
        let moved = done.dragged;
        let was_pinned = self.settings_for("@me").pinned(&moved);
        if hint.list != PINNED {
            if was_pinned {
                self.prefs.pinned_dm_order.retain(|id| *id != moved);
                self.prefs.save();
                self.set_pinned_dm(&moved, false, cx);
            }
            return;
        }
        let (pinned, _) = self.dm_sections();
        let order = pinned_order(pinned.iter().map(|c| c.id.clone()).collect(), &moved, &hint);
        if order != self.prefs.pinned_dm_order {
            self.prefs.pinned_dm_order = order;
            self.prefs.save();
            self.redraw(Column::Nav, cx);
        }
        if !was_pinned {
            self.set_pinned_dm(&moved, true, cx);
        }
    }

    fn set_pinned_dm(&mut self, id: &str, pin: bool, cx: &mut Context<Self>) {
        let flags = self.settings_for("@me").channel_flags(id);
        let flags = if pin { flags | channel_flag::FAVORITED } else { flags & !channel_flag::FAVORITED };
        self.set_channel_flags("@me".into(), id, flags, cx);
    }
}

// The Pinned list with `moved` taken out and put back where `hint` opens.
fn pinned_order(mut order: Vec<String>, moved: &str, hint: &Hint) -> Vec<String> {
    order.retain(|id| id != moved);
    let at = match &hint.target {
        Some(target) => order.iter().position(|id| id == target).map_or(order.len(), |i| i + usize::from(hint.place == Place::After)),
        None => 0,
    };
    order.insert(at, moved.to_owned());
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint(target: Option<&str>, place: Place) -> Hint {
        Hint { list: PINNED.into(), target: target.map(str::to_owned), place }
    }

    #[test]
    fn a_dropped_dm_lands_where_the_list_opened() {
        let order = || ["a", "b", "c"].map(str::to_owned).to_vec();
        assert_eq!(pinned_order(order(), "a", &hint(Some("c"), Place::After)), ["b", "c", "a"]);
        assert_eq!(pinned_order(order(), "c", &hint(Some("a"), Place::Before)), ["c", "a", "b"]);
        assert_eq!(pinned_order(order(), "new", &hint(Some("b"), Place::Before)), ["a", "new", "b", "c"]);
        assert_eq!(pinned_order(order(), "new", &hint(None, Place::Into)), ["new", "a", "b", "c"]);
    }
}
