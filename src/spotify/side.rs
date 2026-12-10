// The panel beside the page (the queue or now playing): it slides in and out on the app's side-panel spring,
// keeps drawing what it showed while it leaves, and its left edge drags to resize it.
use gpui_kit::{AnyElement, Context, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Styled, Window, div, prelude::*, px};

use super::{dock::MIN_PAGE, model::PlayerState, player::SpotifyPlayer};
use crate::ui::prelude::*;

const RANGE: (f32, f32) = (280., 480.);
const DEFAULT_WIDTH: f32 = 320.;
// The glass between the page card and the docked panel.
const GUTTER: f32 = 8.;

// Where the panel draws: beside the page card on the glass, or over the page, inside the card.
#[derive(Default)]
pub(super) struct Placed {
    pub(super) docked: Option<AnyElement>,
    pub(super) floating: Option<AnyElement>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Shows {
    Queue,
    NowPlaying,
}

pub(super) struct Side {
    pub(super) width: f32,
    // Where a drag of the edge started: the pointer's x and the width then.
    drag: Option<(f32, f32)>,
    shows: Shows,
}

impl Default for Side {
    fn default() -> Self {
        Self { width: DEFAULT_WIDTH, drag: None, shows: Shows::Queue }
    }
}

impl SpotifyPlayer {
    fn side_open(&self) -> Option<Shows> {
        match (self.queue_open, self.now_open) {
            (true, _) => Some(Shows::Queue),
            (false, true) => Some(Shows::NowPlaying),
            (false, false) => None,
        }
    }

    pub(super) fn side_panel(&mut self, state: &PlayerState, floats: bool, window: &mut Window, cx: &mut Context<Self>) -> Placed {
        let open = self.side_open();
        if let Some(shows) = open {
            self.side.shows = shows;
        }
        let reveal = gpui_kit::base::spring("spotify-side-reveal", if open.is_some() { 1. } else { 0. }, gpui_kit::base::Spring::new(ui::DUR_PANEL), window, cx);
        if reveal <= 0.001 {
            return Placed::default();
        }
        let right = gpui_kit::point(gpui_kit::relative(1.), gpui_kit::relative(0.5));
        if floats {
            // Over the page there's no slot to widen: the card rides in from the page's right edge as the docked
            // panel does, fading and growing from 96%.
            let card = self.side_content(self.side.shows, state, true, cx);
            let layer = div().absolute().top_0().bottom_0().w_full().left(px((1. - reveal) * self.side.width)).opacity(reveal).child(card);
            return Placed { floating: Some(layer.when(reveal < 1., |l| l.transform_origin(right).scale(0.96 + 0.04 * reveal)).into_any_element()), docked: None };
        }
        let width = self.side.width;
        let panel = ui::col().relative().size_full().child(self.side_content(self.side.shows, state, false, cx)).child(self.side_grip(cx));
        // As the app's side panel does: the slot widens as the page gives way, and the panel rides its left edge in,
        // fading and growing from 96%, at its full width so its rows never reflow.
        let card = div().absolute().top_0().left_2().h_full().w(px(width)).opacity(reveal).child(panel);
        let card = card.when(reveal < 1., |c| c.transform_origin(right).scale(0.96 + 0.04 * reveal));
        Placed { docked: Some(ui::row().relative().w(px((width + GUTTER) * reveal)).h_full().flex_none().child(card).into_any_element()), floating: None }
    }

    fn side_content(&mut self, shows: Shows, state: &PlayerState, floats: bool, cx: &mut Context<Self>) -> AnyElement {
        match shows {
            Shows::Queue => self.queue_panel(state, floats, cx),
            Shows::NowPlaying => self.now_playing_panel(state, floats, cx),
        }
    }

    // An 8px grab strip over the panel's left edge, drawing the app's resize line (accent on hover, full while dragged).
    fn side_grip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = palette::accent();
        let active = self.side.drag.is_some();
        ui::row()
            .id("spotify-side-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left_neg_1()
            .w_2()
            .group("spotify-side-grip")
            .cursor_col_resize()
            .justify_center()
            .child(div().w_0p5().h_full().rounded_xs().when(active, |l| l.bg(accent)).when(!active, |l| l.group_hover("spotify-side-grip", |l| l.bg(accent.opacity(0.6)))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.side.drag = Some((f32::from(event.position.x), this.side.width));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    // The panel grows leftward, as far as the page keeps its room.
    pub(super) fn side_drag_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((start_x, start_width)) = self.side.drag else { return };
        let room = self.width.map_or(RANGE.1, |w| w - MIN_PAGE).clamp(RANGE.0, RANGE.1);
        let width = (start_width - (f32::from(event.position.x) - start_x)).clamp(RANGE.0, room);
        if width != self.side.width {
            self.side.width = width;
            cx.notify();
        }
    }

    pub(super) fn side_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.side.drag.take().is_some() {
            cx.notify();
        }
    }
}
