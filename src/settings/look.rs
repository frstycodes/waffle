// Appearance's two looks: light, dark or the system's, each option a tiny Waffle, and the primary colour's swatches.
use gpui_kit::{AnyElement, Context, FontWeight, Hsla, SharedString, Window, div, prelude::*};

use super::{ThemePref, meter::inset_ring, mini::{mini_sync, mini_window}};
use crate::{Waffle, app_icon::AppIcon, coat::Coat, palette, ui::{self, Squircle}};

impl Waffle {
    pub(super) fn theme_picks(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let os_dark = matches!(window.appearance(), gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark);
        let looks = [
            (ThemePref::Light, "Light", None, mini_window(false)),
            (ThemePref::Dark, "Dark", None, mini_window(true)),
            (ThemePref::System, "Sync with OS", Some(if os_dark { "Dark now" } else { "Light now" }), mini_sync()),
        ];
        ui::row()
            .items_stretch()
            .gap_2()
            .children(looks.map(|(pref, label, note, preview)| {
                self.look_tile(label, note, self.prefs.theme == pref, preview, cx).on_click(cx.listener(move |this, _, window, cx| {
                    this.update_prefs(cx, |prefs| prefs.theme = pref);
                    palette::sync(window, cx);
                }))
            }))
            .into_any_element()
    }

    // The primary colours as dots, each named on hover; `ring` is the surface under them.
    pub(super) fn coat_picks(&self, ring: Hsla, cx: &mut Context<Self>) -> gpui_kit::Div {
        ui::row().flex_none().gap_2().children(Coat::ALL.map(|coat| {
            ui::swatch(SharedString::from(format!("coat-{}", coat.key())), palette::data_color(coat.dyed().tile), palette::coat() == coat, ring)
                .rounded_full()
                .tooltip(ui::Tooltip::text(coat.label()))
                .on_click(cx.listener(move |this, _, _, cx| this.wear(coat, cx)))
        }))
    }

    // The app icon goes with the coat until another is picked.
    pub(crate) fn wear(&mut self, coat: Coat, cx: &mut Context<Self>) {
        let matching = self.prefs.app_icon == AppIcon::of(self.prefs.coat);
        self.update_prefs(cx, |prefs| {
            prefs.coat = coat;
            if matching {
                prefs.app_icon = AppIcon::of(coat);
            }
        });
        if matching {
            self.prefs.app_icon.apply();
        }
    }

    // lint-allow(custom-component): ui::RadioGroupItem is a dot and a line of text; this option is a picture with its name under it
    fn look_tile(&self, label: &'static str, note: Option<&'static str>, on: bool, preview: AnyElement, cx: &mut Context<Self>) -> ui::Pressable {
        ui::pressable(div().id(SharedString::from(format!("look-{label}"))), 0.97)
            .flex_1()
            .min_w_0()
            .pt_1p5()
            .px_1p5()
            .pb_2p5()
            .squircle(ui::RADIUS_LG)
            .flex()
            .flex_col()
            .gap_2()
            .cursor_pointer()
            .font_weight(FontWeight::NORMAL)
            .text_color(if on { palette::strong(cx) } else { palette::text(cx) })
            .when(on, |d| d.bg(palette::selected(cx)).shadow(vec![inset_ring(palette::accent_mark(), 2.)]))
            .when(!on, |d| {
                let hover = palette::hover(cx);
                d.hover(move |s| s.bg(hover))
            })
            .child(preview)
            .child(ui::col().gap_px().text_center().child(ui::line(label)).children(note.map(|n| div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(n))))
    }
}
