// Where the client is and how it got there: home, a list (playlist, album, Liked Songs), an artist, a search or the
// lyrics, with back and forward as a browser keeps them. Each page loads what it shows when it opens, showing what it had
// last time meanwhile; a list loads
// its first page and then whichever pages scroll into view.
use std::{collections::HashMap, time::Duration};

use gpui_kit::{Context, ListAlignment, ListState, px};

use super::{
    Track,
    catalog::{self, Artist, Found, Home, LIKED, Lyrics},
    listing::{Listing, PAGE, Selection, Sort},
    player::{Loaded, SpotifyPlayer, loaded},
};
use crate::{
    query::Query,
    tiered::{Caps, Codec, Tiered},
};

// Rows the track list builds past what shows, so a fling doesn't reveal blank rows.
const OVERDRAW: f32 = 600.;
// Where back keeps pages; older ones fall off.
const HISTORY: usize = 50;
// Rows ahead of the shown window whose page loads with it.
const AHEAD: usize = 20;
// Songs whose heart is remembered; past it they're asked again.
const LIKED_KEPT: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    // A playlist, an album or Liked Songs, by its uri.
    Listing(String),
    Artist(String),
    Search(String),
    Lyrics,
    // Browse all's genre tiles, and one genre's page by its uri.
    Browse,
    Genre(String),
}

// What the open page shows, each kind loaded when its page opens.
pub struct Browse {
    pub page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    pub listing: Loaded<Listing>,
    pub artist: Loaded<Artist>,
    pub home: Loaded<Home>,
    pub found: Loaded<Found>,
    pub genres: Loaded<Vec<catalog::Genre>>,
    pub genre: Loaded<catalog::GenrePage>,
    // The lyrics of the track named, once asked for.
    pub lyrics: Option<(String, Loaded<Option<Lyrics>>)>,
    pub sort: Sort,
    pub find: String,
    pub selection: Selection,
    // The open list's rows: the hero, the actions and the header come first (`LEAD_ROWS`).
    pub rows: ListState,
    // Songs in Liked Songs (and lists, albums and artists in your library), by uri, as Spotify last said.
    pub liked: HashMap<String, bool>,
    // An artist's popular songs opened past five; the lyric line last scrolled to.
    pub more: bool,
    pub lyric_at: Option<usize>,
    // Scrolled away from the sung line by hand: the lyrics stop following it until Sync.
    pub lyrics_loose: bool,
    // Pages as Spotify last sent them, kept as the app keeps what it fetches from Discord (query.rs).
    pub seen: Seen,
}

pub struct Seen {
    pub home: Query<Home>,
    pub listings: Query<Listing>,
    pub artists: Query<Artist>,
    pub found: Query<Found>,
    pub genres: Query<catalog::GenrePage>,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            home: query("spotify-home", HOME_FRESH),
            listings: query("spotify-lists", PAGE_FRESH),
            artists: query("spotify-artists", PAGE_FRESH),
            found: query("spotify-search", SEARCH_FRESH),
            genres: query("spotify-genres", SEARCH_FRESH),
        }
    }
}

// How long a page counts as current before coming back to it asks Spotify again (it shows meanwhile).
const PAGE_FRESH: Duration = Duration::from_secs(60);
const SEARCH_FRESH: Duration = Duration::from_secs(10 * 60);
const HOME_FRESH: Duration = Duration::from_secs(10 * 60);
// A list keeps every song loaded, a few thousand rows of JSON for a long one, so the tiers are larger than query.rs's.
const SEEN_MEMORY: usize = 16 << 20;
const SEEN_DISK: u64 = 64 << 20;

pub fn query<V: Clone + serde::Serialize + serde::de::DeserializeOwned + Send + 'static>(name: &'static str, fresh_for: Duration) -> Query<V> {
    Query::from_tiers(Tiered::new(name, Caps { memory: SEEN_MEMORY, disk: SEEN_DISK, fresh_for }, Codec::json()))
}

// The list's own rows above its songs: the hero, the actions row and the column header.
pub const LEAD_ROWS: usize = 3;

impl Default for Browse {
    fn default() -> Self {
        Self {
            page: Page::Home,
            back: Vec::new(),
            forward: Vec::new(),
            listing: Loaded::Loading,
            artist: Loaded::Loading,
            home: Loaded::Loading,
            found: Loaded::Loading,
            genres: Loaded::Loading,
            genre: Loaded::Loading,
            lyrics: None,
            sort: Sort::default(),
            find: String::new(),
            selection: Selection::default(),
            rows: ListState::new(LEAD_ROWS, ListAlignment::Top, px(OVERDRAW)),
            liked: HashMap::new(),
            more: false,
            lyric_at: None,
            lyrics_loose: false,
            seen: Seen::default(),
        }
    }
}

impl Browse {
    // The open page, if it's still loading, from what the disk tier just handed its cache.
    pub fn landed_from_disk(&mut self) {
        match &self.page {
            Page::Home if matches!(self.home, Loaded::Loading) => self.home = self.seen.home.peek(HOME_KEY).map_or(Loaded::Loading, Loaded::Ready),
            Page::Listing(uri) if matches!(self.listing, Loaded::Loading) => self.listing = self.seen.listings.peek(uri).map_or(Loaded::Loading, |l| Loaded::Ready(l.restored())),
            Page::Artist(uri) if matches!(self.artist, Loaded::Loading) => self.artist = self.seen.artists.peek(uri).map_or(Loaded::Loading, Loaded::Ready),
            Page::Search(q) if matches!(self.found, Loaded::Loading) => self.found = self.seen.found.peek(q).map_or(Loaded::Loading, Loaded::Ready),
            Page::Genre(uri) if matches!(self.genre, Loaded::Loading) => self.genre = self.seen.genres.peek(uri).map_or(Loaded::Loading, Loaded::Ready),
            _ => {}
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    // The list's rows to show: its songs, sorted and narrowed, as indices into it.
    pub fn shown(&self) -> Vec<usize> {
        match &self.listing {
            Loaded::Ready(l) => super::listing::order(&l.rows, self.sort, &self.find),
            _ => Vec::new(),
        }
    }
}

impl SpotifyPlayer {
    // Opens `page`, keeping where you were for back.
    pub(super) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == self.browse.page {
            return;
        }
        let was = std::mem::replace(&mut self.browse.page, page);
        self.browse.back.push(was);
        if self.browse.back.len() > HISTORY {
            self.browse.back.remove(0);
        }
        self.browse.forward.clear();
        self.open_page(cx);
    }

    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.browse.back.pop() else { return };
        let was = std::mem::replace(&mut self.browse.page, page);
        self.browse.forward.push(was);
        self.open_page(cx);
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.browse.forward.pop() else { return };
        let was = std::mem::replace(&mut self.browse.page, page);
        self.browse.back.push(was);
        self.open_page(cx);
    }

    // Loads what the open page shows, from the top.
    pub(super) fn open_page(&mut self, cx: &mut Context<Self>) {
        self.page_scroll.set_offset(gpui_kit::Point::default());
        self.browse.selection.clear();
        (self.browse.more, self.browse.lyric_at, self.browse.lyrics_loose) = (false, None, false);
        self.menu = None;
        // The new page lights its own glow once its art loads; until then the last page's would show.
        self.glow = None;
        match self.browse.page.clone() {
            Page::Home => self.load_home(cx),
            Page::Listing(uri) => self.load_listing(uri, cx),
            Page::Artist(uri) => self.load_artist(uri, cx),
            Page::Search(q) => self.load_search(q, cx),
            Page::Lyrics => self.load_lyrics(cx),
            Page::Browse => self.load_genres(cx),
            Page::Genre(uri) => self.load_genre(uri, cx),
        }
        cx.notify();
    }

    fn load_home(&mut self, cx: &mut Context<Self>) {
        if let Some(home) = self.browse.seen.home.cached(HOME_KEY) {
            self.browse.home = Loaded::Ready(home);
        }
        if !self.browse.seen.home.should_fetch(HOME_KEY) {
            return;
        }
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let home = api.browse(async move |link| catalog::home(&link).await).await;
            this.update(cx, |this, cx| {
                match home {
                    Ok(home) => {
                        this.browse.seen.home.store(HOME_KEY, home.clone());
                        this.browse.home = Loaded::Ready(home);
                    }
                    Err(why) => {
                        this.browse.seen.home.failed(HOME_KEY);
                        if !matches!(this.browse.home, Loaded::Ready(_)) {
                            this.browse.home = Loaded::Failed(why);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        });
    }

    fn load_listing(&mut self, uri: String, cx: &mut Context<Self>) {
        self.browse.listing = self.browse.seen.listings.cached(&uri).map_or(Loaded::Loading, |l| Loaded::Ready(l.restored()));
        self.browse.sort = Sort::default();
        self.browse.find.clear();
        self.browse.rows.reset(LEAD_ROWS);
        self.listing_changed(cx);
        if !self.browse.seen.listings.should_fetch(&uri) {
            return self.listing_shown(cx);
        }
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let first = api.browse({
                let uri = uri.clone();
                async move |link| fetch(&link, &uri, 0).await
            })
            .await;
            this.update(cx, |this, cx| {
                let fresh = first.map(|(mut listing, tracks, total)| {
                    listing.requested.insert(0);
                    listing.fill(0, total, tracks);
                    listing
                });
                match &fresh {
                    Ok(l) => this.browse.seen.listings.store(&uri, l.clone()),
                    Err(_) => this.browse.seen.listings.failed(&uri),
                }
                if this.browse.page != Page::Listing(uri.clone()) {
                    return;
                }
                // A list shown from before keeps the pages it had, unless Spotify's answer differs from it.
                match (&mut this.browse.listing, fresh) {
                    (Loaded::Ready(shown), Ok(fresh)) if same_songs(shown, &fresh) => {
                        (shown.title, shown.description, shown.cover, shown.editable, shown.own) = (fresh.title, fresh.description, fresh.cover, fresh.editable, fresh.own);
                    }
                    (Loaded::Ready(_), Err(_)) => {}
                    (listing, fresh) => *listing = loaded(fresh),
                }
                this.listing_shown(cx);
            })
            .ok();
        });
    }

    // The list on screen changed: its rows, its glow and which of its songs you've liked.
    fn listing_shown(&mut self, cx: &mut Context<Self>) {
        self.listing_changed(cx);
        if let Loaded::Ready(l) = &self.browse.listing {
            let (art, uris) = (l.cover.clone(), l.loaded().filter_map(|t| t.uri.clone()).chain([l.uri.clone()]).collect());
            if let Some(art) = art {
                self.load_glow(art, cx);
            }
            self.check_liked(uris, cx);
        }
        cx.notify();
    }

    // The list's row count changed: the list view resizes to it.
    pub(super) fn listing_changed(&mut self, _: &mut Context<Self>) {
        let shown = self.browse.shown().len();
        // Your own playlist ends in a search for more to put in it.
        let fills = matches!(&self.browse.listing, Loaded::Ready(l) if l.own && shown > 0);
        let rows = LEAD_ROWS + shown.max(1) + usize::from(fills);
        if self.browse.rows.item_count() != rows {
            self.browse.rows.reset(rows);
        }
    }

    // Rows `from..to` of the shown list came into view: the pages under them (and a few ahead) load.
    pub(super) fn rows_in_view(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Loaded::Ready(listing) = &mut self.browse.listing else { return };
        let pages = listing.wanted(from, to + AHEAD);
        for page in pages {
            self.load_rows(page, cx);
        }
    }

    // Sorting or finding needs the whole list: every page not here yet loads.
    pub(super) fn load_every_page(&mut self, cx: &mut Context<Self>) {
        let Loaded::Ready(listing) = &mut self.browse.listing else { return };
        for page in listing.every_page() {
            self.load_rows(page, cx);
        }
    }

    fn load_rows(&mut self, page: u32, cx: &mut Context<Self>) {
        let Loaded::Ready(listing) = &self.browse.listing else { return };
        let (api, uri) = (self.api.clone(), listing.uri.clone());
        self.spawn_load(cx, async move |this, cx| {
            let rows = api.browse({
                let uri = uri.clone();
                async move |link| fetch(&link, &uri, page * PAGE).await
            })
            .await;
            this.update(cx, |this, cx| {
                let Loaded::Ready(listing) = &mut this.browse.listing else { return };
                if listing.uri != uri {
                    return;
                }
                match rows {
                    Ok((_, tracks, total)) => {
                        let uris = tracks.iter().filter_map(|t| t.uri.clone()).collect();
                        listing.fill(page * PAGE, total, tracks);
                        this.browse.seen.listings.store(&uri, listing.clone());
                        this.check_liked(uris, cx);
                    }
                    Err(_) => listing.refused(page),
                }
                this.listing_changed(cx);
                cx.notify();
            })
            .ok();
        });
    }

    fn load_artist(&mut self, uri: String, cx: &mut Context<Self>) {
        self.browse.artist = self.browse.seen.artists.cached(&uri).map_or(Loaded::Loading, Loaded::Ready);
        if !self.browse.seen.artists.should_fetch(&uri) {
            return self.artist_shown(cx);
        }
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let artist = api.browse({
                let uri = uri.clone();
                async move |link| catalog::artist(&link, &uri).await
            })
            .await;
            this.update(cx, |this, cx| {
                match &artist {
                    Ok(a) => this.browse.seen.artists.store(&uri, a.clone()),
                    Err(_) => this.browse.seen.artists.failed(&uri),
                }
                if this.browse.page != Page::Artist(uri.clone()) {
                    return;
                }
                match artist {
                    Ok(a) => this.browse.artist = Loaded::Ready(a),
                    Err(_) if matches!(this.browse.artist, Loaded::Ready(_)) => {}
                    Err(why) => this.browse.artist = Loaded::Failed(why),
                }
                this.artist_shown(cx);
                cx.notify();
            })
            .ok();
        });
    }

    fn load_search(&mut self, q: String, cx: &mut Context<Self>) {
        self.browse.found = self.browse.seen.found.cached(&q).map_or(Loaded::Loading, Loaded::Ready);
        if !self.browse.seen.found.should_fetch(&q) {
            return self.found_shown(cx);
        }
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let found = api.browse({
                let q = q.clone();
                async move |link| catalog::search(&link, &q).await
            })
            .await;
            this.update(cx, |this, cx| {
                match &found {
                    Ok(f) => this.browse.seen.found.store(&q, f.clone()),
                    Err(_) => this.browse.seen.found.failed(&q),
                }
                if this.browse.page != Page::Search(q.clone()) {
                    return;
                }
                match found {
                    Ok(f) => this.browse.found = Loaded::Ready(f),
                    Err(_) if matches!(this.browse.found, Loaded::Ready(_)) => {}
                    Err(why) => this.browse.found = Loaded::Failed(why),
                }
                this.found_shown(cx);
                cx.notify();
            })
            .ok();
        });
    }

    // The playing song's lyrics, once per song.
    pub(super) fn load_lyrics(&mut self, cx: &mut Context<Self>) {
        if let Some(art) = self.state.as_ref().and_then(|s| s.track.cover.clone().or(s.track.thumb.clone())) {
            self.load_glow(art, cx);
        }
        self.fetch_lyrics(cx);
    }

    // The playing song's lyrics alone, for the lyrics page and the now-playing panel's card.
    pub(super) fn fetch_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.state.as_ref().and_then(|s| s.track.uri.clone()) else {
            self.browse.lyrics = None;
            return;
        };
        if self.browse.lyrics.as_ref().is_some_and(|(uri, _)| *uri == track) {
            return;
        }
        self.browse.lyrics = Some((track.clone(), Loaded::Loading));
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let lyrics = api.browse({
                let track = track.clone();
                async move |link| catalog::lyrics(&link, &track).await
            })
            .await;
            this.update(cx, |this, cx| {
                if this.browse.lyrics.as_ref().is_some_and(|(uri, _)| *uri == track) {
                    this.browse.lyrics = Some((track, loaded(lyrics)));
                    cx.notify();
                }
            })
            .ok();
        });
    }

    // Asks Spotify which of `uris` are in Liked Songs, for their hearts.
    pub(super) fn check_liked(&mut self, uris: Vec<String>, cx: &mut Context<Self>) {
        let uris: Vec<String> = uris.into_iter().filter(|u| !self.browse.liked.contains_key(u)).collect();
        if uris.is_empty() {
            return;
        }
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let asked = uris.clone();
            let Ok(saved) = api.browse(async move |link| catalog::saved(&link, &asked).await).await else { return };
            this.update(cx, |this, cx| {
                if this.browse.liked.len() > LIKED_KEPT {
                    this.browse.liked.clear();
                }
                this.browse.liked.extend(uris.into_iter().zip(saved));
                cx.notify();
            })
            .ok();
        });
    }

    pub(super) fn is_liked(&self, track: &Track) -> bool {
        track.uri.as_ref().is_some_and(|u| self.browse.liked.get(u) == Some(&true))
    }
}

// A page of any list, by what its uri names.
impl SpotifyPlayer {
    fn artist_shown(&mut self, cx: &mut Context<Self>) {
        let Loaded::Ready(a) = &self.browse.artist else { return cx.notify() };
        let (art, uris) = (a.header.clone().or(a.avatar.clone()), a.top.iter().filter_map(|(t, _)| t.uri.clone()).chain([a.uri.clone()]).collect());
        if let Some(art) = art {
            self.load_glow(art, cx);
        }
        self.check_liked(uris, cx);
        cx.notify();
    }

    fn found_shown(&mut self, cx: &mut Context<Self>) {
        let Loaded::Ready(f) = &self.browse.found else { return cx.notify() };
        let (art, uris) = (f.top.as_ref().and_then(|c| c.image.clone()), f.tracks.iter().filter_map(|t| t.uri.clone()).collect());
        if let Some(art) = art {
            self.load_glow(art, cx);
        }
        self.check_liked(uris, cx);
        cx.notify();
    }
}

// Home is one page; the account it's for is the tier's own folder.
const HOME_KEY: &str = "home";

// Whether a fresh first page agrees with the list as shown: the same count and the same songs up top.
fn same_songs(shown: &Listing, fresh: &Listing) -> bool {
    let uris = |l: &Listing| l.rows.iter().take(PAGE as usize).map(|t| t.as_ref().and_then(|t| t.uri.clone())).collect::<Vec<_>>();
    shown.uri == fresh.uri && shown.total() == fresh.total() && uris(shown) == uris(fresh)
}

async fn fetch(link: &super::link::Link, uri: &str, offset: u32) -> Result<(Listing, Vec<Track>, u32), String> {
    match uri {
        LIKED => catalog::liked(link, offset, PAGE).await,
        u if u.starts_with("spotify:album:") => catalog::album(link, u, offset, PAGE).await,
        u => catalog::playlist(link, u, offset, PAGE).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_walk_the_pages_visited() {
        let mut b = Browse::default();
        assert!(!b.can_go_back() && !b.can_go_forward());
        b.back.push(Page::Home);
        b.page = Page::Search("x".into());
        assert!(b.can_go_back());
    }
}
