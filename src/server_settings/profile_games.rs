// The games a server says it plays: the ones picked, a search over Discord's games, and what its members play most.
use std::{collections::HashMap, sync::Arc};

use gpui_kit::{AnyElement, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Task, Window, component::input::{InputEvent, InputState}, div};
use serde_json::Value;

use super::{api::Call, public_profile::Change};
use crate::{
    Waffle,
    discord::{Method, app_icon_url},
    games::KnownGame,
    icons::Glyph,
    palette,
    ui::{self, OnPress as _},
};

const MAX_GAMES: usize = 20;
// Rows the search shows at once.
const SHOWN: usize = 30;
const POPULAR: usize = 8;
const TRIGGER: f32 = 32.;

#[derive(Default)]
pub struct ProfileGames {
    // Name and icon of every game shown here, by application.
    known: HashMap<String, (String, Option<String>)>,
    // What members play, most first.
    popular: Vec<String>,
    adding: Option<Adding>,
}

struct Adding {
    search: Entity<InputState>,
    // None while they load.
    all: Option<Arc<Vec<KnownGame>>>,
    _loading: Task<()>,
}

impl ProfileGames {
    pub(super) fn get(&self, id: &str) -> Option<(&str, Option<&str>)> {
        self.known.get(id).map(|(name, icon)| (name.as_str(), icon.as_deref()))
    }

    // The picked ones as the profile shows them: what members play most first.
    pub(super) fn in_order(&self, picked: &[String]) -> Vec<String> {
        let mut games = picked.to_vec();
        games.sort_by_key(|id| self.popular.iter().position(|p| p == id).unwrap_or(usize::MAX));
        games
    }

    #[cfg(debug_assertions)]
    pub(super) fn sample() -> Self {
        let known = [("g1", "Hades II"), ("g2", "Stardew Valley"), ("g3", "Celeste")].map(|(id, name)| (id.to_owned(), (name.to_owned(), None)));
        ProfileGames { known: known.into(), popular: vec!["g3".into(), "g1".into()], adding: None }
    }
}

fn parse_popular(v: &Value) -> Vec<String> {
    let mut games: Vec<(String, f64)> = v["top_games"].as_object().into_iter().flatten().map(|(id, g)| (id.clone(), g["score"].as_f64().unwrap_or(0.))).collect();
    games.sort_by(|a, b| b.1.total_cmp(&a.1));
    games.into_iter().map(|(id, _)| id).collect()
}

fn matching<'a>(all: &'a [KnownGame], typed: &str, picked: &[String]) -> Vec<&'a KnownGame> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<&KnownGame> = all.iter().filter(|g| g.name.to_lowercase().contains(&typed) && !picked.contains(&g.id)).collect();
    found.sort_by_cached_key(|g| (!g.name.to_lowercase().starts_with(&typed), g.name.len()));
    found.truncate(SHOWN);
    found
}

impl Waffle {
    pub(super) fn load_profile_games(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        self.settings_call(Call::new(Method::GET, format!("/guilds/{guild_id}/top-games"), None), |this, result, cx| {
            if let (Some(view), Ok(found)) = (&mut this.server_settings, result) {
                view.lists.profile_games.popular = parse_popular(&found);
            }
            this.name_profile_games(cx);
        }, cx);
    }

    // Asks for the names not known yet; a game Discord won't name is left out.
    fn name_profile_games(&mut self, cx: &mut Context<Self>) {
        let picked = self.public_profile().map(|p| p.games.clone()).unwrap_or_default();
        let Some(view) = &self.server_settings else { return };
        let games = &view.lists.profile_games;
        let missing: Vec<String> = picked.iter().chain(games.popular.iter().take(POPULAR + MAX_GAMES)).filter(|id| !games.known.contains_key(*id)).map(|id| format!("application_ids={id}")).collect();
        if missing.is_empty() {
            return;
        }
        self.settings_call(Call::new(Method::GET, format!("/applications/public?{}", missing.join("&")), None), |this, result, _| {
            let (Some(view), Ok(found)) = (&mut this.server_settings, result) else { return };
            let named = found.as_array().into_iter().flatten().filter_map(|a| {
                let id = a["id"].as_str()?;
                Some((id.to_owned(), (a["name"].as_str()?.to_owned(), a["icon"].as_str().map(|icon| app_icon_url(id, icon)))))
            });
            view.lists.profile_games.known.extend(named);
        }, cx);
    }

    fn edit_games(&mut self, edit: impl FnOnce(&mut Vec<String>), cx: &mut Context<Self>) {
        let Some(mut games) = self.public_profile().map(|p| p.games.clone()) else { return };
        edit(&mut games);
        self.change_public_profile(Change::Games(games), cx);
    }

    fn add_profile_game(&mut self, id: String, cx: &mut Context<Self>) {
        self.edit_games(|games| {
            if games.len() < MAX_GAMES && !games.contains(&id) {
                games.push(id);
            }
        }, cx);
    }

    fn toggle_game_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let games = &mut view.lists.profile_games;
        games.adding = match games.adding.take() {
            Some(_) => None,
            None => {
                let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search for a game..."));
                search.update(cx, |s, cx| s.focus(window, cx));
                cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
                    }
                })
                .detach(); // lint-allow(detached-task): the subscription ends when the search field drops with its list
                let loading = cx.spawn(async move |this, cx| {
                    let all = cx.background_executor().spawn(async { crate::games::known_games() }).await;
                    this.update(cx, |this, cx| {
                        if let Some(adding) = this.server_settings.as_mut().and_then(|v| v.lists.profile_games.adding.as_mut()) {
                            adding.all = Some(Arc::new(all));
                            cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
                        }
                    })
                    .ok();
                });
                Some(Adding { search, all: None, _loading: loading })
            }
        };
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn games_group(&self, picked: &[String], cx: &mut Context<Self>) -> Option<AnyElement> {
        let games = &self.server_settings.as_ref()?.lists.profile_games;
        let tile = |id: &str, name: &str, icon: Option<&str>, cx: &Context<Self>| ui::app_tile(icon, name, id, ui::AVATAR_SM, cx);
        let rows: Vec<AnyElement> = picked
            .iter()
            .filter_map(|id| Some((id, games.get(id)?)))
            .enumerate()
            .map(|(at, (id, (name, icon)))| {
                let gone = id.clone();
                let remove = ui::Button::new(SharedString::from(format!("ss-game-remove-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text(format!("Remove {name}")).on_click(cx.listener(move |this, _, _, cx| this.edit_games(|games| games.retain(|g| *g != gone), cx)));
                ui::Item::setting(SharedString::from(format!("ss-game-{id}")), at > 0, cx).child(tile(id, name, icon, cx)).child(ui::settings_text(name.to_owned(), None::<SharedString>, cx)).child(remove).into_any_element()
            })
            .collect();
        let full = picked.len() >= MAX_GAMES;
        let popular: Vec<AnyElement> = games
            .popular
            .iter()
            .filter(|id| !full && !picked.contains(id))
            .filter_map(|id| Some((id, games.get(id)?)))
            .take(POPULAR)
            .map(|(id, (name, icon))| {
                let add = id.clone();
                let label = ui::row().gap_2().child(tile(id, name, icon, cx)).child(ui::line(name.to_owned()));
                ui::Button::new(SharedString::from(format!("ss-game-popular-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).max_w_full().child(label).on_click(cx.listener(move |this, _, _, cx| this.add_profile_game(add.clone(), cx))).into_any_element()
            })
            .collect();
        let popular = (!popular.is_empty()).then(|| ui::col().gap_2().child(ui::settings_caption("Your Members Play", cx)).child(ui::row().flex_wrap().gap_2().children(popular)));
        let add = ui::Button::new("ss-game-add").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).disabled(full).child("Add game").on_press(cx.listener(|this, _, window, cx| this.toggle_game_search(window, cx)));
        let list = games.adding.as_ref().map(|adding| self.game_search(adding, picked, cx));
        let add = ui::row().child(div().relative().flex_none().child(add).children(list));
        let limit = full.then(|| ui::settings_caption(format!("You can only add up to {MAX_GAMES} games."), cx));
        let group = ui::settings_group("Games", cx).child(ui::settings_caption("What games does your server play?", cx)).children((!rows.is_empty()).then(|| ui::Card::new(cx).children(rows)));
        Some(group.child(add).children(limit).children(popular).into_any_element())
    }

    fn game_search(&self, adding: &Adding, picked: &[String], cx: &mut Context<Self>) -> AnyElement {
        let typed = adding.search.read(cx).value();
        let found = adding.all.as_ref().map(|all| matching(all, &typed, picked)).unwrap_or_default();
        let rows: Vec<AnyElement> = found
            .into_iter()
            .map(|game| {
                let icon = game.icon.as_ref().map(|icon| app_icon_url(&game.id, icon));
                let (id, name) = (game.id.clone(), game.name.clone());
                ui::DropdownMenuItem::new(SharedString::from(format!("ss-game-found-{id}")), cx)
                    .child(ui::app_tile(icon.as_deref(), &name, &id, ui::AVATAR_SM, cx))
                    .child(ui::line(name.clone()).flex_1())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(view) = &mut this.server_settings {
                            view.lists.profile_games.adding = None;
                            view.lists.profile_games.known.insert(id.clone(), (name.clone(), icon.clone()));
                        }
                        this.add_profile_game(id.clone(), cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let empty = match &adding.all {
            None => "Loading games",
            Some(_) if typed.trim().is_empty() => "Type a game's name.",
            Some(_) => "No games match.",
        };
        let this = cx.entity();
        ui::Combobox::list("ss-game-search", &adding.search, rows, empty, TRIGGER, move |_, cx| {
            this.update(cx, |this, cx| {
                if let Some(view) = &mut this.server_settings {
                    view.lists.profile_games.adding = None;
                    cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
                }
            })
        })
    }

    // The games as the profile card shows them.
    pub(super) fn games_strip(&self, picked: &[String], cx: &mut Context<Self>) -> Option<AnyElement> {
        let games = &self.server_settings.as_ref()?.lists.profile_games;
        let named: Vec<String> = games.in_order(picked).into_iter().filter(|id| games.get(id).is_some()).collect();
        let shown = named.iter().take(CARD_GAMES).filter_map(|id| games.get(id).map(|(name, icon)| {
            let name = name.to_owned();
            div().id(SharedString::from(format!("ss-card-game-{id}"))).flex_none().child(ui::app_tile(icon, &name, id, ui::AVATAR_MD, cx)).tooltip(ui::Tooltip::text(name)).into_any_element()
        }));
        let shown: Vec<AnyElement> = shown.collect();
        let more = named.len().saturating_sub(CARD_GAMES);
        let more = (more > 0).then(|| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(format!("+{more}")));
        (!shown.is_empty()).then(|| ui::row().gap_2().children(shown).children(more).into_any_element())
    }
}

const CARD_GAMES: usize = 5;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn game(id: &str, name: &str) -> KnownGame {
        KnownGame { id: id.into(), name: name.into(), icon: None }
    }

    #[test]
    fn members_games_come_most_played_first() {
        let popular = parse_popular(&json!({ "top_games": { "a": { "score": 1.5 }, "b": { "score": 9 } } }));
        assert_eq!(popular, ["b", "a"]);
        let games = ProfileGames { popular, ..Default::default() };
        assert_eq!(games.in_order(&["x".into(), "a".into(), "b".into()]), ["b", "a", "x"]);
        assert!(parse_popular(&json!({})).is_empty());
    }

    #[test]
    fn a_name_that_starts_with_the_search_comes_first() {
        let all = [game("1", "The Hades Story"), game("2", "Hades II"), game("3", "Hades"), game("4", "Celeste")];
        let ids = |picked: &[String]| matching(&all, "hades", picked).iter().map(|g| g.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&[]), ["3", "2", "1"]);
        assert_eq!(ids(&["3".into()]), ["2", "1"]);
        assert!(matching(&all, " ", &[]).is_empty());
    }
}
