// The GIF tab of the composer's picker: category tiles until you search or open Trending GIFs, then results.
use super::*;
use crate::{
    discord::{Gif, GifCategory},
    expression_favorites::{Favorite, FavoriteGif, gif_star},
};

use super::grid_nav::{GridCursor, grid_keys, reveal, step_columns};

// A category tile's height, and the fade that grounds its name over the picture.
const TILE_HEIGHT: f32 = 84.;
const TILE_FADE: f32 = 48.;
// Between tiles, and between the results in a column.
const GAP: f32 = 4.;

const FAVORITES: &str = "Favorites";
const FAVORITES_SHOWN: usize = 60;
const SUGGESTED: usize = 5;
// The tiles an empty Favorites shows.
const BLANK_FAVORITES: usize = 36;

#[derive(Default)]
pub(crate) struct GifPicker {
    // None while loading.
    pub(crate) results: Option<Result<Vec<Gif>, SharedString>>,
    // What `results` were searched for; typing goes ahead of them.
    pub(crate) searched: String,
    pub(crate) categories: Option<Result<Vec<GifCategory>, SharedString>>,
    // The Trending GIFs tile is open: results for an empty search.
    pub(crate) trending: bool,
    // The Favorites tile is open; the search then looks through those.
    pub(crate) favorites: bool,
    // Other searches to try, for the results shown.
    pub(crate) suggestions: Vec<String>, // lint-allow(unbounded-growth): five a search, replaced by the next
}

// What a cell of the GIF tab does when picked, and where it lies: its column, its top under the first row, its height.
struct GifCell {
    does: GifPick,
    column: usize,
    top: f32,
    height: f32,
}

enum GifPick {
    Favorites,
    Category(String),
    Send(String),
}

// Results in two columns, each going to the one that is shorter so far.
fn in_columns(gifs: &[Gif]) -> Vec<GifCell> {
    let (mut filled, mut tops) = ([0f32; 2], [0f32; 2]);
    let place = |gif: &Gif| {
        let height = column_width() * gif.height / gif.width.max(1.);
        let column = usize::from(filled[1] < filled[0]);
        let top = tops[column];
        filled[column] += height;
        tops[column] += height + GAP;
        GifCell { does: GifPick::Send(gif.url.clone()), column, top, height }
    };
    gifs.iter().map(place).collect()
}

impl Waffle {
    pub(crate) fn open_gifs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gif_picker = Some(GifPicker::default());
        self.picker_tab = crate::stickers::PickerTab::Gifs;
        self.gif_search.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.fetch_gif_categories(cx);
        self.load_favorites(cx);
    }

    pub(crate) fn on_gif_search(&mut self, state: &Entity<SearchState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        let InputEvent::Change = event else { return };
        let query = state.read(cx).value().to_string();
        // Waits for a pause in typing, then searches if the text is still the same.
        let input = state.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            this.update(cx, |this, cx| {
                if input.read(cx).value() == query.as_str() {
                    this.search_gifs(query, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot debounce that ends after its timer fires, holding a WeakEntity
    }

    // An empty query goes back to the categories; anything else searches.
    fn search_gifs(&mut self, query: String, cx: &mut Context<Self>) {
        let query = query.trim().to_owned();
        let Some(picker) = self.gif_picker.as_mut() else { return };
        if picker.favorites {
            return self.redraw_overlays(cx);
        }
        picker.results = None;
        picker.trending = false;
        if query.is_empty() {
            return self.redraw_overlays(cx);
        }
        self.fetch_gifs(query, cx);
    }

    fn open_trending_gifs(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.gif_picker.as_mut() else { return };
        picker.results = None;
        picker.trending = true;
        self.fetch_gifs(String::new(), cx);
    }

    // A category tile: its name fills the search and runs it.
    fn open_gif_category(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if name == crate::discord::TRENDING {
            return self.open_trending_gifs(cx);
        }
        self.gif_search.update(cx, |state, cx| {
            state.set_value(name, window, cx);
            state.focus(window, cx);
        });
        self.search_gifs(name.to_owned(), cx);
    }

    fn open_favorite_gifs(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self.gif_picker.as_mut() else { return };
        picker.favorites = true;
        self.redraw_overlays(cx);
    }

    // The results shown aren't for what the search field says now.
    fn gifs_behind(&self, cx: &App) -> bool {
        self.gif_picker.as_ref().is_some_and(|p| !p.favorites && p.searched != self.gif_search.read(cx).value().trim())
    }

    // Back from Trending GIFs, Favorites or a search to the categories.
    fn close_gif_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.gif_picker.as_mut() else { return };
        (picker.trending, picker.favorites, picker.results) = (false, false, None);
        self.gif_search.update(cx, |state, cx| state.set_value("", window, cx));
        self.redraw_overlays(cx);
    }

    fn fetch_gifs(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.gifs(&query).await;
            let suggestions = if query.is_empty() { Vec::new() } else { client.gif_suggestions(&query).await.unwrap_or_default() };
            this.update(cx, |this, cx| {
                // A search that was cleared or replaced while this was in flight no longer applies.
                let current = this.gif_search.read(cx).value().trim().to_owned();
                if let Some(picker) = this.gif_picker.as_mut().filter(|p| current == query && (p.trending || !query.is_empty())) {
                    picker.results = Some(result.map_err(Into::into));
                    picker.searched = query;
                    picker.suggestions = suggestions;
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot search that ends when the request returns, holding a WeakEntity
    }

    fn fetch_gif_categories(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.gif_categories().await;
            this.update(cx, |this, cx| {
                if let Some(picker) = this.gif_picker.as_mut() {
                    picker.categories = Some(result.map_err(Into::into));
                }
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    pub(super) fn gif_tab(&self, picker: &GifPicker, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let query = self.gif_search.read(cx).value().trim().to_owned();
        let searching = !query.is_empty();
        let cells = self.gif_cells(picker, &query);
        // Another list starts with nothing picked.
        let cursor = window.use_keyed_state(SharedString::from(format!("gif-cursor-{}-{}-{query}", picker.favorites, picker.trending)), cx, |_, _| GridCursor::default());
        let picked = cursor.update(cx, |cursor, _| cursor.settle("", &[cells.len()])).map(|(_, cell)| cell);
        let scroll = window.use_keyed_state("gif-scroll-at", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let body = match (&picker.results, picker.trending || searching) {
            _ if picker.favorites => self.favorite_gifs_view(picked, window, cx),
            (_, false) => self.gif_categories_view(picker.categories.as_ref(), picked, window, cx),
            (None, true) => div().p_4().child(ui::Skeleton::tiles("gif-wait", 8, column_width() - 16.)).into_any_element(),
            (Some(Err(error)), true) => {
                let retry = ui::Button::retry("gifs-retry").on_click(cx.listener(|this, _, _, cx| {
                    let query = this.gif_search.read(cx).value().trim().to_owned();
                    if let Some(picker) = this.gif_picker.as_mut() {
                        picker.results = None;
                    }
                    this.fetch_gifs(query, cx);
                }));
                ui::Alert::load_failed("Couldn't load GIFs", error.clone(), cx).child(retry).into_any_element()
            }
            (Some(Ok(gifs)), true) if gifs.is_empty() => {
                let line = "Nothing matched your search and we couldn't find any related terms. Keep trying for that perfect GIF.";
                match picker.suggestions.is_empty() {
                    true => gif_note(line, cx),
                    false => ui::col().child(gif_note("No GIFs match your search.", cx)).child(gif_suggestions(&picker.suggestions, cx)).into_any_element(),
                }
            }
            (Some(Ok(gifs)), true) => {
                let more = (!picker.suggestions.is_empty()).then(|| {
                    ui::col().child(gif_note("Your perfect GIF is in another castle. Try the suggested keywords below!", cx)).child(gif_suggestions(&picker.suggestions, cx))
                });
                ui::col().child(self.gif_results(gifs, picked, window, cx)).children(more).into_any_element()
            }
        };
        let title = match (picker.favorites, picker.trending) {
            (true, _) => Some(FAVORITES),
            (_, true) => Some(crate::discord::TRENDING),
            _ => None,
        };
        let back = title.map(|title| {
            ui::row().gap_1().pb_1p5().child(self.gif_back(cx)).child(ui::section_label(title, ui::Heading::Strong, cx))
        });
        // The grid is the scrolled column's last child, under Back when that shows.
        let grid = usize::from(back.is_some());
        let content = ui::col()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(ui::row().p_2p5().gap_1().children((back.is_none() && searching).then(|| self.gif_back(cx))).child(div().flex_1().min_w_0().child(ui::InputGroup::search("gif-search", &self.gif_search, cx))))
            .child(ui::ScrollArea::new(div().id("gif-scroll").flex_1().px_2().pb_2().children(back).child(body), &scroll).flex_1().min_h_0());
        vec![grid_keys(content, gif_keys(cells, grid, cursor, scroll), cx).into_any_element()]
    }

    fn gif_back(&self, cx: &mut Context<Self>) -> ui::Button {
        ui::Button::new("gif-back").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::ArrowLeft).tooltip_text("Back").on_click(cx.listener(|this, _, window, cx| this.close_gif_results(window, cx)))
    }

    // The tab's cells as drawn; none while loading, or where there's nothing.
    fn gif_cells(&self, picker: &GifPicker, query: &str) -> Vec<GifCell> {
        if picker.favorites {
            let gifs = self.favorite_gifs(query);
            return in_columns(&gifs[..gifs.len().min(FAVORITES_SHOWN)]);
        }
        if picker.trending || !query.is_empty() {
            return picker.results.as_ref().and_then(|r| r.as_ref().ok()).map(|gifs| in_columns(gifs)).unwrap_or_default();
        }
        let Some(Ok(categories)) = &picker.categories else { return Vec::new() };
        let does = std::iter::once(GifPick::Favorites).chain(categories.iter().map(|c| GifPick::Category(c.name.clone())));
        does.enumerate().map(|(i, does)| GifCell { does, column: i % 2, top: (i / 2) as f32 * (TILE_HEIGHT + GAP), height: TILE_HEIGHT }).collect()
    }

    fn gif_categories_view(&self, categories: Option<&Result<Vec<GifCategory>, SharedString>>, picked: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match categories {
            None => div().p_2().child(ui::Skeleton::tiles("gif-categories-wait", 6, TILE_HEIGHT)).into_any_element(),
            Some(Err(error)) => {
                let retry = ui::Button::retry("gif-categories-retry").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(picker) = this.gif_picker.as_mut() {
                        picker.categories = None;
                    }
                    this.redraw_overlays(cx);
                    this.fetch_gif_categories(cx);
                }));
                ui::Alert::load_failed("Couldn't load GIF categories", error.clone(), cx).child(retry).into_any_element()
            }
            Some(Ok(categories)) => ui::row().items_stretch().flex_wrap().gap(px(GAP)).child(self.favorites_tile(picked == Some(0), window, cx)).children(categories.iter().enumerate().map(|(i, category)| category_tile(i, category, picked == Some(i + 1), window, cx))).into_any_element(),
        }
    }

    fn gif_results(&self, gifs: &[Gif], picked: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut columns: [Vec<AnyElement>; 2] = Default::default();
        for (i, (g, cell)) in gifs.iter().zip(in_columns(gifs)).enumerate() {
            columns[cell.column].push(self.gif_cell(i, g, cell.height, picked == Some(i), window, cx));
        }
        ui::row().items_start().gap(px(GAP)).children(columns.map(|cells| ui::col().w(px(column_width())).flex_none().gap(px(GAP)).children(cells))).into_any_element()
    }

    fn gif_cell(&self, i: usize, g: &Gif, height: f32, picked: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (url, link) = (g.url.clone(), g.url.clone());
        let favorite = Favorite::Gif(FavoriteGif::new(&g.url, &g.preview, g.width, g.height));
        let on = self.is_favorite(&favorite);
        let menu_favorite = favorite.clone();
        let group: SharedString = format!("gif-cell-{i}").into();
        let this = cx.weak_entity();
        let star = gif_star(format!("gif-star-{i}"), &group, on, move |cx| {
            this.update(cx, |this, cx| this.toggle_favorite(favorite.clone(), cx)).ok();
        });
        ui::pressable(div().id(SharedString::from(format!("gif-{i}"))), 0.97)
            .group(group)
            .relative()
            .w(px(column_width()))
            .h(px(height))
            .squircle(RADIUS_MD)
            .overflow_hidden()
            .bg(cx.theme().background)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(gif_picture(format!("gif-clip-{}", g.url), &g.preview, height, window, cx))
            .child(star)
            .children(picked.then(|| ui::picked_edge(RADIUS_MD)))
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| {
                let link = link.clone();
                let copy = crate::menu::item("Copy Link", move |this, _, cx| {
                    this.copy_link(link.clone(), cx);
                });
                let entries = vec![this.favorite_entry(menu_favorite.clone()), copy.icon(Glyph::Link).entry()];
                this.open_menu(e.position, entries, cx);
            }))
            // Shift keeps the link in the draft instead of sending it, as Discord does.
            .on_click(cx.listener(move |this, _, window, cx| {
                if window.modifiers().shift {
                    this.insert_gif_link(&url, window, cx);
                } else {
                    this.send_gif(url.clone(), window, cx);
                }
            }))
            .into_any_element()
    }

    fn favorite_gifs_view(&self, picked: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.gif_search.read(cx).value();
        let gifs = self.favorite_gifs(query.trim());
        match gifs.is_empty() {
            true if query.trim().is_empty() => no_favorites(cx),
            true => gif_note("No favorite GIFs match your search.", cx),
            // The list is yours to grow to hundreds: the newest ones, and a search finds the rest.
            false => self.gif_results(&gifs[..gifs.len().min(FAVORITES_SHOWN)], picked, window, cx),
        }
    }

    // The first tile, pictured by your newest favorite.
    // lint-allow(custom-component): ui::pressable and ui::edge_fade, through `tile` at the end
    fn favorites_tile(&self, picked: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let preview = self.desk.favorites.gifs.first().map(|gif| gif_picture("gif-favorites-clip".into(), &gif.src, TILE_HEIGHT, window, cx));
        tile(SharedString::from("gif-favorites"), FAVORITES.into(), preview, picked, cx).on_click(cx.listener(|this, _, _, cx| this.open_favorite_gifs(cx))).into_any_element()
    }
}

// Where the first ones will go: rows of blank tiles, with a word further and further down.
fn no_favorites(cx: &App) -> AnyElement {
    let says = |i: usize| match i {
        0 => Some("Click the star in the corner of a gif to favorite it"),
        1 => Some("Favorites will show up here!"),
        2 => Some("So uhh… maybe go favorite some GIFs?"),
        18 => Some("Uh, go favorite them… please"),
        35 => Some("Why uh are you still here?"),
        _ => None,
    };
    let blank = |i: usize| {
        let star = (i == 0).then(|| ui::Icon::new(Glyph::Star).size(ui::ICON_SM).flex_none().text_color(palette::accent_ink(cx)));
        // lint-allow(custom-badge): ui::Card is a surface to act on and ui::Skeleton pulses; this blank tile holds a line of words
        ui::col().w(px(column_width())).h(px(TILE_HEIGHT)).flex_none().p_2().gap_1().items_center().justify_center().squircle(RADIUS_MD).bg(palette::surface(palette::Level::Raised, cx)).text_center().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).children(star).children(says(i))
    };
    ui::row().items_stretch().flex_wrap().gap(px(GAP)).children((0..BLANK_FAVORITES).map(blank)).into_any_element()
}

fn gif_note(line: &'static str, cx: &App) -> AnyElement {
    div().py_6().px_6().text_center().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(line).into_any_element()
}

// Up to five searches that may find more; a click runs one.
fn gif_suggestions(words: &[String], cx: &mut Context<Waffle>) -> impl IntoElement + use<> {
    ui::row().flex_wrap().justify_center().gap_1p5().pb_4().children(words.iter().take(SUGGESTED).enumerate().map(|(i, word)| {
        let term = word.clone();
        ui::Button::new(("gif-suggestion", i)).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(word.clone()).on_click(cx.listener(move |this, _, window, cx| this.open_gif_category(&term, window, cx)))
    }))
}

fn column_width() -> f32 {
    (PICKER_SIZE.0 - 28.) / 2.
}

// Two to a row: the category's picture, its name on a fade at the foot.
// lint-allow(custom-component): ui::pressable and ui::edge_fade, through `tile` at the end
fn category_tile(i: usize, category: &GifCategory, picked: bool, window: &mut Window, cx: &mut Context<Waffle>) -> AnyElement {
    let name = category.name.clone();
    tile(SharedString::from(format!("gif-category-{i}")), category.name.clone().into(), Some(gif_picture(format!("gif-category-clip-{i}"), &category.preview, TILE_HEIGHT, window, cx)), picked, cx).on_click(cx.listener(move |this, _, window, cx| this.open_gif_category(&name, window, cx))).into_any_element()
}

// A GIF filling a cell: favorites saved from Tenor and Klipy are kept as clips, the rest are pictures.
fn gif_picture(key: String, url: &str, height: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    match crate::gif::is_clip(url) {
        true => crate::gif::clip_tile(SharedString::from(key), url, gpui_kit::size(px(column_width()), px(height)), window, cx),
        false => img(url.to_owned()).size_full().object_fit(gpui_kit::ObjectFit::Cover).squircle(RADIUS_MD).into_any_element(),
    }
}

fn tile(id: SharedString, name: SharedString, preview: Option<AnyElement>, picked: bool, cx: &App) -> ui::Pressable {
    ui::pressable(div().id(id), 0.97)
        .relative()
        .w(px(column_width()))
        .h(px(TILE_HEIGHT))
        .squircle(RADIUS_MD)
        .overflow_hidden()
        .bg(palette::surface(palette::Level::Raised, cx))
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .children(preview)
        .child(ui::edge_fade(false, TILE_FADE, palette::media_scrim().opacity(0.8), 0.))
        .child(ui::row().absolute().left_2p5().bottom_2().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(gpui_kit::white()).child(ui::line(name)))
        .children(picked.then(|| ui::picked_edge(RADIUS_MD)))
}

// The arrows move the picked cell while the search field keeps the keyboard; Enter opens the tile or sends the GIF, and
// with Shift only its link goes in the draft. `grid`: the scrolled child the cells are in.
fn gif_keys(cells: Vec<GifCell>, grid: usize, cursor: Entity<GridCursor>, scroll: ScrollHandle) -> impl Fn(&mut Waffle, &str, bool, &mut Window, &mut Context<Waffle>) -> bool + 'static {
    let places: Vec<(usize, f32)> = cells.iter().map(|c| (c.column, c.top)).collect();
    move |this, key, shift, window, cx| {
        let at = cursor.read(cx).at().map(|(_, cell)| cell);
        if key == "enter" {
            let Some(cell) = at.and_then(|at| cells.get(at)) else { return false };
            match &cell.does {
                GifPick::Favorites => this.open_favorite_gifs(cx),
                GifPick::Category(name) => this.open_gif_category(name, window, cx),
                // Still the results of what was typed before.
                GifPick::Send(_) if this.gifs_behind(cx) => {}
                GifPick::Send(url) if shift => this.insert_gif_link(url, window, cx),
                GifPick::Send(url) => this.send_gif(url.clone(), window, cx),
            }
            return true;
        }
        let Some(to) = step_columns(&places, at, key) else { return false };
        if let Some(body) = scroll.bounds_for_item(grid) {
            let top = body.top() + px(cells[to].top);
            reveal(&scroll, top, top + px(cells[to].height));
        }
        if cursor.update(cx, |cursor, _| cursor.pick((0, to))) {
            this.redraw_overlays(cx);
        }
        true
    }
}
