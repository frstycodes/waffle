// Your library in the channel list's place: filter chips (Playlists, Albums, Artists), a find and a sort, then
// Liked Songs, your playlists, albums, artists and folders, pinned ones first as Spotify keeps them. A folder
// opens in place, with a way back out.
use gpui_kit::{AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, WeakEntity, component::Icon, div, prelude::*, px, uniform_list};

use super::{
    catalog::{Filter, ItemKind, LibraryItem, Order},
    nav::Page,
    player::{Loaded, Popup, SpotifyPlayer},
};
use crate::{mascot::Mood, ui::prelude::*};

const LIST_ART: f32 = 48.;
const ROW: f32 = 64.;
const SKELETONS: usize = 8;
// The sort menu hangs this far under the top of its trigger.
const SORT_TRIGGER: f32 = 28.;

impl SpotifyPlayer {
    pub(crate) fn library(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.library_collapsed {
            return self.collapsed_library(cx);
        }
        let find = self.library_find.as_ref().map(|input| ui::InputGroup::search("spotify-library-find", input, cx).on_sidebar().size(ui::InputSize::Sm));
        let text = self.library_find.as_ref().map(|i| i.read(cx).value().to_lowercase()).unwrap_or_default();
        let tools = ui::row().gap_2().child(div().flex_1().min_w_0().children(find)).child(self.library_sort(cx));
        let list: AnyElement = match &self.library {
            Loaded::Loading => ui::col().px_2().child(ui::Skeleton::cover_rows("spotify-library-loading", SKELETONS, LIST_ART)).into_any_element(),
            Loaded::Failed(_) => ui::Empty::new("spotify-library-failed", Mood::Idle, "Spotify didn't send your library", "Try again in a moment.", cx).into_any_element(),
            Loaded::Ready(items) => {
                let shown: Vec<LibraryItem> = items.iter().filter(|i| text.is_empty() || i.name.to_lowercase().contains(&text) || i.subtitle.to_lowercase().contains(&text)).cloned().collect();
                match shown.is_empty() {
                    true => ui::Empty::new("spotify-library-none", Mood::Idle, "Couldn't find that in Your Library", "Try searching again with a different spelling or keyword.", cx).into_any_element(),
                    false => self.library_rows(shown, cx),
                }
            }
        };
        // The rows take their inset inside the list, so the open item's pill reaches the library's edge unclipped.
        let head = ui::col().px_2().gap_2().child(self.library_chips(cx)).child(tools);
        // Right-clicking the library's empty space offers to make something; a row's own menu stops it reaching here.
        let list = ui::col().id("spotify-library-space").flex_1().min_h_0().child(list).on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_library_menu(e.position, cx)));
        ui::col().size_full().pt_1().gap_2().child(head).child(list).into_any_element()
    }

    // Collapsed, as Spotify's narrow library: only each item's art, its name on hover.
    fn collapsed_library(&self, cx: &mut Context<Self>) -> AnyElement {
        let Loaded::Ready(items) = &self.library else {
            return ui::col().px_2().child(ui::Skeleton::cover_rows("spotify-library-loading", SKELETONS, LIST_ART)).into_any_element();
        };
        let (items, this) = (items.clone(), cx.entity().downgrade());
        let open = self.open_uri();
        uniform_list("spotify-library-tiles", items.len(), move |range, _, cx| items[range].iter().map(|item| library_tile(item, open.as_deref() == Some(&item.uri), &this, cx)).collect()).size_full().px_2().into_any_element()
    }

    pub(crate) fn toggle_library(&mut self, cx: &mut Context<Self>) {
        self.library_collapsed = !self.library_collapsed;
        cx.notify();
    }

    fn open_uri(&self) -> Option<String> {
        match &self.browse.page {
            Page::Listing(uri) | Page::Artist(uri) => Some(uri.clone()),
            _ => None,
        }
    }

    // Playlists, Albums, Artists: one at a time, the chosen one with a × back to everything. Inside a folder, the
    // folder's name with a way out.
    fn library_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((_, name)) = &self.folder {
            let out = ui::Button::new("spotify-folder-out").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::ChevronLeft).tooltip_text("Back to Your Library").on_click(cx.listener(|this, _, _, cx| this.open_folder(None, cx)));
            return ui::row().gap_2().child(out).child(ui::line(name.clone()).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx))).into_any_element();
        }
        let chips = Filter::CHIPS.iter().filter(|f| self.filter == Filter::All || self.filter == **f).map(|f| {
            let (f, on) = (*f, self.filter == *f);
            let chip = ui::Toggle::new(SharedString::from(format!("spotify-filter-{}", f.label()))).size(ui::ToggleSize::Sm).pressed(on).child(f.label()).on_click(cx.listener(move |this, _, _, cx| this.set_filter(if on { Filter::All } else { f }, cx)));
            match on {
                true => chip.removable(cx.listener(|this, _, _, cx| this.set_filter(Filter::All, cx))).into_any_element(),
                false => chip.into_any_element(),
            }
        });
        ui::row().gap_2().children(chips).into_any_element()
    }

    fn library_sort(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.popup == Some(("library", Popup::LibrarySort));
        let trigger = ui::Button::new("spotify-library-sort")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Sm)
            .child(self.order.label())
            .child(Icon::new(Glyph::SortDesc).size(ICON_SM))
            .toggled(open)
            .tooltip_text("Sort by")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_popup("library", Popup::LibrarySort, cx)));
        let menu = open.then(|| {
            let rows = Order::ALL.iter().map(|o| self.choice_row(format!("spotify-order-{}", o.label()), o.label(), self.order == *o, { let o = *o; move |this: &mut Self, cx: &mut Context<Self>| this.set_order(o, cx) }, cx)).collect();
            let this = cx.entity().downgrade();
            ui::DropdownMenu::menu("spotify-library-sort-menu", SORT_TRIGGER, ui::Align::End, rows, move |_, cx| close(&this, cx), cx)
        });
        div().relative().flex_none().child(trigger).children(menu).into_any_element()
    }

    // One choice in a sort menu, ticked when it's the one in use.
    pub(super) fn choice_row(&self, id: String, label: &'static str, on: bool, pick: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let tick = on.then(|| Icon::new(Glyph::Checkmark).size(ICON_MD).text_color(palette::accent_ink(cx)));
        ui::DropdownMenuItem::new(SharedString::from(id), cx)
            .gap_2()
            .child(div().flex_1().min_w_0().when(on, |d| d.text_color(palette::accent_ink(cx))).child(label))
            .children(tick)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.popup = None;
                pick(this, cx);
            }))
            .into_any_element()
    }

    fn library_rows(&self, items: Vec<LibraryItem>, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let open = self.open_uri();
        let playing = self.state.as_ref().and_then(|s| s.context_uri.clone());
        uniform_list("spotify-library-rows", items.len(), move |range, _, cx| items[range].iter().map(|item| library_row(item, open.as_deref() == Some(&item.uri), playing.as_deref() == Some(&item.uri), &this, cx)).collect()).size_full().px_2().into_any_element()
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.filter != filter {
            self.filter = filter;
            self.reload_library(cx);
            cx.notify();
        }
    }

    fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        if self.order != order {
            self.order = order;
            self.reload_library(cx);
            cx.notify();
        }
    }

    fn open_folder(&mut self, folder: Option<(String, String)>, cx: &mut Context<Self>) {
        self.folder = folder;
        self.reload_library(cx);
        cx.notify();
    }

    fn open_item(&mut self, item: &LibraryItem, cx: &mut Context<Self>) {
        match item.kind {
            ItemKind::Folder => self.open_folder(Some((item.uri.clone(), item.name.clone())), cx),
            ItemKind::Artist => self.go(Page::Artist(item.uri.clone()), cx),
            ItemKind::Liked | ItemKind::Playlist | ItemKind::Album => self.go(Page::Listing(item.uri.clone()), cx),
        }
    }
}

fn library_row(item: &LibraryItem, open: bool, playing: bool, this: &WeakEntity<SpotifyPlayer>, cx: &mut App) -> AnyElement {
    let art = item_art(item, cx);
    let subtitle = ui::row().gap_1().children(item.pinned.then(|| Icon::new(Glyph::Pin).size(ICON_XS).text_color(palette::accent_ink(cx)))).child(ui::line(item.subtitle.clone()));
    let row = ui::Item::new(SharedString::from(format!("spotify-lib-{}", item.uri)), item.name.clone(), cx).lead(art).subtitle(subtitle).height(ui::RowHeight::Exact(ROW)).control(|c| c.toggled(open, cx));
    let row = if playing { row.title_ink(palette::accent_ink(cx)).trailing(Icon::new(Glyph::VolumeHigh).size(ICON_MD).text_color(palette::accent_ink(cx))) } else { row };
    let (this, picked) = (this.clone(), item.clone());
    let menu = super::item_menu::right_click(&this, super::item_menu::Thing::of(item));
    let row = row.on_click(move |_, _, cx| {
        this.update(cx, |this, cx| this.open_item(&picked, cx)).ok();
    });
    ui::edge_pill(row.on_mouse_down(gpui_kit::MouseButton::Right, menu), open, cx).into_any_element()
}

fn library_tile(item: &LibraryItem, open: bool, this: &WeakEntity<SpotifyPlayer>, cx: &mut App) -> AnyElement {
    let (this, picked) = (this.clone(), item.clone());
    let menu = super::item_menu::right_click(&this, super::item_menu::Thing::of(item));
    let tile = ui::Button::new(SharedString::from(format!("spotify-lib-tile-{}", item.uri)))
        .variant(ui::ButtonVariant::Ghost)
        .size(ui::ButtonSize::Square(ROW))
        .toggled(open)
        .tooltip_text(item.name.clone())
        .child(item_art(item, cx))
        .on_click(move |_, _, cx| {
            this.update(cx, |this, cx| this.open_item(&picked, cx)).ok();
        });
    ui::edge_pill(div().on_mouse_down(gpui_kit::MouseButton::Right, menu).child(tile), open, cx).into_any_element()
}

fn item_art(item: &LibraryItem, cx: &App) -> AnyElement {
    match (&item.image, item.kind) {
        (_, ItemKind::Liked) => super::browse::liked_art(LIST_ART).into_any_element(),
        (_, ItemKind::Folder) | (None, _) => {
            let glyph = if item.kind == ItemKind::Artist { Glyph::User } else { Glyph::Folder };
            ui::row().size(px(LIST_ART)).flex_none().justify_center().bg(palette::selected(cx)).child(Icon::new(glyph).size(ICON_XL).text_color(palette::faint(cx))).into_any_element()
        }
        (Some(src), ItemKind::Artist) => ui::artwork(Some(SharedString::from(src.clone())), LIST_ART).rounded_full().into_any_element(),
        (Some(src), _) => ui::artwork(Some(SharedString::from(src.clone())), LIST_ART).into_any_element(),
    }
}

fn close(this: &WeakEntity<SpotifyPlayer>, cx: &mut App) {
    this.update(cx, |this, cx| this.close_popup(cx)).ok();
}
