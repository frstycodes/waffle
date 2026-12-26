// "Select an Image": a new file, a GIF from the library, or one of your recent avatars, for the avatar being edited.
use std::{sync::Arc, time::Duration};

use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledImage as _, Subscription, Task, WeakEntity, Window,
    component::input::{InputEvent, InputState},
    div, img, px,
};

use super::{AvatarChoice, ProfileTab, Waffle};
use crate::{
    crop_dialog::Picked,
    discord::Gif,
    icons::Glyph,
    palette::{self, Level},
    server_settings::api::image_data,
    settings::profile_draft::RecentAvatar,
    ui::{self, CropMask, Icon, Squircle},
};

const RECENT: f32 = 56.;
const GIFS_HEIGHT: f32 = 300.;
const GIF_TILE: (f32, f32) = (116., 88.);
// The most GIFs one search shows here.
const GIFS_SHOWN: usize = 48;
const SEARCH_AFTER: Duration = Duration::from_millis(300);
// Discord's limit for an avatar.
const MAX_BYTES: usize = 10 * 1024 * 1024;
const TOO_LARGE: &str = "Uh oh! That file size was too large. Please use a different image under 10 MB.";
const FAILED: &str = "Couldn't get that GIF. Please try another.";

// Whether these bytes are a GIF Discord takes as an avatar.
fn gif_problem(bytes: &[u8]) -> Option<&'static str> {
    match () {
        _ if !bytes.starts_with(b"GIF8") => Some(FAILED),
        _ if bytes.len() > MAX_BYTES => Some(TOO_LARGE),
        _ => None,
    }
}

impl Waffle {
    // A new avatar for the profile being edited: your main one, or the open server's.
    pub(super) fn choose_avatar(&mut self, choice: AvatarChoice, cx: &mut Context<Self>) {
        self.edit_profile(cx, |e| match e.tab {
            ProfileTab::Main => e.avatar = choice,
            ProfileTab::Server => e.server_avatar = choice,
        });
    }

    pub(super) fn select_an_image(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.profile_editor_ref() else { return };
        // A server's avatar can't be put back from the recent ones: Discord takes only a new picture there.
        let recent = (editor.tab == ProfileTab::Main).then(|| editor.recent.clone());
        let animated = self.my_account.premium;
        let waffle = cx.weak_entity();
        self.notice("Select an Image", "", "Cancel", cx);
        let view = cx.new(|_| SelectImage { waffle, recent, animated, gifs: None });
        self.set_dialog_view(view.into());
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_select_image(&mut self, gifs: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.my_account.premium = gifs;
        self.select_an_image(cx);
        let Some(view) = gifs.then(|| self.dialog_view()).flatten().and_then(|view| view.downcast::<SelectImage>().ok()) else { return };
        // Its search reads Waffle, which this is still building.
        window.defer(cx, move |window, cx| view.update(cx, |view, cx| {
            view.open_gifs(window, cx);
            let gif = |name: &str| Gif { url: format!("https://example.com/{name}"), preview: format!("brand/icons/{name}.png"), width: 200., height: 150. };
            if let Some(gifs) = &mut view.gifs {
                gifs.found = Some(Ok(["peek", "riso", "sticker", "riso", "peek"].map(gif).to_vec()));
            }
        }));
    }
}

struct Gifs {
    input: Entity<InputState>,
    // None while they load.
    found: Option<Result<Vec<Gif>, String>>,
    // The one being fetched for your avatar.
    taking: Option<String>,
    scroll: ScrollHandle,
    search: Option<Task<()>>,
    take: Option<Task<()>>,
    _sub: Subscription,
}

struct SelectImage {
    waffle: WeakEntity<Waffle>,
    // None where recent avatars can't be used.
    recent: Option<Vec<RecentAvatar>>,
    // Moving avatars are Nitro's.
    animated: bool,
    gifs: Option<Gifs>,
}

impl SelectImage {
    fn open_gifs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search Tenor"));
        input.update(cx, |state, cx| state.focus(window, cx));
        let sub = cx.subscribe(&input, |view: &mut Self, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value().trim().to_owned();
                view.search(query, SEARCH_AFTER, cx);
            }
        });
        self.gifs = Some(Gifs { input, found: None, taking: None, scroll: ScrollHandle::new(), search: None, take: None, _sub: sub });
        self.search(String::new(), Duration::ZERO, cx);
    }

    // A newer search drops the one before it.
    fn search(&mut self, query: String, after: Duration, cx: &mut Context<Self>) {
        let client = self.waffle.read_with(cx, |this, _| this.client.clone()).ok().flatten();
        let (Some(client), Some(gifs)) = (client, &mut self.gifs) else { return };
        gifs.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let found = client.gifs(&query).await;
            this.update(cx, |view, cx| {
                if let Some(gifs) = &mut view.gifs {
                    gifs.found = Some(found);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn take_gif(&mut self, gif: &Gif, cx: &mut Context<Self>) {
        let Some(gifs) = self.gifs.as_mut().filter(|g| g.taking.is_none()) else { return };
        gifs.taking = Some(gif.url.clone());
        let source = gif.preview.clone();
        let fetch = crate::discord::runtime().spawn(async move { reqwest::get(source).await.ok()?.error_for_status().ok()?.bytes().await.ok() });
        let waffle = self.waffle.clone();
        gifs.take = Some(cx.spawn(async move |this, cx| {
            let bytes = fetch.await.ok().flatten().map(|b| b.to_vec()).unwrap_or_default();
            if let Some(problem) = gif_problem(&bytes) {
                _ = this.update(cx, |view, cx| {
                    if let Some(gifs) = &mut view.gifs {
                        gifs.taking = None;
                        cx.notify();
                    }
                });
                _ = waffle.update(cx, |this, cx| this.show_failure(problem, cx));
                return;
            }
            let (data, bytes) = cx.background_executor().spawn(async move { (image_data("image/gif", &bytes), bytes) }).await;
            let picture = Picked::Cut(Arc::new(gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Gif, bytes)));
            _ = waffle.update(cx, |this, cx| {
                this.dialog = None;
                this.choose_avatar(AvatarChoice::Upload { picture, data }, cx);
            });
        }));
        cx.notify();
    }

    fn gif_grid(&self, gifs: &Gifs, cx: &mut Context<Self>) -> gpui_kit::Div {
        let note = |line: &'static str| ui::col().h(px(GIFS_HEIGHT)).items_center().justify_center().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(line);
        let found = match &gifs.found {
            None => return note("Searching"),
            Some(Err(_)) => return note("Couldn't load GIFs. Try another search."),
            Some(Ok(found)) if found.is_empty() => return note("No GIFs match that search."),
            Some(Ok(found)) => found,
        };
        let tiles = found.iter().take(GIFS_SHOWN).enumerate().map(|(i, gif)| {
            let (picked, busy) = (gif.clone(), gifs.taking.as_ref() == Some(&gif.url));
            let tile = div().id(("select-gif", i)).w(px(GIF_TILE.0)).h(px(GIF_TILE.1)).flex_none().overflow_hidden().squircle(ui::RADIUS_MD).bg(palette::surface(Level::Raised, cx)).cursor_pointer();
            let picture = img(gif.preview.clone()).size_full().object_fit(ObjectFit::Cover);
            ui::pressable(tile, 0.97).child(if busy { picture.opacity(0.5) } else { picture }).on_click(cx.listener(move |view, _, _, cx| view.take_gif(&picked, cx)))
        });
        // lint-allow(unvirtualized-list): one page of GIFs, GIFS_SHOWN at most
        let grid = ui::row().flex_wrap().gap_2().children(tiles);
        ui::col().h(px(GIFS_HEIGHT)).child(ui::ScrollArea::new(div().id("select-gifs").child(grid), &gifs.scroll))
    }
}

impl Render for SelectImage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("SelectImage");
        if let Some(gifs) = &self.gifs {
            let back = ui::Button::new("select-gif-back").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::ArrowLeft).tooltip_text("Back").on_click(cx.listener(|view, _, _, cx| {
                view.gifs = None;
                cx.notify();
            }));
            let search = div().flex_1().min_w_0().child(ui::InputGroup::search("select-gif-search", &gifs.input, cx));
            let grid = self.gif_grid(gifs, cx);
            return ui::col().gap_3().child(ui::row().gap_2().child(back).child(search)).child(grid);
        }
        let upload = ui::Button::new("select-image-upload").variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child("Upload Image").on_click(cx.listener(|view, _, _, cx| {
            view.waffle
                .update(cx, |this, cx| {
                    this.dialog = None;
                    this.prompt_profile_image(CropMask::Circle, cx, |this, picture, data, cx| this.choose_avatar(AvatarChoice::Upload { picture, data }, cx));
                    this.redraw_overlays(cx);
                })
                .ok();
        }));
        let gif = ui::Button::new("select-image-gif").variant(ui::ButtonVariant::Secondary).disabled(!self.animated).child(Icon::new(Glyph::Gif).size(ui::ICON_MD)).child("Choose GIF").on_click(cx.listener(|view, _, window, cx| {
            view.open_gifs(window, cx);
            cx.notify();
        }));
        let gif = if self.animated { gif } else { gif.tooltip_text("Animated avatars need Nitro") };
        let recents = self.recent.as_ref().map(|recent| {
            let faces = recent.iter().map(|avatar| {
                let id = avatar.id.clone();
                let face = div().id(SharedString::from(format!("select-image-{id}"))).rounded_full().cursor_pointer().child(ui::Avatar::new(avatar.url.clone(), RECENT));
                ui::pressable(face, 0.96).on_click(cx.listener(move |view, _, _, cx| {
                    let id = id.clone();
                    view.waffle
                        .update(cx, |this, cx| {
                            this.dialog = None;
                            this.choose_avatar(AvatarChoice::Recent(id), cx);
                        })
                        .ok();
                }))
            });
            let shelf = ui::row().flex_wrap().gap_3().children(faces);
            let empty = recent.is_empty().then(|| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("You have no recent avatars."));
            ui::Field::new("Recent Avatars", cx).child(shelf).children(empty)
        });
        ui::col().gap_4().child(ui::row().gap_2().child(upload).child(gif)).children(recents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_gif_of_discords_size_becomes_an_avatar() {
        assert_eq!(gif_problem(b"GIF89a...."), None);
        assert_eq!(gif_problem(b"\0\0\0\x20ftypmp42"), Some(FAILED));
        assert_eq!(gif_problem(b""), Some(FAILED));
        let mut big = b"GIF89a".to_vec();
        big.resize(MAX_BYTES + 1, 0);
        assert_eq!(gif_problem(&big), Some(TOO_LARGE));
    }
}
