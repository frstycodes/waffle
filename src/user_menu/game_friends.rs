// Game Friends: friendships a game made through Discord, one per person and game. Only the gateway lists them.
use std::collections::HashMap;

use gpui_kit::Context;
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{Method, Relation, User},
    icons::Glyph,
    menu::{Entry, item, submenu},
};

#[derive(Clone, Debug, PartialEq)]
pub struct GameFriend {
    pub user_id: String,
    pub app_id: String,
    pub kind: Relation,
}

impl GameFriend {
    // READY's `game_relationships[]` and GAME_RELATIONSHIP_ADD.
    pub(crate) fn parse(r: &Value) -> Option<Self> {
        Some(Self { user_id: r["id"].as_str()?.to_owned(), app_id: r["application_id"].as_str()?.to_owned(), kind: Relation::parse(r["type"].as_u64()?)? })
    }

    fn is(&self, user_id: &str, app_id: &str) -> bool {
        self.user_id == user_id && self.app_id == app_id
    }
}

#[derive(Default)]
pub struct GameFriends {
    all: Vec<GameFriend>,
    // The games' names, by app; one Discord doesn't know offers nothing.
    names: HashMap<String, String>, // lint-allow(unbounded-growth): one per game that made you a friend
}

fn set(all: &mut Vec<GameFriend>, friend: GameFriend) {
    all.retain(|f| !f.is(&friend.user_id, &friend.app_id));
    all.push(friend);
}

impl Waffle {
    pub(crate) fn seed_game_friends(&mut self, all: Vec<GameFriend>, cx: &mut Context<Self>) {
        self.friends.games.all = all;
        self.name_games(cx);
    }

    pub(crate) fn game_friend_changed(&mut self, friend: Option<GameFriend>, user_id: &str, app_id: &str, cx: &mut Context<Self>) {
        match friend {
            Some(friend) => {
                set(&mut self.friends.games.all, friend);
                self.name_games(cx);
            }
            None => self.friends.games.all.retain(|f| !f.is(user_id, app_id)),
        }
    }

    fn name_games(&mut self, cx: &mut Context<Self>) {
        let games = &self.friends.games;
        let mut missing: Vec<&str> = games.all.iter().map(|f| f.app_id.as_str()).filter(|id| !games.names.contains_key(*id)).collect();
        missing.sort_unstable();
        missing.dedup();
        let Some(client) = self.client.clone().filter(|_| !missing.is_empty()) else { return };
        let path = format!("/applications/public?{}", missing.iter().map(|id| format!("application_ids={id}")).collect::<Vec<_>>().join("&"));
        cx.spawn(async move |this, cx| {
            // Without their names the menu leaves the games out, as Discord's does.
            let Ok(found) = client.call(Method::GET, path, None).await else { return };
            let names = found.as_array().into_iter().flatten().filter_map(|a| Some((a["id"].as_str()?.to_owned(), a["name"].as_str()?.to_owned()))).collect::<Vec<_>>();
            this.update(cx, |this, _| this.friends.games.names.extend(names)).ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }

    // Accept the requests a game sent for them, and leave the ones you accepted. A full friend has neither.
    pub(super) fn game_friend_entries(&self, user: &User) -> Vec<Entry> {
        if user.bot || user.id == self.my_id() || self.relation(&user.id) == Some(Relation::Friend) {
            return Vec::new();
        }
        let of = |kind: Relation| {
            let games = &self.friends.games;
            games.all.iter().filter(|f| f.kind == kind && f.user_id == user.id).filter_map(|f| Some((f.app_id.clone(), games.names.get(&f.app_id)?.clone()))).collect::<Vec<_>>()
        };
        let add = one_or_list("Add Game Friend", Glyph::GroupPlus, false, of(Relation::Incoming), |app_id| {
            let user_id = user.id.clone();
            Box::new(move |this, cx| this.accept_game_friend(&user_id, &app_id, cx))
        });
        let remove = one_or_list("Remove Game Friend", Glyph::UserMinus, true, of(Relation::Friend), |app_id| {
            let user = user.clone();
            Box::new(move |this, cx| this.ask_remove_game_friend(&user, &app_id, cx))
        });
        add.into_iter().chain(remove).collect()
    }

    fn accept_game_friend(&mut self, user_id: &str, app_id: &str, cx: &mut Context<Self>) {
        let friend = GameFriend { user_id: user_id.to_owned(), app_id: app_id.to_owned(), kind: Relation::Friend };
        self.change_game_friend(Method::PUT, friend.clone(), Some(friend), cx);
    }

    fn ask_remove_game_friend(&mut self, user: &User, app_id: &str, cx: &mut Context<Self>) {
        let game = self.friends.games.names.get(app_id).cloned().unwrap_or_default();
        let gone = GameFriend { user_id: user.id.clone(), app_id: app_id.to_owned(), kind: Relation::Friend };
        let body = format!("Are you sure you want to remove {} from your Game Friends in {game}?", user.name);
        self.confirm(format!("Remove '{}' as game friend", user.name), body, "Remove Game Friend", move |this, _, cx| this.change_game_friend(Method::DELETE, gone.clone(), None, cx), cx);
    }

    fn change_game_friend(&mut self, method: Method, which: GameFriend, next: Option<GameFriend>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let path = format!("/users/@me/game-relationships/{}/{}", which.user_id, which.app_id);
        // 1: a friend.
        let body = next.is_some().then(|| json!({ "type": 1 }));
        let before = self.friends.games.all.iter().find(|f| f.is(&which.user_id, &which.app_id)).cloned();
        self.game_friend_changed(next, &which.user_id, &which.app_id, cx);
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(method, path, body).await else { return };
            this.update(cx, |this, cx| {
                this.game_friend_changed(before, &which.user_id, &which.app_id, cx);
                this.show_failure(format!("Game Friend request failed. {error}"), cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the request returns, and holds only a WeakEntity.
        .detach();
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_game_friends(&mut self, all: Vec<GameFriend>, names: &[(&str, &str)]) {
        self.friends.games = GameFriends { all, names: names.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned())).collect() };
    }
}

type Act = Box<dyn Fn(&mut Waffle, &mut Context<Waffle>)>;

// One game is the item itself, with the game under it; more open as a list of games.
fn one_or_list(label: &'static str, glyph: Glyph, danger: bool, games: Vec<(String, String)>, act: impl Fn(String) -> Act) -> Option<Entry> {
    let single = games.len() == 1;
    let mut rows = games.into_iter().map(|(app_id, name)| {
        let act = act(app_id);
        let row = item(if single { label.to_owned() } else { name.clone() }, move |this, _, cx| act(this, cx));
        if single { row.hint(name).icon(glyph) } else { row }
    });
    let entry = if single { rows.next()? } else { submenu(label, Some(rows.map(|r| r.entry()).collect::<Vec<_>>()).filter(|r| !r.is_empty())?).icon(glyph) };
    Some(if danger { entry.danger() } else { entry }.entry())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_friendship_is_one_per_person_and_game() {
        let read = |app: &str, kind: u64| GameFriend::parse(&json!({ "id": "1", "application_id": app, "type": kind })).expect("a game friend");
        let mut all = Vec::new();
        for friend in [read("7", 3), read("8", 1), read("7", 1)] {
            set(&mut all, friend);
        }
        assert_eq!(all, [read("8", 1), read("7", 1)]);
        assert_eq!(GameFriend::parse(&json!({ "id": "1", "type": 1 })), None);
    }
}
