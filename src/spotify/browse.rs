// Home and search: Spotify's greeting over what you were playing as tiles, then its shelves of albums, playlists
// and artists; a search's top result beside its songs, then artists, albums and playlists. A shelf shows the one
// row of cards its width has room for.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, component::Icon, div, prelude::*, px};

use super::{
    catalog::{Card, ItemKind, LibraryItem},
    model::PlayerState,
    nav::Page,
    player::{Loaded, SpotifyPlayer},
    row::Slot,
};
use crate::{mascot::Mood, ui::prelude::*};

// A card is at least this wide; a shelf fits as many as its width allows.
const CARD_MIN: f32 = 160.;
// The page's own padding either side (`px_6`) and the gap between cards (`gap_2`).
pub(super) const PAGE_PAD: f32 = 48.;
const CARD_GAP: f32 = 8.;
const TILE_ART: f32 = 48.;
const TILES: usize = 8;
const TILE_MIN: f32 = 240.;
// Songs a search shows beside its top result.
const FOUND_SONGS: usize = 4;
const TOP_ART: f32 = 92.;
const SHELF_SKELETONS: usize = 6;

impl SpotifyPlayer {
    pub(super) fn home_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.browse.home {
            Loaded::Loading => ui::col().gap_6().child(ui::Skeleton::new("spotify-home-greeting").h_8().w(gpui_kit::relative(0.3))).child(ui::Skeleton::tiles("spotify-home-loading", SHELF_SKELETONS, CARD_MIN)).into_any_element(),
            Loaded::Failed(_) => ui::Empty::new("spotify-home-failed", Mood::Idle, "Spotify didn't send your home", "Try again in a moment.", cx).py_8().into_any_element(),
            Loaded::Ready(home) => {
                let greeting = div().text_size(TEXT_HEADLINE).line_height(LINE_HEADLINE).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(palette::strong(cx)).child(home.greeting.clone());
                let shelves: Vec<_> = home.shelves.iter().enumerate().map(|(i, s)| self.shelf(&format!("home-{i}"), &s.title, &s.cards, cx)).collect();
                // lint-allow(unvirtualized-list): Spotify's home, a dozen shelves of ten cards at most.
                let pick_up = self.pick_up(cx).map(|tiles| ui::col().gap_3().child(heading("Pick up where you left off", cx)).child(tiles));
                ui::col().gap_8().child(greeting).children(pick_up).children(shelves).into_any_element()
            }
        };
        self.scrolled_page("spotify-home", body, cx)
    }

    // What you were playing lately, as tiles: the top of your library in its recent order.
    fn pick_up(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Loaded::Ready(items) = &self.library else { return None };
        let items: Vec<&LibraryItem> = items.iter().filter(|i| i.kind != ItemKind::Folder).take(TILES).collect();
        if items.is_empty() {
            return None;
        }
        let per_row = self.page_width().map_or(4, |w| (((w - PAGE_PAD + CARD_GAP) / (TILE_MIN + CARD_GAP)) as usize).clamp(1, 4));
        let rows = items.chunks(per_row).enumerate().map(|(r, chunk)| ui::row().gap_2().children(chunk.iter().map(|item| self.pick_up_tile(item, cx))).children((chunk.len()..per_row).map(move |i| div().id(SharedString::from(format!("spotify-tile-pad-{r}-{i}"))).flex_1())));
        Some(ui::col().gap_2().children(rows).into_any_element())
    }

    fn pick_up_tile(&self, item: &LibraryItem, cx: &mut Context<Self>) -> AnyElement {
        let art = match (&item.image, item.kind) {
            (_, ItemKind::Liked) | (None, _) => liked_art(TILE_ART),
            (Some(src), _) => ui::artwork(Some(SharedString::from(src.clone())), TILE_ART),
        };
        let page = page_of(&item.uri);
        let playing = self.is_playing_from(&item.uri);
        ui::Card::interactive(SharedString::from(format!("spotify-tile-{}", item.uri)), cx)
            .p_0()
            .gap_3()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(RADIUS_XS))
            .corner_shape(SQUIRCLE)
            .child(art)
            .child(ui::line(item.name.clone()).flex_1().text_size(TEXT_SM).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(if playing { palette::accent_ink(cx) } else { palette::strong(cx) }))
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
            .on_mouse_down(gpui_kit::MouseButton::Right, super::item_menu::right_click(&cx.entity().downgrade(), super::item_menu::Thing::of(item)))
            .into_any_element()
    }

    // A shelf: its title over one row of cards, as many as fit.
    pub(super) fn shelf(&self, id: &str, title: &str, cards: &[Card], cx: &mut Context<Self>) -> AnyElement {
        let fit = self.page_width().map_or(5, |w| (((w - PAGE_PAD + CARD_GAP) / (CARD_MIN + CARD_GAP)) as usize).max(2));
        let pads = fit.saturating_sub(cards.len());
        let cards: Vec<AnyElement> = cards.iter().take(fit).map(|c| self.card(id, c, cx)).collect();
        let title = div().text_size(TEXT_LG).line_height(LINE_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(title.to_owned());
        let id = id.to_owned();
        ui::col().gap_2().child(title).child(ui::row().gap_2().items_start().children(cards).children((0..pads).map(move |i| div().id(SharedString::from(format!("spotify-pad-{id}-{i}"))).flex_1()))).into_any_element()
    }

    // An album, playlist or artist: art (round for a person), its name and a line; play shows under the pointer.
    fn card(&self, shelf: &str, c: &Card, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("{shelf}-{}", c.uri);
        let group = SharedString::from(format!("spotify-card-{key}"));
        let art = ui::artwork(c.image.clone().map(SharedString::from), CARD_MIN).w_full().h_auto().aspect_ratio(1.).when(c.round, |a| a.rounded_full());
        let (uri, page) = (c.uri.clone(), page_of(&c.uri));
        let playing = self.is_playing_from(&c.uri) && self.state.as_ref().is_some_and(|s| s.playing);
        let play = ui::Button::new(SharedString::from(format!("spotify-card-play-{key}")))
            .round()
            .size(ui::ButtonSize::Icon)
            .icon(if playing { Glyph::Pause } else { Glyph::Play })
            .tooltip_text(if playing { "Pause".to_owned() } else { format!("Play {}", c.name) })
            .disabled(!self.can_control())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                match this.is_playing_from(&uri) {
                    true => this.toggle_play(cx),
                    false => this.play_context(uri.clone(), cx),
                }
            }));
        // lint-allow(custom-mark): ui::badged takes status marks sized to a face; this is a play key over cover art, shown under the pointer.
        let play = div().relative().child(art).child(div().absolute().bottom_2().right_2().when(!playing, |d| d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))).child(play));
        ui::Card::interactive(SharedString::from(format!("spotify-card-{key}")), cx)
            .flat()
            .stacked()
            .group(group)
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(play)
            .child(ui::line(c.name.clone()).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(palette::strong(cx)))
            .child(div().line_clamp(2).text_size(TEXT_DETAIL).text_color(palette::muted(cx)).child(c.subtitle.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
            .when_some(super::item_menu::Thing::from_uri(&c.uri, &c.name), |card, thing| card.on_mouse_down(gpui_kit::MouseButton::Right, super::item_menu::right_click(&cx.entity().downgrade(), thing)))
            .into_any_element()
    }

    pub(super) fn search_page(&mut self, state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.browse.found {
            Loaded::Loading => ui::Skeleton::cover_rows("spotify-search-loading", SHELF_SKELETONS, 40.).into_any_element(),
            Loaded::Failed(_) => ui::Empty::new("spotify-search-failed", Mood::Idle, "Spotify didn't answer that search", "Try again in a moment.", cx).py_8().into_any_element(),
            Loaded::Ready(f) if f.top.is_none() && f.tracks.is_empty() => {
                let q = match &self.browse.page {
                    Page::Search(q) => q.clone(),
                    _ => String::new(),
                };
                ui::Empty::new("spotify-search-none", Mood::Idle, format!("No results found for “{q}”"), "Please make sure your words are spelled correctly, or use fewer or different keywords.", cx).py_8().into_any_element()
            }
            Loaded::Ready(f) => {
                let f = f.clone();
                let top = f.top.as_ref().map(|c| self.top_result(c, cx));
                let columns = self.columns(false);
                let songs: Vec<_> = f.tracks.iter().take(FOUND_SONGS).enumerate().map(|(i, t)| self.track_row(Slot::Loose(i), t, None, columns, state, cx)).collect();
                let songs = (!songs.is_empty()).then(|| ui::col().flex_1().min_w_0().gap_2().child(heading("Songs", cx)).children(songs));
                let head = ui::row().gap_6().items_start().children(top).children(songs);
                let shelves = [("Artists", &f.artists), ("Albums", &f.albums), ("Playlists", &f.playlists)].into_iter().filter(|(_, c)| !c.is_empty()).map(|(t, c)| self.shelf(&format!("search-{t}"), t, c, cx)).collect::<Vec<_>>();
                ui::col().gap_8().child(head).children(shelves).into_any_element()
            }
        };
        self.scrolled_page("spotify-search", body, cx)
    }

    fn top_result(&self, c: &Card, cx: &mut Context<Self>) -> AnyElement {
        let art = ui::artwork(c.image.clone().map(SharedString::from), TOP_ART).when(c.round, |a| a.rounded_full());
        let page = page_of(&c.uri);
        let card = ui::Card::interactive("spotify-top-result", cx)
            .stacked()
            .gap_3()
            .p_5()
            .child(art)
            .child(ui::line(c.name.clone()).text_size(TEXT_HEADLINE).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(palette::strong(cx)))
            .child(ui::line(c.subtitle.clone()).text_size(TEXT_SM).text_color(palette::muted(cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
            .when_some(super::item_menu::Thing::from_uri(&c.uri, &c.name), |card, thing| card.on_mouse_down(gpui_kit::MouseButton::Right, super::item_menu::right_click(&cx.entity().downgrade(), thing)));
        ui::col().w(gpui_kit::relative(0.4)).flex_none().gap_2().child(heading("Top result", cx)).child(card).into_any_element()
    }

    // A page that isn't a list: its body scrolls in the page's scroller.
    pub(super) fn scrolled_page(&self, id: &'static str, body: AnyElement, _: &mut Context<Self>) -> AnyElement {
        let content = ui::col().id(id).overflow_y_scroll().track_scroll(&self.page_scroll).px_6().pt_4().pb_8().child(body);
        ui::ScrollArea::new(content, &self.page_scroll).flex_1().min_h_0().into_any_element()
    }
}

// Liked Songs' cover: a heart on a honey fill, never Spotify's own art.
pub(super) fn liked_art(size: f32) -> gpui_kit::Div {
    let fill = gpui_kit::linear_gradient(145., gpui_kit::linear_color_stop(palette::accent(), 0.), gpui_kit::linear_color_stop(palette::accent_press(), 1.));
    ui::row().size(px(size)).flex_none().justify_center().bg(fill).child(Icon::new(Glyph::Heart).size(px(size * 0.42)).text_color(palette::on_accent()))
}

pub(super) fn heading(text: &'static str, cx: &mut Context<SpotifyPlayer>) -> impl IntoElement {
    div().text_size(TEXT_LG).line_height(LINE_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(text)
}

// The page a card or library entry opens: an artist's, or the list.
pub(super) fn page_of(uri: &str) -> Page {
    match uri.split(':').nth(1) {
        Some("artist") => Page::Artist(uri.to_owned()),
        Some("page") => Page::Genre(uri.to_owned()),
        _ => Page::Listing(uri.to_owned()),
    }
}
