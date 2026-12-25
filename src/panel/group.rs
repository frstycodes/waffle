// A group DM's members beside it.
use gpui_kit::{AnyElement, App, Context, div, prelude::*};

use super::group_label;
use crate::{
    Waffle,
    discord::{Member, Presence, Relation, User},
    icons::Glyph,
    ui::{self, Icon},
};

impl Waffle {
    // Someone's presence in a group: yours and your friends'. Anyone else shows as offline, as Discord has it.
    pub(super) fn group_presence(&self, user_id: &str, cx: &App) -> Presence {
        let known = user_id == self.my_id() || self.relationships.iter().any(|r| r.user.id == user_id && r.kind == Relation::Friend);
        self.presences.read(cx).get(user_id).filter(|_| known).cloned().unwrap_or_default()
    }

    // A group DM's members, you among them, the owner crowned, by username. Its people have no roles or server, and
    // you see what someone is up to only as their friend.
    pub(super) fn group_member_list(&self, cx: &mut Context<Self>) -> AnyElement {
        // Before READY nobody's presence is known, and listing them all as offline would say otherwise.
        let Some(group) = self.open_group().filter(|_| self.live()) else { return div().into_any_element() };
        let mut members: Vec<Member> = self
            .me
            .iter()
            .chain(&group.recipients)
            .map(|user| {
                let name = crate::relations::friend_name(&self.relationships, user).to_owned();
                Member { user: User { name, ..user.clone() }, roles: Vec::new(), presence: self.group_presence(&user.id, cx), boosting_since: None }
            })
            .collect();
        members.sort_by_cached_key(|m| if m.user.username.is_empty() { m.user.name.to_lowercase() } else { m.user.username.to_lowercase() }); // lint-allow(render-work): a group's members, 25 at most
        let typing = self.typing_ids();
        let rows: Vec<AnyElement> = members.iter().map(|member| self.member_row(member, self.side_spot(cx), &typing, cx)).collect();
        ui::col().gap_0p5().child(group_label(format!("Members · {}", rows.len()), cx)).children(rows).into_any_element()
    }

    // "Invite to Group DM" under the list while the group has room.
    pub(super) fn group_invite_foot(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let group = self.open_group()?.clone();
        if group.recipients.len() + 1 >= crate::group_dm::LIMIT {
            return None;
        }
        let invite = ui::Button::new("group-invite").variant(ui::ButtonVariant::Ghost)
            .w_full()
            .child(Icon::new(Glyph::GroupPlus).size(ui::ICON_LG))
            .child("Invite to Group DM")
            .on_click(cx.listener(move |this, _, window, cx| this.open_group_picker(Some(group.clone()), window, cx)));
        Some(div().px_2().child(invite).into_any_element())
    }
}
