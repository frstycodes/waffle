//! The open pins list follows pins and unpins made elsewhere, without losing the reader's place.
use std::time::Duration;

use gpui_kit::{Context, ListOffset};

use crate::{Waffle, part::Column};

// A moderator clearing several pins sends one event each: one request answers them all.
const SETTLE: Duration = Duration::from_millis(400);

// Where a list scrolled to `top` stands once `old` became `new`: on the same pin, or in the same spot when that pin went.
fn kept_place(old: &[String], new: &[String], top: ListOffset) -> ListOffset {
    let held = old.get(top.item_ix).and_then(|id| new.iter().position(|n| n == id));
    match held {
        // Someone reading from the top sees what was just pinned.
        Some(_) if top.item_ix == 0 && top.offset_in_item == gpui_kit::Pixels::ZERO => top,
        Some(ix) => ListOffset { item_ix: ix, offset_in_item: top.offset_in_item },
        None => ListOffset { item_ix: top.item_ix.min(new.len().saturating_sub(1)), offset_in_item: gpui_kit::Pixels::ZERO },
    }
}

impl Waffle {
    pub(crate) fn refresh_pins(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if self.pins_page.channel_id != channel_id || !matches!(self.pins, Some(Some(_))) {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        let channel_id = channel_id.to_owned();
        self.pins_page.refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            // A refresh nobody asked for keeps what's shown when it fails.
            let Ok((fresh, next)) = client.pins(&channel_id, None).await else { return };
            this.update(cx, |this, cx| {
                if this.pins_page.channel_id != channel_id {
                    return;
                }
                let ids = |pins: &[crate::discord::Message]| pins.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
                let old = match &this.pins {
                    Some(Some(Ok(pins))) => ids(pins),
                    Some(Some(Err(_))) => Vec::new(),
                    _ => return,
                };
                let new = ids(&fresh);
                let top = kept_place(&old, &new, this.pins_list.logical_scroll_top());
                this.pins_page.next = next;
                this.pins_page.loading = false;
                this.pins = Some(Some(Ok(fresh)));
                this.pins_list.reset(new.len());
                this.pins_list.scroll_to(top);
                this.redraw(Column::Panel, cx);
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn place(old: &[&str], new: &[&str], item_ix: usize, offset: f32) -> (usize, f32) {
        let at = kept_place(&ids(old), &ids(new), ListOffset { item_ix, offset_in_item: px(offset) });
        (at.item_ix, at.offset_in_item.into())
    }

    #[test]
    fn the_reader_stays_on_the_same_pin() {
        assert_eq!(place(&["c", "b", "a"], &["d", "c", "b", "a"], 1, 12.), (2, 12.));
        assert_eq!(place(&["c", "b", "a"], &["b", "a"], 2, 4.), (1, 4.));
    }

    #[test]
    fn at_the_top_a_new_pin_shows() {
        assert_eq!(place(&["c", "b"], &["d", "c", "b"], 0, 0.), (0, 0.));
    }

    #[test]
    fn a_pin_that_went_leaves_the_reader_in_its_spot() {
        assert_eq!(place(&["c", "b", "a"], &["c", "b"], 2, 9.), (1, 0.));
        assert_eq!(place(&["a"], &[], 0, 0.), (0, 0.));
    }
}
