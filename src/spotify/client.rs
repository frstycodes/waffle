// The Spotify client inside Waffle: a tile in the rail above the Inbox (the record turning while something plays,
// Spotify's mark otherwise) that swaps the channel list for your library and the chat for the player, keeping the
// rail. The tile and the library are views of their own, so the turning record and a scrolling library redraw only
// themselves.
use gpui_kit::{AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, WeakEntity, Window, component::Icon, div, prelude::*, px};

use super::player::{PlayerEvent, SpotifyPlayer};
use crate::{Waffle, sidebar::TILE, ui::prelude::*};


// The collapsed library: a column of art tiles with the list's inset either side.
const COLLAPSED_LIBRARY: f32 = 80.;
const LIBRARY_KEY: &str = "spotify-library-key";
// Wider than the channel list: the library's rows carry art and a second line.
const LIBRARY_WIDTH: f32 = 340.;
const LIBRARY_RANGE: (f32, f32) = (280., 480.);
impl Waffle {
    // Makes the client's views for a new player, and listens for it asking to sign in.
    pub(super) fn mount_spotify(&mut self, player: Entity<SpotifyPlayer>, cx: &mut Context<Self>) {
        let waffle = cx.entity().downgrade();
        player.update(cx, |p, _| p.waffle = Some(waffle.clone()));
        self.spotify.tile = Some(cx.new(|cx| SpotifyTile::new(player.clone(), waffle.clone(), cx)));
        self.spotify.library = Some(cx.new(|cx| SpotifyLibrary::new(player.clone(), cx)));
        self.spotify.create = Some(cx.new(|cx| super::create::SpotifyCreate::new(player.clone(), cx)));
        self.spotify.top = Some(cx.new(|cx| super::top::SpotifyTopBar::new(player.clone(), cx)));
        self.spotify.dock = Some(cx.new(|cx| super::dock::SpotifyDock::new(player.clone(), waffle.clone(), cx)));
        self.spotify.events = Some(cx.subscribe(&player, |this, player, event: &PlayerEvent, cx| match event {
            PlayerEvent::SignIn => this.sign_in_spotify(cx),
            PlayerEvent::SignOut => this.sign_out_spotify(cx),
            PlayerEvent::Toast(text) => this.show_toast(text.clone(), cx),
            PlayerEvent::Menu(at, build) => {
                let build = build.clone();
                this.open_live_menu(*at, move |_, cx| build(cx), cx);
            }
            PlayerEvent::MenuChanged => {
                if this.menu.is_some() {
                    cx.notify(); // lint-allow(global-notify): a Spotify menu's facts landed, and the menu is drawn by the root
                }
            }
            PlayerEvent::Undoable(text) => {
                let player = player.downgrade();
                let run: crate::toast::ToastRun = std::rc::Rc::new(move |_, cx| {
                    player.update(cx, |player, cx| player.undo(cx)).ok();
                });
                this.show_toast_action(text.clone(), crate::toast::ToastAction { glyph: Glyph::ArrowCounterClockwise, detail: None, label: "Undo".into(), run }, cx);
            }
        }));
    }

    pub(crate) fn toggle_spotify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.spotify.open {
            true => self.close_spotify(cx),
            false => self.open_spotify(window, cx),
        }
    }

    fn open_spotify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(player) = self.spotify.view.clone() else { return };
        self.spotify.open = true;
        player.update(cx, |player, cx| player.show(window, cx));
        cx.notify(); // lint-allow(global-notify): the client takes the channel list's and the chat's place, and the panel closes
    }

    // Anywhere else you go closes the client; the record keeps turning in the rail.
    pub(crate) fn close_spotify(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.spotify.open, false) {
            return;
        }
        if let Some(player) = self.spotify.view.clone() {
            player.update(cx, |player, cx| player.hide(cx));
        }
        cx.notify(); // lint-allow(global-notify): the channel list, the chat and the panel come back
    }

    // The bar across the window's top while the client is open, over the rail, the library and the page.
    pub(crate) fn spotify_top_bar(&self) -> Option<AnyElement> {
        self.spotify.open.then(|| self.spotify.top.clone()).flatten().map(|top| top.into_any_element())
    }

    // The rail's tile, above the Inbox.
    pub(crate) fn spotify_in_rail(&self) -> Option<AnyElement> {
        self.spotify.tile.clone().map(|tile| tile.into_any_element())
    }

    // The channel list, or your library under a header of its own while the client is open.
    pub(crate) fn nav_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(library) = self.spotify.open.then(|| self.spotify.library.clone()).flatten() else {
            return self.render_channels(window, cx).into_any_element();
        };
        let collapsed = self.library_collapsed(cx);
        // Spotify's "Your Library" key folds the library; under the pointer its glyph turns to the fold it does.
        let glyph = |g: Glyph| div().absolute().inset_0().child(Icon::new(g).size(ICON_LG));
        let rest = glyph(Glyph::Library).group_hover(LIBRARY_KEY, |g| g.opacity(0.));
        let fold = glyph(if collapsed { Glyph::SidebarExpand } else { Glyph::SidebarCollapse }).opacity(0.).group_hover(LIBRARY_KEY, |g| g.opacity(1.));
        let face = ui::row().gap_2().child(div().relative().size(ICON_LG).flex_none().child(rest).child(fold)).when(!collapsed, |f| {
            f.child(ui::line("Your Library").text_size(TEXT_MD).font_weight(gpui_kit::FontWeight::SEMIBOLD))
        });
        let toggle = ui::Button::new("spotify-library-toggle")
            .variant(ui::ButtonVariant::Ghost)
            .child(face)
            .tooltip_text(if collapsed { "Expand Your Library" } else { "Collapse Your Library" })
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(player) = this.spotify.view.clone() {
                    player.update(cx, |player, cx| player.toggle_library(cx));
                }
                cx.notify(); // lint-allow(global-notify): the library's width resizes the columns the root lays out
            }));
        // Under the client's top bar, so it neither clears the traffic lights nor drags the window.
        let create = self.spotify.create.clone().filter(|_| !collapsed);
        let header = ui::row().h(px(crate::layout::HEADER_HEIGHT)).flex_none().px_2().justify_between().child(div().group(LIBRARY_KEY).min_w_0().child(toggle)).children(create);
        let width = self.spotify.list_shown;
        let edge = (!collapsed).then(|| self.resize_handle(crate::Edge::Channels, cx));
        ui::col().relative().w(px(width)).h_full().flex_none().pb(self.user_panel_clearance()).child(header).child(ui::col().flex_1().min_h_0().child(library)).children(edge).into_any_element()
    }

    pub(crate) fn resize_library(&mut self, width: f32) {
        self.spotify.library_width = Some(width.clamp(LIBRARY_RANGE.0, LIBRARY_RANGE.1));
    }

    pub(crate) fn library_width(&self) -> f32 {
        self.spotify.library_width.unwrap_or(LIBRARY_WIDTH)
    }

    fn library_collapsed(&self, cx: &App) -> bool {
        self.spotify.open && self.spotify.view.as_ref().is_some_and(|view| view.read(cx).library_collapsed)
    }

    // The channel list's width, or the library's on the app's panel spring as it folds to its art or opens; a dragged edge follows at once.
    pub(crate) fn shown_list_width(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let folded = gpui_kit::base::spring("spotify-library-fold", if self.library_collapsed(cx) { 1. } else { 0. }, gpui_kit::base::Spring::new(ui::DUR_PANEL), window, cx);
        let width = match self.spotify.open {
            true => self.library_width() + (COLLAPSED_LIBRARY - self.library_width()) * folded,
            false => self.channels_width,
        };
        self.spotify.list_shown = width;
        width
    }

    // What plays, across the window's foot while the client is open.
    pub(crate) fn spotify_dock(&self) -> Option<AnyElement> {
        self.spotify.open.then(|| self.spotify.dock.clone()).flatten().map(|dock| dock.into_any_element())
    }

    // The player in the chat's place while the client is open, its top band dragging the window like a header.
    pub(crate) fn spotify_main(&self) -> Option<AnyElement> {
        let view = self.spotify.open.then(|| self.spotify.view.clone()).flatten()?;
        // The window drags by the client's top bar (top.rs), above this.
        Some(ui::row().relative().flex_1().min_w_0().h_full().items_stretch().child(view).into_any_element())
    }
}

// What the tile shows; it redraws only when this changes.
#[derive(Clone, Default, PartialEq)]
struct Shown {
    playing: bool,
    cover: Option<String>,
    title: Option<String>,
    open: bool,
}

pub struct SpotifyTile {
    player: Entity<SpotifyPlayer>,
    waffle: WeakEntity<Waffle>,
    shown: Shown,
    _observing: [Subscription; 2],
}

impl SpotifyTile {
    fn new(player: Entity<SpotifyPlayer>, waffle: WeakEntity<Waffle>, cx: &mut Context<Self>) -> Self {
        let observing = [cx.observe(&player, |this, _, cx| this.refresh(cx)), cx.observe(&waffle.upgrade().expect("the app makes the tile"), |this, _, cx| this.refresh(cx))];
        // Made inside Waffle's own update, so it can't read Waffle yet; the client starts closed.
        let shown = shown(&player, false, cx);
        Self { player, waffle, shown, _observing: observing }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let open = self.waffle.upgrade().is_some_and(|w| w.read(cx).spotify.open);
        let shown = shown(&self.player, open, cx);
        if shown != self.shown {
            self.shown = shown;
            cx.notify();
        }
    }
}

fn shown(player: &Entity<SpotifyPlayer>, open: bool, cx: &App) -> Shown {
    let state = player.read(cx).state.as_ref();
    Shown { playing: state.is_some_and(|s| s.playing), cover: state.and_then(|s| s.track.thumb.clone()), title: state.map(|s| format!("{} · {}", s.track.name, super::disc::artists(&s.track))), open }
}

impl Render for SpotifyTile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify tile");
        let shown = self.shown.clone();
        let waffle = self.waffle.clone();
        let tooltip = shown.title.clone().filter(|_| shown.playing).unwrap_or_else(|| "Spotify".to_owned());
        let content = match shown.playing {
            true => ui::record("spotify-rail-record", shown.cover.clone().map(SharedString::from), TILE, true),
            false => crate::icons::brand_mark("spotify").map(|path| gpui_kit::svg().path(path).size(ICON_XL).text_color(if shown.open { palette::accent_ink(cx) } else { palette::muted(cx) }).into_any_element()).unwrap_or_else(|| div().into_any_element()),
        };
        let player = self.player.clone();
        let tile = match shown.playing {
            true => crate::sidebar::rail_tile_bare("rail-spotify", content, false, cx).hoverable_tooltip(move |_, cx| super::mini::MiniPlayer::view(player.clone(), cx)).tooltip_placement(gpui_kit::TooltipPlacement::Side),
            false => crate::sidebar::rail_tile("rail-spotify", content, tooltip, cx),
        };
        // Playing, the record stands on the rail by itself, with no tile behind it.
        tile.when(shown.playing, |t| t.p_0().rounded_full())
            .when(shown.open, |t| t.bg(palette::selected(cx)))
            .on_click(move |_, window, cx| {
                waffle.update(cx, |this, cx| this.toggle_spotify(window, cx)).ok();
            })
    }
}

pub struct SpotifyLibrary {
    player: Entity<SpotifyPlayer>,
    _observing: Subscription,
}

impl SpotifyLibrary {
    fn new(player: Entity<SpotifyPlayer>, cx: &mut Context<Self>) -> Self {
        let observing = cx.observe(&player, |_, _, cx| cx.notify());
        Self { player, _observing: observing }
    }
}

impl Render for SpotifyLibrary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify library");
        let library = self.player.update(cx, |player, cx| player.library(cx).into_any_element());
        div().size_full().min_w_0().child(library)
    }
}
