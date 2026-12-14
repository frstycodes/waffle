// A list of songs as the client holds it: a playlist, an album or Liked Songs, sized to its whole length from the
// first page and filled a page at a time as the rows come into view, as Spotify's own track list does. Sorting,
// finding and picking rows read it through `order`, which maps what's shown to where each row sits.
use std::collections::{BTreeSet, HashSet};

use super::Track;

// Rows Spotify sends per request; the list fetches whichever pages the visible rows touch.
pub const PAGE: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ListingKind {
    Playlist,
    Album,
    Liked,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Listing {
    pub uri: String,
    pub kind: ListingKind,
    pub title: String,
    // Who made it: the playlist's owner, the album's artists.
    pub byline: String,
    pub description: Option<String>,
    pub cover: Option<String>,
    // Your own playlist, whose songs you can take out.
    pub editable: bool,
    // A playlist you own, whose name and description you can edit.
    pub own: bool,
    // An album's year and its label line.
    pub released: Option<String>,
    pub label: Option<String>,
    // One slot per song in the list; None until its page arrives.
    pub rows: Vec<Option<Track>>,
    // Pages asked for (in flight or in), and those Spotify refused.
    pub requested: HashSet<u32>,
    pub failed: HashSet<u32>,
}

impl Listing {
    pub fn new(uri: String, kind: ListingKind, title: String) -> Self {
        Self { uri, kind, title, byline: String::new(), description: None, cover: None, editable: false, own: false, released: None, label: None, rows: Vec::new(), requested: HashSet::new(), failed: HashSet::new() }
    }

    // A list read back from the cache: pages that were asked for but never came are asked for again.
    pub fn restored(mut self) -> Self {
        self.failed.clear();
        let rows = &self.rows;
        self.requested.retain(|p| rows.get((p * PAGE) as usize).is_some_and(Option::is_some));
        self
    }

    pub fn total(&self) -> usize {
        self.rows.len()
    }

    // Takes a page in at `offset`, growing the list to `total` (Spotify says it with every page).
    pub fn fill(&mut self, offset: u32, total: u32, tracks: Vec<Track>) {
        self.rows.resize(total as usize, None);
        for (i, t) in tracks.into_iter().enumerate() {
            if let Some(slot) = self.rows.get_mut(offset as usize + i) {
                *slot = Some(t);
            }
        }
        self.failed.remove(&(offset / PAGE));
    }

    pub fn refused(&mut self, page: u32) {
        self.requested.remove(&page);
        self.failed.insert(page);
    }

    // The pages rows `from..to` touch that nobody asked for yet; marks them asked.
    pub fn wanted(&mut self, from: usize, to: usize) -> Vec<u32> {
        let to = to.min(self.rows.len());
        if from >= to {
            return Vec::new();
        }
        let pages = (from as u32 / PAGE)..=((to as u32 - 1) / PAGE);
        pages.filter(|p| self.requested.insert(*p)).collect()
    }

    // Every page not asked for yet: sorting and finding need the whole list.
    pub fn every_page(&mut self) -> Vec<u32> {
        self.wanted(0, self.rows.len())
    }

    pub fn complete(&self) -> bool {
        self.rows.iter().all(Option::is_some)
    }

    pub fn loaded(&self) -> impl Iterator<Item = &Track> {
        self.rows.iter().flatten()
    }

    pub fn duration_ms(&self) -> Option<i64> {
        self.complete().then(|| self.loaded().map(|t| t.duration_ms).sum())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Custom,
    Title,
    Artist,
    Album,
    Added,
    Duration,
}

impl SortKey {
    pub const ALL: [SortKey; 6] = [Self::Custom, Self::Title, Self::Artist, Self::Album, Self::Added, Self::Duration];

    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom order",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Added => "Date added",
            Self::Duration => "Duration",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Sort {
    // A header click: that column ascending, then descending, then back to the list's own order.
    pub fn clicked(self, key: SortKey) -> Self {
        match (self.key == key, self.descending) {
            (false, _) => Sort { key, descending: false },
            (true, false) => Sort { key, descending: true },
            (true, true) => Sort::default(),
        }
    }

    // Whether showing it needs every row first.
    pub fn needs_all(self, find: &str) -> bool {
        self.key != SortKey::Custom || !find.trim().is_empty()
    }
}

// The rows to show, as indices into `rows`, in the order picked and narrowed to what `find` matches. Rows not
// loaded yet keep their place under the list's own order and are left out of any other.
pub fn order(rows: &[Option<Track>], sort: Sort, find: &str) -> Vec<usize> {
    let find = find.trim().to_lowercase();
    if sort.key == SortKey::Custom && find.is_empty() {
        return (0..rows.len()).collect();
    }
    let matches = |t: &Track| find.is_empty() || t.name.to_lowercase().contains(&find) || t.album.to_lowercase().contains(&find) || t.artists.iter().any(|(_, a)| a.to_lowercase().contains(&find));
    let mut shown: Vec<usize> = rows.iter().enumerate().filter_map(|(i, t)| t.as_ref().filter(|t| matches(t)).map(|_| i)).collect();
    let key = |i: &usize| rows[*i].as_ref().map(|t| sort_key(t, sort.key, *i)).unwrap_or_default();
    if sort.key != SortKey::Custom {
        shown.sort_by_cached_key(key);
    }
    if sort.descending {
        shown.reverse();
    }
    shown
}

fn sort_key(t: &Track, key: SortKey, index: usize) -> (String, i64) {
    let first_artist = || t.artists.first().map(|(_, a)| a.to_lowercase()).unwrap_or_default();
    match key {
        SortKey::Custom => (String::new(), index as i64),
        SortKey::Title => (t.name.to_lowercase(), index as i64),
        SortKey::Artist => (first_artist(), index as i64),
        SortKey::Album => (t.album.to_lowercase(), index as i64),
        SortKey::Added => (t.added_at.clone().unwrap_or_default(), index as i64),
        SortKey::Duration => (String::new(), t.duration_ms),
    }
}

// Rows picked in the list, by their place in `rows`; the anchor is where a shift-click range starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub picked: BTreeSet<usize>,
    anchor: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    // A plain click: this row alone.
    Only,
    // ⌘-click: this row in or out, the rest as they are.
    Toggle,
    // ⇧-click: every shown row from the anchor to this one.
    Range,
}

impl Selection {
    pub fn pick(&mut self, row: usize, how: Pick, shown: &[usize]) {
        match how {
            Pick::Only => {
                self.picked = BTreeSet::from([row]);
                self.anchor = Some(row);
            }
            Pick::Toggle => {
                if !self.picked.remove(&row) {
                    self.picked.insert(row);
                }
                self.anchor = Some(row);
            }
            Pick::Range => {
                let place = |r: usize| shown.iter().position(|s| *s == r);
                let (Some(from), Some(to)) = (self.anchor.and_then(place), place(row)) else { return self.pick(row, Pick::Only, shown) };
                let (a, b) = if from <= to { (from, to) } else { (to, from) };
                self.picked = shown[a..=b].iter().copied().collect();
            }
        }
    }

    pub fn clear(&mut self) -> bool {
        self.anchor = None;
        !std::mem::take(&mut self.picked).is_empty()
    }

    pub fn has(&self, row: usize) -> bool {
        self.picked.contains(&row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restored_list_asks_again_for_pages_that_never_came() {
        let mut l = Listing::new("spotify:playlist:p".into(), ListingKind::Playlist, "P".into());
        l.fill(0, PAGE * 3, vec![Track::default()]);
        l.requested.extend([0, 1]);
        l.refused(2);
        let l = l.restored();
        assert_eq!((l.requested.iter().copied().collect::<Vec<_>>(), l.failed.is_empty()), (vec![0], true));
    }

    fn song(name: &str, artist: &str, ms: i64) -> Option<Track> {
        Some(Track { name: name.into(), artists: vec![("a".into(), artist.into())], duration_ms: ms, uri: Some(format!("spotify:track:{name}")), ..Track::default() })
    }

    #[test]
    fn a_list_is_sized_from_its_first_page_and_fetches_what_comes_into_view() {
        let mut list = Listing::new("spotify:playlist:p".into(), ListingKind::Playlist, "P".into());
        list.fill(0, 250, vec![song("a", "x", 1).expect("a song")]);
        list.requested.insert(0);
        assert_eq!((list.total(), list.complete()), (250, false));
        assert_eq!(list.wanted(90, 130), vec![1], "page 0 is in; rows 100–129 sit on page 1");
        assert!(list.wanted(110, 120).is_empty(), "asked once");
        assert_eq!(list.every_page(), vec![2]);
        list.refused(2);
        assert!(list.failed.contains(&2) && !list.requested.contains(&2));
        assert_eq!(list.wanted(240, 999), vec![2], "a refused page is asked again when it comes back into view");
    }

    #[test]
    fn sorting_and_finding_order_the_shown_rows() {
        let rows = vec![song("Zebra", "Beta", 300), song("apple", "Alpha", 100), None, song("Mango", "Alpha", 200)];
        assert_eq!(order(&rows, Sort::default(), ""), vec![0, 1, 2, 3], "the list's own order keeps unloaded rows");
        assert_eq!(order(&rows, Sort { key: SortKey::Title, descending: false }, ""), vec![1, 3, 0]);
        assert_eq!(order(&rows, Sort { key: SortKey::Duration, descending: true }, ""), vec![0, 3, 1]);
        assert_eq!(order(&rows, Sort::default(), "alpha"), vec![1, 3], "finds by artist too");
        let header = Sort::default().clicked(SortKey::Title);
        assert_eq!((header.clicked(SortKey::Title).descending, header.clicked(SortKey::Title).clicked(SortKey::Title)), (true, Sort::default()));
    }

    #[test]
    fn rows_pick_as_a_desktop_list_does() {
        let shown = vec![4, 2, 7, 1];
        let mut s = Selection::default();
        s.pick(2, Pick::Only, &shown);
        s.pick(1, Pick::Range, &shown);
        assert_eq!(s.picked.iter().copied().collect::<Vec<_>>(), vec![1, 2, 7], "the range runs in shown order");
        s.pick(7, Pick::Toggle, &shown);
        assert!(!s.has(7) && s.has(1));
        assert!(s.clear() && !s.clear());
        s.pick(4, Pick::Range, &shown);
        assert_eq!(s.picked.len(), 1, "no anchor: a range is one row");
    }
}
