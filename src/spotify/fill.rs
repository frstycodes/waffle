// An empty playlist of yours asks what should go in it, as Spotify's does: a search for songs right on the page,
// each found song with an Add key.
use std::time::Duration;

use gpui_kit::{AnyElement, Context, Entity, IntoElement, ParentElement, SharedString, Styled, Subscription, Task, Window, component::input::{InputEvent, InputState}, div, prelude::*, px};

use super::{Track, catalog, player::{Loaded, SpotifyPlayer}};
use crate::ui::prelude::*;

const FILL_AFTER: Duration = Duration::from_millis(300);
// Spotify lists this many found songs under the field.
const FOUND: usize = 10;
const FIELD_WIDTH: f32 = 360.;
const ART: f32 = 40.;

#[derive(Default)]
pub struct Fill {
    input: Option<Entity<InputState>>,
    // What was searched for and what came back.
    found: Option<(String, Loaded<Vec<Track>>)>,
    pending: Option<Task<()>>,
    _typing: Option<Subscription>,
}

impl Fill {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SpotifyPlayer>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search for songs or episodes"));
        let typing = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                let query = input.read(cx).value().trim().to_owned();
                this.fill_later(query, cx);
            }
        });
        Self { input: Some(input), _typing: Some(typing), ..Self::default() }
    }
}

impl SpotifyPlayer {
    fn fill_later(&mut self, query: String, cx: &mut Context<Self>) {
        if query.is_empty() {
            self.fill.found = None;
            self.fill.pending = None;
            return cx.notify();
        }
        let api = self.api.clone();
        self.fill.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FILL_AFTER).await;
            let q = query.clone();
            let found = api.browse(async move |link| catalog::search(&link, &q).await.map(|f| f.tracks)).await;
            this.update(cx, |this, cx| {
                this.fill.found = Some((query, super::player::loaded(found)));
                cx.notify();
            })
            .ok();
        }));
    }

    // The empty playlist's head, field and what it found.
    pub(super) fn fill_view(&self, playlist: &str, cx: &mut Context<Self>) -> AnyElement {
        let title = div().text_size(TEXT_HEADLINE).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child("Let's find something for your playlist");
        let field = self.fill.input.as_ref().map(|input| div().w(px(FIELD_WIDTH)).max_w_full().child(ui::InputGroup::search("spotify-fill", input, cx)));
        let found = match self.fill.found.as_ref().map(|(_, f)| f) {
            None => None,
            Some(Loaded::Loading) => Some(ui::Skeleton::cover_rows("spotify-fill-loading", 4, ART).into_any_element()),
            Some(Loaded::Failed(_)) => Some(div().text_size(TEXT_SM).text_color(palette::muted(cx)).child("Spotify didn't answer that search. Try again in a moment.").into_any_element()),
            Some(Loaded::Ready(tracks)) if tracks.is_empty() => Some(div().text_size(TEXT_SM).text_color(palette::muted(cx)).child("No songs found. Try different words.").into_any_element()),
            Some(Loaded::Ready(tracks)) => Some(ui::col().gap_1().children(tracks.iter().take(FOUND).map(|t| self.found_row(playlist, t, cx))).into_any_element()),
        };
        ui::col().gap_4().px_6().py_6().child(ui::Separator::new()).child(title).children(field).children(found).into_any_element()
    }

    fn found_row(&self, playlist: &str, track: &Track, cx: &mut Context<Self>) -> AnyElement {
        let Some(uri) = track.uri.clone() else { return div().into_any_element() };
        let (list, name) = (playlist.to_owned(), track.name.clone());
        let add = ui::Button::new(SharedString::from(format!("spotify-fill-add-{uri}")))
            .variant(ui::ButtonVariant::Outline)
            .size(ui::ButtonSize::Sm)
            .round()
            .child("Add")
            .on_click(cx.listener(move |this, _, _, cx| this.fill_add(&list, uri.clone(), cx)));
        ui::Item::new(SharedString::from(format!("spotify-fill-{}", track.uri.as_deref().unwrap_or_default())), name, cx)
            .lead(ui::artwork(track.thumb.clone().map(SharedString::from), ART))
            .subtitle(ui::line(super::disc::artists(track)))
            .trailing(add)
            .into_any_element()
    }

    fn fill_add(&mut self, playlist: &str, uri: String, cx: &mut Context<Self>) {
        let list = playlist.to_owned();
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let to = list.clone();
            let sent = api.browse(async move |link| catalog::add_to_playlist(&link, &to, &[uri]).await).await;
            this.update(cx, |this, cx| match sent {
                Ok(()) => {
                    this.toast("Added to this playlist".to_owned(), cx);
                    this.reload_if_open(&list, cx);
                }
                Err(why) => this.write_failed(&why, cx),
            })
            .ok();
        });
    }
}
