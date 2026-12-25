// The recipient picker's people: your friends, and when you search, members of servers you share who aren't friends
// yet. Those join by a link sent to them in a DM. And the icon a new group can start with.
use std::collections::HashSet;

use gpui_kit::{AnyElement, Context, FontWeight, SharedString, component::input::Input, div, img, prelude::*, px};
use serde_json::json;

use super::{Flavour, Picker, ROW_AVATAR, cancel_button, edit::IconEdit, remaining};
use crate::{
    Waffle,
    discord::{Client, ListItem, Method, Relation, SendOptions, User},
    icons::Glyph,
    layout::avatar_with_status,
    palette,
    ui::{self, Check, Icon},
};

// Server members listed for one search.
const STRANGERS: usize = 25;
const NEW_ICON: f32 = 48.;
// How long a link sent to someone who isn't a friend works, Discord's default for a group invite.
const INVITE_SECONDS: u64 = 86_400;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RowState {
    Open,
    Picked,
    // Already in the group: ticked, not pickable.
    Member,
    // Nothing picked here and no room left.
    Full,
}

impl Waffle {
    // Friends whose names hold the query, by name.
    pub(super) fn pickable_friends(&self, query: &str) -> Vec<User> {
        let query = query.to_lowercase();
        let mut friends: Vec<User> = self.relationships.iter().filter(|r| r.kind == Relation::Friend && (r.user.name.to_lowercase().contains(&query) || self.friend_name(&r.user).to_lowercase().contains(&query))).map(|r| User { name: self.friend_name(&r.user).to_owned(), ..r.user.clone() }).collect();
        friends.sort_by_key(|u| u.name.to_lowercase());
        friends
    }

    // People from the servers you share whose names hold the query: not you, a friend, an app, or anyone blocked.
    pub(super) fn pickable_strangers(&self, query: &str, cx: &Context<Self>) -> Vec<User> {
        if query.is_empty() {
            return Vec::new();
        }
        let members = self.members.read(cx);
        let listed = members.lists.values().flatten().filter_map(|i| match i {
            ListItem::Member(m) => Some(m.user.clone()),
            ListItem::Group { .. } => None,
        });
        let me = self.my_id();
        let open = |u: &User| u.id != me && !u.bot && matches!(self.relation(&u.id), None | Some(Relation::Incoming | Relation::Outgoing));
        strangers_matching(self.known_users(cx).into_iter().chain(listed).filter(open), query)
    }

    fn shared_servers(&self, user_id: &str, cx: &Context<Self>) -> usize {
        self.members.read(cx).roles.values().filter(|members| members.contains_key(user_id)).count()
    }

    // The two sections, each headed only when both could show; and what to say when there's nobody.
    pub(super) fn picker_rows(&self, picker: &Picker, members: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let query = picker.search.read(cx).value().trim().to_owned();
        let left = remaining(members, picker.picked.len());
        let in_already: HashSet<&str> = picker.channel.iter().flat_map(|c| c.recipients.iter().map(|u| u.id.as_str())).collect();
        let state = |user: &User| match () {
            _ if in_already.contains(user.id.as_str()) => RowState::Member,
            _ if picker.picked.iter().any(|p| p.id == user.id) => RowState::Picked,
            _ if left == 0 => RowState::Full,
            _ => RowState::Open,
        };
        let friends: Vec<(User, RowState)> = self.pickable_friends(&query).into_iter().map(|u| { let s = state(&u); (u, s) }).collect();
        let strangers: Vec<(User, RowState)> = self.pickable_strangers(&query, cx).into_iter().map(|u| { let s = state(&u); (u, s) }).collect();
        let mut rows = Vec::with_capacity(friends.len() + strangers.len() + 2);
        for (label, people) in [("Friends", friends), ("Server Members", strangers)] {
            if people.is_empty() {
                continue;
            }
            if !query.is_empty() {
                rows.push(div().px_2().pt_2().pb_1().text_size(ui::TEXT_XS).font_weight(FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child(label).into_any_element());
            }
            for (user, state) in people {
                rows.push(self.person_pick_row(&user, state, cx));
            }
        }
        rows
    }

    fn person_pick_row(&self, user: &User, state: RowState, cx: &mut Context<Self>) -> AnyElement {
        let surface = palette::surface(palette::Level::Raised, cx);
        let check = if matches!(state, RowState::Picked | RowState::Member) { Check::On } else { Check::Off };
        let detail = match state {
            RowState::Member => "Already in the group".to_owned(),
            RowState::Open | RowState::Picked | RowState::Full => pick_detail(&user.username, self.shared_servers(&user.id, cx)),
        };
        let detail = (!detail.is_empty()).then(|| ui::line(detail).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
        let text = ui::col().min_h_0().flex_1().child(ui::line(user.name.clone()).text_color(palette::strong(cx))).children(detail);
        let row = ui::DropdownMenuItem::new(SharedString::from(format!("group-pick-{}", user.id)), cx)
            .h_auto()
            .py_1()
            .disabled(matches!(state, RowState::Member | RowState::Full))
            .child(avatar_with_status(&user.avatar, ROW_AVATAR, self.presences.read(cx).get(&user.id).map(|p| p.mark()), surface))
            .child(text)
            .child(ui::Checkbox::new(SharedString::from(format!("group-pick-check-{}", user.id))).checked(check));
        if matches!(state, RowState::Member | RowState::Full) {
            return row.into_any_element();
        }
        let user = user.clone();
        row.on_click(cx.listener(move |this, _, window, cx| this.toggle_group_pick(user.clone(), window, cx))).into_any_element()
    }

    // Nobody matches: a group you're adding to still has its link.
    pub(super) fn picker_no_results(&self, picker: &Picker, cx: &Context<Self>) -> AnyElement {
        let hint = (picker.flavour == Flavour::Invite).then(|| div().text_size(ui::TEXT_SM).child("Can't find them? Try sending an invite link."));
        ui::col().py_4().gap_1().text_color(palette::muted(cx)).child(div().text_color(palette::strong(cx)).child("No results found.")).children(hint).into_any_element()
    }

    // Said while someone picked isn't a friend.
    pub(super) fn stranger_note(&self, picker: &Picker, cx: &Context<Self>) -> Option<gpui_kit::Div> {
        let any = picker.picked.iter().any(|u| self.relation(&u.id) != Some(Relation::Friend));
        (any && !(picker.flavour == Flavour::New && picker.picked.len() == 1)).then(|| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Non-friends in mutual servers will need to accept your invite before joining."))
    }

    // The picks who are friends, by id, and those who aren't.
    pub(super) fn split_picks(&self, picked: &[User]) -> (Vec<User>, Vec<User>) {
        picked.iter().cloned().partition(|u| self.relation(&u.id) == Some(Relation::Friend))
    }

    // The new group's icon: a click picks one, a click on one picked takes it off.
    pub(super) fn new_group_icon(&self, picker: &Picker, cx: &mut Context<Self>) -> AnyElement {
        let set = matches!(picker.icon, IconEdit::Set { .. });
        let face: AnyElement = match &picker.icon {
            IconEdit::Set { picture, .. } => img(picture.clone()).size(px(NEW_ICON)).rounded_full().into_any_element(),
            IconEdit::Keep | IconEdit::Remove => {
                ui::row().size(px(NEW_ICON)).rounded_full().justify_center().bg(palette::surface(palette::Level::Overlay, cx)).text_color(palette::muted(cx)).child(Icon::new(Glyph::Image).size(ui::ICON_LG)).into_any_element()
            }
        };
        ui::pressable(div().id("group-picker-icon"), 0.97)
            .flex_none()
            .cursor_pointer()
            .child(face)
            .tooltip(ui::Tooltip::text(if set { "Remove Icon" } else { "Upload an Icon" }))
            .on_click(cx.listener(move |this, _, _, cx| match set {
                true => {
                    if let Some(picker) = this.picker_mut() {
                        picker.icon = IconEdit::Keep;
                    }
                    this.redraw_overlays(cx);
                }
                false => this.pick_new_group_icon(cx),
            }))
            .into_any_element()
    }

    fn pick_new_group_icon(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.picker().map(|p| p.search.entity_id()) else { return };
        self.prompt_group_icon(cx, move |this, picked, cx| {
            let Some(picker) = this.picker_mut().filter(|p| p.search.entity_id() == dialog) else { return };
            match picked {
                Ok(cut) => (picker.icon, picker.error) = (IconEdit::Set { picture: cut.picked(), uri: cut.data }, None),
                Err(error) => picker.error = Some(error.into()),
            }
            this.redraw_overlays(cx);
        });
    }

    // "To:", a removable chip per pick, then the search.
    pub(super) fn to_field(&self, picker: &Picker, cx: &mut Context<Self>) -> gpui_kit::Div {
        let chips: Vec<AnyElement> = picker
            .picked
            .iter()
            .map(|user| {
                let chip_user = user.clone();
                ui::Toggle::new(SharedString::from(format!("group-chip-{}", user.id))).pressed(true).child(user.name.clone())
                    .child(Icon::new(Glyph::X).size(ui::ICON_SM))
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle_group_pick(chip_user.clone(), window, cx)))
                    .into_any_element()
            })
            .collect();
        ui::Input::frame(cx)
            .h_auto()
            .min_h_10()
            .py_1()
            .flex_wrap()
            .gap_1p5()
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child("To:"))
            .children(chips)
            .child(div().flex_1().min_w_24().child(Input::new(&picker.search).appearance(false)))
    }

    // A 1:1 DM with someone who isn't a friend: no group until they are.
    pub(super) fn stranger_footer(&self, stranger: User, cx: &mut Context<Self>) -> gpui_kit::Div {
        let sent = self.relation(&stranger.id) == Some(Relation::Outgoing);
        let request = ui::Button::new("group-picker-befriend")
            .disabled(sent)
            .child(if sent { "Friend Request Sent" } else { "Send Friend Request" })
            .on_click(cx.listener(move |this, _, _, cx| this.befriend(stranger.clone(), cx)));
        ui::row().items_stretch().justify_end().gap_2().child(cancel_button("group-picker-cancel", cx)).child(request)
    }

}

// "wren · 2 Mutual Servers".
fn pick_detail(username: &str, mutual: usize) -> String {
    let mutual = match mutual {
        0 => None,
        1 => Some("1 Mutual Server".to_owned()),
        n => Some(format!("{n} Mutual Servers")),
    };
    [Some(crate::streamer_mode::username(username).into_owned()).filter(|u| !u.is_empty()), mutual].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn strangers_matching(people: impl Iterator<Item = User>, query: &str) -> Vec<User> {
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    let mut found: Vec<User> = people.filter(|u| (u.name.to_lowercase().contains(&query) || u.username.to_lowercase().contains(&query)) && seen.insert(u.id.clone())).collect();
    found.sort_by_key(|u| (!u.name.to_lowercase().starts_with(&query), u.name.to_lowercase()));
    found.truncate(STRANGERS);
    found
}

// Sends each person a link to the group in a DM; the names of those it couldn't reach.
pub(super) async fn invite_strangers(client: &Client, group_id: &str, strangers: &[User]) -> Vec<String> {
    let mut missed = Vec::new();
    if strangers.is_empty() {
        return missed;
    }
    let made = client.call(Method::POST, format!("/channels/{group_id}/invites"), Some(json!({ "max_age": INVITE_SECONDS }))).await;
    let Some(code) = made.ok().and_then(|i| i["code"].as_str().map(str::to_owned)) else {
        return strangers.iter().map(|u| u.name.clone()).collect();
    };
    for user in strangers {
        let sent = match client.open_private(std::slice::from_ref(&user.id)).await {
            Ok(dm) => client.post(&dm.id, &format!("https://discord.gg/{code}"), &[], &[], &crate::nonce(), None, SendOptions::default()).await.is_ok(),
            Err(_) => false,
        };
        if !sent {
            missed.push(user.name.clone());
        }
    }
    missed
}

pub(super) fn missed_text(missed: &[String]) -> String {
    format!("Couldn't send invite to {}", missed.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, name: &str, username: &str) -> User {
        User { id: id.into(), name: name.into(), username: username.into(), ..Default::default() }
    }

    #[test]
    fn finds_each_person_once_with_starts_first() {
        let people = [person("1", "Ana Wren", "ana"), person("2", "Wren", "lark"), person("2", "Wren", "lark"), person("3", "Mo", "wrenna"), person("4", "Zed", "zed")];
        let ids: Vec<String> = strangers_matching(people.into_iter(), "wren").into_iter().map(|u| u.id).collect();
        assert_eq!(ids, ["2", "1", "3"]);
    }

    #[test]
    fn a_row_says_who_and_how_you_know_them() {
        assert_eq!(pick_detail("wren", 1), "wren · 1 Mutual Server");
        assert_eq!(pick_detail("", 3), "3 Mutual Servers");
        assert_eq!(pick_detail("wren", 0), "wren");
    }
}
