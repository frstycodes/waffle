// A song as a row: its number (play under the pointer), cover, name and artists, then the columns the width has
// room for, its heart and length, and the ⋯ that opens its menu. In a list, a click picks it (⌘ and ⇧ as a
// desktop list does), a double click plays it, a right-click opens the menu on what's picked.
use gpui_kit::{AnyElement, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent, ParentElement, SharedString, Styled, component::Icon, div, prelude::*, px};

use super::{
    Track,
    disc::{artists, clock},
    listing::{Pick, SortKey},
    model::PlayerState,
    nav::Page,
    player::{SpotifyPlayer, same},
};
use crate::ui::prelude::*;

pub(super) const NUMBER: f32 = 24.;
const ROW_ART: f32 = 40.;
const ALBUM: f32 = 200.;
const ADDED: f32 = 112.;
const LENGTH: f32 = 48.;
// Under these page widths the album column, then the date added, go.
const ALBUM_FROM: f32 = 600.;
const ADDED_FROM: f32 = 820.;

// Which of a row's middle columns show.
#[derive(Clone, Copy, Default)]
pub(super) struct Columns {
    pub album: bool,
    pub added: bool,
}

// Where the row sits: a list's song (its place in the list, which picking names), or a song elsewhere (an artist's
// popular songs, a search) by its place there.
#[derive(Clone, Copy)]
pub(super) enum Slot {
    Listed(usize),
    Loose(usize),
}

impl Slot {
    fn key(self) -> String {
        match self {
            Self::Listed(i) => format!("l{i}"),
            Self::Loose(i) => format!("s{i}"),
        }
    }
}

impl SpotifyPlayer {
    pub(super) fn columns(&self, dated: bool) -> Columns {
        let w = self.page_width();
        Columns { album: w.is_none_or(|w| w >= ALBUM_FROM), added: dated && w.is_none_or(|w| w >= ADDED_FROM) }
    }

    // `plays` is an artist's play count, in the album's place.
    pub(super) fn track_row(&self, slot: Slot, track: &Track, plays: Option<u64>, columns: Columns, state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let current = same(track, &state.track);
        let picked = matches!(slot, Slot::Listed(i) if self.browse.selection.has(i));
        let key = slot.key();
        let number = match slot {
            Slot::Listed(i) | Slot::Loose(i) => i + 1,
        };
        let group = SharedString::from(format!("spotify-row-{key}"));
        let ink = if current { palette::accent_ink(cx) } else { palette::muted(cx) };
        let to_play = track.clone();
        let number = div()
            .id(SharedString::from(format!("spotify-row-play-{key}")))
            .relative()
            .w(px(NUMBER))
            .flex_none()
            .text_right()
            .text_size(TEXT_MD)
            .text_color(ink)
            .child(match current && state.playing {
                true => div().group_hover(group.clone(), |s| s.opacity(0.)).child(ui::row().justify_end().child(ui::equalizer(format!("spotify-row-bars-{key}"), true, palette::accent_ink(cx)))),
                false => div().group_hover(group.clone(), |s| s.opacity(0.)).child(number.to_string()),
            })
            .child(ui::row().absolute().inset_0().justify_end().opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)).child(Icon::new(Glyph::Play).size(ICON_SM).text_color(palette::strong(cx))))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.play(&to_play, cx);
            }));
        let name = ui::line(track.name.clone()).text_size(TEXT_MD);
        let middle = match plays {
            Some(plays) => Some(ui::line(grouped(plays)).w(px(ALBUM)).text_size(TEXT_SM).text_color(palette::muted(cx))),
            None => columns.album.then(|| ui::line(track.album.clone()).w(px(ALBUM)).text_size(TEXT_SM).text_color(palette::muted(cx))),
        };
        let added = columns.added.then(|| ui::line(track.added_at.as_deref().map(added_on).unwrap_or_default()).w(px(ADDED)).text_size(TEXT_SM).text_color(palette::muted(cx)));
        let trailing = ui::row()
            .gap_3()
            .flex_none()
            .children(middle)
            .children(added)
            .child(self.heart(&key, track, &group, cx))
            .child(div().w(px(LENGTH)).flex_none().text_right().text_size(TEXT_SM).text_color(palette::muted(cx)).child(clock(track.duration_ms)))
            .child(self.more_key(&key, slot, track, &group, cx));
        let row = ui::Item::new(SharedString::from(format!("spotify-track-{key}")), track.name.clone(), cx)
            .group(group)
            .lead(ui::row().gap_3().child(number).child(ui::artwork(track.thumb.clone().map(SharedString::from), ROW_ART)))
            .title_element(name)
            .subtitle(ui::line(artists(track)))
            .trailing(trailing)
            .control(|c| c.toggled(picked, cx));
        let row = if current { row.title_ink(palette::accent_ink(cx)) } else { row };
        let (clicked, hovered, menu_for) = (track.clone(), track.clone(), track.clone());
        row.on_hover(cx.listener(move |this, over: &bool, _, cx| this.warm(&hovered, *over, cx)))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.row_clicked(slot, &clicked, e, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.open_menu_at(slot, &menu_for, e.position, window, cx)))
            .into_any_element()
    }

    fn row_clicked(&mut self, slot: Slot, track: &Track, e: &ClickEvent, cx: &mut Context<Self>) {
        if e.click_count() >= 2 {
            return self.play(track, cx);
        }
        let Slot::Listed(row) = slot else { return self.play(track, cx) };
        let m = e.modifiers();
        let how = if m.shift { Pick::Range } else if m.platform || m.control { Pick::Toggle } else { Pick::Only };
        let shown = self.browse.shown();
        self.browse.selection.pick(row, how, &shown);
        cx.notify();
    }

    // The + that opens Save to; a song already saved somewhere shows the tick, always visible.
    fn heart(&self, key: &str, track: &Track, group: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let saved = self.is_liked(track);
        let picking = self.picker.as_ref().is_some_and(|p| super::player::same(&p.track, track));
        let picked = track.clone();
        let button = ui::Button::new(SharedString::from(format!("spotify-row-save-{key}")))
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::IconXs)
            .icon(if saved { Glyph::CheckCircle } else { Glyph::PlusCircle })
            .toggled(saved || picking)
            .tooltip_text(if saved { "Saved. Save to…" } else { "Save to…" })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_picker(picked.clone(), cx);
            }));
        let shown = saved || picking;
        div().relative().flex_none().when(!shown, |d| d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))).child(button).children(picking.then(|| self.picker_card(cx))).into_any_element()
    }

    fn more_key(&self, key: &str, slot: Slot, track: &Track, group: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let picked = track.clone();
        let button = ui::Button::new(SharedString::from(format!("spotify-row-more-{key}")))
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::IconXs)
            .icon(Glyph::More)
            .tooltip_text(format!("More options for {}", track.name))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_menu_at(slot, &picked, e.position(), window, cx);
            }));
        div().relative().flex_none().opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)).child(button).into_any_element()
    }

    // The column heads over a list; a click sorts by that column (then reverses it, then puts it back).
    pub(super) fn track_head(&self, columns: Columns, sortable: bool, cx: &mut Context<Self>) -> AnyElement {
        let sort = self.browse.sort;
        let head = |key: SortKey, label: &'static str, width: Option<f32>, cx: &mut Context<Self>| {
            let on = sortable && sort.key == key && key != SortKey::Custom;
            let mark = on.then(|| Icon::new(if sort.descending { Glyph::ChevronDown } else { Glyph::ChevronUp }).size(ICON_SM).text_color(palette::accent_ink(cx)));
            let cell = ui::row()
                .id(SharedString::from(format!("spotify-head-{label}")))
                .gap_1()
                .text_color(if on { palette::strong(cx) } else { palette::muted(cx) })
                .child(label)
                .children(mark)
                .when(sortable, |c| c.cursor_pointer().hover(|s| s.text_color(palette::strong(cx))).on_click(cx.listener(move |this, _, _, cx| this.sort_by(this.browse.sort.clicked(key), cx))));
            match width {
                Some(w) => cell.w(px(w)).flex_none(),
                None => cell.flex_1().min_w_0(),
            }
        };
        let title = head(SortKey::Title, "Title", None, cx);
        let album = columns.album.then(|| head(SortKey::Album, "Album", Some(ALBUM), cx));
        let added = columns.added.then(|| head(SortKey::Added, "Date added", Some(ADDED), cx));
        let length = head(SortKey::Duration, "", Some(LENGTH), cx).justify_end().child(Icon::new(Glyph::Clock).size(ICON_SM));
        ui::row()
            .gap_3()
            .px_4()
            .py_2()
            .border_b(HAIRLINE)
            .border_color(palette::line(cx))
            .text_size(TEXT_XS)
            .text_color(palette::muted(cx))
            .child(div().w(px(NUMBER)).flex_none().text_right().child("#"))
            .child(div().w(px(ROW_ART)).flex_none())
            .child(title)
            .children(album)
            .children(added)
            // The heart and the ⋯ have no head; their room keeps the length under its clock.
            .child(div().w(px(ICON_ROW_KEYS)).flex_none())
            .child(length)
            .into_any_element()
    }

    pub(super) fn sort_by(&mut self, sort: super::listing::Sort, cx: &mut Context<Self>) {
        self.browse.sort = sort;
        if sort.needs_all(&self.browse.find) {
            self.load_every_page(cx);
        }
        self.listing_changed(cx);
        cx.notify();
    }

    pub(super) fn find_in_list(&mut self, text: String, cx: &mut Context<Self>) {
        if self.browse.find == text {
            return;
        }
        self.browse.find = text;
        if self.browse.sort.needs_all(&self.browse.find) {
            self.load_every_page(cx);
        }
        self.listing_changed(cx);
        cx.notify();
    }

    // Opens an artist's page from a song's artist (its first).
    pub(super) fn go_artist(&mut self, track: &Track, cx: &mut Context<Self>) {
        if let Some((id, _)) = track.artists.first() {
            self.go(Page::Artist(format!("spotify:artist:{id}")), cx);
        }
    }

    pub(super) fn go_album(&mut self, track: &Track, cx: &mut Context<Self>) {
        if !track.album_id.is_empty() {
            self.go(Page::Listing(format!("spotify:album:{}", track.album_id)), cx);
        }
    }
}

// Two IconXs keys and the gap between them, where the head leaves room.
const ICON_ROW_KEYS: f32 = 24. * 2. + 12.;

// A play count as Spotify writes it: 1,103,273,572.
pub(super) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// When a song was added, as Spotify's list shows it: "Nov 6, 2026".
fn added_on(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso).map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_dates_read_as_spotify_writes_them() {
        assert_eq!((grouped(1_103_273_572).as_str(), grouped(999).as_str(), grouped(1000).as_str()), ("1,103,273,572", "999", "1,000"));
        assert_eq!(added_on("2026-11-06T05:02:41.791Z"), "Nov 6, 2026");
        assert_eq!(added_on("nope"), "");
    }
}
