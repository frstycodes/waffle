// The menus on what your library and Spotify's pages list: your playlists and others', albums, artists, folders,
// Liked Songs, and your library's empty space; each in Spotify's order, with what it needs from Spotify (where the
// item sits in your rootlist, what you may do to a playlist, who can see it) filling in as it lands.
use gpui_kit::{App, Context, MouseDownEvent, Pixels, Point, WeakEntity, Window};
use percent_encoding::percent_decode_str;

use super::{
    catalog::{self, ItemKind, LibraryItem},
    menu::{Facts, on, share, taste_row},
    player::SpotifyPlayer,
    rootlist::{self, Place},
    write::{self, Set},
};
use crate::{
    Waffle,
    icons::Glyph,
    menu::{self, Entry},
};

// What a menu is on: an item of your library, or a card on one of Spotify's pages.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub uri: String,
    pub name: String,
    pub kind: ItemKind,
    pub pinned: bool,
}

impl Thing {
    pub fn of(item: &LibraryItem) -> Self {
        Self { uri: item.uri.clone(), name: item.name.clone(), kind: item.kind, pinned: item.pinned }
    }

    // A card's uri says what it is; a song, a genre or anything else has no menu here.
    pub fn from_uri(uri: &str, name: &str) -> Option<Self> {
        let kind = match uri.split(':').nth(1)? {
            "playlist" => ItemKind::Playlist,
            "album" => ItemKind::Album,
            "artist" => ItemKind::Artist,
            "collection" => ItemKind::Liked,
            "user" if uri.contains(":folder:") => ItemKind::Folder,
            _ => return None,
        };
        Some(Self { uri: uri.to_owned(), name: name.to_owned(), kind, pinned: false })
    }
}

// A right-click handler that opens `thing`'s menu at the pointer, for elements built outside the player's listeners.
pub(super) fn right_click(me: &WeakEntity<SpotifyPlayer>, thing: Thing) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let me = me.clone();
    move |e, window, cx| {
        cx.stop_propagation();
        me.update(cx, |p, cx| p.open_thing_menu(thing.clone(), e.position, window, cx)).ok();
    }
}

// Your rootlist as one item's menu needs it: every folder, the folder the item sits in, and whether it's on your profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Root {
    pub folders: Vec<(String, String)>,
    pub parent: Option<String>,
    pub published: bool,
    // Whether the item is in your rootlist at all (someone else's playlist you haven't saved isn't).
    pub listed: bool,
}

// What you may do to a playlist.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caps {
    pub own: bool,
    pub admin: bool,
}

impl SpotifyPlayer {
    pub(super) fn open_thing_menu(&mut self, thing: Thing, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let pinned = self.is_pinned(&thing.uri).unwrap_or(thing.pinned);
        let thing = Thing { pinned, ..thing };
        let find = (thing.kind != ItemKind::Folder).then(|| self.menu_find(window, cx));
        self.menu = Some(Facts { uri: thing.uri.clone(), find, ..Facts::default() });
        self.load_facts(&thing, cx);
        self.show_menu(at, move |p, me, cx| p.thing_entries(&thing, me, cx), cx);
    }

    // Your library's empty space: make something.
    pub(super) fn open_library_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        self.show_menu(at, |_, me, _| create_rows(None, me), cx);
    }

    fn is_pinned(&self, uri: &str) -> Option<bool> {
        let super::player::Loaded::Ready(items) = &self.library else { return None };
        items.iter().find(|i| i.uri == uri).map(|i| i.pinned)
    }

    fn load_facts(&mut self, thing: &Thing, cx: &mut Context<Self>) {
        let (uri, kind) = (thing.uri.clone(), thing.kind);
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let seed = uri.clone();
            let facts = api.browse(async move |link| Ok(gather(&link, &seed, kind).await)).await;
            let Ok(got) = facts else { return };
            this.update(cx, |this, cx| this.menu_changed(&uri, |f| *f = Facts { uri: f.uri.clone(), find: f.find.take(), ..got }, cx)).ok();
        });
    }

    fn thing_entries(&self, thing: &Thing, me: &WeakEntity<SpotifyPlayer>, cx: &App) -> Vec<Entry> {
        let facts = self.menu.as_ref().filter(|f| f.uri == thing.uri);
        match thing.kind {
            ItemKind::Playlist => self.playlist_rows(thing, facts, me, cx),
            ItemKind::Album => self.album_rows(thing, facts, me, cx),
            ItemKind::Artist => artist_rows(thing, facts, me),
            ItemKind::Folder => folder_rows(thing, facts, me),
            ItemKind::Liked => vec![pin_row(thing, "playlist", me)],
        }
    }

    fn playlist_rows(&self, thing: &Thing, facts: Option<&Facts>, me: &WeakEntity<SpotifyPlayer>, cx: &App) -> Vec<Entry> {
        let caps = facts.and_then(|f| f.caps);
        let own = caps.is_some_and(|c| c.own);
        let root = facts.and_then(|f| f.root.as_ref());
        let uri = thing.uri.clone();
        let mut out = Vec::new();
        if !own {
            out.push(library_row(facts.and_then(|f| f.saved), &uri, me));
        }
        out.push(queue_row(&uri, me));
        if own {
            let private = facts.and_then(|f| f.private) == Some(true);
            if !private {
                out.push(Entry::Separator);
                let published = root.map(|r| r.published);
                let (u, on_now) = (uri.clone(), published == Some(true));
                let row = menu::item(if on_now { "Remove from profile" } else { "Add to profile" }, on(me, move |p, _, cx| p.set_published(&u, !on_now, cx))).icon(Glyph::UserCircle);
                out.push(if published.is_none() { row.disabled().entry() } else { row.entry() });
                out.push(Entry::Separator);
            }
            let (u, name) = (uri.clone(), thing.name.clone());
            out.push(menu::item("Edit details", move |w: &mut Waffle, window, cx| super::details::edit_details(w, u.clone(), name.clone(), window, cx)).icon(Glyph::Pen).entry());
            out.push(delete_row(thing, me));
        }
        if caps.is_some_and(|c| c.admin) {
            out.push(Entry::Separator);
            let private = facts.and_then(|f| f.private);
            let (u, on_now) = (uri.clone(), private == Some(true));
            let row = menu::item(if on_now { "Make public" } else { "Make private" }, on(me, move |p, _, cx| p.set_private(&u, !on_now, cx))).icon(if on_now { Glyph::Eye } else { Glyph::EyeSlash });
            out.push(if private.is_none() { row.disabled().entry() } else { row.entry() });
            let u = uri.clone();
            out.push(menu::item("Invite collaborators", on(me, move |p, _, cx| p.invite(&u, cx))).icon(Glyph::GroupPlus).entry());
        }
        out.push(taste_row(facts.and_then(|f| f.excluded), &uri, "playlist", me));
        if root.is_none_or(|r| r.listed) {
            out.push(move_row(thing, root, me));
        }
        out.push(self.add_to_playlist("Add to other playlist", vec![uri.clone()], &thing.name, me, cx).entry());
        out.push(pin_row(thing, "playlist", me));
        out.push(share(&uri, "Copy link to playlist", "Embed playlist", me));
        out
    }

    fn album_rows(&self, thing: &Thing, facts: Option<&Facts>, me: &WeakEntity<SpotifyPlayer>, cx: &App) -> Vec<Entry> {
        let uri = thing.uri.clone();
        vec![
            library_row(facts.and_then(|f| f.saved), &uri, me),
            queue_row(&uri, me),
            Entry::Separator,
            pin_row(thing, "album", me),
            self.add_to_playlist("Add to playlist", vec![uri.clone()], &thing.name, me, cx).entry(),
            share(&uri, "Copy link to Album", "Embed album", me),
        ]
    }
}

fn artist_rows(thing: &Thing, facts: Option<&Facts>, me: &WeakEntity<SpotifyPlayer>) -> Vec<Entry> {
    let uri = thing.uri.clone();
    let followed = facts.and_then(|f| f.saved);
    let (u, on_now) = (uri.clone(), followed == Some(true));
    let follow = menu::item(if on_now { "Unfollow" } else { "Follow" }, on(me, move |p, _, cx| p.save_list(u.clone(), !on_now, cx))).icon(if on_now { Glyph::UserMinus } else { Glyph::GroupPlus });
    let banned = facts.and_then(|f| f.banned);
    let (u, on_now) = (uri.clone(), banned == Some(true));
    let ban = menu::item(if on_now { "Allow this artist to play" } else { "Don't play this artist" }, on(me, move |p, _, cx| p.set_banned(&u, !on_now, cx))).icon(Glyph::Prohibit);
    let seed = uri.clone();
    vec![
        if followed.is_none() { follow.disabled().entry() } else { follow.entry() },
        if banned.is_none() { ban.disabled().entry() } else { ban.entry() },
        pin_row(thing, "artist", me),
        menu::item("Go to artist radio", on(me, move |p, _, cx| p.go_radio(seed.clone(), cx))).icon(Glyph::Soundwave).entry(),
        share(&uri, "Copy link to artist", "Embed artist", me),
    ]
}

fn folder_rows(thing: &Thing, facts: Option<&Facts>, me: &WeakEntity<SpotifyPlayer>) -> Vec<Entry> {
    let Some(hash) = rootlist::folder_hash(&thing.uri).map(str::to_owned) else { return Vec::new() };
    let (h, name) = (hash.clone(), thing.name.clone());
    let rename = menu::item("Rename", move |w: &mut Waffle, window, cx| super::details::rename_folder(w, h.clone(), name.clone(), window, cx)).icon(Glyph::Pen).entry();
    let mut out = vec![rename, delete_row(thing, me), Entry::Separator, pin_row(thing, "folder", me)];
    out.extend(create_rows(Some(hash), me));
    out.push(move_row(thing, facts.and_then(|f| f.root.as_ref()), me));
    out
}

// "Create playlist" and "Create folder", at the top of your library or of a folder.
fn create_rows(folder: Option<String>, me: &WeakEntity<SpotifyPlayer>) -> Vec<Entry> {
    let place = folder.map_or(Place::Top, Place::Folder);
    let (a, b) = (place.clone(), place);
    vec![
        menu::item("Create playlist", on(me, move |p, _, cx| p.create_in(super::create::Made::Playlist, a.clone(), cx))).icon(Glyph::Plus).entry(),
        menu::item("Create folder", on(me, move |p, _, cx| p.create_in(super::create::Made::Folder, b.clone(), cx))).icon(Glyph::FolderPlus).entry(),
    ]
}

fn library_row(saved: Option<bool>, uri: &str, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let (u, on_now) = (uri.to_owned(), saved == Some(true));
    let row = menu::item(if on_now { "Remove from Your Library" } else { "Add to Your Library" }, on(me, move |p, _, cx| p.save_list(u.clone(), !on_now, cx))).icon(if on_now { Glyph::CheckCircle } else { Glyph::PlusCircle });
    if saved.is_none() { row.disabled().entry() } else { row.entry() }
}

fn queue_row(uri: &str, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let u = uri.to_owned();
    menu::item("Add to queue", on(me, move |p, _, cx| p.queue_list(&u, cx))).icon(Glyph::Rows).entry()
}

fn pin_row(thing: &Thing, noun: &str, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let (u, pinned) = (thing.uri.clone(), thing.pinned);
    let label = if pinned { format!("Unpin {noun}") } else { format!("Pin {noun}") };
    menu::item(label, on(me, move |p, _, cx| p.set_pinned(&u, !pinned, cx))).icon(if pinned { Glyph::PinSlash } else { Glyph::Pin }).entry()
}

fn delete_row(thing: &Thing, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let (target, me) = (thing.clone(), me.clone());
    menu::item("Delete", move |w: &mut Waffle, _, cx| {
        let (t, me) = (target.clone(), me.clone());
        w.confirm_delete("Delete from Your Library?", format!("This will delete {} from Your Library.", target.name), "Delete", move |_, _, cx| {
            me.update(cx, |p, cx| p.delete_thing(&t, cx)).ok();
        }, cx);
    })
    .icon(Glyph::Trash)
    .danger()
    .entry()
}

// "Move to folder ▸": a new folder, out of the folder it's in, or into any other folder.
fn move_row(thing: &Thing, root: Option<&Root>, me: &WeakEntity<SpotifyPlayer>) -> Entry {
    let uri = thing.uri.clone();
    let own_hash = rootlist::folder_hash(&uri).map(str::to_owned);
    let mut sub = Vec::new();
    let Some(root) = root else { return menu::submenu("Move to folder", vec![menu::item("Loading your folders…", |_, _, _| {}).disabled().entry()]).icon(Glyph::MoveTo).entry() };
    if root.parent.is_some() {
        let (u, name) = (uri.clone(), thing.name.clone());
        sub.push(menu::item("Remove from folders", on(me, move |p, _, cx| p.move_thing(&u, &name, Place::Top, cx))).icon(Glyph::ArrowLineUp).entry());
    }
    sub.extend(root.folders.iter().filter(|(h, _)| Some(h) != own_hash.as_ref() && Some(h) != root.parent.as_ref()).map(|(hash, name)| {
        let (u, to, folder) = (uri.clone(), Place::Folder(hash.clone()), name.clone());
        menu::item(name.clone(), on(me, move |p, _, cx| p.move_thing(&u, &folder, to.clone(), cx))).icon(Glyph::Folder).entry()
    }));
    if sub.is_empty() {
        sub.push(menu::item("No folders yet", |_, _, _| {}).disabled().entry());
    }
    menu::submenu("Move to folder", sub).icon(Glyph::MoveTo).entry()
}

// Every fact an item's menu can show, asked for together.
async fn gather(link: &super::link::Link, uri: &str, kind: ItemKind) -> Facts {
    let s = &link.session;
    let root = async { if matches!(kind, ItemKind::Playlist | ItemKind::Folder) { rootlist::read(s).await.ok().map(|r| read_root(&r, uri)) } else { None } };
    let saved = async { if matches!(kind, ItemKind::Playlist | ItemKind::Album | ItemKind::Artist) { catalog::saved(link, &[uri.to_owned()]).await.ok().and_then(|v| v.first().copied()) } else { None } };
    let excluded = async { if kind == ItemKind::Playlist { write::in_set(s, Set::Taste, uri).await.ok() } else { None } };
    let banned = async { if kind == ItemKind::Artist { write::in_set(s, Set::Banned, uri).await.ok() } else { None } };
    let caps = async { if kind == ItemKind::Playlist { catalog::capabilities(link, uri).await.ok() } else { None } };
    // Spotify lists the playlists you can edit only against a song: the list's first, its ticks then dropped.
    let playlists = async {
        if !matches!(kind, ItemKind::Playlist | ItemKind::Album) {
            return None;
        }
        let first = list_songs(link, uri).await.ok()?.into_iter().next()?;
        Some(catalog::editable(link, &first).await.ok()?.into_iter().map(|(p, _)| (p, false)).collect())
    };
    let (root, saved, excluded, banned, caps, playlists) = tokio::join!(root, saved, excluded, banned, caps, playlists);
    let caps = caps.map(|(own, admin)| Caps { own, admin });
    let private = match caps {
        Some(Caps { admin: true, .. }) => write::private(s, uri).await.ok(),
        _ => None,
    };
    Facts { uri: uri.to_owned(), playlists, excluded, banned, saved, root, caps, private, find: None }
}

fn read_root(root: &librespot_protocol::playlist4_external::SelectedListContent, uri: &str) -> Root {
    let own_hash = rootlist::folder_hash(uri);
    let mut open: Vec<String> = Vec::new();
    let mut out = Root::default();
    for item in &root.contents.items {
        let u = item.uri();
        if let Some(rest) = u.strip_prefix("spotify:start-group:") {
            let (hash, name) = rest.split_once(':').unwrap_or((rest, ""));
            if Some(hash) == own_hash {
                (out.parent, out.listed) = (open.last().cloned(), true);
            }
            out.folders.push((hash.to_owned(), percent_decode_str(&name.replace('+', " ")).decode_utf8_lossy().into_owned()));
            open.push(hash.to_owned());
        } else if u.starts_with("spotify:end-group:") {
            open.pop();
        } else if u == uri {
            (out.parent, out.listed) = (open.last().cloned(), true);
            out.published = item.attributes.public == Some(true);
        }
    }
    out
}

impl SpotifyPlayer {
    fn set_published(&mut self, uri: &str, on: bool, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let toast = if on { "Added to profile" } else { "Removed from profile" };
        self.write_then(Some(toast.to_owned()), async move |link| rootlist::set_published(&link.session, &u, on).await, cx);
    }

    fn set_private(&mut self, uri: &str, on: bool, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let toast = if on { "Playlist has been made private." } else { "Playlist has been made public." };
        self.write_then(Some(toast.to_owned()), async move |link| write::set_private(&link.session, &u, on).await, cx);
    }

    fn set_banned(&mut self, uri: &str, on: bool, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let toast = if on { "Ok, we won't play music from this artist again." } else { "This artist can play again." };
        self.write_then(Some(toast.to_owned()), async move |link| {
            write::set_in(&link.session, Set::Banned, &u, on).await?;
            // Banning an artist also unfollows them, as Spotify's own does.
            if on { catalog::save(&link, std::slice::from_ref(&u), false).await } else { Ok(()) }
        }, cx);
    }

    fn set_pinned(&mut self, uri: &str, on: bool, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let toast = if on { "Pinned to Your Library" } else { "Unpinned from Your Library" };
        self.write_then(Some(toast.to_owned()), async move |link| write::pin(&link.session, &u, on).await, cx);
    }

    fn invite(&mut self, uri: &str, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let link = api.browse(async move |link| write::invite_link(&link.session, &u).await).await;
            this.update(cx, |this, cx| match link {
                Ok(link) => {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link));
                    this.toast("Invite link copied to clipboard".to_owned(), cx);
                }
                Err(why) => this.write_failed(&why, cx),
            })
            .ok();
        });
    }

    fn move_thing(&mut self, uri: &str, folder: &str, to: Place, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let toast = match &to {
            Place::Top => "Removed from folder".to_owned(),
            Place::Folder(_) => format!("Moved to {folder}"),
        };
        self.write_then(Some(toast), async move |link| {
            let moved = match rootlist::folder_hash(&u) {
                Some(hash) => folder_range_uris(&link.session, hash).await?,
                None => vec![u],
            };
            rootlist::move_to(&link.session, &moved, &to).await
        }, cx);
    }

    // Deletes a folder with what's in it, or takes a playlist out of your library.
    fn delete_thing(&mut self, thing: &Thing, cx: &mut Context<Self>) {
        let u = thing.uri.clone();
        let toast = "Removed from Your Library".to_owned();
        self.write_then(Some(toast), async move |link| match rootlist::folder_hash(&u) {
            Some(hash) => rootlist::delete_folder(&link.session, hash).await,
            None => rootlist::remove(&link.session, std::slice::from_ref(&u)).await,
        }, cx);
        if self.folder.as_ref().is_some_and(|(f, _)| *f == thing.uri) {
            self.folder = None;
        }
    }

    // Queues a playlist's or album's songs, its first hundred.
    fn queue_list(&mut self, uri: &str, cx: &mut Context<Self>) {
        let u = uri.to_owned();
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let songs = api.browse(async move |link| list_songs(&link, &u).await).await;
            this.update(cx, |this, cx| match songs {
                Ok(uris) => {
                    for uri in &uris {
                        this.command(super::api::Command::Queue(uri.clone()), cx);
                    }
                    this.toast("Added to queue".to_owned(), cx);
                }
                Err(why) => this.write_failed(&why, cx),
            })
            .ok();
        });
    }
}

// The songs of a playlist or album, up to the first page Spotify sends.
pub(super) async fn list_songs(link: &super::link::Link, uri: &str) -> Result<Vec<String>, String> {
    const PAGE: u32 = 100;
    let (_, tracks, _) = if uri.starts_with("spotify:album:") { catalog::album(link, uri, 0, PAGE).await? } else { catalog::playlist(link, uri, 0, PAGE).await? };
    Ok(tracks.into_iter().filter_map(|t| t.uri).collect())
}

// A folder moves as its whole range, markers and all.
async fn folder_range_uris(session: &librespot_core::Session, hash: &str) -> Result<Vec<String>, String> {
    let root = rootlist::read(session).await?;
    let items: Vec<&str> = root.contents.items.iter().map(|i| i.uri()).collect();
    let start = items.iter().position(|u| u.starts_with(&format!("spotify:start-group:{hash}:"))).ok_or("no such folder")?;
    let end = items.iter().position(|u| *u == format!("spotify:end-group:{hash}")).ok_or("no such folder")?;
    Ok(items[start..=end].iter().map(|u| (*u).to_owned()).collect())
}

#[cfg(test)]
mod tests {
    use librespot_protocol::playlist4_external::{Item, ItemAttributes, SelectedListContent};

    use super::*;

    #[test]
    fn the_rootlist_says_where_an_item_sits() {
        let mut root = SelectedListContent::default();
        let item = |u: &str, public: bool| Item { uri: Some(u.to_owned()), attributes: Some(ItemAttributes { public: Some(public), ..ItemAttributes::default() }).into(), ..Item::default() };
        root.contents.mut_or_insert_default().items = vec![
            item("spotify:start-group:f1:Road+trip", false),
            item("spotify:playlist:a", true),
            item("spotify:start-group:f2:Caf%C3%A9", false),
            item("spotify:end-group:f2", false),
            item("spotify:end-group:f1", false),
            item("spotify:playlist:b", false),
        ];
        let a = read_root(&root, "spotify:playlist:a");
        assert_eq!((a.parent.as_deref(), a.published), (Some("f1"), true));
        assert_eq!(a.folders, [("f1".to_owned(), "Road trip".to_owned()), ("f2".to_owned(), "Café".to_owned())]);
        assert_eq!(read_root(&root, "spotify:user:me:folder:f2").parent.as_deref(), Some("f1"));
        assert_eq!(read_root(&root, "spotify:playlist:b").parent, None);
        assert_eq!(Thing::from_uri("spotify:user:me:folder:f2", "x").map(|t| t.kind), Some(ItemKind::Folder));
        assert_eq!(Thing::from_uri("spotify:track:t", "x"), None);
    }
}
