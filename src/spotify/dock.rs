// What plays, docked across the window's whole foot while the client is open (in the user area's place), and how
// the page gives up width: gpui has no container queries, so the client measures itself each frame and redraws
// only when its width changes.
use gpui_kit::{Anchor, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, WeakEntity, Window, component::Icon, div, prelude::*, px};

use super::{disc::artists, model::PlayerState, nav::Page, player::SpotifyPlayer};
use crate::{Waffle, ui::prelude::*};

const DOCK_ART: f32 = 56.;
// The keys and scrubber never grow wider than they read well.
const MIDDLE_MAX: f32 = 720.;
const VOLUME: f32 = 112.;
// The page never drops under this beside the docked queue; past it the queue floats over the page.
pub(super) const MIN_PAGE: f32 = 560.;

impl SpotifyPlayer {
    // A layer the size of the client that records its width; the client redraws once when the width changes.
    pub(super) fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        gpui_kit::canvas(
            move |bounds, _, cx| {
                me.update(cx, |this, cx| this.measured(f32::from(bounds.size.width), cx)).ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn measured(&mut self, width: f32, cx: &mut Context<Self>) {
        if self.width.is_some_and(|w| (w - width).abs() < 1.) {
            return;
        }
        self.width = Some(width);
        // Measured while drawing, where a redraw asked for is lost; asked for once the frame is done.
        let me = cx.entity().downgrade();
        cx.defer(move |cx| {
            me.update(cx, |_, cx| cx.notify()).ok();
        });
    }

    // Whether the queue docks beside the page or floats over it as an inset card.
    pub(super) fn queue_floats(&self) -> bool {
        self.width.is_some_and(|w| w - self.side.width < MIN_PAGE)
    }

    // The page's own width: the client's, less the queue when it docks beside it.
    pub(super) fn page_width(&self) -> Option<f32> {
        let docked = (self.queue_open || self.now_open) && !self.queue_floats();
        self.width.map(|w| if docked { w - self.side.width } else { w })
    }

    // What plays and where, the keys over the scrubber, and the queue, devices and volume. `side` is the
    // sidebar's width, so what plays lines up under it. It shows only while the client is open, when the glass spans
    // the whole window, so over the glass it takes the sidebar cards' wash without showing two tones.
    fn dock(&self, side: f32, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let device = state.device.as_ref().map(|d| {
            let glyph = super::popups::device_glyph(&d.kind);
            ui::row().gap_1().text_size(TEXT_XS).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::positive_ink(cx)).child(Icon::new(glyph).size(ICON_SM)).child(ui::line(d.name.clone()))
        });
        let (album, artist) = (state.track.clone(), state.track.clone());
        let title = ui::line(state.track.name.clone()).id("spotify-dock-title").cursor_pointer().hover(|s| s.underline()).text_size(TEXT_SM).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx)).on_click(cx.listener(move |this, _, _, cx| this.go_album(&album, cx)));
        let by = ui::line(artists(&state.track)).id("spotify-dock-artist").cursor_pointer().hover(|s| s.underline()).text_size(TEXT_DETAIL).text_color(palette::muted(cx)).on_click(cx.listener(move |this, _, _, cx| this.go_artist(&artist, cx)));
        let words = ui::col().flex_1().child(title).child(by).children(device);
        // lint-allow(raw-px): the sidebar's width, read from the window as it was dragged.
        let now = ui::row().gap_3().w(px(side)).flex_none().child(ui::artwork(state.track.thumb.clone().map(SharedString::from), DOCK_ART)).child(words).children(state.track.uri.is_some().then(|| self.save_key(state, cx)));
        let middle = ui::col().flex_1().min_w_0().items_center().child(ui::col().w_full().max_w(px(MIDDLE_MAX)).gap_1().child(self.keys("dock", state, window, cx).justify_center()).child(self.scrubber("dock", state, false, cx)));
        let end = ui::row()
            .gap_1()
            .flex_none()
            .justify_end()
            .child(self.now_playing_key(cx))
            .child(self.lyrics_key(cx))
            .child(self.queue_key(cx))
            .child(self.devices_key("dock", Anchor::BottomRight, state, cx))
            .child(self.mute_key("dock", state, cx))
            .child(div().w(px(VOLUME)).flex_none().child(self.volume_slider("dock", state, cx)));
        ui::row().gap_4().px_4().py_3().bg(palette::surface(palette::Level::Sidebar, cx)).child(now).child(middle).child(end)
    }

    // Save to for what plays: the tick once it's in Liked Songs; the picker hangs from it.
    fn save_key(&self, state: &PlayerState, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = self.is_liked(&state.track);
        let picking = self.picker.as_ref().is_some_and(|p| super::player::same(&p.track, &state.track));
        let track = state.track.clone();
        let key = ui::Button::new("spotify-dock-save")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::IconSm)
            .icon(if saved { Glyph::CheckCircle } else { Glyph::PlusCircle })
            .toggled(saved || picking)
            .tooltip_text(if saved { "Saved. Save to…" } else { "Save to…" })
            .on_click(cx.listener(move |this, _, _, cx| this.open_picker(track.clone(), cx)));
        div().relative().flex_none().child(key).children(picking.then(|| self.picker_card(cx)))
    }

    fn now_playing_key(&self, cx: &mut Context<Self>) -> impl IntoElement {
        ui::Button::new("spotify-dock-now")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::AppWindow)
            .toggled(self.now_open)
            .tooltip_text("Now playing view")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_now_playing(cx)))
    }

    fn lyrics_key(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.browse.page == Page::Lyrics;
        ui::Button::new("spotify-dock-lyrics")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::Microphone)
            .toggled(open)
            .tooltip_text("Lyrics")
            .on_click(cx.listener(move |this, _, _, cx| if open { this.go_back(cx) } else { this.go(Page::Lyrics, cx) }))
    }

    fn queue_key(&self, cx: &mut Context<Self>) -> impl IntoElement {
        ui::Button::new("spotify-dock-queue")
            .variant(ui::ButtonVariant::Toolbar)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::Rows)
            .toggled(self.queue_open)
            .tooltip_text("Queue")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_queue(cx)))
    }
}

// The dock as a view of its own across the window's foot: the clock under the scrubber redraws only this.
pub struct SpotifyDock {
    player: Entity<SpotifyPlayer>,
    // The sidebar's width, so what plays sits under it; follows the sidebar as it is dragged.
    side: f32,
    _observing: [Subscription; 2],
}

impl SpotifyDock {
    pub(super) fn new(player: Entity<SpotifyPlayer>, waffle: WeakEntity<Waffle>, cx: &mut Context<Self>) -> Self {
        let waffle = waffle.upgrade().expect("the app makes the dock");
        let observing = [
            cx.observe(&player, |this, _, cx| this.redraw(cx)),
            cx.observe(&waffle, |this, waffle, cx| this.follow(crate::layout::RAIL_WIDTH + waffle.read(cx).library_width(), cx)),
        ];
        // Made inside the app's own update, so it can't read the app yet; the default sidebar until it can.
        Self { player, side: crate::layout::RAIL_WIDTH + crate::layout::CHANNELS_WIDTH, _observing: observing }
    }
}

impl SpotifyDock {
    fn redraw(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn follow(&mut self, side: f32, cx: &mut Context<Self>) {
        if side != self.side {
            self.side = side;
            cx.notify();
        }
    }
}

impl Render for SpotifyDock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify dock");
        let side = self.side;
        let dock = self.player.update(cx, |player, cx| match player.signed_in() {
            true => {
                let state = player.state.clone().unwrap_or_default();
                Some(player.dock(side, &state, window, cx).into_any_element())
            }
            false => None,
        });
        div().w_full().children(dock)
    }
}
