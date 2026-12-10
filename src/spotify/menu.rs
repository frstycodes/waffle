// The menu on songs, from a row's ⋯ or a right-click, in the order Spotify's own lists it: on the one song, or on
// every picked row when the click lands on one of them. It opens through Waffle's own menus (menu.rs), as every
// right-click in Waffle does; what it needs to ask Spotify first (your playlists, your taste profile) fills in as it
// lands.
use std::rc::Rc;

use gpui_kit::{App, AppContext, ClipboardItem, Context, Entity, Pixels, Point, WeakEntity, Window, component::input::{InputEvent, InputState}};

use super::{
    Track,
    api::Command,
    catalog::{self, LIKED, LibraryItem},
    link::Link,
    listing::ListingKind,
    player::{Loaded, PlayerEvent, SpotifyPlayer},
    row::Slot,
    write::{self, Set},
};
use crate::{
    Waffle,
    icons::Glyph,
    menu::{self, Entry},
};

pub type MenuBuild = Rc<dyn Fn(&App) -> Vec<Entry>>;

// What the open menu learned from Spotify about what it's on; each fact stays None until it lands.
#[derive(Default)]
pub struct Facts {
    pub uri: String,
    // Playlists you can add to, and whether the song is in each already.
    pub playlists: Option<Vec<(LibraryItem, bool)>>,
    pub excluded: Option<bool>,
    pub banned: Option<bool>,
    pub saved: Option<bool>,
    pub root: Option<super::item_menu::Root>,
    pub caps: Option<super::item_menu::Caps>,
    pub private: Option<bool>,
    // Filters the menu's "Add to playlist" list.
    pub find: Option<Entity<InputState>>,
}

impl SpotifyPlayer {
    // Opens a menu built from the player's state each time it's drawn, so facts fill in as they land.
    pub(super) fn show_menu(&mut self, at: Point<Pixels>, build: impl Fn(&SpotifyPlayer, &WeakEntity<SpotifyPlayer>, &App) -> Vec<Entry> + 'static, cx: &mut Context<Self>) {
        let me = cx.entity();
        let weak = me.downgrade();
        cx.emit(PlayerEvent::Menu(at, Rc::new(move |cx| build(me.read(cx), &weak, cx))));
    }

    // A fact landed for the open menu: the app redraws it.
    pub(super) fn menu_changed(&mut self, uri: &str, set: impl FnOnce(&mut Facts), cx: &mut Context<Self>) {
        let Some(facts) = self.menu.as_mut().filter(|f| f.uri == uri) else { return };
        set(facts);
        cx.emit(PlayerEvent::MenuChanged);
    }

    // A search field for the "Add to playlist" list, redrawing the menu as you type.
    pub(super) fn menu_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find a playlist"));
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.emit(PlayerEvent::MenuChanged);
            }
        })
        // lint-allow(detached-task): the subscription ends with the input, which the next menu's facts replace.
        .detach();
        input
    }

    pub(super) fn open_menu_at(&mut self, slot: Slot, track: &Track, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        let tracks = self.menu_tracks(slot, track);
        let Some(uri) = track.uri.clone() else { return };
        let find = self.menu_find(window, cx);
        self.menu = Some(Facts { uri: uri.clone(), find: Some(find), ..Facts::default() });
        let api = self.api.clone();
        let single = tracks.len() == 1;
        self.spawn_load(cx, async move |this, cx| {
            let seed = uri.clone();
            let facts = api
                .browse(async move |link| {
                    let (playlists, excluded) = tokio::join!(catalog::editable(&link, &seed), async { if single { write::in_set(&link.session, Set::Taste, &seed).await.ok() } else { None } });
                    Ok((playlists.ok(), excluded))
                })
                .await;
            let Ok((playlists, excluded)) = facts else { return };
            this.update(cx, |this, cx| this.menu_changed(&uri, |f| (f.playlists, f.excluded) = (playlists, excluded), cx)).ok();
        });
        self.show_menu(at, move |p, me, cx| p.song_entries(&tracks, me, cx), cx);
        cx.notify();
    }

    // The picked rows when the click lands on one of them, else this song alone (which then becomes the pick).
    fn menu_tracks(&mut self, slot: Slot, track: &Track) -> Vec<Track> {
        let Slot::Listed(row) = slot else { return vec![track.clone()] };
        let Loaded::Ready(listing) = &self.browse.listing else { return vec![track.clone()] };
        if !self.browse.selection.has(row) {
            self.browse.selection.pick(row, super::listing::Pick::Only, &[row]);
            return vec![track.clone()];
        }
        self.browse.selection.picked.iter().filter_map(|i| listing.rows.get(*i).cloned().flatten()).collect()
    }

    fn song_entries(&self, tracks: &[Track], me: &WeakEntity<SpotifyPlayer>, cx: &App) -> Vec<Entry> {
        let Some(first) = tracks.first() else { return Vec::new() };
        let many = tracks.len() > 1;
        let uris: Vec<String> = tracks.iter().filter_map(|t| t.uri.clone()).collect();
        let liked = tracks.iter().all(|t| self.is_liked(t));
        let own_list = match (&self.browse.listing, &self.browse.page) {
            (Loaded::Ready(l), super::nav::Page::Listing(_)) => l.editable && l.kind == ListingKind::Playlist,
            _ => false,
        };
        let count = |one: &str, other: String| if many { other } else { one.to_owned() };
        let mut out = vec![self.add_to_playlist("Add to playlist", uris.clone(), &first.name, me, cx).entry()];
        if own_list {
            let picked = tracks.to_vec();
            out.push(menu::item(count("Remove from this playlist", format!("Remove {} songs from this playlist", tracks.len())), on(me, move |p, _, cx| p.remove_from_list(&picked, cx))).icon(Glyph::Trash).entry());
        }
        let (u, n) = (uris.clone(), tracks.len());
        out.push(match liked {
            true => menu::item("Remove from your Liked Songs", on(me, move |p, _, cx| p.set_liked(u.clone(), false, cx))).icon(Glyph::Heart).entry(),
            false => menu::item("Save to your Liked Songs", on(me, move |p, _, cx| p.set_liked(u.clone(), true, cx))).icon(Glyph::Heart).entry(),
        });
        let u = uris.clone();
        out.push(menu::item(count("Add to queue", format!("Add {n} songs to queue")), on(me, move |p, _, cx| p.queue_songs(&u, cx))).icon(Glyph::Rows).entry());
        if let (false, Some(uri)) = (many, first.uri.clone()) {
            let excluded = self.menu.as_ref().and_then(|f| f.excluded);
            out.push(taste_row(excluded, &uri, "track", me));
            out.push(Entry::Separator);
            let seed = uri.clone();
            out.push(menu::item("Go to song radio", on(me, move |p, _, cx| p.go_radio(seed.clone(), cx))).icon(Glyph::Soundwave).entry());
            out.push(go_to_artist(first, me));
            let t = first.clone();
            out.push(menu::item("Go to album", on(me, move |p, _, cx| p.go_album(&t, cx))).icon(Glyph::Record).entry());
            let (seed, name) = (uri.clone(), first.name.clone());
            out.push(menu::item("View credits", move |waffle: &mut Waffle, window, cx| super::details::show_credits(waffle, seed.clone(), name.clone(), window, cx)).icon(Glyph::Info).entry());
            out.push(Entry::Separator);
            out.push(share(&uri, "Copy Song Link", "Embed track", me));
        }
        out
    }

    // "Add to playlist ▸": a search, a new playlist named after the first song (or the list), then the playlists you
    // can edit. `uris` may be a playlist's or album's, whose songs go in.
    pub(super) fn add_to_playlist(&self, label: &'static str, uris: Vec<String>, name: &str, me: &WeakEntity<SpotifyPlayer>, cx: &App) -> menu::Item {
        let facts = self.menu.as_ref();
        let query = facts.and_then(|f| f.find.as_ref()).map(|i| i.read(cx).value().to_lowercase()).unwrap_or_default();
        let mut sub: Vec<Entry> = facts.and_then(|f| f.find.clone()).map(Entry::Search).into_iter().collect();
        let (u, title) = (uris.clone(), name.to_owned());
        sub.push(menu::item("New playlist", on(me, move |p, _, cx| p.playlist_from(title.clone(), u.clone(), cx))).icon(Glyph::Plus).entry());
        sub.push(Entry::Separator);
        match facts.and_then(|f| f.playlists.as_ref()) {
            None => sub.push(menu::item("Loading your playlists…", |_, _, _| {}).disabled().entry()),
            Some(lists) => sub.extend(lists.iter().filter(|(l, _)| l.uri != LIKED && l.name.to_lowercase().contains(&query)).map(|(list, has)| {
                let (to, u, name) = (list.uri.clone(), uris.clone(), list.name.clone());
                menu::item(list.name.clone(), on(me, move |p, _, cx| p.add_songs(&to, &name, u.clone(), cx))).checked(*has && uris.len() == 1).entry()
            })),
        }
        menu::submenu(label, sub).icon(Glyph::PlusCircle)
    }

    fn queue_songs(&mut self, uris: &[String], cx: &mut Context<Self>) {
        for uri in uris {
            self.command(Command::Queue(uri.clone()), cx);
        }
        self.toast(if uris.len() > 1 { format!("Added {} songs to queue", uris.len()) } else { "Added to queue".to_owned() }, cx);
    }

    fn add_songs(&mut self, playlist: &str, name: &str, uris: Vec<String>, cx: &mut Context<Self>) {
        let to = playlist.to_owned();
        let toast = format!("Added to {name}");
        self.browse.seen.listings.changed(|k| k == to);
        self.write_then(Some(toast), async move |link| catalog::add_to_playlist(&link, &to, &songs(&link, uris).await?).await, cx);
    }

    // A new playlist named `name` holding `uris`, opened once it's made; as Spotify's "New playlist" from songs.
    pub(super) fn playlist_from(&mut self, name: String, uris: Vec<String>, cx: &mut Context<Self>) {
        let place = self.new_item_place();
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let made = api
                .browse(async move |link| {
                    let songs = songs(&link, uris).await?;
                    let uri = super::create::new_playlist(&link.session, Some(name), &place).await?;
                    catalog::add_to_playlist(&link, &uri, &songs).await?;
                    Ok(uri)
                })
                .await;
            this.update(cx, |this, cx| match made {
                Ok(uri) => {
                    this.go(super::nav::Page::Listing(uri), cx);
                    this.load_library(cx);
                }
                Err(why) => this.write_failed(&why, cx),
            })
            .ok();
        });
    }

    pub(super) fn go_radio(&mut self, seed: String, cx: &mut Context<Self>) {
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let made = api.browse(async move |link| write::radio(&link.session, &seed).await).await;
            this.update(cx, |this, cx| match made {
                Ok(uri) => this.go(super::nav::Page::Listing(uri), cx),
                Err(why) => this.write_failed(&why, cx),
            })
            .ok();
        });
    }

    // Runs one change on Spotify, then says so and reads your library again; or says Spotify refused.
    pub(super) fn write_then<Fut>(&mut self, toast: Option<String>, work: impl FnOnce(Link) -> Fut + Send + 'static, cx: &mut Context<Self>)
    where
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let sent = api.browse(work).await;
            this.update(cx, |this, cx| match sent {
                Ok(()) => {
                    if let Some(toast) = toast {
                        this.toast(toast, cx);
                    }
                    this.load_library(cx);
                }
                Err(why) => this.write_failed(&why, cx),
            })
            .ok();
        });
    }

    pub(super) fn write_failed(&mut self, why: &str, cx: &mut Context<Self>) {
        eprintln!("spotify: {why}");
        self.toast("Spotify didn't take that. Try again.".to_owned(), cx);
    }

    // Puts songs in Liked Songs or takes them out, showing it at once and undoing it if Spotify refuses.
    pub(super) fn set_liked(&mut self, uris: Vec<String>, on: bool, cx: &mut Context<Self>) {
        self.set_saved(uris, on, if on { "Added to Liked Songs" } else { "Removed from Liked Songs" }, cx);
    }

    // Saves a list or album to your library, or follows an artist; or undoes that.
    pub(super) fn save_list(&mut self, uri: String, on: bool, cx: &mut Context<Self>) {
        let followed = uri.starts_with("spotify:artist:");
        let toast = match (followed, on) {
            (true, true) => "Followed",
            (true, false) => "Unfollowed",
            (false, true) => "Added to Your Library",
            (false, false) => "Removed from Your Library",
        };
        self.set_saved(vec![uri], on, toast, cx);
        self.load_library(cx);
    }

    fn set_saved(&mut self, uris: Vec<String>, on: bool, toast: &str, cx: &mut Context<Self>) {
        let before: Vec<(String, bool)> = uris.iter().map(|u| (u.clone(), self.browse.liked.get(u).copied().unwrap_or(false))).collect();
        for u in &uris {
            self.browse.liked.insert(u.clone(), on);
        }
        self.toast(toast.to_owned(), cx);
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let sent = api.browse(async move |link| catalog::save(&link, &uris, on).await).await;
            this.update(cx, |this, cx| {
                if sent.is_err() {
                    this.browse.liked.extend(before);
                    this.toast("Spotify didn't take that. Try again.".to_owned(), cx);
                }
                this.reload_if_open(LIKED, cx);
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    // Takes songs out of the open playlist, by their places in it.
    fn remove_from_list(&mut self, tracks: &[Track], cx: &mut Context<Self>) {
        let Loaded::Ready(listing) = &self.browse.listing else { return };
        let playlist = listing.uri.clone();
        let uids: Vec<String> = tracks.iter().filter_map(|t| t.uid.clone()).collect();
        if uids.is_empty() {
            return;
        }
        let n = uids.len();
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let list = playlist.clone();
            let sent = api.browse(async move |link| catalog::remove_from_playlist(&link, &list, &uids).await).await;
            this.update(cx, |this, cx| {
                match sent {
                    Ok(()) => {
                        this.toast(if n == 1 { "Removed from this playlist".to_owned() } else { format!("Removed {n} songs from this playlist") }, cx);
                        this.reload_if_open(&playlist, cx);
                    }
                    Err(_) => this.toast("Spotify didn't take that. Try again.".to_owned(), cx),
                }
            })
            .ok();
        });
    }

    // Copies the web link of a song, list, album or artist.
    pub(super) fn copy_link(&mut self, uri: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(web_link(uri)));
        self.toast("Link copied to clipboard".to_owned(), cx);
    }

    fn copy_embed(&mut self, uri: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(write::embed_code(uri)));
        self.toast("Embed code copied to clipboard".to_owned(), cx);
    }

    // A list changed on Spotify's side: if it's open, it loads again.
    pub(super) fn reload_if_open(&mut self, uri: &str, cx: &mut Context<Self>) {
        self.browse.seen.listings.changed(|k| k == uri);
        if self.browse.page == super::nav::Page::Listing(uri.to_owned()) {
            self.open_page(cx);
        }
    }
}

// Songs as they are; a playlist or album as its songs.
async fn songs(link: &Link, uris: Vec<String>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for uri in uris {
        match uri.starts_with("spotify:playlist:") || uri.starts_with("spotify:album:") {
            true => out.extend(super::item_menu::list_songs(link, &uri).await?),
            false => out.push(uri),
        }
    }
    Ok(out)
}

// A menu row's act, run on the player.
pub(super) fn on(me: &WeakEntity<SpotifyPlayer>, act: impl Fn(&mut SpotifyPlayer, &mut Window, &mut Context<SpotifyPlayer>) + 'static) -> impl Fn(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static {
    let me = me.clone();
    move |_, window, cx| {
        me.update(cx, |p, cx| act(p, window, cx)).ok();
    }
}

// "Exclude from your taste profile", or "Include" once it is; greyed until Spotify says which.
pub(super) fn taste_row(excluded: Option<bool>, uri: &str, noun: &'static str, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let on_now = excluded == Some(true);
    let label = if on_now { "Include in your taste profile" } else { "Exclude from your taste profile" };
    let uri = uri.to_owned();
    let row = menu::item(label, on(me, move |p, _, cx| p.set_taste(&uri, !on_now, noun, cx))).icon(Glyph::XCircle);
    if excluded.is_none() { row.disabled().entry() } else { row.entry() }
}

// "Share ▸": the web link, and the embed code.
pub(super) fn share(uri: &str, copy: &'static str, embed: &'static str, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let (a, b) = (uri.to_owned(), uri.to_owned());
    let sub = vec![menu::item(copy, on(me, move |p, _, cx| p.copy_link(&a, cx))).icon(Glyph::Link).entry(), menu::item(embed, on(me, move |p, _, cx| p.copy_embed(&b, cx))).icon(Glyph::CopySimple).entry()];
    menu::submenu("Share", sub).icon(Glyph::PaperPlane).entry()
}

// One artist goes straight there; several open a submenu of them.
fn go_to_artist(track: &Track, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let go = |id: &str| {
        let page = super::nav::Page::Artist(format!("spotify:artist:{id}"));
        on(me, move |p, _, cx| p.go(page.clone(), cx))
    };
    match track.artists.as_slice() {
        [(id, _)] => menu::item("Go to artist", go(id)).icon(Glyph::User).entry(),
        many => menu::submenu("Go to artist", many.iter().map(|(id, name)| menu::item(name.clone(), go(id)).entry()).collect()).icon(Glyph::User).entry(),
    }
}

impl SpotifyPlayer {
    pub(super) fn set_taste(&mut self, uri: &str, exclude: bool, noun: &'static str, cx: &mut Context<Self>) {
        let toast = match exclude {
            true => format!("Listening to this {noun} will have less impact on your taste profile and recommendations."),
            false => format!("Listening to this {noun} will impact your taste profile and recommendations."),
        };
        let uri = uri.to_owned();
        self.write_then(Some(toast), async move |link| write::set_in(&link.session, Set::Taste, &uri, exclude).await, cx);
    }
}

// `spotify:album:abc` as the page Spotify's web player opens for it.
fn web_link(uri: &str) -> String {
    format!("https://open.spotify.com/{}", uri.trim_start_matches("spotify:").replace(':', "/"))
}

impl PartialEq for Slot {
    fn eq(&self, other: &Self) -> bool {
        matches!((self, other), (Slot::Listed(a), Slot::Listed(b)) | (Slot::Loose(a), Slot::Loose(b)) if a == b)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_uri_links_to_its_web_page() {
        assert_eq!(super::web_link("spotify:album:abc"), "https://open.spotify.com/album/abc");
        assert_eq!(super::web_link("spotify:collection:tracks"), "https://open.spotify.com/collection/tracks");
    }
}
