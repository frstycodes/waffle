//! Favorite emoji, stickers and GIFs, kept on the account in settings-proto type 2 (FrecencyUserSettings):
//! `favorite_gifs` 2 { gifs 1: map<url, { format 1, src 2, width 3, height 4, order 5 }>, hide_tooltip 2 },
//! `favorite_stickers` 3 { sticker_ids 1: repeated fixed64 }, `favorite_emojis` 5 { emojis 1: repeated string }.
//! A change reads the account's list again, changes that, and writes the one field whole.
use std::{collections::HashSet, rc::Rc};

use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::{App, Context, Div, SharedString, div, prelude::*};

use crate::{
    Waffle,
    discord::{Emoji, Gif, Sticker},
    frecency_sync::{SETTINGS_TYPE, key},
    icons::Glyph,
    menu::{Entry, item},
    ui,
};

const GIFS: u64 = 2;
const STICKERS: u64 = 3;
const EMOJIS: u64 = 5;
const MOST: usize = 250;
// The size a list of GIFs may reach once encoded.
const GIF_BYTES: usize = 762_880;
// The size a copied sticker link asks for.
const STICKER_LINK: u32 = 160;
const GIF_IMAGE: u64 = 1;
const GIF_VIDEO: u64 = 2;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FavoriteGif {
    // What a pick sends.
    pub url: String,
    format: u64,
    pub src: String,
    pub width: u32,
    pub height: u32,
    order: u64,
}

impl FavoriteGif {
    pub(crate) fn new(url: &str, src: &str, width: f32, height: f32) -> Self {
        let path = src.split('?').next().unwrap_or(src);
        let video = [".mp4", ".webm"].iter().any(|end| path.ends_with(end));
        Self { url: url.to_owned(), format: if video { GIF_VIDEO } else { GIF_IMAGE }, src: src.to_owned(), width: width as u32, height: height as u32, order: 0 }
    }

    pub(crate) fn tile(&self) -> Gif {
        Gif { url: self.url.clone(), preview: self.src.clone(), width: self.width.max(1) as f32, height: self.height.max(1) as f32 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Favorites {
    // Unicode names and custom ids, as Discord keys them.
    pub emojis: Vec<String>, // lint-allow(unbounded-growth): the account holds 250
    pub stickers: Vec<String>, // lint-allow(unbounded-growth): the account holds 250
    // Newest first.
    pub gifs: Vec<FavoriteGif>, // lint-allow(unbounded-growth): the account's list stops at 763 kB
    // The links of `gifs`, shared with the rows that draw a star.
    pub gif_links: Rc<HashSet<String>>,
    // Entries that don't read here, kept to be written back as they came.
    unread_gifs: Vec<Vec<u8>>, // lint-allow(unbounded-growth): what the account's list holds, read anew with it
    hide_gif_hint: bool,
    pub loaded: bool,
    asked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Favorite {
    Emoji(String),
    Sticker(String),
    Gif(FavoriteGif),
}

#[derive(Debug, PartialEq)]
enum Full {
    Count,
    Bytes,
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn read_varint(buf: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = buf.split_first()?;
        *buf = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

// A message's fields; None when it's cut short.
fn fields(mut buf: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let head = read_varint(&mut buf)?;
        let value = match head & 7 {
            0 => Value::Number(read_varint(&mut buf)?),
            1 => {
                let (word, rest) = buf.split_first_chunk::<8>()?;
                buf = rest;
                Value::Number(u64::from_le_bytes(*word))
            }
            2 => {
                let len = usize::try_from(read_varint(&mut buf)?).ok()?;
                let (bytes, rest) = buf.split_at_checked(len)?;
                buf = rest;
                Value::Bytes(bytes)
            }
            5 => {
                let (word, rest) = buf.split_first_chunk::<4>()?;
                buf = rest;
                Value::Number(u64::from(u32::from_le_bytes(*word)))
            }
            _ => return None,
        };
        out.push((head >> 3, value));
    }
    Some(out)
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn number_field(out: &mut Vec<u8>, number: u64, value: u64) {
    if value > 0 {
        varint(out, number << 3);
        varint(out, value);
    }
}

fn bytes_field(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    varint(out, number << 3 | 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn text(bytes: &[u8]) -> Option<String> {
    String::from_utf8(bytes.to_vec()).ok()
}

fn read_gif(entry: &[u8]) -> Option<FavoriteGif> {
    let mut gif = FavoriteGif { url: String::new(), format: 0, src: String::new(), width: 0, height: 0, order: 0 };
    for (n, value) in fields(entry)? {
        match (n, value) {
            (1, Value::Bytes(url)) => gif.url = text(url)?,
            (2, Value::Bytes(body)) => {
                for (n, value) in fields(body)? {
                    match (n, value) {
                        (1, Value::Number(format)) => gif.format = format,
                        (2, Value::Bytes(src)) => gif.src = text(src)?,
                        (3, Value::Number(width)) => gif.width = width as u32,
                        (4, Value::Number(height)) => gif.height = height as u32,
                        (5, Value::Number(order)) => gif.order = order,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (!gif.url.is_empty()).then_some(gif)
}

// Whether two of Discord's emoji keys are one emoji: several names stand for the same Unicode one.
fn same_emoji(a: &str, b: &str) -> bool {
    a == b || emojis::get_by_shortcode(a).is_some_and(|found| emojis::get_by_shortcode(b) == Some(found))
}

impl Favorites {
    /// Reads the account's settings over these. A `partial` update holds only what changed.
    fn read(&mut self, settings: &[u8], partial: bool) -> Option<()> {
        let fields_in = fields(settings)?;
        let mut next = if partial { self.clone() } else { Self { asked: self.asked, ..Default::default() } };
        for (n, value) in fields_in {
            let Value::Bytes(body) = value else { continue };
            match n {
                GIFS => {
                    let (mut gifs, mut unread, mut hide) = (Vec::new(), Vec::new(), false);
                    for (n, value) in fields(body)? {
                        match (n, value) {
                            (1, Value::Bytes(entry)) => match read_gif(entry) {
                                Some(gif) => gifs.push(gif),
                                None => unread.push(entry.to_vec()),
                            },
                            (2, Value::Number(on)) => hide = on != 0,
                            _ => {}
                        }
                    }
                    gifs.sort_by_key(|gif| std::cmp::Reverse(gif.order));
                    (next.gifs, next.unread_gifs, next.hide_gif_hint) = (gifs, unread, hide);
                }
                STICKERS => {
                    next.stickers.clear();
                    for (n, value) in fields(body)? {
                        match (n, value) {
                            (1, Value::Bytes(packed)) => next.stickers.extend(packed.as_chunks::<8>().0.iter().map(|id| u64::from_le_bytes(*id).to_string())),
                            (1, Value::Number(id)) => next.stickers.push(id.to_string()),
                            _ => {}
                        }
                    }
                }
                EMOJIS => next.emojis = fields(body)?.into_iter().filter_map(|(n, value)| match value {
                    Value::Bytes(name) if n == 1 => text(name),
                    _ => None,
                }).collect(),
                _ => {}
            }
        }
        next.loaded = true;
        next.link_gifs();
        *self = next;
        Some(())
    }

    pub(crate) fn has(&self, favorite: &Favorite) -> bool {
        match favorite {
            Favorite::Emoji(key) => self.emojis.iter().any(|k| same_emoji(k, key)),
            Favorite::Sticker(id) => self.stickers.contains(id),
            Favorite::Gif(gif) => self.gif_links.contains(&gif.url),
        }
    }

    fn set(&mut self, favorite: &Favorite, on: bool) -> Result<(), Full> {
        if self.has(favorite) == on {
            return Ok(());
        }
        match (favorite, on) {
            (Favorite::Emoji(_), true) if self.emojis.len() >= MOST => return Err(Full::Count),
            (Favorite::Sticker(_), true) if self.stickers.len() >= MOST => return Err(Full::Count),
            (Favorite::Emoji(key), true) => self.emojis.push(key.clone()),
            (Favorite::Emoji(key), false) => self.emojis.retain(|k| !same_emoji(k, key)),
            (Favorite::Sticker(id), true) => self.stickers.push(id.clone()),
            (Favorite::Sticker(id), false) => self.stickers.retain(|s| s != id),
            (Favorite::Gif(gif), true) => {
                let order = self.gifs.iter().map(|g| g.order).max().unwrap_or(0) + 1;
                self.gifs.insert(0, FavoriteGif { order, ..gif.clone() });
                self.hide_gif_hint = true;
                if self.field(GIFS).len() > GIF_BYTES {
                    self.gifs.remove(0);
                    return Err(Full::Bytes);
                }
            }
            (Favorite::Gif(gif), false) => self.gifs.retain(|g| g.url != gif.url),
        }
        self.link_gifs();
        Ok(())
    }

    fn link_gifs(&mut self) {
        if self.gif_links.len() != self.gifs.len() || !self.gifs.iter().all(|gif| self.gif_links.contains(&gif.url)) {
            self.gif_links = Rc::new(self.gifs.iter().map(|gif| gif.url.clone()).collect());
        }
    }

    // One field whole, as the settings message carrying only it.
    fn field(&self, number: u64) -> Vec<u8> {
        let mut body = Vec::new();
        match number {
            GIFS => {
                for gif in &self.gifs {
                    let (mut value, mut entry) = (Vec::new(), Vec::new());
                    number_field(&mut value, 1, gif.format);
                    bytes_field(&mut value, 2, gif.src.as_bytes());
                    number_field(&mut value, 3, u64::from(gif.width));
                    number_field(&mut value, 4, u64::from(gif.height));
                    number_field(&mut value, 5, gif.order);
                    bytes_field(&mut entry, 1, gif.url.as_bytes());
                    bytes_field(&mut entry, 2, &value);
                    bytes_field(&mut body, 1, &entry);
                }
                self.unread_gifs.iter().for_each(|entry| bytes_field(&mut body, 1, entry));
                number_field(&mut body, 2, u64::from(self.hide_gif_hint));
            }
            STICKERS => {
                let packed: Vec<u8> = self.stickers.iter().filter_map(|id| id.parse::<u64>().ok()).flat_map(u64::to_le_bytes).collect();
                if !packed.is_empty() {
                    bytes_field(&mut body, 1, &packed);
                }
            }
            _ => self.emojis.iter().for_each(|key| bytes_field(&mut body, 1, key.as_bytes())),
        }
        let mut out = Vec::new();
        bytes_field(&mut out, number, &body);
        out
    }
}

impl Favorite {
    pub(crate) fn emoji(emoji: &Emoji) -> Option<Self> {
        key(emoji).map(Self::Emoji)
    }

    fn field(&self) -> u64 {
        match self {
            Favorite::Emoji(_) => EMOJIS,
            Favorite::Sticker(_) => STICKERS,
            Favorite::Gif(_) => GIFS,
        }
    }
}

impl Waffle {
    /// A picker opened: the account's favorites, once a session. Later changes arrive by themselves.
    pub(crate) fn load_favorites(&mut self, cx: &mut Context<Self>) {
        self.sign_favorite_gifs(cx);
        let Some(client) = self.client.clone().filter(|_| !self.desk.favorites.asked) else { return };
        self.desk.favorites.asked = true;
        cx.spawn(async move |this, cx| {
            let read = client.settings_proto(SETTINGS_TYPE).await;
            this.update(cx, |this, cx| match read {
                Ok(settings) => this.favorites_changed(&settings, false, cx),
                Err(error) => {
                    // The next picker asks again.
                    this.desk.favorites.asked = false;
                    eprintln!("favorites: {error}");
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one read, then it ends
        .detach();
    }

    /// The account's settings as another of your devices left them.
    pub(crate) fn favorites_changed(&mut self, settings: &str, partial: bool, cx: &mut Context<Self>) {
        let Ok(bytes) = STANDARD.decode(settings) else { return };
        let before = self.desk.favorites.clone();
        if self.desk.favorites.read(&bytes, partial).is_some() && before != self.desk.favorites {
            self.sign_favorite_gifs(cx);
            self.redraw_overlays(cx);
            self.redraw_main(cx);
        }
    }

    pub(crate) fn is_favorite(&self, favorite: &Favorite) -> bool {
        self.desk.favorites.has(favorite)
    }

    /// Adds or removes a favorite: shown at once, put back when Discord won't have it.
    pub(crate) fn toggle_favorite(&mut self, favorite: Favorite, cx: &mut Context<Self>) {
        let on = !self.is_favorite(&favorite);
        if let Err(full) = self.desk.favorites.set(&favorite, on) {
            return self.favorites_full(full, cx);
        }
        // Said for the first two, while the list is still news.
        if on && matches!(favorite, Favorite::Gif(_)) && self.desk.favorites.gifs.len() <= 2 {
            self.show_toast("Added to Favorites!", cx);
        }
        self.redraw_overlays(cx);
        self.redraw_main(cx);
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let saved = async {
                let settings = STANDARD.decode(client.settings_proto(SETTINGS_TYPE).await?).map_err(|e| e.to_string())?;
                let mut theirs = Favorites::default();
                theirs.read(&settings, false).ok_or("Unreadable favorites")?;
                if let Err(full) = theirs.set(&favorite, on) {
                    return Ok(Err(full));
                }
                client.patch_settings_proto(SETTINGS_TYPE, STANDARD.encode(theirs.field(favorite.field()))).await?;
                Ok::<_, String>(Ok(theirs))
            }
            .await;
            this.update(cx, |this, cx| {
                match saved {
                    Ok(Ok(theirs)) => {
                        this.desk.favorites = Favorites { asked: true, ..theirs };
                        this.sign_favorite_gifs(cx);
                    }
                    Ok(Err(full)) => {
                        this.desk.favorites.set(&favorite, !on).ok();
                        this.favorites_full(full, cx);
                    }
                    Err(error) => {
                        eprintln!("favorites: {error}");
                        this.desk.favorites.set(&favorite, !on).ok();
                        this.show_failure("Couldn't save your favorites. Please try again.", cx);
                    }
                }
                this.redraw_overlays(cx);
                this.redraw_main(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one read and one write, then it ends
        .detach();
    }

    fn favorites_full(&mut self, full: Full, cx: &mut Context<Self>) {
        let line = match full {
            Full::Count => format!("You cannot have more than {MOST} favorites."),
            Full::Bytes => "You cannot have more favorites.".to_owned(),
        };
        self.notice("Oh no!", line, "Okay", cx);
    }

    /// The menu row that adds or removes one.
    pub(crate) fn favorite_entry(&self, favorite: Favorite) -> Entry {
        let label = if self.is_favorite(&favorite) { "Remove from Favorites" } else { "Add to Favorites" };
        item(label, move |this, _, cx| this.toggle_favorite(favorite.clone(), cx)).icon(Glyph::Star).entry()
    }

    /// Your favorite emoji as the picker lists them: one from a server you've left is skipped.
    pub(crate) fn favorite_emojis(&self) -> Vec<Emoji> {
        if self.desk.favorites.emojis.is_empty() {
            return Vec::new();
        }
        let custom: std::collections::HashMap<&str, &Emoji> = self.guilds.iter().flat_map(|g| &g.emojis).filter_map(|e| Some((e.id.as_deref()?, e))).collect();
        self.desk.favorites.emojis.iter().filter_map(|key| crate::frecency_sync::emoji(key, |id| custom.get(id).map(|e| (*e).clone()))).collect()
    }

    /// Your favorite stickers that this account can still send.
    pub(crate) fn favorite_stickers(&self) -> Vec<Sticker> {
        let favorites = &self.desk.favorites.stickers;
        if favorites.is_empty() {
            return Vec::new();
        }
        let here = self.guild_id.as_deref();
        let servers = self.guilds.iter().filter(|g| self.my_account.premium || Some(g.id.as_str()) == here).flat_map(|g| &g.stickers);
        let packs = self.sticker_packs.iter().flatten().flatten().flat_map(|p| &p.stickers);
        let known: std::collections::HashMap<&str, &Sticker> = servers.chain(packs).map(|s| (s.id.as_str(), s)).collect();
        favorites.iter().filter_map(|id| known.get(id.as_str()).map(|s| (*s).clone())).collect()
    }

    /// A right-click on a sticker in the picker.
    pub(crate) fn sticker_entries(&self, sticker: &Sticker) -> Vec<Entry> {
        let mut out = vec![self.favorite_entry(Favorite::Sticker(sticker.id.clone()))];
        if self.developer_mode {
            let id = sticker.id.clone();
            out.push(item("Copy Sticker ID", move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Copy).entry());
        }
        if let Some(url) = sticker.url(STICKER_LINK) {
            out.push(item("Copy Sticker Image Link", move |this, _, cx| this.copy_text(url.clone(), cx)).icon(Glyph::Link).entry());
        }
        out
    }

    /// Your favorite GIFs whose link holds every word of `query`, newest first.
    pub(crate) fn favorite_gifs(&self, query: &str) -> Vec<Gif> {
        gifs_for(&self.desk.favorites.gifs, query)
    }
}

fn gifs_for(gifs: &[FavoriteGif], query: &str) -> Vec<Gif> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    gifs.iter().filter(|gif| words.iter().all(|word| gif.url.to_lowercase().contains(word))).map(FavoriteGif::tile).collect()
}

/// What a GIF in a message is saved as: its page's link when that is all the message says, else the clip's own.
pub(crate) fn gif_in_message(content: &str, item: &crate::discord::Media) -> FavoriteGif {
    let content = content.trim();
    let page = content.starts_with("https://") && !content.contains(char::is_whitespace);
    FavoriteGif::new(if page { content } else { &item.url }, &item.url, item.width, item.height)
}

/// The star at a GIF's corner: there while the pointer is on the GIF (`group`), and always on a favorite.
pub(crate) fn gif_star(id: impl Into<SharedString>, group: &SharedString, on: bool, toggle: impl Fn(&mut App) + 'static) -> Div {
    let button = ui::Button::new(id.into())
        .variant(ui::ButtonVariant::Secondary)
        .scope(ui::ButtonScope::Media)
        .size(ui::ButtonSize::IconSm)
        .icon(Glyph::Star)
        .toggled(on)
        .tooltip_text(if on { "Remove from Favorites" } else { "Add to Favorites" })
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            toggle(cx);
        });
    div().absolute().top_1p5().right_1p5().when(!on, |star| star.invisible().group_hover(group.clone(), |s| s.visible())).child(button)
}

#[cfg(debug_assertions)]
impl Waffle {
    pub(crate) fn demo_favorites(&mut self, emojis: &[&str], gifs: Vec<FavoriteGif>) {
        self.desk.favorites = Favorites { emojis: emojis.iter().map(|e| (*e).to_owned()).collect(), gifs, loaded: true, asked: true, ..Default::default() };
        self.desk.favorites.link_gifs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(name: &str) -> FavoriteGif {
        FavoriteGif::new(&format!("https://tenor.com/view/{name}"), &format!("https://media.example/{name}.mp4"), 498., 280.)
    }

    #[test]
    fn what_is_written_reads_back() {
        let mut favorites = Favorites::default();
        for one in [Favorite::Emoji("fire".into()), Favorite::Emoji("1234".into()), Favorite::Sticker("749054660769218631".into()), Favorite::Gif(gif("wave")), Favorite::Gif(gif("dance"))] {
            favorites.set(&one, true).unwrap();
        }
        let settings = [GIFS, STICKERS, EMOJIS].map(|n| favorites.field(n)).concat();
        let mut read = Favorites::default();
        read.read(&settings, false).unwrap();
        assert_eq!(read, Favorites { loaded: true, ..favorites });
        assert_eq!(read.gifs[0], FavoriteGif { order: 2, ..gif("dance") }, "the newest leads");
    }

    #[test]
    fn a_gif_that_doesnt_read_is_written_back_as_it_came() {
        // One with no address, and one cut short.
        let odd: [&[u8]; 2] = [&[0x12, 2, 0x08, 7], &[0x0a, 9, b'x']];
        let mut settings = Favorites { hide_gif_hint: true, ..Default::default() }.field(GIFS);
        let mut body = Vec::new();
        odd.iter().for_each(|entry| bytes_field(&mut body, 1, entry));
        bytes_field(&mut settings, GIFS, &body);
        let mut favorites = Favorites::default();
        favorites.read(&settings, false).unwrap();
        assert!(favorites.gifs.is_empty());
        favorites.set(&Favorite::Gif(gif("wave")), true).unwrap();
        let mut again = Favorites::default();
        again.read(&favorites.field(GIFS), false).unwrap();
        assert_eq!((again.gifs.len(), again.unread_gifs), (1, odd.map(<[u8]>::to_vec).to_vec()));
    }

    #[test]
    fn a_partial_update_leaves_the_rest() {
        let mut favorites = Favorites { emojis: vec!["fire".into()], stickers: vec!["7".into()], ..Default::default() };
        let emojis = Favorites { emojis: vec!["wave".into()], ..Default::default() }.field(EMOJIS);
        favorites.read(&emojis, true).unwrap();
        assert_eq!((favorites.emojis.as_slice(), favorites.stickers.as_slice()), (&["wave".to_owned()][..], &["7".to_owned()][..]));
        favorites.read(&emojis, false).unwrap();
        assert!(favorites.stickers.is_empty(), "a whole one says there are none");
        assert!(favorites.read(&[0x2a, 9, 1], true).is_none(), "cut short");
    }

    #[test]
    fn a_full_list_takes_no_more() {
        let mut favorites = Favorites { emojis: (0..MOST).map(|i| i.to_string()).collect(), ..Default::default() };
        assert_eq!(favorites.set(&Favorite::Emoji("fire".into()), true), Err(Full::Count));
        assert_eq!(favorites.set(&Favorite::Emoji("3".into()), false), Ok(()));
        assert_eq!(favorites.set(&Favorite::Emoji("fire".into()), true), Ok(()));
        let huge = FavoriteGif { src: "x".repeat(GIF_BYTES), ..gif("huge") };
        assert_eq!(favorites.set(&Favorite::Gif(huge), true), Err(Full::Bytes));
        assert!(favorites.gifs.is_empty());
        assert!(same_emoji("thumbsup", "+1") && !same_emoji("fire", "wave") && !same_emoji("1", "2"));
    }

    #[test]
    fn favorites_search_by_link() {
        let gifs = [gif("cat-waving"), gif("dog-dancing")];
        assert_eq!(gifs_for(&gifs, "Cat wav").len(), 1);
        assert_eq!(gifs_for(&gifs, "").len(), 2);
        assert!(gifs_for(&gifs, "bird").is_empty());
    }
}
