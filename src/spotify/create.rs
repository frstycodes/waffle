// Spotify's Create key at the end of the library's header: a new empty playlist or a playlist folder, made as
// Spotify's web player makes them (playlist v2 through spclient) and put at the top of your library, or of the
// folder open in it.
use gpui_kit::{AnyElement, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window, component::Icon, div, prelude::*};
use librespot_core::Session;
use librespot_protocol::playlist4_external::{CreateListReply, ListAttributes, ListAttributesPartialState, Op, OpList, UpdateListAttributes, op::Kind};
use protobuf::Message as _;

use super::{
    catalog::{self, Filter, ItemKind, LibraryItem, Order},
    link::Link,
    nav::Page,
    player::{Loaded, Popup, SpotifyPlayer},
    rootlist::{self, Place},
};
use crate::ui::prelude::*;

// The menu hangs under its trigger, an IconSm button.
const CREATE_TRIGGER: f32 = 32.;
// Spotify's `playlist.default_folder_name`.
const FOLDER_NAME: &str = "New Folder";
// How long a new item may take to show in your library: up to ten seconds, then it shows what it has.
const LANDING_TRIES: u32 = 10;
const LANDING_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Playlist,
    Folder,
}

// The key and its menu as a view of their own: the header is drawn by the app's root, which the player's popup
// state doesn't redraw.
pub struct SpotifyCreate {
    player: Entity<SpotifyPlayer>,
    _observing: Subscription,
}

impl SpotifyCreate {
    pub(super) fn new(player: Entity<SpotifyPlayer>, cx: &mut Context<Self>) -> Self {
        let observing = cx.observe(&player, |_, _, cx| cx.notify());
        Self { player, _observing: observing }
    }
}

impl Render for SpotifyCreate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify create");
        self.player.update(cx, |player, cx| player.create_menu(cx))
    }
}

impl SpotifyPlayer {
    fn create_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.popup == Some(("library", Popup::Create));
        let trigger = ui::Button::new("spotify-create")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconSm)
            .icon(Glyph::Plus)
            .toggled(open)
            .tooltip_text("Create a playlist or folder")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_popup("library", Popup::Create, cx)));
        let menu = open.then(|| {
            let rows = vec![
                self.create_row(Made::Playlist, Glyph::Library, "Playlist", "Create a playlist with songs or episodes", cx),
                self.create_row(Made::Folder, Glyph::Folder, "Folder", "Organize your playlists", cx),
            ];
            let this = cx.entity().downgrade();
            ui::DropdownMenu::menu("spotify-create-menu", CREATE_TRIGGER, ui::Align::End, rows, move |_, cx| {
                this.update(cx, |this, cx| this.close_popup(cx)).ok();
            }, cx)
        });
        div().relative().flex_none().child(trigger).children(menu).into_any_element()
    }

    fn create_row(&self, made: Made, glyph: Glyph, label: &'static str, about: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let words = ui::col().flex_1().min_w_0().child(ui::line(label).text_color(palette::strong(cx))).child(ui::line(about).text_size(TEXT_XS).text_color(palette::muted(cx)));
        ui::DropdownMenuItem::new(SharedString::from(format!("spotify-create-{label}")), cx)
            .gap_3()
            .py_2()
            .child(Icon::new(glyph).size(ICON_LG).flex_none())
            .child(words)
            .on_click(cx.listener(move |this, _, window, cx| match made {
                Made::Playlist => this.compose_here(window, cx),
                Made::Folder => {
                    let place = this.new_item_place();
                    this.create_in(made, place, cx);
                }
            }))
            .into_any_element()
    }

    // New items go at the top of the folder open in your library, else at the top of your library.
    pub(super) fn new_item_place(&self) -> Place {
        self.folder.as_ref().and_then(|(uri, _)| rootlist::folder_hash(uri)).map_or(Place::Top, |h| Place::Folder(h.to_owned()))
    }

    // Makes it and shows it at once where it went; a new playlist also opens. Your library then reads again once
    // Spotify lists it, a few seconds behind.
    pub(super) fn create_in(&mut self, made: Made, place: Place, cx: &mut Context<Self>) {
        self.close_popup(cx);
        let api = self.api.clone();
        let at = place.clone();
        self.spawn_load(cx, async move |this, cx| {
            let made_item = api
                .browse(async move |link| match made {
                    Made::Playlist => {
                        let name = catalog::new_playlist_name(&link.session).await?;
                        Ok((new_playlist(&link.session, Some(name.clone()), &at).await?, name))
                    }
                    Made::Folder => Ok((new_folder(&link.session, FOLDER_NAME, &at).await?, FOLDER_NAME.to_owned())),
                })
                .await;
            this.update(cx, |this, cx| match made_item {
                Ok((uri, name)) => {
                    this.show_new(&uri, &name, made, &place, cx);
                    this.land(uri, cx);
                }
                Err(why) => {
                    eprintln!("spotify: can't create: {why}");
                    this.toast("Spotify couldn't create that. Try again.".to_owned(), cx);
                }
            })
            .ok();
        });
    }

    // Your library reads again once Spotify lists `uri`.
    pub(super) fn land(&mut self, uri: String, cx: &mut Context<Self>) {
        let (api, order, folder) = (self.api.clone(), self.order, self.folder.as_ref().map(|(f, _)| f.clone()));
        self.spawn_load(cx, async move |this, cx| {
            let items = api.browse(async move |link| landed(&link, &uri, order, folder).await).await;
            this.update(cx, |this, cx| {
                if (this.filter, this.order) == (Filter::All, order) {
                    this.library = super::player::loaded(items);
                    cx.notify();
                }
            })
            .ok();
        });
    }

    // The new item heads the list it went into before Spotify lists it.
    pub(super) fn show_new(&mut self, uri: &str, name: &str, made: Made, place: &Place, cx: &mut Context<Self>) {
        self.library_seen.changed(|_| true);
        let shows_place = *place == self.new_item_place();
        if !shows_place {
            self.folder = None;
        }
        self.filter = Filter::All;
        let (kind, subtitle) = match made {
            Made::Playlist => (ItemKind::Playlist, "Playlist".to_owned()),
            Made::Folder => (ItemKind::Folder, "Folder".to_owned()),
        };
        let item = LibraryItem { uri: uri.to_owned(), name: name.to_owned(), kind, subtitle, image: None, pinned: false, editable: made == Made::Playlist };
        match &mut self.library {
            Loaded::Ready(items) if shows_place => items.insert(items.iter().take_while(|i| i.pinned).count(), item),
            _ => self.library = Loaded::Ready(vec![item]),
        }
        if made == Made::Playlist {
            self.go(Page::Listing(uri.to_owned()), cx);
        }
        cx.notify();
    }
}

// Your library once `uri` shows in it. Spotify's library answers a few seconds behind the rootlist it reads.
async fn landed(link: &Link, uri: &str, order: Order, folder: Option<String>) -> Result<Vec<LibraryItem>, String> {
    let mut items = Vec::new();
    for _ in 0..LANDING_TRIES {
        items = catalog::library(link, Filter::All, order, folder.clone()).await?;
        if items.iter().any(|i| i.uri == uri) {
            break;
        }
        tokio::time::sleep(LANDING_WAIT).await;
    }
    Ok(items)
}

// An empty playlist named `name` (Spotify names it when None), at `place` in your library.
pub(super) async fn new_playlist(session: &Session, name: Option<String>, place: &Place) -> Result<String, String> {
    let name = match name {
        Some(name) => name,
        None => catalog::new_playlist_name(session).await?,
    };
    let values = ListAttributes { name: Some(name), ..ListAttributes::default() };
    let rename = UpdateListAttributes { new_attributes: Some(ListAttributesPartialState { values: Some(values).into(), ..ListAttributesPartialState::default() }).into(), ..UpdateListAttributes::default() };
    let op = Op { kind: Some(Kind::UPDATE_LIST_ATTRIBUTES.into()), update_list_attributes: Some(rename).into(), ..Op::default() };
    // A new list takes its first ops bare, not in a delta.
    let answer = rootlist::post(session, "/playlist/v2/playlist", &OpList { ops: vec![op], ..OpList::default() }).await?;
    let made = CreateListReply::parse_from_bytes(&answer).map_err(|e| e.to_string())?;
    let uri = made.uri.ok_or("Spotify named no playlist")?;
    rootlist::add(session, std::slice::from_ref(&uri), place).await?;
    Ok(uri)
}

async fn new_folder(session: &Session, name: &str, place: &Place) -> Result<String, String> {
    let hash: String = rand::random::<[u8; 8]>().iter().map(|b| format!("{b:02x}")).collect();
    rootlist::add(session, &rootlist::folder_markers(&hash, name), place).await?;
    Ok(rootlist::folder_uri(session, &hash))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Run by hand: makes "My Playlist #N" and a "New Folder" in the signed-in account, as the menu does, and checks
    // the playlist took its name and both lead your rootlist.
    #[tokio::test]
    #[ignore = "creates a playlist and a folder in your own Spotify account"]
    async fn creates_a_playlist_and_a_folder_in_your_library() {
        let session = super::super::link::bare_session().await.expect("a Spotify session kept by a debug build");
        let playlist = new_playlist(&session, None, &Place::Top).await.expect("a new playlist");
        let folder = new_folder(&session, FOLDER_NAME, &Place::Top).await.expect("a new folder");
        let root = rootlist::read(&session).await.expect("your rootlist");
        let top: Vec<&str> = root.contents.items.iter().take(3).map(|i| i.uri()).collect();
        let hash = rootlist::folder_hash(&folder).expect("a folder hash");
        assert_eq!(top, [format!("spotify:start-group:{hash}:New+Folder").as_str(), &format!("spotify:end-group:{hash}"), &playlist]);
    }
}
