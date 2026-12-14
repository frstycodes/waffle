// What the client browses, through your own session's pathfinder (internal.rs): your library with its filters
// and sorts, playlists, albums and Liked Songs a page at a time, artists, home, search, what you've saved, lyrics,
// and the changes you make to your library and playlists. Each answer is read into the client's own types here.
use librespot_core::Session;
use serde_json::{Value, json};

use super::{
    Track,
    internal::{self, query, query_as, tail},
    link::Link,
    listing::{Listing, ListingKind},
    model,
};

const LIBRARY: (&str, &str) = ("libraryV3", "83c39c86ce0bd2f045ba068154ef1bf7a75483951fa1c7f1bf28a77b9540f38c");
const PLAYLIST: (&str, &str) = ("fetchPlaylist", "9d10e82a075b6d371a5a8161fc8b1b802ca55971d52bb79d127a0251a432c57e");
const ALBUM: (&str, &str) = ("getAlbum", "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f");
const LIKED_TRACKS: (&str, &str) = ("fetchLibraryTracks", "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240");
const ARTIST: (&str, &str) = ("queryArtistOverview", "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7");
const HOME: (&str, &str) = ("home", "e8cedfc1aa7cc8bad7a83a3f39456164fbca7eb92dd626640a5910991ec898c0");
const SEARCH: (&str, &str) = ("searchDesktop", "dd4baf2c2759133c5422531bda654eadd8363589991778e0496abb8b9d9a40bc");
const BROWSE_ALL: (&str, &str) = ("browseAll", "dbd8b55e09a58afc52eab438bc228ba28fd72ac2f2148c6c26354980e4579001");
const BROWSE_PAGE: (&str, &str) = ("browsePage", "6725ed9af4252225fb94a93debf333e019889f1e2ee732642a3285d0f342ed2d");
const SAVED: (&str, &str) = ("areEntitiesInLibrary", "134337999233cc6fdd6b1e6dbf94841409f04a946c5c7b744b09ba0dfe5a85ed");
const EDITABLE: (&str, &str) = ("editablePlaylists", "d5c4b8096437dcc2ac9528c91dfcd299e35b747cda2f8f75d28f41f49c5092ba");
// One persisted query answers several operations; the name says which.
const ADD_TO_LIBRARY: (&str, &str) = ("addToLibrary", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148");
const REMOVE_FROM_LIBRARY: (&str, &str) = ("removeFromLibrary", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148");
const ADD_TO_PLAYLIST: (&str, &str) = ("addToPlaylist", "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a");
const REMOVE_FROM_PLAYLIST: (&str, &str) = ("removeFromPlaylist", "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a");
// Home's sections each list up to this many cards.
const SHELF: u32 = 10;
// Liked Songs is the library's pseudo-playlist; how many rows one library request may ask for.
pub const LIKED: &str = "spotify:collection:tracks";
const LIBRARY_PAGE: u32 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ItemKind {
    Liked,
    Playlist,
    Album,
    Artist,
    Folder,
}

// One row of your library.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LibraryItem {
    pub uri: String,
    pub name: String,
    pub kind: ItemKind,
    // "Playlist · frsty", "Album · Tame Impala", "Artist".
    pub subtitle: String,
    pub image: Option<String>,
    pub pinned: bool,
    // A playlist you can add songs to.
    pub editable: bool,
}

// What the library's head filters by and sorts on, as Spotify names them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Playlists,
    Albums,
    Artists,
}

impl Filter {
    pub const CHIPS: [Filter; 3] = [Self::Playlists, Self::Albums, Self::Artists];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Playlists => "Playlists",
            Self::Albums => "Albums",
            Self::Artists => "Artists",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Recents,
    RecentlyAdded,
    Alphabetical,
    Creator,
}

impl Order {
    pub const ALL: [Order; 4] = [Self::Recents, Self::RecentlyAdded, Self::Alphabetical, Self::Creator];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recents => "Recents",
            Self::RecentlyAdded => "Recently Added",
            Self::Alphabetical => "Alphabetical",
            Self::Creator => "Creator",
        }
    }
}

// Your library (or one of its folders) under `filter`, in `order`.
pub async fn library(link: &Link, filter: Filter, order: Order, folder: Option<String>) -> Result<Vec<LibraryItem>, String> {
    let filters: Vec<&str> = match filter {
        Filter::All => Vec::new(),
        other => vec![other.label()],
    };
    read_library(&link.session, &filters, order, folder, false).await
}

// What Spotify calls a new playlist: "My Playlist #N", N one past your folders and the playlists you can edit, as
// its web player counts them.
pub async fn new_playlist_name(session: &Session) -> Result<String, String> {
    let items = read_library(session, &[], Order::Recents, None, true).await?;
    let own = items.iter().filter(|i| i.kind == ItemKind::Folder || (i.kind == ItemKind::Playlist && i.editable)).count();
    Ok(format!("My Playlist #{}", own + 1))
}

// `flatten` lists what's inside folders too, the folders included.
async fn read_library(session: &Session, filters: &[&str], order: Order, folder: Option<String>, flatten: bool) -> Result<Vec<LibraryItem>, String> {
    let mut items = Vec::new();
    let mut offset = 0;
    // Spotify answers 50 at a time; a library is a few hundred rows, so it's read whole.
    loop {
        let variables = json!({ "filters": filters, "order": order.label(), "textFilter": "", "features": ["LIKED_SONGS", "YOUR_EPISODES"], "limit": LIBRARY_PAGE, "offset": offset, "flatten": flatten, "expandedFolders": [], "folderUri": folder, "includeFoldersWhenFlattening": true });
        let data = query_as(session, LIBRARY, variables).await?;
        let page = &data["me"]["libraryV3"];
        items.extend(page["items"].as_array().into_iter().flatten().filter_map(library_item));
        offset += LIBRARY_PAGE;
        if u64::from(offset) >= page["totalCount"].as_u64().unwrap_or(0) {
            return Ok(items);
        }
    }
}

fn library_item(entry: &Value) -> Option<LibraryItem> {
    let d = &entry["item"]["data"];
    let uri = d["uri"].as_str().or(entry["item"]["_uri"].as_str())?.to_owned();
    let name = d["name"].as_str().or(d["profile"]["name"].as_str())?.to_owned();
    let names = |v: &Value| v["items"].as_array().into_iter().flatten().filter_map(|a| a["profile"]["name"].as_str()).collect::<Vec<_>>().join(", ");
    let (kind, subtitle, sources) = match d["__typename"].as_str()? {
        "PseudoPlaylist" => (ItemKind::Liked, format!("Playlist · {} songs", d["count"].as_u64().unwrap_or(0)), &d["image"]["sources"]),
        "Playlist" => (ItemKind::Playlist, format!("Playlist · {}", d["ownerV2"]["data"]["name"].as_str().unwrap_or_default()), &d["images"]["items"][0]["sources"]),
        "Album" => (ItemKind::Album, format!("Album · {}", names(&d["artists"])), &d["coverArt"]["sources"]),
        "Artist" => (ItemKind::Artist, "Artist".to_owned(), &d["visuals"]["avatarImage"]["sources"]),
        "Folder" => (ItemKind::Folder, "Folder".to_owned(), &Value::Null),
        _ => return None,
    };
    Some(LibraryItem {
        uri,
        name,
        kind,
        subtitle,
        image: smallest(sources),
        pinned: entry["pinned"] == true,
        editable: kind == ItemKind::Liked || d["currentUserCapabilities"]["canEditItems"] == true,
    })
}

// A playlist's details and rows `offset..offset+limit`, and how many it has.
pub async fn playlist(link: &Link, uri: &str, offset: u32, limit: u32) -> Result<(Listing, Vec<Track>, u32), String> {
    let variables = json!({ "uri": uri, "offset": offset, "limit": limit, "enableWatchFeedEntrypoint": false, "includeEpisodeContentRatingsV2": false });
    let data = query(link, PLAYLIST, variables).await?;
    Ok(read_playlist(uri, &data["playlistV2"]))
}

fn read_playlist(uri: &str, p: &Value) -> (Listing, Vec<Track>, u32) {
    let mut listing = Listing::new(uri.to_owned(), ListingKind::Playlist, p["name"].as_str().unwrap_or_default().to_owned());
    listing.byline = p["ownerV2"]["data"]["name"].as_str().unwrap_or_default().to_owned();
    listing.description = p["description"].as_str().filter(|d| !d.is_empty()).map(strip_tags);
    listing.cover = largest(&p["images"]["items"][0]["sources"]);
    listing.editable = p["currentUserCapabilities"]["canEditItems"] == true;
    listing.own = p["currentUserCapabilities"]["canEditMetadata"] == true;
    let content = &p["content"];
    let tracks = content["items"].as_array().into_iter().flatten().filter_map(|i| row(&i["itemV2"]["data"], i)).collect();
    (listing, tracks, content["totalCount"].as_u64().unwrap_or(0) as u32)
}

// Whether you own a playlist (may edit its details) and may say who can see it.
pub async fn capabilities(link: &Link, uri: &str) -> Result<(bool, bool), String> {
    let variables = json!({ "uri": uri, "offset": 0, "limit": 0, "enableWatchFeedEntrypoint": false, "includeEpisodeContentRatingsV2": false });
    let caps = &query(link, PLAYLIST, variables).await?["playlistV2"]["currentUserCapabilities"];
    Ok((caps["canEditMetadata"] == true, caps["canAdministratePermissions"] == true))
}

// An album's details and rows `offset..offset+limit`, and how many it has.
pub async fn album(link: &Link, uri: &str, offset: u32, limit: u32) -> Result<(Listing, Vec<Track>, u32), String> {
    let data = query(link, ALBUM, json!({ "uri": uri, "locale": "", "offset": offset, "limit": limit })).await?;
    Ok(read_album(uri, &data["albumUnion"]))
}

fn read_album(uri: &str, a: &Value) -> (Listing, Vec<Track>, u32) {
    let mut listing = Listing::new(uri.to_owned(), ListingKind::Album, a["name"].as_str().unwrap_or_default().to_owned());
    listing.byline = names(&a["artists"]);
    listing.cover = largest(&a["coverArt"]["sources"]);
    listing.released = a["date"]["isoString"].as_str().and_then(|d| d.get(..4)).map(str::to_owned);
    listing.label = a["copyright"]["items"][0]["text"].as_str().map(str::to_owned);
    // Album rows leave the album out; every row shares this one.
    let album = json!({ "uri": uri, "name": a["name"], "type": a["type"], "coverArt": a["coverArt"] });
    let tracks = a["tracksV2"]["items"].as_array().into_iter().flatten().filter_map(|i| {
        let mut t = i["track"].clone();
        t["__typename"] = "Track".into();
        t["albumOfTrack"] = album.clone();
        row(&t, i)
    });
    (listing, tracks.collect(), a["tracksV2"]["totalCount"].as_u64().unwrap_or(0) as u32)
}

// Liked Songs, rows `offset..offset+limit`, and how many there are.
pub async fn liked(link: &Link, offset: u32, limit: u32) -> Result<(Listing, Vec<Track>, u32), String> {
    let data = query(link, LIKED_TRACKS, json!({ "offset": offset, "limit": limit })).await?;
    let page = &data["me"]["library"]["tracks"];
    let tracks = page["items"].as_array().into_iter().flatten().filter_map(|i| row(&liked_track(i), i)).collect();
    let mut listing = Listing::new(LIKED.to_owned(), ListingKind::Liked, "Liked Songs".to_owned());
    listing.editable = true;
    Ok((listing, tracks, page["totalCount"].as_u64().unwrap_or(0) as u32))
}

// A Liked Songs row names its song outside the song's details.
fn liked_track(entry: &Value) -> Value {
    let mut t = entry["track"]["data"].clone();
    t["uri"] = entry["track"]["_uri"].clone();
    t
}

// A card for an album, a playlist or an artist, as home, search and an artist's page show them.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Card {
    pub uri: String,
    pub name: String,
    pub subtitle: String,
    pub image: Option<String>,
    // People are round.
    pub round: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub title: String,
    pub cards: Vec<Card>,
}

// One of the things a card stands for, from any of pathfinder's wrappers.
fn card(d: &Value) -> Option<Card> {
    let d = if d["data"].is_object() { &d["data"] } else { d };
    let uri = d["uri"].as_str()?.to_owned();
    let (name, subtitle, sources, round) = match d["__typename"].as_str()? {
        "Playlist" => (d["name"].as_str()?, d["description"].as_str().filter(|s| !s.is_empty()).map(strip_tags).unwrap_or_else(|| format!("By {}", d["ownerV2"]["data"]["name"].as_str().unwrap_or_default())), &d["images"]["items"][0]["sources"], false),
        "Album" => {
            let year = d["date"]["year"].as_u64().map(|y| format!("{y} · ")).unwrap_or_default();
            (d["name"].as_str()?, format!("{year}{}", names(&d["artists"])), &d["coverArt"]["sources"], false)
        }
        "Artist" => (d["profile"]["name"].as_str()?, "Artist".to_owned(), &d["visuals"]["avatarImage"]["sources"], true),
        _ => return None,
    };
    Some(Card { uri, name: name.to_owned(), subtitle, image: middle(sources), round })
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Home {
    pub greeting: String,
    pub shelves: Vec<Shelf>,
}

pub async fn home(link: &Link) -> Result<Home, String> {
    let zone = iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_owned());
    let variables = json!({ "includeHomeChapterVideoCards": false, "homeEndUserIntegration": "INTEGRATION_WEB_PLAYER", "timeZone": zone, "sp_t": "", "facet": "", "sectionItemsLimit": SHELF, "includeEpisodeContentRatingsV2": false });
    Ok(read_home(&query(link, HOME, variables).await?["home"]))
}

fn read_home(h: &Value) -> Home {
    let sections = h["sectionContainer"]["sections"]["items"].as_array().into_iter().flatten();
    // Generic sections are the shelves; the rest (shorts, one-card feeds) are Spotify's mobile surfaces.
    let shelves = sections.filter(|s| s["data"]["__typename"] == "HomeGenericSectionData").filter_map(|s| {
        let title = s["data"]["title"]["transformedLabel"].as_str().or(s["data"]["title"]["text"].as_str())?.to_owned();
        let cards: Vec<Card> = s["sectionItems"]["items"].as_array().into_iter().flatten().filter_map(|i| card(&i["content"])).collect();
        (!cards.is_empty()).then_some(Shelf { title, cards })
    });
    Home { greeting: h["greeting"]["transformedLabel"].as_str().unwrap_or("Good day").to_owned(), shelves: shelves.collect() }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Artist {
    pub uri: String,
    pub name: String,
    pub header: Option<String>,
    pub avatar: Option<String>,
    pub verified: bool,
    pub listeners: Option<u64>,
    pub followers: Option<u64>,
    // Their place among all artists by monthly listeners; Spotify sends 0 when it ranks them nowhere.
    pub world_rank: Option<u64>,
    // Where they're listened to most: city, country code, listeners.
    pub cities: Vec<(String, String, u64)>,
    // Their own pages elsewhere: what Spotify names the site, and the address.
    pub links: Vec<(String, String)>,
    pub gallery: Vec<String>,
    pub biography: Option<String>,
    // Popular: each with its play count.
    pub top: Vec<(Track, Option<u64>)>,
    pub releases: Vec<Card>,
    pub related: Vec<Card>,
    pub appears_on: Vec<Card>,
    pub playlists: Vec<Card>,
}

pub async fn artist(link: &Link, uri: &str) -> Result<Artist, String> {
    let data = query(link, ARTIST, json!({ "uri": uri, "locale": "", "preReleaseV2": false, "includeMusicVideoPreviews": false })).await?;
    Ok(read_artist(uri, &data["artistUnion"]))
}

fn read_artist(uri: &str, a: &Value) -> Artist {
    let list = |v: &Value| v["items"].as_array().cloned().unwrap_or_default();
    let top: Vec<(Track, Option<u64>)> = list(&a["discography"]["topTracks"]).iter().filter_map(|i| {
        let mut t = i["track"].clone();
        t["__typename"] = "Track".into();
        let plays = t["playcount"].as_str().and_then(|p| p.parse().ok());
        row(&t, i).map(|t| (t, plays))
    }).collect();
    let release = |r: &Value| {
        let mut r = r.clone();
        r["__typename"] = "Album".into();
        r["artists"] = json!({ "items": [] });
        card(&r).map(|mut c| {
            let kind = r["type"].as_str().map(|t| t[..1].to_owned() + &t[1..].to_lowercase()).unwrap_or_default();
            c.subtitle = format!("{} · {kind}", r["date"]["year"]);
            c
        })
    };
    let releases = list(&a["discography"]["popularReleasesAlbums"]).iter().filter_map(release).collect();
    let appears_on = list(&a["relatedContent"]["appearsOn"]).iter().filter_map(|i| card(&{
        let mut r = i["releases"]["items"][0].clone();
        r["__typename"] = "Album".into();
        r
    })).collect();
    let related = list(&a["relatedContent"]["relatedArtists"]).iter().filter_map(|r| card(&{
        let mut r = r.clone();
        r["__typename"] = "Artist".into();
        r
    })).collect();
    let playlists = list(&a["relatedContent"]["featuringV2"]).iter().filter_map(card).collect();
    Artist {
        uri: uri.to_owned(),
        name: a["profile"]["name"].as_str().unwrap_or_default().to_owned(),
        header: largest(&a["headerImage"]["data"]["sources"]),
        avatar: middle(&a["visuals"]["avatarImage"]["sources"]),
        verified: a["onPlatformReputationTrait"]["verification"]["isVerified"] == true,
        listeners: a["stats"]["monthlyListeners"].as_u64(),
        followers: a["stats"]["followers"].as_u64(),
        world_rank: a["stats"]["worldRank"].as_u64().filter(|r| *r > 0),
        cities: list(&a["stats"]["topCities"]).iter().filter_map(|c| Some((c["city"].as_str()?.to_owned(), c["country"].as_str().unwrap_or_default().to_owned(), c["numberOfListeners"].as_u64()?))).collect(),
        links: list(&a["profile"]["externalLinks"]).iter().filter_map(|l| Some((l["name"].as_str()?.to_owned(), l["url"].as_str()?.to_owned()))).collect(),
        gallery: list(&a["visuals"]["gallery"]).iter().filter_map(|g| largest(&g["sources"])).collect(),
        biography: a["profile"]["biography"]["text"].as_str().filter(|b| !b.is_empty()).map(strip_tags),
        top,
        releases,
        related,
        appears_on,
        playlists,
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Found {
    pub top: Option<Card>,
    pub tracks: Vec<Track>,
    pub artists: Vec<Card>,
    pub albums: Vec<Card>,
    pub playlists: Vec<Card>,
}

pub async fn search(link: &Link, q: &str) -> Result<Found, String> {
    let variables = json!({ "searchTerm": q, "offset": 0, "limit": SHELF, "numberOfTopResults": 5, "includeAudiobooks": false, "includeArtistHasConcertsField": false, "includePreReleases": false, "includeAlbumPreReleases": false, "includeAuthors": false, "includeEpisodeContentRatingsV2": false });
    Ok(read_search(&query(link, SEARCH, variables).await?["searchV2"]))
}

fn read_search(s: &Value) -> Found {
    let cards = |v: &Value| v["items"].as_array().into_iter().flatten().filter_map(card).collect::<Vec<_>>();
    let tracks = s["tracksV2"]["items"].as_array().into_iter().flatten().filter_map(|i| row(&i["item"]["data"], &Value::Null)).collect();
    Found {
        top: s["topResultsV2"]["itemsV2"].as_array().into_iter().flatten().find_map(|i| card(&i["item"])),
        tracks,
        artists: cards(&s["artists"]),
        albums: cards(&s["albumsV2"]),
        playlists: cards(&s["playlists"]),
    }
}

// Whether each of `uris` is in your library (a song in Liked Songs), in order.
pub async fn saved(link: &Link, uris: &[String]) -> Result<Vec<bool>, String> {
    let data = query(link, SAVED, json!({ "uris": uris })).await?;
    Ok(data["lookup"].as_array().into_iter().flatten().map(|l| l["data"]["saved"] == true).collect())
}

// Puts `uris` in your library (a song into Liked Songs), or takes them out.
pub async fn save(link: &Link, uris: &[String], on: bool) -> Result<(), String> {
    let op = if on { ADD_TO_LIBRARY } else { REMOVE_FROM_LIBRARY };
    query(link, op, json!({ "libraryItemUris": uris, "interactionId": null })).await.map(|_| ())
}

// Playlists you can add to, and whether `uri` is in each already.
pub async fn editable(link: &Link, uri: &str) -> Result<Vec<(LibraryItem, bool)>, String> {
    let data = query(link, EDITABLE, json!({ "offset": 0, "limit": 200, "textFilter": "", "uris": [uri] })).await?;
    let items = data["me"]["editablePlaylists"]["items"].as_array().cloned().unwrap_or_default();
    let editable = |i: &Value| library_item(i).map(|item| LibraryItem { editable: true, subtitle: "Playlist".to_owned(), ..item });
    Ok(items.iter().filter_map(|i| Some((editable(i)?, i["curates"] == true))).collect())
}

// Adds songs at the playlist's end.
pub async fn add_to_playlist(link: &Link, playlist: &str, uris: &[String]) -> Result<(), String> {
    let variables = json!({ "playlistUri": playlist, "playlistItemUris": uris, "newPosition": { "moveType": "BOTTOM_OF_PLAYLIST", "fromUid": null }, "interactionId": null });
    query(link, ADD_TO_PLAYLIST, variables).await.map(|_| ())
}

// Takes rows out of a playlist by their places in it.
pub async fn remove_from_playlist(link: &Link, playlist: &str, uids: &[String]) -> Result<(), String> {
    query(link, REMOVE_FROM_PLAYLIST, json!({ "playlistUri": playlist, "uids": uids })).await.map(|_| ())
}

// Where `track` sits in `playlist`, to take it out by: read a page at a time until it turns up.
pub async fn place_in(link: &Link, playlist: &str, track: &str) -> Result<Option<String>, String> {
    let mut offset = 0;
    loop {
        let (_, rows, total) = self::playlist(link, playlist, offset, super::listing::PAGE).await?;
        if let Some(uid) = rows.iter().find(|t| t.uri.as_deref() == Some(track)).and_then(|t| t.uid.clone()) {
            return Ok(Some(uid));
        }
        offset += super::listing::PAGE;
        if offset >= total || offset >= PLACE_SCAN {
            return Ok(None);
        }
    }
}

// How far into a playlist `place_in` reads before giving up: ten pages.
const PLACE_SCAN: u32 = 1000;

// A song's words, line by line with when each starts; None where Spotify has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<(i64, String)>,
}

pub async fn lyrics(link: &Link, track_uri: &str) -> Result<Option<Lyrics>, String> {
    let id = librespot_core::SpotifyId::from_base62(tail(track_uri)).map_err(|e| e.to_string())?;
    match link.session.spclient().get_lyrics(&id).await {
        Ok(bytes) => Ok(read_lyrics(&serde_json::from_slice(&bytes).map_err(|e| e.to_string())?)),
        // Spotify answers 404 for a song without lyrics.
        Err(e) if e.to_string().contains("404") || e.to_string().contains("NotFound") => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn read_lyrics(body: &Value) -> Option<Lyrics> {
    let l = &body["lyrics"];
    let lines: Vec<(i64, String)> = l["lines"].as_array()?.iter().map(|line| (line["startTimeMs"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0), line["words"].as_str().unwrap_or_default().to_owned())).collect();
    (!lines.is_empty()).then(|| Lyrics { synced: l["syncType"] == "LINE_SYNCED", lines })
}

fn names(artists: &Value) -> String {
    artists["items"].as_array().into_iter().flatten().filter_map(|a| a["profile"]["name"].as_str()).collect::<Vec<_>>().join(", ")
}

// A pathfinder row as a track, with when it was added and its place in the list.
pub(super) fn row(track: &Value, entry: &Value) -> Option<Track> {
    let mut t = internal::track(track)?;
    t["added_at"] = entry["addedAt"]["isoString"].clone();
    t["uid"] = entry["uid"].clone();
    model::track(&t)
}

// Pathfinder's image sources, the one for a cover and the one for a row.
pub(super) fn largest(sources: &Value) -> Option<String> {
    sized(sources).last().map(|(_, u)| u.clone())
}

// The size cards draw at: the second smallest of Spotify's three (300px), else what there is.
pub(super) fn middle(sources: &Value) -> Option<String> {
    let all = sized(sources);
    all.get(all.len() / 2).map(|(_, u)| u.clone())
}

pub(super) fn smallest(sources: &Value) -> Option<String> {
    sized(sources).first().map(|(_, u)| u.clone())
}

fn sized(sources: &Value) -> Vec<(u64, String)> {
    let mut all: Vec<(u64, String)> = sources.as_array().into_iter().flatten().filter_map(|s| { let url = s["url"].as_str()?; Some((s["width"].as_u64().unwrap_or_else(|| internal::width_in(url)), url.to_owned())) }).collect();
    all.sort_by_key(|(w, _)| *w);
    all
}

// Spotify's descriptions carry links as HTML; the client shows the words.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&#x27;", "'").replace("&quot;", "\"")
}

// A tile of Browse all, or of a genre's own grid: a genre or mood, in its colour, with a picture.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Genre {
    pub uri: String,
    pub title: String,
    pub color: Option<String>,
    pub image: Option<String>,
}

// A genre's page: its name and colour, Spotify's shelves for it, and the narrower genres inside it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct GenrePage {
    pub title: String,
    pub color: Option<String>,
    pub shelves: Vec<Shelf>,
    pub genres: Vec<Genre>,
}

pub async fn browse_all(link: &Link) -> Result<Vec<Genre>, String> {
    let variables = json!({ "pagePagination": { "offset": 0, "limit": 10 }, "sectionPagination": { "offset": 0, "limit": 99 }, "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER" });
    Ok(genres(&query(link, BROWSE_ALL, variables).await?["browseStart"]["sections"]))
}

pub async fn genre(link: &Link, uri: &str) -> Result<GenrePage, String> {
    let variables = json!({ "pagePagination": { "offset": 0, "limit": 10 }, "sectionPagination": { "offset": 0, "limit": SHELF }, "uri": uri, "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER", "includeEpisodeContentRatingsV2": false });
    Ok(read_genre(&query(link, BROWSE_PAGE, variables).await?["browse"]))
}

fn read_genre(b: &Value) -> GenrePage {
    let sections = b["sections"]["items"].as_array().into_iter().flatten();
    let shelves = sections.filter(|s| s["data"]["__typename"] == "BrowseGenericSectionData").filter_map(|s| {
        let title = s["data"]["title"]["transformedLabel"].as_str()?.to_owned();
        let cards: Vec<Card> = s["sectionItems"]["items"].as_array().into_iter().flatten().filter_map(|i| card(&i["content"])).collect();
        (!cards.is_empty()).then_some(Shelf { title, cards })
    });
    GenrePage { title: b["header"]["title"]["transformedLabel"].as_str().unwrap_or_default().to_owned(), color: b["header"]["color"]["hex"].as_str().map(str::to_owned), shelves: shelves.collect(), genres: genres(&b["sections"]) }
}

// The genre tiles in a page's grid sections.
fn genres(sections: &Value) -> Vec<Genre> {
    let grids = sections["items"].as_array().into_iter().flatten().filter(|s| s["data"]["__typename"] == "BrowseGridSectionData");
    grids.flat_map(|s| s["sectionItems"]["items"].as_array().into_iter().flatten()).filter_map(genre_tile).collect()
}

fn genre_tile(item: &Value) -> Option<Genre> {
    let face = &item["content"]["data"]["data"]["cardRepresentation"];
    Some(Genre {
        uri: item["uri"].as_str()?.to_owned(),
        title: face["title"]["transformedLabel"].as_str()?.to_owned(),
        color: face["backgroundColor"]["hex"].as_str().map(str::to_owned),
        image: face["artwork"]["sources"][0]["url"].as_str().map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_reads_genre_tiles_and_a_genre_page() {
        let tile = json!({ "uri": "spotify:page:music", "content": { "data": { "data": { "cardRepresentation": { "title": { "transformedLabel": "Music" }, "backgroundColor": { "hex": "#dc148c" }, "artwork": { "sources": [{ "url": "art" }] } } } } } });
        let odd = json!({ "uri": "spotify:page:x", "content": { "data": { "__typename": "BrowseClientFeature" } } });
        let grid = json!({ "data": { "__typename": "BrowseGridSectionData" }, "sectionItems": { "items": [tile, odd] } });
        let playlist = json!({ "content": { "data": { "__typename": "Playlist", "uri": "spotify:playlist:p", "name": "Fresh", "description": "", "ownerV2": { "data": { "name": "Spotify" } }, "images": { "items": [{ "sources": [] }] } } } });
        let shelf = json!({ "data": { "__typename": "BrowseGenericSectionData", "title": { "transformedLabel": "New" } }, "sectionItems": { "items": [playlist] } });
        let page = read_genre(&json!({ "header": { "title": { "transformedLabel": "Music" }, "color": { "hex": "#DC148C" } }, "sections": { "items": [shelf, grid] } }));
        assert_eq!(page.genres, vec![Genre { uri: "spotify:page:music".into(), title: "Music".into(), color: Some("#dc148c".into()), image: Some("art".into()) }]);
        assert_eq!((page.title.as_str(), page.shelves.len(), page.shelves[0].cards[0].name.as_str()), ("Music", 1, "Fresh"));
    }

    #[test]
    fn library_rows_read_each_kind() {
        let liked = json!({ "pinned": true, "item": { "_uri": LIKED, "data": { "__typename": "PseudoPlaylist", "name": "Liked Songs", "uri": LIKED, "count": 127, "image": { "sources": [{ "url": "big", "width": 640 }, { "url": "small", "width": 64 }] } } } });
        let album = json!({ "item": { "data": { "__typename": "Album", "uri": "spotify:album:a", "name": "Currents", "artists": { "items": [{ "profile": { "name": "Tame Impala" } }] }, "coverArt": { "sources": [] } } } });
        let liked = library_item(&liked).expect("liked");
        assert_eq!((liked.kind, liked.subtitle.as_str(), liked.image.as_deref(), liked.pinned, liked.editable), (ItemKind::Liked, "Playlist · 127 songs", Some("small"), true, true));
        assert_eq!(library_item(&album).map(|a| a.subtitle), Some("Album · Tame Impala".into()));
        assert!(library_item(&json!({ "item": { "data": { "__typename": "Episode" } } })).is_none());
    }

    #[test]
    fn a_playlist_page_reads_its_details_and_rows() {
        let track = json!({ "__typename": "Track", "uri": "spotify:track:t", "name": "DtMF", "trackDuration": { "totalMilliseconds": 237117 }, "artists": { "items": [] }, "albumOfTrack": { "uri": "spotify:album:b", "coverArt": { "sources": [] } } });
        let p = json!({ "name": "Hits", "description": "<a href=\"x\">Bad Bunny</a> &amp; more", "ownerV2": { "data": { "name": "Spotify" } }, "currentUserCapabilities": { "canEditItems": false },
            "content": { "totalCount": 50, "items": [{ "uid": "u1", "addedAt": { "isoString": "2026-11-06T05:02:41Z" }, "itemV2": { "data": track } }] } });
        let (listing, tracks, total) = read_playlist("spotify:playlist:p", &p);
        assert_eq!((listing.title.as_str(), listing.byline.as_str(), listing.description.as_deref(), total), ("Hits", "Spotify", Some("Bad Bunny & more"), 50));
        assert_eq!((tracks[0].uid.as_deref(), tracks[0].added_at.as_deref()), (Some("u1"), Some("2026-11-06T05:02:41Z")));
    }
}
