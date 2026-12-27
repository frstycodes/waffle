// The Friends page's Suggestions tab, there only while Discord has people to suggest: each with Accept, which
// sends a request, and Ignore.
use std::ops::Range;

use gpui_kit::{AnyElement, Context, IntoElement, SharedString, Window, prelude::*, uniform_list};
use serde_json::{Value, json};

use super::{FriendsTab, friends::{heading_line, nobody_found, ringed}};
use crate::{
    Waffle,
    discord::{Method, Relation, User, parse_user},
    layout::avatar_with_status,
    part::Column,
    ui::{self},
};

const FACE: f32 = 32.;

#[derive(Clone, Debug)]
pub(crate) struct Suggestion {
    user: User,
    // The name the linked account that suggested them knows them by.
    known_as: Option<String>,
    mutual_friends: u64,
}

pub(crate) fn parse_suggestion(v: &Value) -> Option<Suggestion> {
    let user = &v["suggested_user"];
    user["id"].as_str()?;
    Some(Suggestion {
        user: parse_user(user),
        known_as: v["reasons"].as_array().into_iter().flatten().find_map(|r| r["name"].as_str()).filter(|n| !n.is_empty()).map(str::to_owned),
        mutual_friends: v["mutual_friends_count"].as_u64().unwrap_or(0),
    })
}

// The name, username or the name they're known by holds what's typed.
fn found(s: &Suggestion, query: &str) -> bool {
    [&s.user.name, &s.user.username].into_iter().chain(&s.known_as).any(|name| name.to_lowercase().contains(query))
}

fn detail(s: &Suggestion) -> String {
    let mutual = match s.mutual_friends {
        0 => None,
        1 => Some("1 Mutual Friend".to_owned()),
        n => Some(format!("{n} Mutual Friends")),
    };
    let known = s.known_as.clone().filter(|n| *n != s.user.name);
    let username = Some(crate::streamer_mode::username(&s.user.username).into_owned()).filter(|u| !u.is_empty());
    [known.or(username), mutual].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl Waffle {
    #[cfg(debug_assertions)]
    pub(crate) fn demo_suggestions(&mut self, people: &[(User, Option<&str>, u64)]) {
        self.friends.suggestions = people.iter().map(|(user, known_as, mutual_friends)| Suggestion { user: user.clone(), known_as: known_as.map(str::to_owned), mutual_friends: *mutual_friends }).collect();
    }

    pub(crate) fn fetch_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            // Nothing was asked for by hand, so a refusal only leaves the tab away.
            let Ok(body) = client.call(Method::GET, "/friend-suggestions".into(), None).await else { return };
            let list: Vec<Suggestion> = body.as_array().into_iter().flatten().filter_map(parse_suggestion).collect();
            this.update(cx, |this, cx| {
                this.friends.suggestions = list;
                this.suggestions_changed(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    /// FRIEND_SUGGESTION_CREATE and _DELETE: someone new to suggest, or someone taken back.
    pub(crate) fn on_friend_suggestion(&mut self, added: Option<&Value>, removed: Option<&str>, cx: &mut Context<Self>) {
        if let Some(suggestion) = added.and_then(parse_suggestion) {
            self.friends.suggestions.retain(|s| s.user.id != suggestion.user.id);
            self.friends.suggestions.push(suggestion);
        }
        if let Some(user_id) = removed {
            self.friends.suggestions.retain(|s| s.user.id != user_id);
        }
        self.suggestions_changed(cx);
    }

    fn suggestions_changed(&mut self, cx: &mut Context<Self>) {
        if self.friends.suggestions.is_empty() && self.friends_tab == FriendsTab::Suggestions {
            self.friends_tab = FriendsTab::Pending;
        }
        self.redraw(Column::Main, cx);
    }

    fn accept_friend_suggestion(&mut self, user: User, cx: &mut Context<Self>) {
        self.take_friend_suggestion(&user.id, cx);
        self.relation_optimistic(&user.id.clone(), Some((user, Relation::Outgoing)), Method::PUT, Some(json!({ "from_friend_suggestion": true })), cx);
    }

    fn ignore_friend_suggestion(&mut self, user_id: &str, cx: &mut Context<Self>) {
        let Some((at, gone)) = self.take_friend_suggestion(user_id, cx) else { return };
        let put_back = move |this: &mut Waffle, cx: &mut Context<Waffle>| {
            let list = &mut this.friends.suggestions;
            list.insert(at.min(list.len()), gone);
            this.redraw(Column::Main, cx);
        };
        self.rest_optimistic(Method::DELETE, format!("/friend-suggestions/{user_id}"), None, |_, _| {}, put_back, cx);
    }

    fn take_friend_suggestion(&mut self, user_id: &str, cx: &mut Context<Self>) -> Option<(usize, Suggestion)> {
        let at = self.friends.suggestions.iter().position(|s| s.user.id == user_id)?;
        let gone = self.friends.suggestions.remove(at);
        self.suggestions_changed(cx);
        Some((at, gone))
    }

    pub(super) fn suggestions_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.friends.search.read(cx).value().trim().to_lowercase();
        let list: Vec<Suggestion> = self.friends.suggestions.iter().filter(|s| found(s, &query)).cloned().collect();
        let search = ui::InputGroup::search("friends-search", &self.friends.search, cx);
        let page = ui::col().flex_1().min_h_0().pt_4().px_4().gap_1().child(search);
        if list.is_empty() {
            return page.child(nobody_found(cx)).into_any_element();
        }
        let keys = self.people_keys("friend-suggestion-keys", list.iter().map(|s| s.user.clone()).collect(), false, window, cx);
        let ring = keys.clone();
        let label = heading_line("Friend Suggestions", list.len(), cx);
        let rows = uniform_list("friend-suggestions", list.len(), cx.processor(move |this: &mut Waffle, range: Range<usize>, _, cx| range.map(|i| ringed(&ring, i, this.suggestion_row(&list[i], cx))).collect::<Vec<_>>())).track_scroll(&self.friends.scroll).scroll_fade(ui::SCROLL_FADE);
        page.child(label).child(keys.list(ui::col().id("friend-suggestions-list").flex_1().min_h_0()).child(rows.flex_1().min_h_0().pb_6())).into_any_element()
    }

    fn suggestion_row(&self, s: &Suggestion, cx: &mut Context<Self>) -> AnyElement {
        let id = s.user.id.clone();
        let page = crate::material::behind_frame(cx);
        let (accept, open) = (s.user.clone(), s.user.clone());
        let ignore = id.clone();
        let actions = ui::row()
            .flex_none()
            .gap_2()
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui::Button::new(SharedString::from(format!("suggestion-ignore-{id}"))).variant(ui::ButtonVariant::Secondary).child("Ignore").on_click(cx.listener(move |this, _, _, cx| this.ignore_friend_suggestion(&ignore, cx))))
            .child(ui::Button::new(SharedString::from(format!("suggestion-accept-{id}"))).child("Accept").on_click(cx.listener(move |this, _, _, cx| this.accept_friend_suggestion(accept.clone(), cx))));
        ui::Item::new(SharedString::from(format!("suggestion-{id}")), s.user.name.clone(), cx)
            .height(ui::RowHeight::Tall)
            .lead(avatar_with_status(&s.user.avatar, FACE, None, page))
            .subtitle(ui::line(detail(s)))
            .trailing(actions)
            .on_click(cx.listener(move |this, _, _, cx| this.open_full_profile(open.clone(), crate::profile::FullTab::Activity, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_says_how_you_might_know_them() {
        let s = parse_suggestion(&json!({ "suggested_user": { "id": "1", "username": "wren", "global_name": "Wren" }, "reasons": [{ "type": 1, "platform": "contacts", "name": "Wren from work" }], "mutual_friends_count": 2 })).unwrap();
        assert_eq!(detail(&s), "Wren from work · 2 Mutual Friends");
        assert!(found(&s, "work") && found(&s, "") && !found(&s, "owl"));
        let plain = parse_suggestion(&json!({ "suggested_user": { "id": "1", "username": "wren", "global_name": "Wren" } })).unwrap();
        assert_eq!(detail(&plain), "wren");
        assert!(parse_suggestion(&json!({})).is_none());
    }
}
