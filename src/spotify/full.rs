// The client's main column: a top bar (back, forward, home, search), the open page lit by its art blurred behind
// the whole column, and the page itself. A list (playlist, album, Liked Songs) is one virtualized list whose first
// rows are its hero, its actions and its column heads, so a list of ten thousand songs lays out only what shows.
use gpui_kit::{
    AnyElement, Context, IntoElement, ListOffset, ParentElement, SharedString, Styled, Window,
    component::Icon,
    div, linear_color_stop, linear_gradient, list, prelude::*, px,
};

use super::{
    listing::{Listing, ListingKind, PAGE, SortKey},
    model::PlayerState,
    nav::{LEAD_ROWS, Page},
    player::{Loaded, Popup, SpotifyPlayer},
    row::Slot,
};
use crate::{mascot::Mood, ui::prelude::*};

// The hero's cover is this share of the page's width, kept between the two sizes; unmeasured, the middle one.
const HERO_COVER: f32 = 200.;
const HERO_SHARE: f32 = 0.24;
const HERO_RANGE: (f32, f32) = (128., 232.);
// Under this page width the title takes the headline size.
const NARROW_TITLE: f32 = 720.;
// A name longer than this takes the headline size, not the display size.
const LONG_TITLE: usize = 22;
const ROW_ART: f32 = 40.;
const FIND_WIDTH: f32 = 200.;
const SEARCH_MAX: f32 = 560.;
// The title bar is a little taller than a column header: it holds the 40px search.
// The list's sort menu hangs this far under the top of its trigger.
const SORT_TRIGGER: f32 = 36.;
// The page's play key: bigger than any button size, as Spotify's.
const BIG_PLAY: f32 = 56.;
// The account menu hangs this far under the top of its key.
const ACCOUNT_TRIGGER: f32 = 32.;
// The page's wash over the song's colour behind the lyrics, and how tall the band it lights at the page's top.
const WASH: f32 = 0.7;
const GLOW_HEIGHT: f32 = 360.;
// How strongly the art's colour lights the top of a page.
const TINT: f32 = 0.22;

impl SpotifyPlayer {
    pub(super) fn glow_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // A flat band of one colour fading down to nothing: the blurred picture stretched across a wide page darkened
        // at its sides.
        let band = |color: gpui_kit::Hsla| div().absolute().top_0().left_0().right_0().h(px(GLOW_HEIGHT)).bg(linear_gradient(180., linear_color_stop(color.opacity(TINT), 0.), linear_color_stop(color.opacity(0.), 1.)));
        // Liked Songs has no cover to sample; it is lit in honey, as its tile is.
        if matches!(self.browse.page, Page::Listing(_)) && matches!(&self.browse.listing, Loaded::Ready(l) if l.kind == ListingKind::Liked) {
            return Some(band(palette::accent()).into_any_element());
        }
        if let Some(tint) = self.genre_tint() {
            return Some(band(tint).into_any_element());
        }
        let (_, glow) = self.glow.as_ref()?;
        // Lyrics stand on the song's colour across the whole page, one flat fill darkened for the words: the blurred
        // picture darkened at its sides.
        if self.browse.page == Page::Lyrics {
            let page = palette::surface(palette::Level::Page, cx);
            return Some(div().absolute().inset_0().bg(glow.tint).child(div().absolute().inset_0().bg(page.opacity(WASH))).into_any_element());
        }
        Some(band(glow.tint).into_any_element())
    }

    // The window's title bar while the client is open (top.rs): back and forward after the traffic lights (`lead`
    // clears the rail and them), home, the search and Browse centred on the window. It drags the window; its keys
    // take their own clicks.
    pub(super) fn top_bar(&self, lead: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let key = |id: &'static str, glyph: Glyph, label: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(label);
        let back = key("spotify-back", Glyph::ChevronLeft, "Go back").disabled(!self.browse.can_go_back()).on_click(cx.listener(|this, _, _, cx| this.go_back(cx)));
        let forward = key("spotify-forward", Glyph::ChevronRight, "Go forward").disabled(!self.browse.can_go_forward()).on_click(cx.listener(|this, _, _, cx| this.go_forward(cx)));
        let at_home = self.browse.page == Page::Home;
        let home = ui::Button::new("spotify-home").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconLg).icon(Glyph::Home).toggled(at_home).tooltip_text("Home").on_click(cx.listener(|this, _, _, cx| this.go(Page::Home, cx)));
        let search = self.search.as_ref().map(|input| div().flex_1().min_w_0().child(ui::InputGroup::search("spotify-search", input, cx).on_sidebar()));
        let browsing = matches!(self.browse.page, Page::Browse | Page::Genre(_));
        let browse = ui::Button::new("spotify-browse").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconLg).icon(Glyph::Archive).toggled(browsing).tooltip_text("Browse").on_click(cx.listener(|this, _, _, cx| this.go(Page::Browse, cx)));
        let center = ui::row().w(px(SEARCH_MAX)).flex_shrink_1().min_w_0().gap_2().child(home).children(search).child(browse);
        ui::row()
            .id("spotify-top")
            .h(px(crate::layout::HEADER_HEIGHT))
            .flex_none()
            .gap_2()
            .px_2()
            .pl(px(lead))
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .child(ui::row().flex_1().min_w_0().gap_0p5().child(back).child(forward))
            .child(center)
            .child(ui::row().flex_1().min_w_0().justify_end().child(self.account_key(cx)))
            // The client is the window's last column: its bar runs under Windows' caption buttons.
            .child(div().flex_none().w(px(crate::window_controls::WIDTH)))
    }

    // Your Spotify account: signing out.
    fn account_key(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.popup == Some(("top", Popup::Account));
        let trigger = ui::Button::new("spotify-account").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconSm).icon(Glyph::User).toggled(open).tooltip_text("Spotify account").on_click(cx.listener(|this, _, _, cx| this.toggle_popup("top", Popup::Account, cx)));
        let menu = open.then(|| {
            let sign_out = ui::DropdownMenuItem::new("spotify-sign-out", cx).child("Sign out of Spotify").on_click(cx.listener(|this, _, _, cx| {
                this.popup = None;
                cx.emit(super::player::PlayerEvent::SignOut);
            }));
            let this = cx.entity().downgrade();
            ui::DropdownMenu::menu("spotify-account-menu", ACCOUNT_TRIGGER, ui::Align::End, vec![sign_out.into_any_element()], move |_, cx| {
                this.update(cx, |this, cx| this.close_popup(cx)).ok();
            }, cx)
        });
        div().relative().flex_none().child(trigger).children(menu).into_any_element()
    }

    // The open page, by what it is.
    pub(super) fn page(&mut self, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.browse.page.clone() {
            Page::Listing(_) => self.listing_page(state, window, cx),
            Page::Home => self.home_page(cx),
            Page::Search(_) => self.search_page(state, cx),
            Page::Artist(_) => self.artist_page(state, window, cx),
            Page::Lyrics => self.lyrics_page(state, cx),
            Page::Browse => self.browse_page(cx),
            Page::Genre(_) => self.genre_page(cx),
        }
    }

    fn listing_page(&mut self, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.browse.listing {
            Loaded::Loading => return self.page_loading(cx),
            Loaded::Failed(_) => return ui::Empty::new("spotify-page-failed", Mood::Idle, "Spotify didn't send these songs", "Try again in a moment.", cx).py_8().into_any_element(),
            Loaded::Ready(_) => {}
        }
        self.listing_changed(cx);
        let shown: std::rc::Rc<[usize]> = self.browse.shown().into();
        let state = state.clone();
        let rows = list(
            self.browse.rows.clone(),
            cx.processor(move |this, ix: usize, window, cx| match ix {
                0 => this.listing_hero(cx),
                1 => this.listing_actions(&state, window, cx),
                2 => this.listing_head(cx),
                _ => this.listing_row(ix - LEAD_ROWS, &shown, &state, cx),
            }),
        )
        .size_full();
        let bar = (self.browse.rows.logical_scroll_top().item_ix >= 1).then(|| self.listing_bar(window, cx));
        ui::col().relative().flex_1().min_w_0().min_h_0().child(ui::ScrollArea::list(rows, &self.browse.rows).flex_1().min_h_0()).children(bar).into_any_element()
    }

    // The list's scroller tells the player which rows show, so their pages load.
    pub(super) fn follow_rows(&self, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        self.browse.rows.set_scroll_handler(move |event, _, cx| {
            let (from, to) = (event.visible_range.start.saturating_sub(LEAD_ROWS), event.visible_range.end.saturating_sub(LEAD_ROWS));
            me.update(cx, |this, cx| this.rows_in_view(from, to, cx)).ok();
        });
    }

    fn page_loading(&self, cx: &mut Context<Self>) -> AnyElement {
        let cover = self.hero_cover();
        let hero = ui::row()
            .gap_6()
            .items_end()
            .px_6()
            .pt_12()
            .pb_6()
            .child(ui::Skeleton::new("spotify-hero-art").radius(0.).size(px(cover)).flex_none())
            .child(ui::col().flex_1().gap_3().child(ui::Skeleton::new("spotify-hero-title").h_12().w(gpui_kit::relative(0.6))).child(ui::Skeleton::new("spotify-hero-meta").h_3().w(gpui_kit::relative(0.3))));
        let _ = cx;
        ui::col().flex_1().min_h_0().child(hero).child(ui::Skeleton::cover_rows("spotify-page-loading", 10, ROW_ART).px_4()).into_any_element()
    }

    fn listing_hero(&self, cx: &mut Context<Self>) -> AnyElement {
        let Loaded::Ready(l) = &self.browse.listing else { return div().into_any_element() };
        let kind = match l.kind {
            ListingKind::Album => "Album",
            ListingKind::Playlist | ListingKind::Liked => "Playlist",
        };
        let art = match l.kind {
            ListingKind::Liked => super::browse::liked_art(self.hero_cover()).shadow_lg().into_any_element(),
            _ if l.own => ui::art_edit("spotify-hero-photo", ui::artwork(l.cover.clone().map(SharedString::from), self.hero_cover()).shadow_lg(), "Choose photo").into_any_element(),
            _ => ui::artwork(l.cover.clone().map(SharedString::from), self.hero_cover()).shadow_lg().into_any_element(),
        };
        let description = l.description.clone().filter(|d| !d.is_empty()).map(|d| div().line_clamp(2).text_size(TEXT_SM).text_color(palette::muted(cx)).child(d));
        let (who, rest) = meta(l);
        let hero = self.hero(kind, &l.title, art, description, who, rest, cx);
        let thing = super::item_menu::Thing { uri: l.uri.clone(), name: l.title.clone(), kind: listing_item_kind(l.kind), pinned: false };
        let (own, uri, name) = (l.own, l.uri.clone(), l.title.clone());
        div()
            .id("spotify-hero")
            .on_mouse_down(gpui_kit::MouseButton::Right, super::item_menu::right_click(&cx.entity().downgrade(), thing))
            // Your own playlist's head opens Edit details, as Spotify's does.
            .when(own, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.edit_details_here(uri.clone(), name.clone(), window, cx))))
            .child(hero)
            .into_any_element()
    }

    // A page's head: its kind, its name large, a line under it and the facts; art to its left.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hero(&self, kind: &'static str, title: &str, art: AnyElement, under: Option<gpui_kit::Div>, who: Option<String>, facts: String, cx: &mut Context<Self>) -> AnyElement {
        let long = title.chars().count() > LONG_TITLE || self.page_width().is_some_and(|w| w < NARROW_TITLE);
        let heading = div()
            .line_clamp(2)
            .text_size(if long { TEXT_HEADLINE } else { TEXT_DISPLAY })
            .line_height(if long { LINE_HEADLINE } else { LINE_DISPLAY })
            .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
            .text_color(palette::strong(cx))
            .child(title.to_owned());
        let words = ui::col()
            .flex_1()
            .gap_2()
            .child(div().text_size(TEXT_SM).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(palette::strong(cx)).child(kind))
            .child(heading)
            .children(under)
            .child(self.facts(who, facts, cx));
        ui::row().gap_6().items_end().px_6().pt_12().pb_6().child(art).child(words).into_any_element()
    }

    // Who made it in strong ink, then the rest of the facts.
    fn facts(&self, who: Option<String>, rest: String, cx: &mut Context<Self>) -> impl IntoElement {
        let who = who.filter(|w| !w.is_empty()).map(|w| ui::line(w).flex_shrink_1().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx)));
        let dot = who.is_some().then(|| div().flex_none().child("·"));
        ui::row().gap_1p5().text_size(TEXT_SM).text_color(palette::text(cx)).children(who).children(dot).child(ui::line(rest).flex_shrink_1())
    }

    // Play, shuffle, save the list to your library, then find in the list and its sort.
    fn listing_actions(&mut self, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Loaded::Ready(l) = &self.browse.listing else { return div().into_any_element() };
        let (uri, title, own, liked) = (l.uri.clone(), l.title.clone(), l.editable, l.kind == ListingKind::Liked);
        let edit = l.own.then(|| {
            let (uri, name) = (uri.clone(), title.clone());
            act_key("spotify-page-edit", Glyph::Pen, "Edit details", false, cx).on_click(cx.listener(move |this, _, window, cx| this.edit_details_here(uri.clone(), name.clone(), window, cx)))
        });
        let empty = l.total() == 0;
        let save = (!own && !liked).then(|| {
            let saved = self.browse.liked.get(&uri) == Some(&true);
            let label = if saved { "Remove from Your Library" } else { "Save to Your Library" };
            let uri = uri.clone();
            act_key("spotify-page-save", if saved { Glyph::CheckCircle } else { Glyph::PlusCircle }, label, saved, cx).on_click(cx.listener(move |this, _, _, cx| this.save_list(uri.clone(), !saved, cx)))
        });
        let thing = super::item_menu::Thing { uri, name: title.clone(), kind: listing_item_kind(l.kind), pinned: false };
        let more = act_key("spotify-page-more", Glyph::More, "More options", false, cx).on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, window, cx| this.open_thing_menu(thing.clone(), e.position(), window, cx)));
        let find = self.find.as_ref().map(|input| div().w(px(FIND_WIDTH)).min_w_0().child(ui::InputGroup::search("spotify-find", input, cx).on_sidebar().size(ui::InputSize::Sm)));
        ui::row()
            .gap_4()
            .px_6()
            .py_4()
            .child(self.play_key("spotify-page", &title, empty, state, window, cx))
            .child(self.shuffle_key("spotify-page", state, window, cx))
            .children(save)
            .children(edit)
            .child(more)
            .child(div().flex_1())
            .children(find)
            .child(self.list_sort(cx))
            .into_any_element()
    }

    fn list_sort(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.popup == Some(("page", Popup::ListSort));
        let trigger = ui::Button::new("spotify-list-sort")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Sm)
            .child(self.browse.sort.key.label())
            .child(Icon::new(Glyph::SortDesc).size(ICON_SM))
            .toggled(open)
            .tooltip_text("Sort by")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_popup("page", Popup::ListSort, cx)));
        let menu = open.then(|| {
            let sort = self.browse.sort;
            let rows = SortKey::ALL
                .iter()
                .map(|k| {
                    let k = *k;
                    let to = if k == SortKey::Custom { super::listing::Sort::default() } else { super::listing::Sort { key: k, descending: sort.key == k && !sort.descending } };
                    // lint-allow(render-work): sort_by runs in the row's click handler; this builds the menu's six rows.
                    self.choice_row(format!("spotify-sort-{}", k.label()), k.label(), sort.key == k, move |this: &mut Self, cx: &mut Context<Self>| this.sort_by(to, cx), cx)
                })
                .collect();
            let this = cx.entity().downgrade();
            ui::DropdownMenu::menu("spotify-list-sort-menu", SORT_TRIGGER, ui::Align::End, rows, move |_, cx| {
                this.update(cx, |this, cx| this.close_popup(cx)).ok();
            }, cx)
        });
        div().relative().flex_none().child(trigger).children(menu).into_any_element()
    }

    fn listing_head(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let dated = matches!(&self.browse.listing, Loaded::Ready(l) if l.kind != ListingKind::Album);
        let columns = self.columns(dated);
        div().px_4().pb_2().child(self.track_head(columns, true, cx)).into_any_element()
    }

    fn listing_row(&mut self, at: usize, shown: &[usize], state: &PlayerState, cx: &mut Context<Self>) -> AnyElement {
        let Loaded::Ready(l) = &self.browse.listing else { return div().into_any_element() };
        let Some(&row) = shown.get(at) else {
            return match l.own && (l.total() == 0 || !shown.is_empty()) {
                true => self.fill_view(&l.uri.clone(), cx),
                false => self.listing_empty(l.total() == 0, cx),
            };
        };
        let dated = l.kind != ListingKind::Album;
        match l.rows.get(row).cloned().flatten() {
            Some(track) => {
                let columns = self.columns(dated);
                div().px_4().child(self.track_row(Slot::Listed(row), &track, None, columns, state, cx)).into_any_element()
            }
            None if l.failed.contains(&(row as u32 / PAGE)) => self.failed_rows(row, cx),
            None => div().px_4().child(ui::Skeleton::cover_rows(SharedString::from(format!("spotify-row-wait-{row}")), 1, ROW_ART)).into_any_element(),
        }
    }

    fn listing_empty(&self, empty: bool, cx: &mut Context<Self>) -> AnyElement {
        let (title, body) = match empty {
            true => ("Let's find something for your playlist", "Songs you add show here."),
            false => ("Couldn't find that in this list", "Try a different spelling or keyword."),
        };
        ui::Empty::new("spotify-page-empty", Mood::Idle, title, body, cx).py_8().into_any_element()
    }

    // A page Spotify refused: one row saying so, with a retry.
    fn failed_rows(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let retry = ui::Button::new(SharedString::from(format!("spotify-retry-{row}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child("Try again").on_click(cx.listener(move |this, _, _, cx| this.rows_in_view(row, row + 1, cx)));
        ui::row().gap_3().px_6().py_2().text_size(TEXT_SM).text_color(palette::muted(cx)).child(div().flex_1().min_w_0().child("Spotify didn't send these songs.")).child(retry).into_any_element()
    }

    // Once the hero scrolls off, a bar with the list's play key and name pins to the top.
    fn listing_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let title = match &self.browse.listing {
            Loaded::Ready(l) => l.title.clone(),
            _ => String::new(),
        };
        let state = self.state.clone().unwrap_or_default();
        let to_top = cx.listener(|this, _, _, cx| {
            this.browse.rows.scroll_to(ListOffset::default());
            cx.notify();
        });
        // lint-allow(custom-mark): ui::Popover::bar floats over a page's foot; this one pins to the list's top, over the hero it replaces.
        let bar = ui::row()
            .id("spotify-page-bar")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h_16()
            .gap_3()
            .pl_6()
            .pr_16()
            .bg(palette::surface(palette::Level::Overlay, cx))
            .border_b(HAIRLINE)
            .border_color(palette::line(cx))
            .child(self.play_key("spotify-bar", &title, false, &state, window, cx))
            .child(div().id("spotify-bar-title").flex_1().min_w_0().cursor_pointer().on_click(to_top).child(ui::line(title).text_size(TEXT_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx))));
        bar.into_any_element()
    }

    // The round play key of a page: plays the page, or pauses it when it's what plays.
    pub(super) fn play_key(&self, id: &'static str, title: &str, empty: bool, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let here = self.page_context().is_some_and(|c| self.is_playing_from(&c));
        let playing = here && state.playing;
        ui::Button::new(SharedString::from(format!("{id}-play")))
            .round()
            .size(ui::ButtonSize::Square(BIG_PLAY))
            .shadow_md()
            .tooltip_text(if playing { "Pause".to_owned() } else { format!("Play {title}") })
            .disabled(!self.can_control() || empty)
            .child(ui::play_pause(SharedString::from(format!("{id}-play-glyph")), playing, ICON_XXL, ui::theme::primary_foreground(), window, cx))
            .on_click(cx.listener(|this, _, _, cx| this.play_page(cx)))
            .into_any_element()
    }

    pub(super) fn shuffle_key(&self, id: &'static str, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mode = match state.shuffle {
            super::model::Shuffle::Off => ui::ShuffleMode::Off,
            super::model::Shuffle::On => ui::ShuffleMode::On,
            super::model::Shuffle::Smart => ui::ShuffleMode::Smart,
        };
        let shuffled = mode != ui::ShuffleMode::Off;
        ui::Button::new(SharedString::from(format!("{id}-shuffle")))
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::IconLg)
            .relative()
            .tooltip_text(if shuffled { "Disable shuffle" } else { "Enable shuffle" })
            .disabled(!self.can_control())
            .child(ui::shuffle(SharedString::from(format!("{id}-shuffle-glyph")), mode, self.presses.shuffle, ICON_XXL, if shuffled { palette::accent_ink(cx) } else { palette::muted(cx) }, window, cx))
            .child(ui::mode_dot(shuffled, palette::accent_ink(cx)))
            .on_click(cx.listener(|this, _, _, cx| this.cycle_shuffle(cx)))
            .into_any_element()
    }

    pub(super) fn hero_cover(&self) -> f32 {
        let (min, max) = HERO_RANGE;
        self.page_width().map_or(HERO_COVER, |w| (w * HERO_SHARE).clamp(min, max))
    }
}

// The facts under a list's name: who made it, then its year, its count and, once every song is in, its length.
fn meta(l: &Listing) -> (Option<String>, String) {
    let count = l.total();
    let mut parts: Vec<String> = l.released.clone().into_iter().filter(|s| !s.is_empty()).collect();
    let mut songs = if count == 1 { "1 song".to_owned() } else { format!("{count} songs") };
    if let Some(ms) = l.duration_ms().filter(|_| count > 0) {
        songs.push_str(&format!(", {}", length(ms)));
    }
    parts.push(songs);
    (Some(l.byline.clone()).filter(|b| !b.is_empty()), parts.join(" · "))
}

// A page's action key: a 28px-class glyph in a 40px square, the accent when it's on.
fn listing_item_kind(kind: ListingKind) -> super::catalog::ItemKind {
    match kind {
        ListingKind::Album => super::catalog::ItemKind::Album,
        ListingKind::Playlist => super::catalog::ItemKind::Playlist,
        ListingKind::Liked => super::catalog::ItemKind::Liked,
    }
}

impl SpotifyPlayer {
    fn edit_details_here(&mut self, uri: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waffle) = self.waffle.clone() else { return };
        cx.defer_in(window, move |_, window, cx| {
            waffle.update(cx, |w, cx| super::details::edit_details(w, uri, name, window, cx)).ok();
        });
    }
}

fn act_key(id: &'static str, glyph: Glyph, label: &'static str, on: bool, cx: &mut Context<SpotifyPlayer>) -> ui::Button {
    let ink = if on { palette::accent_ink(cx) } else { palette::muted(cx) };
    ui::Button::new(id).variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::IconLg).toggled(on).tooltip_text(label).child(Icon::new(glyph).size(ICON_XXL).text_color(ink))
}

// A list's running time as Spotify writes it: "34 min", "4 hr 46 min".
fn length(ms: i64) -> String {
    let minutes = (ms / 60_000).max(1);
    match minutes >= 60 {
        true => format!("{} hr {} min", minutes / 60, minutes % 60),
        false => format!("{minutes} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lists_length_reads_as_spotify_writes_it() {
        assert_eq!(length(35 * 60_000), "35 min");
        assert_eq!(length(286 * 60_000), "4 hr 46 min");
        assert_eq!(length(10_000), "1 min");
    }

    #[test]
    fn a_lists_facts_name_maker_year_and_count() {
        let mut l = Listing::new("u".into(), ListingKind::Album, "A".into());
        (l.byline, l.released) = ("Daft Punk".into(), Some("2001".into()));
        l.rows = vec![None, None];
        assert_eq!(meta(&l), (Some("Daft Punk".to_owned()), "2001 · 2 songs".to_owned()));
    }
}
