// Create → Playlist as one dialog, past what Spotify's own does: name, photo, description and songs are set
// before the playlist exists, then made in one go. Spotify makes an empty "My Playlist #N" and leaves the rest
// to its page.
use std::{path::PathBuf, time::Duration};

use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::{AnyElement, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, ScrollHandle, SharedString, Styled, Subscription, Task, Window, div, img, prelude::*, px};

use super::{
    Track,
    api::Api,
    catalog,
    cover,
    create::{self, Made},
    player::{Loaded, SpotifyPlayer, loaded},
    rootlist::Place,
    write,
};
use crate::{Waffle, ui::prelude::*};

const NAME_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 300;
const COVER_SIZE: f32 = 148.;
const ART: f32 = 40.;
// Both lists scroll inside this; the dialog keeps one height as songs come and go.
const LIST_HEIGHT: f32 = 248.;
const FIND_AFTER: Duration = Duration::from_millis(300);
// What the finder offers before you search: your latest liked songs.
const SUGGESTED: u32 = 30;
// Spotify draws its own cover as a 2×2 of the first four albums once a playlist has four.
const MOSAIC: usize = 4;

pub struct Composer {
    api: Api,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    search: Entity<InputState>,
    photo: Option<(PathBuf, Vec<u8>)>,
    photo_error: Option<String>,
    // Liked songs until you search, then what the search found.
    found: Loaded<Vec<Track>>,
    searching: bool,
    picked: Vec<Track>,
    found_scroll: ScrollHandle,
    picked_scroll: ScrollHandle,
    _typing: Subscription,
    finding: Option<Task<()>>,
    _picking: Option<Task<()>>,
}

impl Composer {
    fn new(api: Api, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("My Playlist"));
        let description = cx.new(|cx| TextareaState::new(window, cx).placeholder("Add an optional description"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search for songs"));
        let typing = cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                let query = input.read(cx).value().trim().to_owned();
                this.find(query, cx);
            }
        });
        name.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            api,
            name,
            description,
            search,
            photo: None,
            photo_error: None,
            found: Loaded::Loading,
            searching: false,
            picked: Vec::new(),
            found_scroll: ScrollHandle::new(),
            picked_scroll: ScrollHandle::new(),
            _typing: typing,
            finding: None,
            _picking: None,
        };
        this.find(String::new(), cx);
        this
    }

    // An empty query brings back your liked songs.
    fn find(&mut self, query: String, cx: &mut Context<Self>) {
        let api = self.api.clone();
        self.searching = !query.is_empty();
        self.finding = Some(cx.spawn(async move |this, cx| {
            if !query.is_empty() {
                cx.background_executor().timer(FIND_AFTER).await;
            }
            let found = api
                .browse(async move |link| match query.is_empty() {
                    true => catalog::liked(&link, 0, SUGGESTED).await.map(|(_, tracks, _)| tracks),
                    false => catalog::search(&link, &query).await.map(|f| f.tracks),
                })
                .await;
            this.update(cx, |this, cx| {
                this.found = loaded(found);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn toggle(&mut self, track: &Track, cx: &mut Context<Self>) {
        match self.picked.iter().position(|t| t.uri == track.uri) {
            Some(at) => drop(self.picked.remove(at)),
            None => self.picked.push(track.clone()),
        }
        cx.notify();
    }

    fn pick_photo(&mut self, cx: &mut Context<Self>) {
        self._picking = Some(super::details::pick_photo(cx, |this, path, encoded, _| match encoded {
            Ok(jpeg) => (this.photo, this.photo_error) = (Some((path, jpeg)), None),
            Err(why) => this.photo_error = Some(why),
        }));
    }

    fn draft(&self, cx: &gpui_kit::App) -> Draft {
        let trimmed = |s: &str, max| s.trim().chars().take(max).collect::<String>();
        Draft {
            name: Some(trimmed(&self.name.read(cx).value(), NAME_MAX)).filter(|n| !n.is_empty()),
            description: trimmed(&self.description.read(cx).value(), DESCRIPTION_MAX),
            photo: self.photo.as_ref().map(|(_, jpeg)| jpeg.clone()),
            songs: self.picked.iter().filter_map(|t| t.uri.clone()).collect(),
        }
    }
}

// What Create sends: a name (Spotify's "My Playlist #N" when blank), a description, a photo and the songs, in order.
struct Draft {
    name: Option<String>,
    description: String,
    photo: Option<Vec<u8>>,
    songs: Vec<String>,
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify composer");
        let head = ui::row().items_start().gap_5().child(self.cover(cx)).child(self.fields(cx));
        let lists = ui::row().items_start().gap_4().child(self.finder(cx)).child(self.chosen(cx));
        ui::col().gap_5().child(head).child(lists)
    }
}

impl Composer {
    fn cover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let art = match &self.photo {
            Some((path, _)) => ui::artwork(None, COVER_SIZE).child(img(path.clone()).size_full().object_fit(gpui_kit::ObjectFit::Cover)),
            None => auto_cover(&self.picked),
        };
        let label = if self.photo.is_some() { "Change photo" } else { "Choose photo" };
        let photo = ui::art_edit("spotify-compose-photo", art.shadow_lg(), label).on_click(cx.listener(|this, _, _, cx| this.pick_photo(cx)));
        let remove = self.photo.is_some().then(|| {
            ui::Button::new("spotify-compose-remove-photo").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).danger().child("Remove photo").on_click(cx.listener(|this, _, _, cx| {
                this.photo = None;
                cx.notify();
            }))
        });
        ui::col().flex_none().items_center().gap_1().child(photo).children(remove).children(self.photo_error.clone().map(|why| ui::FieldError::new(why, cx).w(px(COVER_SIZE))))
    }

    fn fields(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name_focus = self.name.read(cx).focus_handle(cx);
        let description_focus = self.description.read(cx).focus_handle(cx);
        let length = self.description.read(cx).value().chars().count();
        let name = ui::Field::new("Name", cx).child(ui::Input::new("spotify-compose-name", Input::new(&self.name).appearance(false), &name_focus));
        let description = ui::Field::new("Description", cx)
            .child(ui::Textarea::new("spotify-compose-description", Textarea::new(&self.description).appearance(false).px_0().text_size(ui::TEXT_SM), &description_focus).error(length > DESCRIPTION_MAX))
            .child(ui::FieldDescription::new("", Some(format!("{length}/{DESCRIPTION_MAX}").into()), cx));
        ui::col().flex_1().gap_3().child(name).child(description)
    }

    fn finder(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = if self.searching { "Add songs" } else { "Add from your Liked Songs" };
        let body = match &self.found {
            Loaded::Loading => ui::Skeleton::cover_rows("spotify-compose-loading", 5, ART).into_any_element(),
            Loaded::Failed(_) => quiet("Spotify didn't answer. Try again in a moment.", cx),
            Loaded::Ready(tracks) if tracks.is_empty() => quiet(if self.searching { "No songs found. Try different words." } else { "Search for songs to add." }, cx),
            Loaded::Ready(tracks) => {
                // lint-allow(unvirtualized-list): a search's songs or your latest 30 liked, a few dozen at most.
                let rows = ui::col().id("spotify-compose-found").overflow_y_scroll().track_scroll(&self.found_scroll).children(tracks.iter().filter(|t| t.uri.is_some()).map(|t| self.found_row(t, cx)));
                ui::ScrollArea::new(rows, &self.found_scroll).h_full().into_any_element()
            }
        };
        ui::col()
            .flex_1()
            .gap_2()
            .child(heading_line(heading, cx))
            .child(ui::InputGroup::search("spotify-compose-search", &self.search, cx))
            .child(ui::col().h(px(LIST_HEIGHT)).min_h_0().child(body))
    }

    fn found_row(&self, track: &Track, cx: &mut Context<Self>) -> AnyElement {
        let added = self.picked.iter().any(|t| t.uri == track.uri);
        let id = track.uri.clone().unwrap_or_default();
        let tapped = track.clone();
        let add = ui::Button::new(SharedString::from(format!("spotify-compose-add-{id}")))
            .variant(if added { ui::ButtonVariant::Default } else { ui::ButtonVariant::Ghost })
            .size(ui::ButtonSize::IconSm)
            .round()
            .icon(if added { Glyph::Checkmark } else { Glyph::Plus })
            .tooltip_text(if added { "Remove from this playlist" } else { "Add to this playlist" })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&tapped, cx)));
        song_row(SharedString::from(format!("spotify-compose-found-{id}")), track, add, cx)
    }

    fn chosen(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.picked.len();
        let heading = match count {
            0 => "In this playlist".to_owned(),
            1 => "In this playlist · 1 song".to_owned(),
            n => format!("In this playlist · {n} songs"),
        };
        let body = match count {
            0 => quiet("Songs you add show up here. You can also add them later.", cx),
            _ => {
                // lint-allow(unvirtualized-list): songs picked by hand in one sitting, a few dozen at most.
                let rows = ui::col().id("spotify-compose-picked").overflow_y_scroll().track_scroll(&self.picked_scroll).children(self.picked.iter().map(|t| self.picked_row(t, cx)));
                ui::ScrollArea::new(rows, &self.picked_scroll).h_full().into_any_element()
            }
        };
        let well = ui::col().h(px(LIST_HEIGHT + LIST_HEAD)).min_h_0().p_2().squircle(ui::RADIUS_LG).bg(palette::surface(palette::Level::Page, cx)).child(body);
        ui::col().flex_1().gap_2().child(heading_line(heading, cx)).child(well)
    }

    fn picked_row(&self, track: &Track, cx: &mut Context<Self>) -> AnyElement {
        let id = track.uri.clone().unwrap_or_default();
        let tapped = track.clone();
        let remove = ui::Button::new(SharedString::from(format!("spotify-compose-remove-{id}")))
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::X)
            .tooltip_text("Remove")
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&tapped, cx)));
        song_row(SharedString::from(format!("spotify-compose-picked-{id}")), track, remove, cx)
    }
}

// The search field's height, which the chosen list's well takes on so both lists end level.
const LIST_HEAD: f32 = 44.;

fn song_row(id: SharedString, track: &Track, trailing: ui::Button, cx: &mut Context<Composer>) -> AnyElement {
    ui::Item::new(id, track.name.clone(), cx).lead(ui::artwork(track.thumb.clone().map(SharedString::from), ART)).subtitle(ui::line(super::disc::artists(track))).trailing(trailing).into_any_element()
}

fn heading_line(text: impl Into<SharedString>, cx: &mut Context<Composer>) -> impl IntoElement {
    ui::line(text.into()).text_size(TEXT_SM).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx))
}

fn quiet(text: &'static str, cx: &mut Context<Composer>) -> AnyElement {
    ui::col().size_full().justify_center().items_center().px_6().child(div().text_center().text_size(TEXT_SM).text_color(palette::muted(cx)).child(text)).into_any_element()
}

// The cover Spotify will draw with no photo: the first album's art, or a 2×2 of the first four once there are four.
fn auto_cover(picked: &[Track]) -> gpui_kit::Div {
    let mut albums: Vec<&Track> = Vec::new();
    for track in picked {
        if !albums.iter().any(|a| a.album_id == track.album_id) {
            albums.push(track);
        }
    }
    match albums.len() {
        0 => ui::artwork(None, COVER_SIZE),
        n if n < MOSAIC => ui::artwork(albums[0].cover.clone().map(SharedString::from), COVER_SIZE),
        _ => ui::artwork(None, COVER_SIZE).child(ui::row().flex_wrap().size_full().children(albums.iter().take(MOSAIC).map(|t| ui::artwork(t.cover.clone().map(SharedString::from), COVER_SIZE / 2.)))),
    }
}

// Create → Playlist: the composer, for the folder open in your library or the top of it.
pub(super) fn compose(waffle: &mut Waffle, window: &mut Window, cx: &mut gpui_kit::Context<Waffle>) {
    let Some(player) = waffle.spotify.view.clone() else { return };
    let (api, place) = {
        let p = player.read(cx);
        (p.api.clone(), p.new_item_place())
    };
    let view = cx.new(|cx| Composer::new(api, window, cx));
    let form = view.clone();
    waffle.confirm(
        "Create playlist",
        "",
        "Create",
        move |_, _, cx| {
            let draft = form.read(cx).draft(cx);
            let place = place.clone();
            player.update(cx, |player, cx| player.create_composed(draft, place, cx));
        },
        cx,
    );
    if let Some(dialog) = &mut waffle.dialog {
        dialog.danger = false;
    }
    waffle.set_dialog_width(crate::menu::DialogWidth::Large);
    waffle.set_dialog_note(super::details::RIGHTS);
    waffle.set_dialog_view(view.into());
}

impl SpotifyPlayer {
    pub(super) fn compose_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popup(cx);
        let Some(waffle) = self.waffle.clone() else { return };
        cx.defer_in(window, move |_, window, cx| {
            waffle.update(cx, |w, cx| compose(w, window, cx)).ok();
        });
    }

    // Makes the playlist, then its photo and description, then fills it, and opens it once it's all there. A
    // playlist that was made but missed a step still opens, with a word on what it missed.
    fn create_composed(&mut self, draft: Draft, place: Place, cx: &mut Context<Self>) {
        let api = self.api.clone();
        let at = place.clone();
        self.toast("Creating your playlist…".to_owned(), cx);
        self.spawn_load(cx, async move |this, cx| {
            let made = api
                .browse(async move |link| {
                    let name = match draft.name {
                        Some(name) => name,
                        None => catalog::new_playlist_name(&link.session).await?,
                    };
                    let uri = create::new_playlist(&link.session, Some(name.clone()), &at).await?;
                    let rest = finish(&link, &uri, &name, draft.description, draft.photo, &draft.songs).await;
                    Ok((uri, name, rest))
                })
                .await;
            this.update(cx, |this, cx| {
                let (uri, name, rest) = match made {
                    Ok(made) => made,
                    Err(why) => {
                        eprintln!("spotify: can't create: {why}");
                        return this.toast("Spotify couldn't create that. Try again.".to_owned(), cx);
                    }
                };
                this.show_new(&uri, &name, Made::Playlist, &place, cx);
                match rest {
                    Ok((description, picture)) => this.patch_details(&uri, &name, &description, Some(&picture)),
                    Err(why) => this.write_failed(&why, cx),
                }
                this.land(uri, cx);
            })
            .ok();
        });
    }
}

// The steps after the playlist exists: photo, description, songs. Answers what was set, for the page and library.
async fn finish(link: &super::link::Link, uri: &str, name: &str, description: String, photo: Option<Vec<u8>>, songs: &[String]) -> Result<(String, write::Picture), String> {
    let picture = match photo {
        Some(jpeg) => write::Picture::Set(cover::upload(&link.session, &link.token().await?, uri, jpeg).await?),
        None => write::Picture::Keep,
    };
    if picture != write::Picture::Keep || !description.is_empty() {
        write::edit_details(&link.session, uri, name, &description, picture.clone()).await?;
    }
    if !songs.is_empty() {
        catalog::add_to_playlist(link, uri, songs).await?;
    }
    Ok((description, picture))
}
