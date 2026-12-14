// Browse all, behind the button beside the search: Spotify's genres and moods as coloured tiles, each opening its
// own page of shelves under a band of its colour, with the narrower genres inside it after.
use gpui_kit::{AnyElement, Context, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};

use super::{
    catalog::{self, Genre},
    nav::Page,
    player::{Loaded, SpotifyPlayer, loaded},
};
use crate::{mascot::Mood, ui::prelude::*};

const TILE_MIN: f32 = 200.;
const TILE_HEIGHT: f32 = 120.;
const TILE_ART: f32 = 80.;
const SKELETONS: usize = 12;

impl SpotifyPlayer {
    pub(super) fn load_genres(&mut self, cx: &mut Context<Self>) {
        if matches!(self.browse.genres, Loaded::Ready(_)) {
            return;
        }
        self.browse.genres = Loaded::Loading;
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let genres = api.browse(async move |link| catalog::browse_all(&link).await).await;
            this.update(cx, |this, cx| {
                this.browse.genres = loaded(genres);
                cx.notify();
            })
            .ok();
        });
    }

    pub(super) fn load_genre(&mut self, uri: String, cx: &mut Context<Self>) {
        self.browse.genre = self.browse.seen.genres.cached(&uri).map_or(Loaded::Loading, Loaded::Ready);
        if !self.browse.seen.genres.should_fetch(&uri) {
            return cx.notify();
        }
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let page = api.browse({
                let uri = uri.clone();
                async move |link| catalog::genre(&link, &uri).await
            })
            .await;
            this.update(cx, |this, cx| {
                match &page {
                    Ok(p) => this.browse.seen.genres.store(&uri, p.clone()),
                    Err(_) => this.browse.seen.genres.failed(&uri),
                }
                if this.browse.page != Page::Genre(uri.clone()) {
                    return;
                }
                match page {
                    Ok(p) => this.browse.genre = Loaded::Ready(p),
                    Err(_) if matches!(this.browse.genre, Loaded::Ready(_)) => {}
                    Err(why) => this.browse.genre = Loaded::Failed(why),
                }
                cx.notify();
            })
            .ok();
        });
    }

    pub(super) fn browse_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.browse.genres {
            Loaded::Loading => ui::Skeleton::tiles("spotify-browse-loading", SKELETONS, TILE_MIN).into_any_element(),
            Loaded::Failed(_) => ui::Empty::new("spotify-browse-failed", Mood::Idle, "Spotify didn't send Browse all", "Try again in a moment.", cx).py_8().into_any_element(),
            Loaded::Ready(genres) => {
                let genres = genres.clone();
                ui::col().gap_4().child(super::browse::heading("Browse all", cx)).child(self.genre_grid("browse", &genres, cx)).into_any_element()
            }
        };
        self.scrolled_page("spotify-browse", body, cx)
    }

    pub(super) fn genre_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let page = match &self.browse.genre {
            Loaded::Loading => return self.scrolled_page("spotify-genre", ui::Skeleton::tiles("spotify-genre-loading", SKELETONS, TILE_MIN).into_any_element(), cx),
            Loaded::Failed(_) => return ui::Empty::new("spotify-genre-failed", Mood::Idle, "Spotify didn't send this page", "Try again in a moment.", cx).py_8().into_any_element(),
            Loaded::Ready(page) => page.clone(),
        };
        let title = div().text_size(TEXT_DISPLAY).line_height(LINE_DISPLAY).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(palette::strong(cx)).child(page.title.clone());
        let shelves: Vec<AnyElement> = page.shelves.iter().enumerate().map(|(i, s)| self.shelf(&format!("genre-{i}"), &s.title, &s.cards, cx)).collect();
        let more = (!page.genres.is_empty()).then(|| ui::col().gap_4().child(super::browse::heading("Browse all", cx)).child(self.genre_grid("genre", &page.genres, cx)));
        let body = ui::col().gap_8().pt_8().child(title).children(shelves).children(more);
        self.scrolled_page("spotify-genre", body.into_any_element(), cx)
    }

    // The open genre's colour, for the band across the top of its page.
    pub(super) fn genre_tint(&self) -> Option<Hsla> {
        match (&self.browse.page, &self.browse.genre) {
            (Page::Genre(_), Loaded::Ready(page)) => page.color.as_deref().and_then(hex),
            _ => None,
        }
    }

    // As many tiles to a row as fit at their smallest, the last row padded so tiles keep one width.
    fn genre_grid(&self, id: &str, genres: &[Genre], cx: &mut Context<Self>) -> AnyElement {
        let gap = 16.;
        let per_row = self.page_width().map_or(4, |w| (((w - super::browse::PAGE_PAD + gap) / (TILE_MIN + gap)) as usize).max(2));
        let rows = genres.chunks(per_row).enumerate().map(|(r, chunk)| {
            let pads = (chunk.len()..per_row).map(move |i| div().id(SharedString::from(format!("spotify-{id}-pad-{r}-{i}"))).flex_1());
            ui::row().gap_4().children(chunk.iter().map(|g| self.genre_tile(id, g, cx))).children(pads)
        });
        // lint-allow(unvirtualized-list): Spotify's genres, about seventy at most.
        ui::col().gap_4().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    fn genre_tile(&self, id: &str, g: &Genre, cx: &mut Context<Self>) -> AnyElement {
        let fill = g.color.as_deref().and_then(hex).unwrap_or_else(|| palette::selected(cx));
        let page = Page::Genre(g.uri.clone());
        let art = g.image.clone().map(|src| ui::artwork(Some(SharedString::from(src)), TILE_ART).absolute().right_neg_4().bottom_neg_2().shadow_md());
        // Spotify's layout: the name wraps across the top left, over the art tucked into the bottom right corner.
        let title = div().absolute().top_0().left_0().right_0().p_4().text_size(TEXT_LG).line_height(LINE_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(gpui_kit::white()).child(g.title.clone());
        ui::Card::interactive(SharedString::from(format!("spotify-{id}-tile-{}", g.uri)), cx)
            .p_0()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(TILE_HEIGHT))
            .overflow_hidden()
            .bg(fill)
            .children(art)
            .child(title)
            .on_click(cx.listener(move |this, _, _, cx| this.go(page.clone(), cx)))
            .into_any_element()
    }
}

// A colour Spotify sends as `#rrggbb`.
fn hex(text: &str) -> Option<Hsla> {
    gpui_kit::Rgba::try_from(text).ok().map(Hsla::from)
}
