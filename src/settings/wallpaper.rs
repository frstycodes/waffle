// Appearance's chat wallpaper picker: each wallpaper as a card showing a swatch of it on the page, the chosen one
// marked.
use gpui_kit::{Context, Div, SharedString, div, prelude::*, px};

use super::Section;
use crate::{Waffle, palette, ui::{self, Squircle}, wallpaper::Wallpaper};

// A swatch's size: a corner of the chat, wide enough to show a few doodles.
const SWATCH: (f32, f32) = (160., 96.);

impl Waffle {
    pub(super) fn wallpaper_section(&self, cx: &mut Context<Self>) -> Section {
        let cards = Wallpaper::ALL.map(|wallpaper| self.wallpaper_card(wallpaper, div().w(px(SWATCH.0)).h(px(SWATCH.1)), cx));
        let picks = ui::row().items_stretch().flex_wrap().gap_2().children(cards);
        let caption = "A faint texture behind your messages. Christmas comes on with the winter edition; pick another and it stays.";
        Section::keyed("Chat wallpaper", ui::settings_group("Chat wallpaper", cx).child(picks).child(ui::settings_caption(caption, cx)))
    }

    // One wallpaper to pick, shown on `swatch`, a box already its size.
    pub(super) fn wallpaper_card(&self, wallpaper: Wallpaper, swatch: Div, cx: &mut Context<Self>) -> ui::Control {
        let chosen = wallpaper == self.prefs.chat_wallpaper;
        let swatch = swatch
            .relative()
            .overflow_hidden()
            .squircle(ui::RADIUS_MD)
            .bg(palette::surface(palette::Level::Page, cx))
            // The page's own colour, edged so the swatch reads as a corner of the chat on the settings page; the
            // chosen one is ringed in the accent, as the theme picker marks its choice.
            .map(|d| if chosen { d.border_2().border_color(palette::accent_mark()) } else { d.border_1().border_color(palette::line(cx)) })
            .children(crate::wallpaper::sample(wallpaper, cx));
        ui::Card::interactive(SharedString::from(format!("wallpaper-{}", wallpaper.label())), cx)
            .flat()
            .stacked()
            .shrinks(0.97)
            .toggled(chosen, cx)
            .gap_1p5()
            .text_size(ui::TEXT_XS)
            .child(swatch)
            .child(wallpaper.label())
            .on_click(cx.listener(move |this, _, _, cx| this.update_prefs(cx, |prefs| prefs.chat_wallpaper = wallpaper)))
    }
}
