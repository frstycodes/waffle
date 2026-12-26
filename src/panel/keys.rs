// The arrow keys through a server's member list: Enter opens the profile beside the row, Shift+F10 the menu.
use gpui_kit::{Context, Entity, SharedString, Window, point, px};

use super::{Entry, beside_panel};
use crate::{
    Waffle,
    discord::{ListItem, User},
    part::Column,
    ui,
    user_menu::Surface,
};

// The members the arrows stop at: each one's place in the list, how far down the block it starts and its height.
fn member_stops(entries: &[(f32, Entry)], gap: f32) -> Vec<(usize, f32, f32)> {
    let mut top = 0.;
    let mut stops = Vec::new();
    for (height, entry) in entries {
        if let Entry::Member(i) = entry {
            stops.push((*i, top, *height));
        }
        top += height + gap;
    }
    stops
}

impl Waffle {
    fn listed_member(&self, of: &str, at: usize, cx: &gpui_kit::App) -> Option<User> {
        match self.members.read(cx).lists.get(of)?.get(at)? {
            ListItem::Member(member) => Some(member.user.clone()),
            ListItem::Group { .. } => None,
        }
    }

    // `block`: how far down the panel the list's rows start, once they've been laid out.
    pub(super) fn member_keys(&self, entries: &[(f32, Entry)], of: &str, gap: f32, block: Entity<Option<f32>>, window: &mut Window, cx: &mut Context<Self>) -> ui::Roving {
        let stops = member_stops(entries, gap);
        let list = self.members.read(cx).lists.get(of);
        let keys = stops.iter().map(|(i, ..)| match list.and_then(|l| l.get(*i)) {
            Some(ListItem::Member(member)) => SharedString::from(member.user.id.clone()),
            _ => SharedString::default(),
        });
        let keys = keys.collect();
        let stops: std::rc::Rc<[(usize, f32, f32)]> = stops.into();
        let (this, that, there) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let (opened, menus, scroll) = (stops.clone(), stops.clone(), self.panel_scroll.clone());
        let (start, list_of, menu_of) = (block.clone(), of.to_owned(), of.to_owned());
        ui::Roving::new("member-keys", keys, window, cx)
            .on_reveal(move |i, _, cx| {
                let (Some(&(_, top, height)), Some(block)) = (stops.get(i), *start.read(cx)) else { return };
                let (at, shown) = (scroll.offset(), scroll.bounds().size.height);
                if let Some(to) = crate::sidebar::reveal_offset(block + top, height, -f32::from(at.y), f32::from(shown)) {
                    // lint-allow(raw-px): the offset is where the row sits in the list
                    scroll.set_offset(point(at.x, px(-to)));
                }
                this.update(cx, |this, cx| this.redraw(Column::Panel, cx)).ok();
            })
            .on_open(move |i, _, cx| {
                let (Some(&(at, top, _)), Some(block)) = (opened.get(i), *block.read(cx)) else { return };
                that.update(cx, |this, cx| {
                    let Some(user) = this.listed_member(&list_of, at, cx) else { return };
                    let scroll = &this.panel_scroll;
                    // lint-allow(raw-px): where the row sits on screen, for its profile to open beside
                    let y = scroll.bounds().top() + scroll.offset().y + px(block + top);
                    this.open_profile(user, beside_panel(point(scroll.bounds().left(), y)), cx);
                })
                .ok();
            })
            .on_menu(move |i, at, _, cx| {
                let Some(&(row, ..)) = menus.get(i) else { return };
                there.update(cx, |this, cx| {
                    let Some(user) = this.listed_member(&menu_of, row, cx) else { return };
                    this.open_user_menu(user, this.guild_id.clone(), Surface::ServerChat, at, cx);
                })
                .ok();
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_pass_the_group_labels_by() {
        let label = |spaced| Entry::Group { label: String::new(), icon: None, spaced };
        let entries = [(28., label(false)), (44., Entry::Member(1)), (44., Entry::Member(2)), (40., label(true)), (44., Entry::Member(4))];
        assert_eq!(member_stops(&entries, 2.), [(1, 30., 44.), (2, 76., 44.), (4, 164., 44.)]);
    }
}
