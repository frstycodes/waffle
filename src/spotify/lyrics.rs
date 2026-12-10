// The playing song's lyrics, large, as Spotify shows them: in time, the sung lines lit and the one being sung
// kept in view; a click on a line seeks there. Lyrics without timing read as plain text.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, ScrollHandle, SharedString, Styled, component::Icon, div, prelude::*, px};

use super::{
    catalog::Lyrics,
    model::PlayerState,
    player::{Loaded, SpotifyPlayer},
};
use crate::{mascot::Mood, ui::prelude::*};

// Lines grow with the page, as Spotify's do: this share of its width, between the two sizes.
const LYRIC_SHARE: f32 = 0.026;
const LYRIC_SIZES: (f32, f32) = (24., 44.);
// A line's height, and the column's width, as multiples of its size: room between wraps, a column not a page.
const LYRIC_LEADING: f32 = 1.3;
const LYRIC_MEASURE: f32 = 20.;
// The lines the now-playing panel's card shows.
const CARD_LINES: usize = 4;

impl SpotifyPlayer {
    pub(super) fn lyrics_page(&mut self, state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let lyrics = match self.browse.lyrics.as_ref().map(|(_, l)| l) {
            None => return self.no_lyrics("Nothing's playing", "Play a song to see its lyrics.", cx),
            Some(Loaded::Loading) => return self.scrolled_page("spotify-lyrics", ui::Skeleton::rows("spotify-lyrics-loading", 8, false).into_any_element(), cx),
            Some(Loaded::Failed(_)) => return self.no_lyrics("Couldn't load the lyrics for this song", "Try again in a moment.", cx),
            Some(Loaded::Ready(None)) => return self.no_lyrics("Looks like we don't have the lyrics for this song", "Enjoy the music.", cx),
            Some(Loaded::Ready(Some(l))) => l.clone(),
        };
        let at = state.position_ms(chrono::Utc::now().timestamp_millis());
        let now = sung(&lyrics, at);
        let lead = usize::from(!lyrics.synced);
        if now.is_some() && now != self.browse.lyric_at {
            self.browse.lyric_at = now;
            if let Some(line) = now.filter(|_| !self.browse.lyrics_loose) {
                centre(&self.page_scroll, line + lead);
            }
        }
        let duration = state.track.duration_ms.max(1) as f32;
        let size = self.page_width().map_or(LYRIC_SIZES.0, |w| (w * LYRIC_SHARE).clamp(LYRIC_SIZES.0, LYRIC_SIZES.1));
        let lines = lyrics.lines.iter().enumerate().map(|(i, (start, words))| {
            // Over the song's darkened colour: sung lines and the one being sung in the strongest ink, those to come muted.
            let ink = match (lyrics.synced, now) {
                (true, Some(n)) if i > n => palette::muted(cx),
                (true, None) => palette::muted(cx),
                _ => palette::strong(cx),
            };
            let fraction = *start as f32 / duration;
            let line = div().id(SharedString::from(format!("spotify-lyric-{i}"))).max_w(px(size * LYRIC_MEASURE)).text_center().text_size(px(size)).line_height(px(size * LYRIC_LEADING)).font_weight(gpui_kit::FontWeight::BOLD).text_color(ink);
            // An instrumental stretch is a blank line in Spotify's lyrics; it shows as a note.
            let line = match words.trim().is_empty() {
                true => line.child(Icon::new(Glyph::Soundboard).size(px(size))),
                false => line.child(words.clone()),
            };
            match lyrics.synced && self.can_control() {
                true => line.cursor_pointer().hover(|s| s.text_color(palette::strong(cx))).on_click(cx.listener(move |this, _, _, cx| this.seek_to(fraction, cx))).into_any_element(),
                false => line.into_any_element(),
            }
        });
        let note = (!lyrics.synced).then(|| div().text_size(TEXT_XS).text_color(palette::muted(cx)).child("These lyrics aren't synced to the song yet."));
        // Lines are the scroller's own children, so the sung one can be found by its index and centred; Spotify centres
        // the column on the page, each line under the last.
        // lint-allow(unvirtualized-list): a song's lines, about a hundred at most.
        let column = ui::col()
            .id("spotify-lyrics")
            .size_full()
            .items_center()
            .gap_3()
            .px_6()
            .py_8()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .on_scroll(cx.listener(|this, _, _, cx| this.loosen_lyrics(cx)))
            .children(note)
            .children(lines);
        let sync = (lyrics.synced && self.browse.lyrics_loose).then(|| {
            let button = ui::Button::new("spotify-lyrics-sync").shadow_md().child("Sync").on_click(cx.listener(|this, _, _, cx| this.follow_lyrics(cx)));
            // Floats over the lines: it takes their clicks and hover, the strip beside it doesn't.
            ui::row().absolute().bottom_6().left_0().right_0().justify_center().child(div().id("spotify-lyrics-sync-float").occlude().child(button))
        });
        let scroller = ui::ScrollArea::new(column, &self.page_scroll).flex_1().min_h_0();
        ui::col().relative().flex_1().min_h_0().child(scroller).children(sync).into_any_element()
    }

    fn loosen_lyrics(&mut self, cx: &mut Context<Self>) {
        if !self.browse.lyrics_loose {
            self.browse.lyrics_loose = true;
            cx.notify();
        }
    }

    fn follow_lyrics(&mut self, cx: &mut Context<Self>) {
        self.browse.lyrics_loose = false;
        self.browse.lyric_at = None;
        cx.notify();
    }

    // The now-playing panel's Lyrics card: the lines around the one being sung (the first few when they aren't
    // timed), the sung one lit; a click opens the lyrics page.
    pub(super) fn lyrics_card(&self, state: &PlayerState, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some((_, Loaded::Ready(Some(lyrics)))) = &self.browse.lyrics else { return None };
        let now = sung(lyrics, state.position_ms(chrono::Utc::now().timestamp_millis()));
        let first = now.map_or(0, |n| n.saturating_sub(1));
        let lines = lyrics.lines.iter().enumerate().skip(first).filter(|(_, (_, words))| !words.trim().is_empty()).take(CARD_LINES).map(|(i, (_, words))| {
            let ink = if now == Some(i) || !lyrics.synced { palette::strong(cx) } else { palette::muted(cx) };
            div().w_full().whitespace_normal().text_size(TEXT_LG).line_height(LINE_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(ink).child(words.clone())
        });
        let head = div().font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child("Lyrics");
        let card = ui::Card::interactive("spotify-np-lyrics", cx).fill(crate::material::card(cx), cx).stacked().gap_2().p_4().child(head).children(lines).on_click(cx.listener(|this, _, _, cx| this.go(super::nav::Page::Lyrics, cx)));
        Some(card.into_any_element())
    }

    fn no_lyrics(&self, title: &'static str, body: &'static str, cx: &mut Context<Self>) -> AnyElement {
        ui::Empty::new("spotify-lyrics-none", Mood::Idle, title, body, cx).py_8().into_any_element()
    }
}

// Scrolls so child `ix` sits in the middle of the view, as far as the list's ends allow. Reads last frame's layout.
fn centre(scroll: &ScrollHandle, ix: usize) {
    let (Some(item), view) = (scroll.bounds_for_item(ix), scroll.bounds()) else { return };
    // Child bounds are kept unscrolled, at their place in the content.
    let top = item.origin.y - view.origin.y;
    let y = (top - (view.size.height - item.size.height) / 2.).clamp(gpui_kit::Pixels::ZERO, scroll.max_offset().y);
    scroll.set_offset(gpui_kit::point(scroll.offset().x, -y));
}

// The line being sung at `ms`: the last one started.
fn sung(lyrics: &Lyrics, ms: i64) -> Option<usize> {
    if !lyrics.synced {
        return None;
    }
    lyrics.lines.iter().rposition(|(start, _)| *start <= ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sung_line_is_the_last_one_started() {
        let l = Lyrics { synced: true, lines: vec![(1000, "a".into()), (3000, "b".into()), (5000, "c".into())] };
        assert_eq!((sung(&l, 0), sung(&l, 1000), sung(&l, 4999), sung(&l, 9000)), (None, Some(0), Some(1), Some(2)));
        assert_eq!(sung(&Lyrics { synced: false, ..l }, 4000), None);
    }
}
