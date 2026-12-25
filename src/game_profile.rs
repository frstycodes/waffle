// A game's own page: what it is, who made it, who among your friends is playing, and games like it. Games are asked for
// once and kept, for the Board and activity cards too.
use std::collections::{HashMap, HashSet};

use gpui_kit::{AnyElement, Context, Div, FontWeight, ObjectFit, SharedString, Window, div, prelude::*, px};

use crate::{
    Waffle,
    discord::{ActivityKind, GameInfo, Relation, User},
    icons::Glyph,
    overlays::backdrop,
    palette,
    profile::board::GamePicker,
    ui::{self, Icon, Squircle},
};

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 560.;
const COVER: f32 = 96.;
pub(crate) const SMALL_COVER: f32 = 72.;
// Discord's covers are three wide to four tall.
const TALL: f32 = 4. / 3.;
const SHOT: f32 = 208.;
const SHOTS: usize = 4;
const SIMILAR: usize = 6;
const LABEL: f32 = 112.;

#[derive(Default)]
pub(crate) struct Catalogue {
    // lint-allow(unbounded-growth): one small entry per game a profile, card or search named this run
    known: HashMap<String, GameInfo>,
    // lint-allow(unbounded-growth): ids only, as above
    asked: HashSet<String>,
    open: Option<GameDialog>,
}

pub(crate) enum GameDialog {
    Page(GamePage),
    Pick(Box<GamePicker>),
}

pub(crate) struct GamePage {
    id: String,
    // What the opener called it, until the game is known.
    name: String,
    similar: Vec<String>,
    state: Load,
}

#[derive(Clone, PartialEq)]
enum Load {
    Waiting,
    Ready,
    // Discord has nothing on it.
    Nothing,
    Failed(SharedString),
}

impl Waffle {
    pub(crate) fn game(&self, id: &str) -> Option<&GameInfo> {
        self.catalogue.known.get(id)
    }

    pub(crate) fn learn_games(&mut self, games: Vec<GameInfo>) {
        self.catalogue.known.extend(games.into_iter().map(|g| (g.id.clone(), g)));
    }

    // Asks for the games not known yet, each once; whatever shows them redraws.
    pub(crate) fn want_games(&mut self, ids: impl IntoIterator<Item = String>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let missing: Vec<String> = ids.into_iter().filter(|id| !self.catalogue.known.contains_key(id) && self.catalogue.asked.insert(id.clone())).collect();
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = client.games(&missing).await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(games) => this.learn_games(games),
                    // Asked again by the next thing that wants them.
                    Err(_) => this.catalogue.asked.retain(|id| !missing.contains(id)),
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    pub(crate) fn open_game_profile(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        self.menu = None;
        let state = if self.catalogue.known.contains_key(&id) { Load::Ready } else { Load::Waiting };
        self.catalogue.open = Some(GameDialog::Page(GamePage { id: id.clone(), name, similar: Vec::new(), state }));
        self.redraw_overlays(cx);
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let known = this.update(cx, |this, _| this.catalogue.known.contains_key(&id)).unwrap_or(true);
            if !known {
                let found = client.games(std::slice::from_ref(&id)).await;
                let there = this.update(cx, |this, cx| {
                    let state = match found {
                        Ok(games) if games.iter().any(|g| g.id == id) => {
                            this.learn_games(games);
                            Load::Ready
                        }
                        Ok(_) => Load::Nothing,
                        Err(error) => Load::Failed(error.into()),
                    };
                    let there = state == Load::Ready;
                    if let Some(page) = this.game_page_mut(&id) {
                        page.state = state;
                    }
                    this.redraw_overlays(cx);
                    there
                });
                if !there.unwrap_or(false) {
                    return;
                }
            }
            // The row is left out when Discord has none.
            let similar = client.similar_games(&id).await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.want_games(similar.iter().take(SIMILAR).cloned(), cx);
                if let Some(page) = this.game_page_mut(&id) {
                    page.similar = similar;
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its requests resolve, and holds only a weak handle
    }

    fn game_page_mut(&mut self, id: &str) -> Option<&mut GamePage> {
        match &mut self.catalogue.open {
            Some(GameDialog::Page(page)) if page.id == id => Some(page),
            _ => None,
        }
    }

    pub(crate) fn game_picker(&self) -> Option<&GamePicker> {
        match &self.catalogue.open {
            Some(GameDialog::Pick(picker)) => Some(picker),
            _ => None,
        }
    }

    pub(crate) fn game_picker_mut(&mut self) -> Option<&mut GamePicker> {
        match &mut self.catalogue.open {
            Some(GameDialog::Pick(picker)) => Some(picker),
            _ => None,
        }
    }

    pub(crate) fn show_game_picker(&mut self, picker: GamePicker, cx: &mut Context<Self>) {
        self.menu = None;
        self.catalogue.open = Some(GameDialog::Pick(Box::new(picker)));
        self.redraw_overlays(cx);
    }

    pub(crate) fn close_game_dialog(&mut self) -> bool {
        self.catalogue.open.take().is_some()
    }

    pub(crate) fn game_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, body) = match self.catalogue.open.as_ref()? {
            GameDialog::Page(page) => ("game-profile", self.game_page_body(page, window, cx)),
            GameDialog::Pick(picker) => ("game-picker", self.game_picker_body(picker, cx)),
        };
        Some(ui::Dialog::modal(backdrop("game-backdrop", cx), ui::Dialog::new(id, WIDTH, body, window, cx), cx))
    }

    fn game_page_body(&self, page: &GamePage, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(game) = self.game(&page.id).filter(|_| page.state == Load::Ready) else {
            let head = game_head(page.name.clone(), None, cx);
            let below = match &page.state {
                Load::Failed(error) => {
                    let (id, name) = (page.id.clone(), page.name.clone());
                    ui::Alert::load_failed("Couldn't load this game", error.clone(), cx).child(ui::Button::retry("game-retry").on_click(cx.listener(move |this, _, _, cx| this.open_game_profile(id.clone(), name.clone(), cx)))).into_any_element()
                }
                Load::Nothing => div().text_color(palette::muted(cx)).child("Discord has no page for this game.").into_any_element(),
                Load::Waiting | Load::Ready => ui::col().gap_2().children(["game-wait-1", "game-wait-2", "game-wait-3"].map(|id| ui::Skeleton::new(id).radius(ui::RADIUS_XS).h_3().w_full())).into_any_element(),
            };
            return ui::DialogContent::new().child(head).child(below);
        };
        let scroll = window.use_keyed_state(SharedString::from(format!("game-scroll-{}", game.id)), cx, |_, _| gpui_kit::ScrollHandle::new()).read(cx).clone();
        let year = game.released.as_ref().and_then(|d| d.split('-').next()).map(str::to_owned);
        let sub = [year, game.genres.first().map(|g| (*g).to_owned()), game.developers.first().cloned()].into_iter().flatten().collect::<Vec<_>>().join(" \u{2022} ");
        let head = ui::row().items_start().gap_4().child(game_cover(Some(game), COVER, cx)).child(game_head(game.name.clone(), Some(sub).filter(|s| !s.is_empty()), cx));
        let friends = self.friends_playing(&game.id, &game.name, cx);
        let friends = (!friends.is_empty()).then(|| {
            let rows: Vec<_> = friends.into_iter().map(|user| {
                let target = user.clone();
                // lint-allow(unvirtualized-list): friends in one game right now, a handful
                ui::Item::new(SharedString::from(format!("game-friend-{}", user.id)), user.name.clone(), cx).lead(ui::Avatar::new(user.avatar.clone(), ui::AVATAR_LG)).on_click(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| this.open_profile(target.clone(), event.position(), cx)))
            }).collect();
            block("Playing now", ui::col().children(rows), cx)
        });
        let about = (!game.about.is_empty()).then(|| block("About", div().text_color(palette::text(cx)).child(game.about.clone()), cx));
        let facts = [
            (if game.developers.len() > 1 { "Developers" } else { "Developer" }, game.developers.join(", ")),
            (if game.publishers.len() > 1 { "Publishers" } else { "Publisher" }, game.publishers.join(", ")),
            ("Release Date", game.released.as_deref().map(long_date).unwrap_or_default()),
            ("Platforms", game.platforms.join(", ")),
            ("Genres", game.genres.join(", ")),
        ];
        let facts: Vec<_> = facts.into_iter().filter(|(_, text)| !text.is_empty()).map(|(label, text)| ui::row().items_start().gap_3().child(div().w(px(LABEL)).flex_none().text_color(palette::muted(cx)).child(label)).child(div().flex_1().min_w_0().text_color(palette::text(cx)).child(text))).collect();
        let links = (!game.links.is_empty()).then(|| {
            let buttons: Vec<_> = game.links.iter().enumerate().map(|(i, (name, url))| {
                let url = url.clone();
                ui::Button::new(("game-link", i)).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(*name).child(Icon::new(Glyph::Open).size(ui::ICON_SM)).on_click(cx.listener(move |this, _, window, cx| this.open_link_button(url.clone(), window, cx)))
            }).collect();
            block("Links", ui::row().flex_wrap().gap_2().children(buttons), cx)
        });
        let shots = (!game.screenshots.is_empty()).then(|| {
            let shots = game.screenshots.iter().take(SHOTS).map(|url| ui::media(url.clone(), ui::all(ui::RADIUS_SM)).w(px(SHOT)).h(px(SHOT * 9. / 16.)).object_fit(ObjectFit::Cover));
            block("Screenshots", ui::row().flex_wrap().gap_2().children(shots), cx)
        });
        let similar: Vec<GameInfo> = page.similar.iter().filter_map(|id| self.game(id)).take(SIMILAR).cloned().collect();
        let similar = (!similar.is_empty()).then(|| block("Similar Games", ui::row().items_start().gap_2().children(similar.iter().map(|g| self.cover_tile("game-similar", g, cx)).collect::<Vec<_>>()), cx));
        let content = ui::col().gap_5().pr_2().children(friends).children(about).child(ui::col().gap_2().children(facts)).children(links).children(shots).children(similar);
        ui::DialogContent::new().child(head).child(ui::ScrollArea::faded(div().id("game-profile-body").max_h(px(HEIGHT)).child(content), &scroll, ui::theme::popover(cx)))
    }

    // A cover that opens its game, the name in a tooltip.
    pub(crate) fn cover_tile(&self, key: &'static str, game: &GameInfo, cx: &mut Context<Self>) -> ui::Pressable {
        let (id, name) = (game.id.clone(), game.name.clone());
        ui::pressable(div().id(SharedString::from(format!("{key}-{id}"))), 0.97)
            .flex_none()
            .cursor_pointer()
            .child(game_cover(Some(game), SMALL_COVER, cx))
            .tooltip(ui::Tooltip::text(name.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.open_game_profile(id.clone(), name.clone(), cx)))
    }

    fn friends_playing(&self, id: &str, name: &str, cx: &gpui_kit::App) -> Vec<User> {
        let presences = self.presences.read(cx);
        let playing = |user: &User| presences.get(&user.id).is_some_and(|p| p.activities.iter().any(|a| a.kind == ActivityKind::Playing && (a.app_id.as_deref() == Some(id) || a.name.eq_ignore_ascii_case(name))));
        self.relationships.iter().filter(|r| r.kind == Relation::Friend && playing(&r.user)).map(|r| r.user.clone()).collect()
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_game_page(&mut self, game: GameInfo, similar: Vec<GameInfo>, cx: &mut Context<Self>) {
        let page = GamePage { id: game.id.clone(), name: game.name.clone(), similar: similar.iter().map(|g| g.id.clone()).collect(), state: Load::Ready };
        self.learn_games(similar.into_iter().chain([game]).collect());
        self.catalogue.open = Some(GameDialog::Page(page));
        self.redraw_overlays(cx);
    }
}

fn game_head(name: String, sub: Option<String>, cx: &mut Context<Waffle>) -> Div {
    let text = ui::col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(name))
        .children(sub.map(|s| div().text_color(palette::muted(cx)).child(s)));
    let close = ui::Button::close("game-close").on_click(cx.listener(|this, _, _, cx| {
        this.close_game_dialog();
        this.redraw_overlays(cx);
    }));
    ui::row().flex_1().min_w_0().items_start().gap_3().child(text).child(close)
}

fn block(title: &'static str, content: impl IntoElement, cx: &gpui_kit::App) -> Div {
    ui::col().gap_2().child(div().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(title)).child(content)
}

// A game's cover, its icon over a plain tile when it has none, or a controller.
pub(crate) fn game_cover(game: Option<&GameInfo>, width: f32, cx: &gpui_kit::App) -> Div {
    let tile = ui::row().flex_none().w(px(width)).h(px(width * TALL)).justify_center().squircle(ui::RADIUS_SM).bg(palette::selected(cx)).text_color(palette::muted(cx));
    match game.map(|g| (&g.cover, &g.icon)) {
        Some((Some(url), _)) => tile.child(ui::media(url.clone(), ui::all(ui::RADIUS_SM)).size_full().object_fit(ObjectFit::Cover)),
        Some((None, Some(url))) => tile.child(ui::media(url.clone(), ui::all(ui::RADIUS_XS)).size(px(width / 2.)).object_fit(ObjectFit::Cover)),
        _ => tile.child(Icon::new(Glyph::Game).size(ui::ICON_XL)),
    }
}

// "Feb 24, 2017", "February 2017" or "2017", by how much of the day is known.
fn long_date(date: &str) -> String {
    if let Ok(day) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        return day.format("%b %-d, %Y").to_string();
    }
    match chrono::NaiveDate::parse_from_str(&format!("{date}-01"), "%Y-%m-%d") {
        Ok(month) => month.format("%B %Y").to_string(),
        Err(_) => date.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_say_what_is_known() {
        assert_eq!(super::long_date("2017-02-24"), "Feb 24, 2017");
        assert_eq!(super::long_date("2017-02"), "February 2017");
        assert_eq!(super::long_date("2017"), "2017");
    }
}
