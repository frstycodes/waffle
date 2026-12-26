// The menu that picks a clip's sound and subtitles, and the subtitles drawn over it.
use super::*;
use crate::{
    playback::Choice,
    ui::{DropdownMenuItem, Popover, PopoverContent, RadioGroupItem, ScrollArea},
};

const MENU_WIDTH: f32 = 240.;
const MENU_HEIGHT: f32 = 320.;
// How far subtitles sit over the picture's foot, and over the bar while it's shown.
const REST: f32 = 12.;
const OVER_BAR: f32 = 76.;

impl VideoPlayer {
    // The bar's button, where there's anything to choose.
    pub(super) fn track_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Stage::Ready(playback) = &self.stage else {
            return None;
        };
        if playback.sounds().len() < 2 && playback.subtitles().is_empty() {
            return None;
        }
        let label = if playback.subtitles().is_empty() {
            "Audio"
        } else {
            "Audio and Subtitles"
        };
        let record = self.tracks_bounds.clone();
        let button = self.icon_button(
            Control::Tracks,
            Glyph::Settings,
            label,
            |this, _, cx| {
                this.menu_open = !this.menu_open;
                cx.notify();
            },
            window,
            cx,
        );
        let button = div()
            .relative()
            .flex_none()
            .child(
                canvas(move |bounds, _, _| record.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(button);
        Some(
            button
                .children(self.menu_open.then(|| self.tracks_menu(cx)))
                .into_any_element(),
        )
    }

    fn tracks_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let Stage::Ready(playback) = &self.stage else {
            return div().into_any_element();
        };
        let (sounds, texts) = (playback.sounds(), playback.subtitles());
        let mut rows = Vec::new();
        if sounds.len() > 1 {
            rows.push(heading("Audio", cx));
            rows.extend(sounds.into_iter().map(|choice| {
                row(
                    choice,
                    |this, track, _| {
                        _ = this.playback().map(|playback| playback.choose_sound(track))
                    },
                    cx,
                )
            }));
        }
        if !texts.is_empty() {
            rows.push(heading("Subtitles", cx));
            let off = Choice {
                track: usize::MAX,
                label: "Off".into(),
                chosen: texts.iter().all(|choice| !choice.chosen),
            };
            rows.extend(std::iter::once(off).chain(texts).map(|choice| {
                row(
                    choice,
                    |this, track, _| this.choose_subtitles((track != usize::MAX).then_some(track)),
                    cx,
                )
            }));
        }
        let bounds = self.tracks_bounds.get();
        let at = gpui_kit::point(bounds.right(), bounds.top() - px(8.)); // lint-allow(raw-px): a point in the window, 8px over the button
        let card = PopoverContent::new(cx).w(px(MENU_WIDTH)).child(
            ScrollArea::fading(
                "video-tracks",
                ui::col().children(rows),
                palette::surface(palette::Level::Overlay, cx),
            )
            .max_h(px(MENU_HEIGHT)),
        );
        let card = card.on_mouse_down_out(cx.listener(
            |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                // The button's own click closes it.
                if !this.tracks_bounds.get().contains(&event.position) {
                    this.menu_open = false;
                    cx.notify();
                }
            },
        ));
        Popover::floating_at("video-tracks-menu", at, gpui_kit::Anchor::BottomRight, card)
            .into_any_element()
    }

    pub(super) fn choose_subtitles(&mut self, track: Option<usize>) {
        if let Some(playback) = self.playback() {
            playback.choose_subtitles(track);
        }
    }

    // Subtitles on, in the first language there is, or off.
    pub(super) fn toggle_subtitles(&mut self, cx: &mut Context<Self>) {
        let Some(texts) = self.playback().map(|playback| playback.subtitles()) else {
            return;
        };
        let on = texts.iter().any(|choice| choice.chosen);
        self.choose_subtitles(texts.first().filter(|_| !on).map(|choice| choice.track));
        self.start_ticking(cx);
        cx.notify();
    }

    pub(super) fn subtitles(&self, over_bar: bool) -> Option<AnyElement> {
        let said = self.said.as_ref()?;
        let size = match self.size.get().1 {
            height if height > 720. => ui::TEXT_XL,
            height if height > 420. => ui::TEXT_LG,
            height if height > 240. => ui::TEXT_MD,
            _ => ui::TEXT_SM,
        };
        let line = |line: &str| {
            div()
                .max_w_full()
                .px_2()
                .py_0p5()
                .rounded_sm()
                .bg(palette::media_scrim().opacity(0.72))
                .child(line.to_owned())
        };
        let lines = ui::col()
            .max_w(relative(0.9))
            .items_center()
            .text_center()
            .text_size(size)
            .line_height(relative(ui::LEADING_TIGHT))
            .text_color(gpui_kit::white())
            .children(said.lines().map(line));
        Some(
            ui::row()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(if over_bar { OVER_BAR } else { REST }))
                .justify_center()
                .child(lines)
                .into_any_element(),
        )
    }
}

fn heading(text: &'static str, cx: &App) -> AnyElement {
    div()
        .px_2p5()
        .pt_2()
        .pb_1()
        .text_size(ui::TEXT_XS)
        .text_color(palette::muted(cx))
        .child(text)
        .into_any_element()
}

fn row(
    choice: Choice,
    choose: impl Fn(&mut VideoPlayer, usize, &mut Context<VideoPlayer>) + 'static,
    cx: &mut Context<VideoPlayer>,
) -> AnyElement {
    let Choice {
        track,
        label,
        chosen,
    } = choice;
    let id = SharedString::from(format!("video-track-{track}"));
    DropdownMenuItem::new(id.clone(), cx)
        .child(ui::truncating(id, label).flex_1())
        .child(RadioGroupItem::mark(chosen).scoped(18., palette::line_strong(cx)))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            choose(this, track, cx);
            this.menu_open = false;
            this.start_ticking(cx);
            cx.notify();
        }))
        .into_any_element()
}
