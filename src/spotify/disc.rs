// The Spotify client's main column, in the chat's place while the rail's Spotify tile is open: the open list lit
// by its art, the queue beside it when asked for, and what plays docked at the foot. Before you sign in, the
// way to.
use gpui_kit::{AnyElement, App, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, component::Icon, div, prelude::*, px};

use super::{
    Track,
    api::Command,
    model::{PlayerState, Repeat, Shuffle},
    player::{Loaded, SpotifyPlayer, same},
};
use crate::ui::prelude::*;

const THUMB: f32 = 40.;
const QUEUE_SKELETONS: usize = 6;
const MARK: f32 = 56.;
const SIGN_IN_WIDTH: f32 = 380.;

impl Render for SpotifyPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Spotify client");
        if !self.signed_in() {
            return self.sign_in_page(cx).into_any_element();
        }
        let state = self.state.clone().unwrap_or_default();
        let floats = self.queue_floats();
        let side = self.side_panel(&state, floats, window, cx);
        // The page is one card framed on the glass, lit by its art at the top, its top corners rounded; the queue or
        // now playing slides in beside it, on the glass.
        let page = ui::row()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .overflow_hidden()
            .bg(palette::surface(palette::Level::Page, cx))
            .border_t(HAIRLINE)
            .border_l(HAIRLINE)
            .border_r(HAIRLINE)
            .border_color(palette::line(cx))
            .shadow_sm()
            .rounded_tl(px(RADIUS_LG))
            .rounded_tr(px(RADIUS_LG))
            .corner_shape(SQUIRCLE)
            .children(self.glow_layer(cx))
            .child(ui::col().relative().flex_1().min_w_0().min_h_0().child(self.page(&state, window, cx)))
            .children(side.floating);
        let main = ui::row().relative().flex_1().min_h_0().items_stretch().pr_2().child(page).children(side.docked);
        ui::col()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(crate::material::sidebar_fill(cx))
            .on_mouse_move(cx.listener(Self::side_drag_move))
            .on_mouse_up(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| this.side_drag_end(cx)))
            .on_mouse_up_out(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| this.side_drag_end(cx)))
            .child(main)
            .children(self.about_dialog(window, cx))
            .children(self.note(cx).map(|n| div().px_4().pb_2().child(n)))
            .child(self.measure(cx))
            .into_any_element()
    }
}

impl SpotifyPlayer {
    // Before you sign in: what signing in gives, and the way to Spotify's own sign-in page.
    fn sign_in_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mark = crate::icons::brand_mark("spotify").map(|path| gpui_kit::svg().path(path).size(px(MARK)).text_color(palette::accent_ink(cx)));
        let button = ui::Button::new("spotify-sign-in").size(ui::ButtonSize::Lg).child("Sign in to Spotify").on_click(cx.listener(|this, _, _, cx| this.ask_sign_in(cx)));
        ui::col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .px_8()
            .children(mark)
            .child(div().text_size(TEXT_HEADLINE).line_height(LINE_HEADLINE).font_weight(gpui_kit::FontWeight::EXTRA_BOLD).text_color(palette::strong(cx)).child("Play Spotify in Waffle"))
            .child(div().max_w(px(SIGN_IN_WIDTH)).text_center().text_color(palette::muted(cx)).child("Sign in once and Waffle becomes a Spotify device: play here, pick up from your phone, and reach your library, search and Smart Shuffle."))
            .child(button)
            .child(div().text_size(TEXT_XS).text_color(palette::faint(cx)).child("You'll sign in on Spotify's own page in your browser. Playing needs Spotify Premium."))
    }

    // The queue beside the page: what played (dimmed), what plays and what's next, opened on what plays. Where
    // docking it would squeeze the page, it `floats` over the page instead, a card inset from every edge.
    pub(super) fn queue_panel(&mut self, state: &PlayerState, floats: bool, cx: &mut Context<Self>) -> AnyElement {
        let next: Vec<Track> = match &self.queue {
            Loaded::Ready(queue) => queue.clone(),
            _ => Vec::new(),
        };
        let past: Vec<Track> = self.history.iter().filter(|t| !same(t, &state.track)).cloned().collect();
        let current = past.len();
        let rows = past.iter().map(|t| (t, Row::Past)).chain([(&state.track, Row::Current)]).chain(next.iter().map(|t| (t, Row::Next)));
        let rows: Vec<AnyElement> = rows.enumerate().map(|(i, (t, kind))| self.queue_row(i, t, kind, state.playing, cx)).collect();
        let loading = matches!(self.queue, Loaded::Loading).then(|| ui::Skeleton::cover_rows("spotify-queue-loading", QUEUE_SKELETONS, THUMB));
        if self.scroll_to_current && matches!(self.queue, Loaded::Ready(_)) {
            self.scroll_to_current = false;
            self.queue_scroll.scroll_to_item(current);
        }
        let close = ui::Button::new("spotify-queue-close").variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::Icon).icon(Glyph::X).tooltip_text("Close").on_click(cx.listener(|this, _, _, cx| this.toggle_queue(cx)));
        let head = ui::row().justify_between().px_4().pt_4().pb_2().child(div().text_size(TEXT_LG).font_weight(gpui_kit::FontWeight::BOLD).text_color(palette::strong(cx)).child("Queue")).child(close);
        // lint-allow(unvirtualized-list): twenty remembered tracks and Spotify's queue page (twenty) at most.
        let list = ui::col().id("spotify-queue-list").p_2().gap_0p5().overflow_y_scroll().track_scroll(&self.queue_scroll).children(rows).children(loading);
        let list = ui::ScrollArea::new(list, &self.queue_scroll).flex_1().min_h_0();
        match floats {
            true => ui::PopoverContent::new(cx).id("spotify-queue-floating").occlude().absolute().top_2().right_2().bottom_2().w(px(self.side.width)).p_0().flex().flex_col().child(head).child(list).into_any_element(),
            false => ui::col().size_full().min_h_0().child(head).child(list).into_any_element(),
        }
    }

    fn queue_row(&self, index: usize, track: &Track, kind: Row, playing: bool, cx: &mut Context<Self>) -> AnyElement {
        let art = ui::artwork(track.thumb.clone().map(SharedString::from), THUMB);
        let lead = match kind {
            Row::Current => ui::now_playing(art, format!("spotify-q-bars-{index}"), playing),
            Row::Past | Row::Next => art,
        };
        let row = ui::Item::new(SharedString::from(format!("spotify-q-{index}")), track.name.clone(), cx)
            .lead(lead)
            .subtitle(ui::line(artists(track)))
            .trailing(ui::line(clock(track.duration_ms)).text_size(TEXT_XS).text_color(palette::faint(cx)));
        let row = match kind {
            Row::Current => row.title_ink(palette::accent_ink(cx)),
            Row::Past => row.title_ink(palette::muted(cx)).opacity(0.7),
            Row::Next => row,
        };
        let uri = track.uri.clone();
        row.on_click(cx.listener(move |this, _, _, cx| {
            if let Some(uri) = uri.clone() {
                this.command(Command::PlayTrack(uri), cx);
            }
        }))
        .into_any_element()
    }

    // The quiet scrubber with the times under it (`stacked`), or beside it in the full player's dock.
    pub(super) fn scrubber(&self, id: &'static str, state: &PlayerState, stacked: bool, cx: &mut Context<Self>) -> AnyElement {
        let at = state.position_ms(chrono::Utc::now().timestamp_millis());
        let fraction = if state.track.duration_ms > 0 { at as f32 / state.track.duration_ms as f32 } else { 0. };
        let this = cx.entity().downgrade();
        let slider = ui::Slider::new(named(id, "seek")).variant(ui::SliderVariant::Quiet).value(fraction).on_value_change(move |v, _, cx| {
            this.update(cx, |this, cx| this.seek_to(v, cx)).ok();
        });
        let time = |ms| div().flex_none().text_size(TEXT_XS).line_height(LINE_XS).text_color(palette::faint(cx)).child(clock(ms));
        let slider = div().flex_1().min_w_0().when(!self.can_control(), |d| d.opacity(0.5)).child(slider);
        match stacked {
            true => ui::col().child(slider).child(ui::row().justify_between().child(time(at)).child(time(state.track.duration_ms))).into_any_element(),
            false => ui::row().gap_2().child(time(at)).child(slider).child(time(state.track.duration_ms)).into_any_element(),
        }
    }

    // Shuffle, previous, play or pause, next, repeat.
    pub(super) fn keys(&self, id: &'static str, state: &PlayerState, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::Div {
        let off = !self.can_control();
        let (ink, on, strong) = (palette::muted(cx), palette::accent_ink(cx), palette::strong(cx));
        let key = |name: &'static str, label: &'static str| ui::Button::new(named(id, name)).variant(ui::ButtonVariant::Toolbar).size(ui::ButtonSize::Icon).tooltip_text(label).disabled(off).relative();
        let shuffled = state.shuffle != Shuffle::Off;
        let (mode, shuffle_label) = match state.shuffle {
            Shuffle::Off => (ui::ShuffleMode::Off, "Enable shuffle"),
            Shuffle::On => (ui::ShuffleMode::On, "Disable shuffle"),
            Shuffle::Smart => (ui::ShuffleMode::Smart, "Disable Smart Shuffle"),
        };
        let shuffle = key("shuffle", shuffle_label)
            .child(ui::shuffle(named(id, "shuffle-glyph"), mode, self.presses.shuffle, ICON_XL, if shuffled { on } else { ink }, window, cx))
            .child(ui::mode_dot(shuffled, on))
            .on_click(cx.listener(|this, _, _, cx| this.cycle_shuffle(cx)));
        let previous = key("previous", "Previous").child(ui::skip(named(id, "prev-glyph"), false, self.presses.previous, ICON_XL, strong, window, cx)).on_click(cx.listener(|this, _, _, cx| this.command(Command::Previous, cx)));
        let next = key("next", "Next").child(ui::skip(named(id, "next-glyph"), true, self.presses.next, ICON_XL, strong, window, cx)).on_click(cx.listener(|this, _, _, cx| this.command(Command::Next, cx)));
        let play = ui::Button::new(named(id, "play"))
            .round()
            .size(ui::ButtonSize::Icon)
            .tooltip_text(if state.playing { "Pause" } else { "Play" })
            .disabled(off)
            .child(ui::play_pause(named(id, "play-glyph"), state.playing, ICON_XL, ui::theme::primary_foreground(), window, cx))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)));
        let repeating = state.repeat != Repeat::Off;
        let repeat_label = match state.repeat {
            Repeat::Off => "Enable repeat",
            Repeat::Context => "Enable repeat one",
            Repeat::Track => "Disable repeat",
        };
        let repeat = key("repeat", repeat_label)
            .child(Icon::new(if state.repeat == Repeat::Track { Glyph::RepeatOne } else { Glyph::Repeat }).size(ICON_XL).text_color(if repeating { on } else { ink }))
            .child(ui::mode_dot(repeating, on))
            .on_click(cx.listener(|this, _, _, cx| this.cycle_repeat(cx)));
        ui::row().gap_2().child(shuffle).child(previous).child(play).child(next).child(repeat)
    }

    // Why the keys don't answer: a free account, or the last command Spotify refused.
    pub(super) fn note(&self, cx: &App) -> Option<AnyElement> {
        let text = match (&self.refused, self.premium) {
            (Some(why), _) => why.clone(),
            (None, Some(false)) => "Controlling playback needs Spotify Premium.".to_owned(),
            _ => return None,
        };
        let icon = Icon::new(Glyph::Info).size(ICON_MD).text_color(palette::accent_ink(cx));
        Some(ui::row().gap_2().text_size(TEXT_DETAIL).text_color(palette::muted(cx)).child(icon).child(div().flex_1().min_w_0().child(text)).into_any_element())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Past,
    Current,
    Next,
}

// A control's id inside one of the player's surfaces (the queue, the dock).
pub(super) fn named(surface: &str, name: &str) -> SharedString {
    SharedString::from(format!("spotify-{surface}-{name}"))
}

pub(super) fn artists(track: &Track) -> String {
    track.artists.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ")
}

pub(super) fn clock(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    match s >= 3600 {
        true => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        false => format!("{}:{:02}", s / 60, s % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_read_as_spotify_shows_them() {
        assert_eq!(clock(7_000), "0:07");
        assert_eq!(clock(292_000), "4:52");
        assert_eq!(clock(3_725_000), "1:02:05");
        assert_eq!(clock(-5), "0:00");
    }
}
