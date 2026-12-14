// The dialogs Spotify's menus open: Edit details (a playlist's photo, name and description), a folder's new name,
// and a song's credits.
use std::path::PathBuf;

use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::{App, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, Styled, Task, Window, div, img, prelude::*};

use super::{api::Api, cover::{self, Cover}, rootlist, write};
use crate::{Waffle, ui::prelude::*};

// Spotify's own limits on a playlist's name and description.
const NAME_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 300;
// The photo beside the fields, as big as Spotify's.
const COVER_SIZE: f32 = 180.;
// Spotify's own line under the form.
pub(super) const RIGHTS: &str = "By proceeding, you agree to give Spotify access to the image you choose to upload. Please make sure you have the right to upload the image.";

pub struct EditDetails {
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    // The photo it has now, and what Save will do to it; `picked` is the new file, shown until Save.
    shown: Option<String>,
    cover: Cover,
    picked: Option<PathBuf>,
    photo_error: Option<String>,
    missing: bool,
    _filling: Option<Task<()>>,
    _picking: Option<Task<()>>,
}

impl EditDetails {
    fn new(api: Api, uri: String, name: &str, open: Option<(Option<String>, Option<String>)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add a name"));
        name_input.update(cx, |s, cx| s.set_value(name.to_owned(), window, cx));
        let description_input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Add an optional description"));
        let (shown, filling) = match open {
            Some((description, shown)) => {
                description_input.update(cx, |s, cx| s.set_value(description.unwrap_or_default(), window, cx));
                (shown, None)
            }
            // Opened from your library: the description and photo come from Spotify.
            None => (None, Some(cx.spawn_in(window, async move |this, cx| {
                let Ok(list) = api.browse(async move |link| super::catalog::playlist(&link, &uri, 0, 0).await.map(|(l, _, _)| l)).await else { return };
                this.update_in(cx, |this, window, cx| this.fill(list.description, list.cover, window, cx)).ok();
            }))),
        };
        Self { name: name_input, description: description_input, shown, cover: Cover::Keep, picked: None, photo_error: None, missing: false, _filling: filling, _picking: None }
    }

    fn fill(&mut self, description: Option<String>, shown: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.description.update(cx, |s, cx| s.set_value(description.unwrap_or_default(), window, cx));
        self.shown = shown;
        cx.notify();
    }

    fn require_name(&mut self, cx: &mut Context<Self>) {
        self.missing = true;
        cx.notify();
    }

    fn pick_photo(&mut self, cx: &mut Context<Self>) {
        self._picking = Some(pick_photo(cx, |this, path, encoded, _| match encoded {
            Ok(jpeg) => (this.cover, this.picked, this.photo_error) = (Cover::Set(jpeg), Some(path), None),
            Err(why) => this.photo_error = Some(why),
        }));
    }

    fn remove_photo(&mut self, cx: &mut Context<Self>) {
        (self.cover, self.picked, self.photo_error) = (Cover::Remove, None, None);
        cx.notify();
    }

    fn has_photo(&self) -> bool {
        match self.cover {
            Cover::Keep => self.shown.is_some(),
            Cover::Set(_) => true,
            Cover::Remove => false,
        }
    }

    fn values(&self, cx: &App) -> (String, String, Cover) {
        let name = self.name.read(cx).value().trim().chars().take(NAME_MAX).collect();
        let description = self.description.read(cx).value().trim().chars().take(DESCRIPTION_MAX).collect();
        (name, description, self.cover.clone())
    }
}

// Asks for a picture, then cuts it square and encodes it off the UI thread; `done` gets the file (to show until
// it's sent) and the JPEG, or why not.
pub(super) fn pick_photo<T: 'static>(cx: &mut Context<T>, done: impl FnOnce(&mut T, PathBuf, Result<Vec<u8>, String>, &mut Context<T>) + 'static) -> Task<()> {
    let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = paths.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let read = path.clone();
        let encoded = cx.background_executor().spawn(async move { read_photo(&read) }).await;
        this.update(cx, |this, cx| {
            done(this, path, encoded, cx);
            cx.notify();
        })
        .ok();
    })
}

fn read_photo(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("Couldn't read that file: {e}"))?.len();
    if size > cover::MAX_FILE {
        return Err("Photos can be up to 20 MB.".to_owned());
    }
    cover::jpeg(&std::fs::read(path).map_err(|e| format!("Couldn't read that file: {e}"))?)
}

impl Render for EditDetails {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify edit details");
        let name_focus = self.name.read(cx).focus_handle(cx);
        let description_focus = self.description.read(cx).focus_handle(cx);
        let length = self.description.read(cx).value().chars().count();
        let art = match (&self.cover, &self.picked) {
            (Cover::Set(_), Some(path)) => ui::artwork(None, COVER_SIZE).child(img(path.clone()).size_full().object_fit(gpui_kit::ObjectFit::Cover)),
            (Cover::Remove, _) => ui::artwork(None, COVER_SIZE),
            _ => ui::artwork(self.shown.clone().map(SharedString::from), COVER_SIZE),
        };
        let photo = ui::art_edit("spotify-details-photo", art.shadow_lg(), "Choose photo").on_click(cx.listener(|this, _, _, cx| this.pick_photo(cx)));
        let remove = self.has_photo().then(|| {
            ui::Button::new("spotify-details-remove-photo").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).danger().child("Remove photo").on_click(cx.listener(|this, _, _, cx| this.remove_photo(cx)))
        });
        let left = ui::col().flex_none().items_center().gap_1().child(photo).children(remove);
        let name = ui::Field::new("Name", cx)
            .child(ui::Input::new("spotify-details-name", Input::new(&self.name).appearance(false), &name_focus).error(self.missing))
            .children(self.missing.then(|| ui::FieldError::new("Playlist name is required.", cx)));
        let description = ui::Field::new("Description", cx)
            .child(ui::Textarea::new("spotify-details-description", Textarea::new(&self.description).appearance(false).px_0().text_size(ui::TEXT_SM), &description_focus).error(length > DESCRIPTION_MAX))
            .child(ui::FieldDescription::new("", Some(format!("{length}/{DESCRIPTION_MAX}").into()), cx));
        let right = ui::col().flex_1().gap_3().child(name).child(description);
        ui::col()
            .gap_3()
            .child(ui::row().items_start().gap_4().child(left).child(right))
            .children(self.photo_error.clone().map(|why| ui::FieldError::new(why, cx)))
    }
}

// Edit details on one of your playlists; the open page fills it at once, else Spotify does.
pub(super) fn edit_details(waffle: &mut Waffle, uri: String, name: String, window: &mut Window, cx: &mut Context<Waffle>) {
    let Some(player) = waffle.spotify.view.clone() else { return };
    let (api, open) = {
        let p = player.read(cx);
        let open = match &p.browse.listing {
            super::player::Loaded::Ready(l) if l.uri == uri => Some((l.description.clone(), l.cover.clone())),
            _ => None,
        };
        (p.api.clone(), open)
    };
    let view = cx.new(|cx| EditDetails::new(api, uri.clone(), &name, open, window, cx));
    open_details(waffle, player, uri, view, cx);
}

fn open_details(waffle: &mut Waffle, player: Entity<super::player::SpotifyPlayer>, uri: String, view: Entity<EditDetails>, cx: &mut Context<Waffle>) {
    let (p, u, form) = (player.clone(), uri.clone(), view.clone());
    waffle.confirm(
        "Edit details",
        "",
        "Save",
        move |this, _, cx| {
            let (name, description, cover) = form.read(cx).values(cx);
            if name.is_empty() {
                form.update(cx, |f, cx| f.require_name(cx));
                return open_details(this, p.clone(), u.clone(), form.clone(), cx);
            }
            p.update(cx, |player, cx| player.save_details(u.clone(), name, description, cover, cx));
        },
        cx,
    );
    if let Some(dialog) = &mut waffle.dialog {
        dialog.danger = false;
    }
    waffle.set_dialog_width(crate::menu::DialogWidth::Wide);
    waffle.set_dialog_note(RIGHTS);
    waffle.set_dialog_view(view.into());
}

// A folder's new name, as Spotify's Rename asks it.
pub(super) fn rename_folder(waffle: &mut Waffle, hash: String, name: String, window: &mut Window, cx: &mut Context<Waffle>) {
    let Some(player) = waffle.spotify.view.clone() else { return };
    waffle.prompt(
        "Rename folder",
        "",
        &name,
        "Save",
        move |_, value, _, cx| {
            let (value, hash) = (value.trim().to_owned(), hash.clone());
            if value.is_empty() {
                return;
            }
            player.update(cx, |player, cx| {
                player.rename_open_folder(&hash, &value, cx);
                player.write_then(None, async move |link| rootlist::rename_folder(&link.session, &hash, &value).await, cx);
            });
        },
        window,
        cx,
    );
}

impl super::player::SpotifyPlayer {
    // The page and your library show the edit at once and keep it: Spotify's reads lag its writes, so the cached
    // copies are patched rather than read again. A refused save reads them again.
    fn save_details(&mut self, uri: String, name: String, description: String, cover: Cover, cx: &mut Context<Self>) {
        self.patch_details(&uri, &name, &description, None);
        cx.notify();
        let api = self.api.clone();
        self.spawn_load(cx, async move |this, cx| {
            let (list, n, d) = (uri.clone(), name.clone(), description.clone());
            let sent = api
                .browse(async move |link| {
                    let picture = match cover {
                        Cover::Keep => write::Picture::Keep,
                        Cover::Remove => write::Picture::Drop,
                        Cover::Set(jpeg) => write::Picture::Set(cover::upload(&link.session, &link.token().await?, &list, jpeg).await?),
                    };
                    write::edit_details(&link.session, &list, &n, &d, picture.clone()).await.map(|()| picture)
                })
                .await;
            this.update(cx, |this, cx| {
                match sent {
                    Ok(picture) => this.patch_details(&uri, &name, &description, Some(&picture)),
                    Err(why) => {
                        this.write_failed(&why, cx);
                        this.reload_if_open(&uri, cx);
                        this.load_library(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        });
    }

    // The new details on the open page, your library, and the copies they're shown from.
    pub(super) fn patch_details(&mut self, uri: &str, name: &str, description: &str, picture: Option<&write::Picture>) {
        let image = picture.and_then(|p| match p {
            write::Picture::Keep => None,
            write::Picture::Set(id) => Some(Some(cover::url(id))),
            write::Picture::Drop => Some(None),
        });
        let patch = |l: &mut super::listing::Listing| {
            (l.title, l.description) = (name.to_owned(), Some(description.to_owned()));
            if let Some(image) = &image {
                l.cover = image.clone();
            }
        };
        if let super::player::Loaded::Ready(l) = &mut self.browse.listing
            && l.uri == uri
        {
            patch(l);
        }
        if let Some(mut cached) = self.browse.seen.listings.peek(uri) {
            patch(&mut cached);
            self.browse.seen.listings.store(uri, cached);
        }
        let key = self.library_key();
        if let super::player::Loaded::Ready(items) = &mut self.library {
            for item in items.iter_mut().filter(|i| i.uri == uri) {
                item.name = name.to_owned();
                if let Some(image) = &image {
                    item.image = image.clone();
                }
            }
            self.library_seen.store(&key, items.clone());
        }
    }

    // The open folder's head shows its new name at once.
    fn rename_open_folder(&mut self, hash: &str, name: &str, cx: &mut Context<Self>) {
        if let Some((uri, shown)) = &mut self.folder
            && rootlist::folder_hash(uri) == Some(hash)
        {
            *shown = name.to_owned();
            cx.notify();
        }
    }
}

pub struct Credits {
    groups: super::player::Loaded<Vec<(String, Vec<write::Credit>)>>,
    scroll: gpui_kit::ScrollHandle,
    _loading: Task<()>,
}

impl Credits {
    fn new(api: Api, track: String, cx: &mut Context<Self>) -> Self {
        let loading = cx.spawn(async move |this, cx| {
            let got = api.browse(async move |link| write::credits(&link.session, &track).await).await;
            this.update(cx, |this, cx| {
                this.groups = super::player::loaded(got);
                cx.notify();
            })
            .ok();
        });
        Self { groups: super::player::Loaded::Loading, scroll: gpui_kit::ScrollHandle::new(), _loading: loading }
    }
}

impl Render for Credits {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify credits");
        let groups = match &self.groups {
            super::player::Loaded::Ready(groups) => groups,
            super::player::Loaded::Loading => return ui::Skeleton::rows("spotify-credits-loading", 4, false).into_any_element(),
            super::player::Loaded::Failed(_) => return div().text_size(TEXT_SM).text_color(palette::muted(cx)).child("Spotify didn't send this song's credits.").into_any_element(),
        };
        let sections = groups.iter().map(|(group, people)| {
            let rows = people.iter().map(|c| ui::col().child(ui::line(c.name.clone()).text_size(TEXT_SM).text_color(palette::strong(cx))).child(ui::line(c.role.clone()).text_size(TEXT_XS).text_color(palette::muted(cx))));
            ui::col().gap_2().child(div().text_size(TEXT_MD).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child(group.clone())).children(rows)
        });
        // lint-allow(unvirtualized-list): a song's credits, a few dozen people at most.
        let list = ui::col().id("spotify-credits").overflow_y_scroll().track_scroll(&self.scroll).gap_6().children(sections);
        ui::ScrollArea::new(list, &self.scroll).max_h(gpui_kit::px(CREDITS_HEIGHT)).into_any_element()
    }
}

// The credits list scrolls past this.
const CREDITS_HEIGHT: f32 = 420.;

pub(super) fn show_credits(waffle: &mut Waffle, track: String, name: String, _: &mut Window, cx: &mut Context<Waffle>) {
    let Some(player) = waffle.spotify.view.clone() else { return };
    let api = player.read(cx).api.clone();
    let view = cx.new(|cx| Credits::new(api, track, cx));
    waffle.alert("Credits", name, cx);
    waffle.set_dialog_view(view.into());
}
