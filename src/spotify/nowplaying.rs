// The now-playing view beside the page: the playing song's art large, its name with Save to, the artist's
// About card, and the next song in the queue. It sits on the sidebar's tone, as the queue does.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, img, prelude::*, px};

use super::{
    catalog,
    disc::artists,
    model::PlayerState,
    player::{Loaded, SpotifyPlayer, loaded},
    row::grouped,
};
use crate::ui::prelude::*;

// The art fills the panel's width less its padding.
const ART_INSET: f32 = 32.;
const ABOUT_ART_HEIGHT: f32 = 200.;
const NEXT_ART: f32 = 48.;
const PANEL_HEAD: f32 = 56.;

impl SpotifyPlayer {
    pub(super) fn toggle_now_playing(&mut self, cx: &mut Context<Self>) {
        self.now_open = !self.now_open;
        self.popup = None;
        if self.now_open {
            self.queue_open = false;
            self.load_queue(cx);
            self.load_np_artist(cx);
            self.fetch_lyrics(cx);
        }
        cx.notify();
    }

    // The playing song's first artist, for the About card; once per artist.
    pub(super) fn load_np_artist(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.state.as_ref().and_then(|s| s.track.artists.first().cloned()) else { return };
        let uri = format!("spotify:artist:{id}");
        if self.np_artist.as_ref().is_some_and(|(u, _)| *u == uri) {
            return;
        }
        self.np_artist = Some((uri.clone(), Loaded::Loading));
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let artist = api.browse({
                let uri = uri.clone();
                async move |link| catalog::artist(&link, &uri).await
            })
            .await;
            this.update(cx, |this, cx| {
                if this.np_artist.as_ref().is_some_and(|(u, _)| *u == uri) {
                    this.np_artist = Some((uri, loaded(artist)));
                    cx.notify();
                }
            })
            .ok();
        });
    }

    pub(super) fn now_playing_panel(&mut self, state: &PlayerState, floats: bool, cx: &mut Context<Self>) -> AnyElement {
        let title = self.playing_from_name().unwrap_or_else(|| "Now playing".to_owned());
        let close = ui::Button::new("spotify-np-close").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| this.toggle_now_playing(cx)));
        let head = ui::row().gap_2().h(px(PANEL_HEAD)).flex_none().pl_4().pr_2().child(ui::line(title).flex_1().font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx))).child(close);
        let track = &state.track;
        let art = ui::artwork(track.cover.clone().or(track.thumb.clone()).map(SharedString::from), self.side.width - ART_INSET).shadow_lg();
        let (album, artist) = (track.clone(), track.clone());
        let name = ui::col()
            .flex_1()
            .min_w_0()
            .child(ui::line(track.name.clone()).id("spotify-np-title").cursor_pointer().text_size(TEXT_XL).line_height(LINE_XL).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(palette::strong(cx)).on_click(cx.listener(move |this, _, _, cx| this.go_album(&album, cx))))
            .child(ui::line(artists(track)).id("spotify-np-artist").cursor_pointer().text_color(palette::muted(cx)).hover(|s| s.underline()).on_click(cx.listener(move |this, _, _, cx| this.go_artist(&artist, cx))));
        let title_row = ui::row().gap_2().child(name).children(track.uri.is_some().then(|| self.np_save_key(state, cx)));
        // lint-allow(unvirtualized-list): five parts at most (art, name, Lyrics, About, Next), not a list of rows.
        let body = ui::col().id("spotify-np-body").overflow_y_scroll().px_4().pb_4().gap_4().child(art).child(title_row).children(self.lyrics_card(state, cx)).children(self.about_card(cx)).children(self.next_card(cx));
        let panel = ui::col().size_full().child(head).child(ui::col().flex_1().min_h_0().child(body));
        match floats {
            true => ui::PopoverContent::new(cx).id("spotify-np-floating").occlude().absolute().top_2().right_2().bottom_2().w(px(self.side.width)).p_0().flex().flex_col().child(panel).into_any_element(),
            false => ui::col().size_full().min_h_0().child(panel).into_any_element(),
        }
    }

    fn np_save_key(&self, state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let saved = self.is_liked(&state.track);
        let picking = self.picker.as_ref().is_some_and(|p| super::player::same(&p.track, &state.track));
        let track = state.track.clone();
        let key = ui::Button::new("spotify-np-save")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::Icon)
            .icon(if saved { Glyph::CheckCircle } else { Glyph::PlusCircle })
            .toggled(saved || picking)
            .tooltip_text(if saved { "Saved. Save to…" } else { "Save to…" })
            .on_click(cx.listener(move |this, _, _, cx| this.open_picker(track.clone(), cx)));
        div().relative().flex_none().child(key).children(picking.then(|| self.picker_card(cx))).into_any_element()
    }

    // About the artist: their picture, name, monthly listeners and the start of their biography.
    fn about_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, Loaded::Ready(a)) = self.np_artist.as_ref()? else { return None };
        let picture = a.header.clone().or(a.avatar.clone()).map(|src| img(SharedString::from(src)).w_full().h(px(ABOUT_ART_HEIGHT)).object_fit(gpui_kit::ObjectFit::Cover));
        let listeners = a.listeners.map(|n| ui::line(format!("{} monthly listeners", grouped(n))).text_size(TEXT_SM).text_color(palette::muted(cx)));
        // The card is a control, whose text won't wrap unless told to.
        let bio = a.biography.clone().map(|b| div().w_full().whitespace_normal().line_clamp(3).text_size(TEXT_SM).text_color(palette::muted(cx)).child(b));
        let words = ui::col().gap_2().p_4().child(ui::line(a.name.clone()).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx))).children(listeners).children(bio);
        let artist = a.clone();
        let card = ui::Card::interactive("spotify-np-about", cx)
            .fill(crate::material::card(cx), cx)
            .stacked()
            .p_0()
            .gap_0()
            .overflow_hidden()
            .child(div().px_4().pt_4().pb_3().font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child("About the artist"))
            .children(picture)
            .child(words)
            .on_click(cx.listener(move |this, _, _, cx| this.open_about(artist.clone(), cx)));
        Some(card.into_any_element())
    }

    // The next song in the queue, with a way to the whole queue.
    fn next_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Loaded::Ready(queue) = &self.queue else { return None };
        let next = queue.first()?;
        let open = ui::Button::new("spotify-np-open-queue").variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child("Open queue").on_click(cx.listener(|this, _, _, cx| this.toggle_queue(cx)));
        let head = ui::row().justify_between().child(div().font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child("Next in queue")).child(open);
        let row = ui::Item::new("spotify-np-next", next.name.clone(), cx).lead(ui::artwork(next.thumb.clone().map(SharedString::from), NEXT_ART)).subtitle(ui::line(artists(next)));
        let card = ui::Card::new(cx).bg(crate::material::card(cx)).gap_3().p_4().child(head).child(row);
        Some(card.into_any_element())
    }

    // The name of the list, album or artist playing, as your library or the open page knows it.
    fn playing_from_name(&self) -> Option<String> {
        let context = self.state.as_ref()?.context_uri.clone()?;
        if let Loaded::Ready(items) = &self.library
            && let Some(item) = items.iter().find(|i| i.uri == context)
        {
            return Some(item.name.clone());
        }
        match &self.browse.listing {
            Loaded::Ready(l) if l.uri == context => Some(l.title.clone()),
            _ => None,
        }
    }
}
