// The Board: the games someone puts on their profile, as widgets. On your own you add widgets and games, say why, and
// tag them; every change saves at once and comes back if Discord refuses it.
use std::time::Duration;

use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, SharedString, Subscription, Window,
    component::input::{InputEvent, InputState},
    div, prelude::*, px,
};

use super::{Ink, ProfileCard, full::full_section};
use crate::{
    Waffle,
    discord::{BoardGame, BoardKind, GameInfo, Profile, Shows, Widget},
    game_profile::game_cover,
    icons::Glyph,
    menu::{Entry, item, label, submenu},
    palette,
    ui::{self, OnPress as _, Icon},
};

const FAVORITE_COVER: f32 = 112.;
const ROW_COVER: f32 = 48.;
const PICK_COVER: f32 = 36.;
const PICK_ROW: f32 = 60.;
const PICK_LIST: f32 = 380.;
// Typing settles this long before a search goes out.
const SEARCH_AFTER: Duration = Duration::from_millis(300);
const COMMENT_MAX: usize = 140;

const SKILL: [(&str, &str); 4] = [("casual", "Casual"), ("intermediate", "Intermediate"), ("expert", "Expert"), ("obsessed", "Obsessed")];
const RATING: [(&str, &str); 4] = [("love_it", "Love it"), ("kind_of_love_it", "Kind of love it"), ("kind_of_hate_it", "Kind of hate it"), ("rage_quitting", "Rage quitting")];
const LOOKING: [(&str, &str); 5] = [("open_to_play", "Open to play"), ("looking_for_group", "Looking for group"), ("looking_for_tips", "Looking for tips"), ("open_to_teach", "Open to teach"), ("looking_to_discuss", "Looking to discuss")];

pub(crate) struct GamePicker {
    kind: BoardKind,
    search: Entity<InputState>,
    // Ids, best first; None while they load.
    found: Option<Vec<String>>,
    suggested: Vec<String>,
    failed: Option<SharedString>,
    // The search last sent; an answer to an older one is dropped.
    seq: u64,
    _sub: Subscription,
}

// Whether Waffle can draw a widget: games it holds, not another app's.
pub(super) fn drawn(widget: &Widget) -> bool {
    matches!(&widget.shows, Shows::Games(_, games) if !games.is_empty())
}

fn tag_name(tag: &str) -> Option<&'static str> {
    SKILL.iter().chain(&RATING).chain(&LOOKING).find(|(wire, _)| *wire == tag).map(|(_, name)| *name)
}

// A tag switched on or off; one of a radio group's replaces the others.
fn toggled(tags: &[String], tag: &str, group: &[(&str, &str)], single: bool) -> Vec<String> {
    let had = tags.iter().any(|t| t == tag);
    let mut out: Vec<String> = tags.iter().filter(|t| *t != tag && !(single && group.iter().any(|(wire, _)| wire == t))).cloned().collect();
    if !had {
        out.push(tag.to_owned());
    }
    out
}

fn games_of(widgets: &[Widget], kind: BoardKind) -> Option<&Vec<BoardGame>> {
    widgets.iter().find_map(|w| match &w.shows {
        Shows::Games(k, games) if *k == kind => Some(games),
        _ => None,
    })
}

// The board with one kind's games changed. A widget is made for its first game, and goes with its last.
fn changed(widgets: &[Widget], kind: BoardKind, change: impl FnOnce(&mut Vec<BoardGame>)) -> Vec<Widget> {
    let mut out = widgets.to_vec();
    if games_of(&out, kind).is_none() {
        out.push(Widget::games(kind, Vec::new()));
    }
    for widget in &mut out {
        if let Shows::Games(k, games) = &mut widget.shows
            && *k == kind
        {
            change(games);
            break;
        }
    }
    out.retain(|w| !matches!(&w.shows, Shows::Games(_, games) if games.is_empty()));
    out
}

fn with_game(widgets: &[Widget], kind: BoardKind, id: &str) -> Vec<Widget> {
    changed(widgets, kind, |games| {
        if games.iter().any(|g| g.id == id) {
            return;
        }
        if kind.most() == 1 {
            games.clear();
        }
        if games.len() < kind.most() {
            games.push(BoardGame { id: id.to_owned(), ..Default::default() });
        }
    })
}

impl Waffle {
    pub(super) fn want_board_games(&mut self, widgets: &[Widget], cx: &mut Context<Self>) {
        let ids: Vec<String> = widgets.iter().filter_map(|w| match &w.shows {
            Shows::Games(_, games) => Some(games.iter().map(|g| g.id.clone())),
            Shows::Other(_) => None,
        }).flatten().collect();
        self.want_games(ids, cx);
    }

    // The games on their Board as one row that opens it, or the icons Discord sent with the profile.
    pub(super) fn collection_row(&self, profile: &Profile, ink: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut ids: Vec<&str> = profile.widgets.iter().filter_map(|w| if let Shows::Games(_, games) = &w.shows { Some(games) } else { None }).flatten().map(|g| g.id.as_str()).collect();
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(*id));
        let icons: Vec<String> = ids.into_iter().filter_map(|id| self.game(id)?.icon.clone()).collect();
        let row = super::activity::game_collection(if icons.is_empty() { &profile.games } else { &icons }, ink)?;
        if !profile.widgets.iter().any(drawn) {
            return Some(row.into_any_element());
        }
        Some(row.id("full-profile-collection").cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
            if let Some(full) = this.profile_card.as_mut().and_then(|c| c.full.as_mut()) {
                *full = super::FullTab::Board;
                this.redraw_overlays(cx);
            }
        })).into_any_element())
    }

    pub(super) fn board_tab(&self, _card: &ProfileCard, profile: &Profile, mine: bool, ink: Ink, cx: &mut Context<Self>) -> Div {
        let missing: Vec<BoardKind> = BoardKind::ALL.into_iter().filter(|k| games_of(&profile.widgets, *k).is_none()).collect();
        let add = (mine && !missing.is_empty()).then(|| {
            ui::Button::new("board-add").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(Icon::new(Glyph::Plus).size(ui::ICON_SM)).child("Add Widget").on_press(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                let missing = missing.clone();
                this.open_live_menu(event.position(), move |_, _| missing.iter().map(|kind| {
                    let kind = *kind;
                    item(kind.title(), move |this, window, cx| this.pick_board_game(kind, window, cx)).entry()
                }).collect(), cx);
            }))
        });
        let widgets: Vec<AnyElement> = profile.widgets.iter().filter(|w| drawn(w)).filter_map(|w| match &w.shows {
            Shows::Games(kind, games) => Some(self.board_widget(*kind, games, mine, ink, cx)),
            Shows::Other(_) => None,
        }).collect();
        if widgets.is_empty() {
            let text = if mine { "Add games you love, play now or want to try, and they show here for anyone who opens your profile." } else { "No games added" };
            return ui::col().items_center().justify_center().py_8().gap_3().text_color(ink.muted).child(div().text_center().child(text)).children(add);
        }
        ui::col().gap_5().children(widgets).children(add.map(|b| ui::row().child(b)))
    }

    fn board_widget(&self, kind: BoardKind, games: &[BoardGame], mine: bool, ink: Ink, cx: &mut Context<Self>) -> AnyElement {
        let body = match kind {
            BoardKind::Favorite => ui::col().children(games.iter().map(|g| self.board_row(kind, g, FAVORITE_COVER, mine, ink, cx)).collect::<Vec<_>>()),
            BoardKind::Rotation => ui::col().gap_3().children(games.iter().map(|g| self.board_row(kind, g, ROW_COVER, mine, ink, cx)).collect::<Vec<_>>()),
            BoardKind::Wanted | BoardKind::Played => ui::row().items_start().flex_wrap().gap_2().children(games.iter().map(|g| self.board_cover(kind, g, mine, cx)).collect::<Vec<_>>()),
        };
        let actions = mine.then(|| {
            let add = (games.len() < kind.most()).then(|| board_button(format!("board-add-{}", kind.title()), Glyph::Plus, "Add Game", ink).on_click(cx.listener(move |this, _, window, cx| this.pick_board_game(kind, window, cx))));
            let remove = board_button(format!("board-remove-{}", kind.title()), Glyph::Trash, "Remove Widget", ink).on_click(cx.listener(move |this, _, _, cx| {
                this.confirm(format!("Remove {}?", kind.title()), format!("Are you sure you want to remove the {} widget? All data from this widget will be permanently deleted.", kind.title()), "Remove Widget", move |this, _, cx| this.change_board(|widgets| changed(widgets, kind, Vec::clear), cx), cx);
            }));
            ui::row().gap_1().children(add).child(remove)
        });
        let section = full_section(kind.title(), body, ink);
        div().relative().child(section).children(actions.map(|a| div().absolute().top_0().right_0().child(a))).into_any_element()
    }

    fn board_row(&self, kind: BoardKind, on: &BoardGame, width: f32, mine: bool, ink: Ink, cx: &mut Context<Self>) -> Div {
        let game = self.game(&on.id);
        let name = game.map_or_else(|| "Loading game".to_owned(), |g| g.name.clone());
        let tags: Vec<&'static str> = on.tags.iter().filter_map(|t| tag_name(t)).collect();
        let tags = (!tags.is_empty()).then(|| ui::row().flex_wrap().gap_1().children(tags.into_iter().map(|t| ui::pill(cx).bg(ink.tile).text_color(ink.text).child(t))));
        let words = ui::col()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(ui::line(name.clone()).font_weight(FontWeight::SEMIBOLD).text_color(ink.strong))
            .children(on.comment.clone().map(|c| div().text_size(ui::TEXT_SM).text_color(ink.text).child(c)))
            .children(tags);
        let (id, title) = (on.id.clone(), name);
        let cover = ui::pressable(div().id(SharedString::from(format!("board-cover-{}-{}", kind.title(), on.id))), 0.97).flex_none().cursor_pointer().child(game_cover(game, width, cx)).on_click(cx.listener(move |this, _, _, cx| this.open_game_profile(id.clone(), title.clone(), cx)));
        let more = mine.then(|| self.board_more(kind, on, ink, cx));
        ui::row().items_start().gap_3().child(cover).child(words).children(more)
    }

    fn board_cover(&self, kind: BoardKind, on: &BoardGame, mine: bool, cx: &mut Context<Self>) -> AnyElement {
        let known = self.game(&on.id).cloned().unwrap_or_else(|| GameInfo { id: on.id.clone(), name: "Loading game".into(), ..Default::default() });
        let tile = self.cover_tile(kind.title(), &known, cx);
        if !mine {
            return tile.into_any_element();
        }
        let id = on.id.clone();
        tile.on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
            let id = id.clone();
            this.open_live_menu(event.position, move |this, _| this.board_menu(kind, &id), cx);
        })).into_any_element()
    }

    fn board_more(&self, kind: BoardKind, on: &BoardGame, ink: Ink, cx: &mut Context<Self>) -> ui::Button {
        let id = on.id.clone();
        board_button(format!("board-more-{}-{}", kind.title(), on.id), Glyph::More, "More", ink).on_press(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
            let id = id.clone();
            this.open_live_menu(event.position(), move |this, _| this.board_menu(kind, &id), cx);
        }))
    }

    // Read again on every redraw, so a tag's tick follows the click.
    fn board_menu(&self, kind: BoardKind, id: &str) -> Vec<Entry> {
        let Some(on) = self.my_board().and_then(|w| games_of(&w, kind).and_then(|g| g.iter().find(|g| g.id == id).cloned())) else { return Vec::new() };
        let mut out = Vec::new();
        if matches!(kind, BoardKind::Favorite | BoardKind::Rotation) {
            let (current, target) = (on.comment.clone().unwrap_or_default(), on.id.clone());
            let title = if current.is_empty() { "Add a comment" } else { "Edit Comment" };
            out.push(item(title, move |this, window, cx| this.edit_board_comment(kind, target.clone(), &current, window, cx)).icon(Glyph::Pen).entry());
        }
        if kind == BoardKind::Rotation {
            let mut tags = Vec::new();
            for (name, group, single) in [("Skill level", &SKILL[..], true), ("Rating", &RATING[..], true), ("Looking for", &LOOKING[..], false)] {
                tags.push(label(name));
                for (wire, shown) in group {
                    let (wire, target) = (*wire, on.id.clone());
                    let on = on.tags.iter().any(|t| t == wire);
                    let row = item(*shown, move |this, _, cx| {
                        let target = target.clone();
                        this.change_board(move |widgets| changed(widgets, kind, |games| {
                            if let Some(game) = games.iter_mut().find(|g| g.id == target) {
                                game.tags = toggled(&game.tags, wire, group, single);
                            }
                        }), cx);
                    });
                    tags.push(if single { row.radio(on) } else { row.checked(on) }.entry());
                }
            }
            out.push(submenu("Tags", tags).icon(Glyph::Tag).entry());
        }
        let target = on.id;
        out.push(item("Remove Game", move |this, _, cx| {
            let target = target.clone();
            this.change_board(move |widgets| changed(widgets, kind, |games| games.retain(|g| g.id != target)), cx);
        }).icon(Glyph::Trash).danger().entry());
        out
    }

    fn edit_board_comment(&mut self, kind: BoardKind, id: String, current: &str, window: &mut Window, cx: &mut Context<Self>) {
        let body = if kind == BoardKind::Favorite { "Let people know why this is your favorite game" } else { "" };
        self.prompt("Add a Comment (Optional)", body, current, "Save", move |this, text, _, cx| {
            let text: String = text.trim().chars().take(COMMENT_MAX).collect();
            let id = id.clone();
            this.change_board(move |widgets| changed(widgets, kind, |games| {
                if let Some(game) = games.iter_mut().find(|g| g.id == id) {
                    game.comment = Some(text).filter(|t| !t.is_empty());
                }
            }), cx);
        }, window, cx);
    }

    fn my_board(&self) -> Option<Vec<Widget>> {
        let card = self.profile_card.as_ref().filter(|c| c.user.id == self.my_id())?;
        card.profile.as_ref().map(|p| p.widgets.clone())
    }

    fn put_board(&mut self, widgets: &[Widget], cx: &mut Context<Self>) {
        let me = self.my_id().to_owned();
        if let Some(profile) = self.profile_card.as_mut().filter(|c| c.user.id == me).and_then(|c| c.profile.as_mut()) {
            profile.widgets = widgets.to_vec();
        }
        let mine = format!("{me}-");
        self.profiles.edit(|key| key.starts_with(&mine), |profile| profile.widgets = widgets.to_vec());
        self.redraw_overlays(cx);
    }

    // A refusal puts back what was there, unless something newer changed it meanwhile.
    fn change_board(&mut self, change: impl FnOnce(&[Widget]) -> Vec<Widget>, cx: &mut Context<Self>) {
        let (Some(client), Some(before)) = (self.client.clone(), self.my_board()) else { return };
        let after = change(&before);
        if after == before {
            return;
        }
        self.put_board(&after, cx);
        self.want_board_games(&after, cx);
        cx.spawn(async move |this, cx| {
            let saved = client.save_widgets(&after).await;
            this.update(cx, |this, cx| {
                let current = this.my_board().is_none_or(|now| now == after);
                match saved {
                    Ok(saved) if current && !saved.is_empty() => this.put_board(&saved, cx),
                    Ok(_) => {}
                    Err(error) => {
                        if current {
                            this.put_board(&before, cx);
                        }
                        this.show_failure(error, cx);
                    }
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    fn pick_board_game(&mut self, kind: BoardKind, window: &mut Window, cx: &mut Context<Self>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search for a game..."));
        search.update(cx, |state, cx| state.focus(window, cx));
        let sub = cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = search.read(cx).value().trim().to_owned();
                this.find_board_games(text, cx);
            }
        });
        self.show_game_picker(GamePicker { kind, search, found: None, suggested: Vec::new(), failed: None, seq: 0, _sub: sub }, cx);
        self.find_board_games(String::new(), cx);
    }

    // What they typed, or with nothing typed the games Discord suggests.
    fn find_board_games(&mut self, text: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let Some(picker) = self.game_picker_mut() else { return };
        picker.seq += 1;
        let (seq, kind) = (picker.seq, picker.kind);
        picker.failed = None;
        if text.is_empty() && !picker.suggested.is_empty() {
            picker.found = Some(picker.suggested.clone());
            return self.redraw_overlays(cx);
        }
        picker.found = None;
        let Some(client) = client else { return };
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let found = if text.is_empty() {
                match client.suggested_games().await {
                    Ok((played, wanted)) => {
                        let ids = if kind == BoardKind::Wanted { wanted } else { played };
                        client.games(&ids).await
                    }
                    Err(error) => Err(error),
                }
            } else {
                cx.background_executor().timer(SEARCH_AFTER).await;
                let stale = this.update(cx, |this, _| this.game_picker().is_none_or(|p| p.seq != seq)).unwrap_or(true);
                if stale {
                    return;
                }
                client.find_games(&text).await
            };
            this.update(cx, |this, cx| {
                if this.game_picker().is_none_or(|p| p.seq != seq) {
                    return;
                }
                let (ids, failed) = match found {
                    Ok(games) => {
                        let ids: Vec<String> = games.iter().map(|g| g.id.clone()).collect();
                        this.learn_games(games);
                        (ids, None)
                    }
                    Err(error) => (Vec::new(), Some(SharedString::from(error))),
                };
                if let Some(picker) = this.game_picker_mut() {
                    if text.is_empty() {
                        picker.suggested = ids.clone();
                    }
                    picker.found = Some(ids);
                    picker.failed = failed;
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    pub(crate) fn game_picker_body(&self, picker: &GamePicker, cx: &mut Context<Self>) -> Div {
        let kind = picker.kind;
        let typed = !picker.search.read(cx).value().trim().is_empty();
        let close = ui::Button::close("game-picker-close").on_click(cx.listener(|this, _, _, cx| {
            this.close_game_dialog();
            this.redraw_overlays(cx);
        }));
        let head = ui::row().gap_3().child(div().flex_1().min_w_0().text_size(ui::TEXT_LG).line_height(ui::LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(kind.title())).child(close);
        let field = ui::InputGroup::search("game-picker-search", &picker.search, cx);
        let on_board: Vec<String> = self.my_board().and_then(|w| games_of(&w, kind).map(|g| g.iter().map(|g| g.id.clone()).collect())).unwrap_or_default();
        let list = match (&picker.found, &picker.failed) {
            (_, Some(error)) => {
                let search = picker.search.clone();
                ui::Alert::load_failed("Couldn't load games", error.clone(), cx).child(ui::Button::retry("game-picker-retry").on_click(cx.listener(move |this, _, _, cx| {
                    let text = search.read(cx).value().trim().to_owned();
                    this.find_board_games(text, cx);
                }))).into_any_element()
            }
            (None, None) => ui::row().h(px(PICK_ROW)).justify_center().child(ui::Spinner::new("game-picker-wait", palette::faint(cx), 16.)).into_any_element(),
            (Some(found), None) if found.is_empty() => ui::row().h(px(PICK_ROW)).justify_center().text_color(palette::muted(cx)).child(if typed { "No games match your search" } else { "Search for a game to add it" }).into_any_element(),
            (Some(found), None) => {
                let rows: Vec<GameInfo> = found.iter().filter_map(|id| self.game(id).cloned()).collect();
                let count = rows.len();
                let list = gpui_kit::uniform_list("game-picker-list", count, cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                    range.filter_map(|i| rows.get(i)).map(|game| {
                        let (id, added) = (game.id.clone(), on_board.contains(&game.id));
                        let sub = [game.released.as_ref().and_then(|d| d.split('-').next()).map(str::to_owned), game.genres.first().map(|g| (*g).to_owned())].into_iter().flatten().collect::<Vec<_>>().join(" \u{2022} ");
                        let row = ui::Item::new(SharedString::from(format!("game-pick-{}", game.id)), game.name.clone(), cx).height(ui::RowHeight::Exact(PICK_ROW)).lead(game_cover(Some(game), PICK_COVER, cx)).subtitle(sub);
                        if added {
                            return row.trailing(Icon::new(Glyph::Checkmark).size(ui::ICON_MD)).into_any_element();
                        }
                        row.on_click(cx.listener(move |this, _, _, cx| {
                            this.close_game_dialog();
                            let id = id.clone();
                            this.change_board(move |widgets| with_game(widgets, kind, &id), cx);
                            this.redraw_overlays(cx);
                        })).into_any_element()
                    }).collect::<Vec<_>>()
                }));
                list.h(px((count as f32 * PICK_ROW).min(PICK_LIST))).scroll_fade(ui::SCROLL_FADE).into_any_element()
            }
        };
        let suggested = (!typed && picker.found.as_ref().is_some_and(|f| !f.is_empty())).then(|| div().text_size(ui::TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(palette::muted(cx)).child("Suggested for you"));
        ui::DialogContent::new().child(head).child(field).children(suggested).child(list)
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_board(&mut self, games: Vec<GameInfo>, widgets: &[Widget], cx: &mut Context<Self>) {
        self.learn_games(games);
        self.put_board(widgets, cx);
    }
}

fn board_button(id: String, glyph: Glyph, tip: &'static str, ink: Ink) -> ui::Button {
    ui::Button::new(SharedString::from(id)).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).scope(ui::ButtonScope::Themed { rest: gpui_kit::transparent_black(), hover: ink.tile, ink: ink.muted, ink_hover: ink.strong }).icon(glyph).tooltip_text(tip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_changes_one_widget_and_keeps_the_rest() {
        let other = Widget { id: Some("9".into()), shows: Shows::Other("{}".into()) };
        let one = with_game(std::slice::from_ref(&other), BoardKind::Favorite, "1");
        assert_eq!((one.len(), games_of(&one, BoardKind::Favorite).map(Vec::len)), (2, Some(1)));
        // One favourite at a time: a second takes its place.
        let two = with_game(&one, BoardKind::Favorite, "2");
        assert_eq!(games_of(&two, BoardKind::Favorite).map(|g| g[0].id.as_str()), Some("2"));
        assert_eq!(changed(&two, BoardKind::Favorite, Vec::clear), vec![other]);
    }

    #[test]
    fn a_full_widget_takes_no_more() {
        let full = (0..9).fold(Vec::new(), |w, i| with_game(&w, BoardKind::Rotation, &i.to_string()));
        assert_eq!(games_of(&full, BoardKind::Rotation).map(Vec::len), Some(BoardKind::Rotation.most()));
        assert_eq!(with_game(&full, BoardKind::Rotation, "0"), full);
    }

    #[test]
    fn one_skill_at_a_time() {
        let tags = vec!["casual".to_owned(), "love_it".to_owned()];
        assert_eq!(toggled(&tags, "expert", &SKILL, true), ["love_it", "expert"]);
        assert_eq!(toggled(&tags, "casual", &SKILL, true), ["love_it"]);
        assert_eq!(toggled(&tags, "open_to_play", &LOOKING, false).len(), 3);
        assert_eq!(tag_name("noob"), None);
    }
}
