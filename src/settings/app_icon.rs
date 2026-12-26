// Appearance's app icon picker: the one-offs, then the icon of each colour, the current one ringed in the accent.
use gpui_kit::{AnyElement, Context, FontWeight, SharedString, div, img, prelude::*, px};

use super::meter::inset_ring;
use crate::{Waffle, app_icon::AppIcon, palette, ui::{self, Squircle}};

// An app icon tile's width and its picture.
const ICON_TILE_WIDTH: f32 = 88.;
const ICON_PICTURE: f32 = 56.;

#[cfg(target_os = "macos")]
pub(super) const APP_ICON_NOTE: &str = "How Waffle looks in your Dock. Changes right away.";
#[cfg(not(target_os = "macos"))]
pub(super) const APP_ICON_NOTE: &str = "How Waffle looks in your taskbar and Start menu. Changes right away.";

impl Waffle {
    pub(super) fn app_icon_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        // One per colour, then the one-offs.
        let shelf = |icons: &[AppIcon], cx: &mut Context<Self>| ui::row().items_stretch().flex_wrap().gap_2().children(icons.iter().map(|&icon| self.app_icon_pick(icon, cx)));
        ui::col().gap_5().child(shelf(&AppIcon::SPECIAL, cx)).child(shelf(&AppIcon::COATS, cx)).into_any_element()
    }

    fn app_icon_pick(&self, icon: AppIcon, cx: &mut Context<Self>) -> AnyElement {
        self.icon_tile(icon.label(), icon, ICON_PICTURE, icon == self.prefs.app_icon, cx)
            .w(px(ICON_TILE_WIDTH))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_prefs(cx, |prefs| prefs.app_icon = icon);
                icon.apply();
            }))
            .into_any_element()
    }

    // lint-allow(custom-component): ui::RadioGroupItem is a dot and a line of text; this option is an app icon with its name under it
    pub(super) fn icon_tile(&self, name: &'static str, icon: AppIcon, size: f32, on: bool, cx: &mut Context<Self>) -> ui::Pressable {
        let hover = palette::hover(cx);
        ui::pressable(div().id(SharedString::from(format!("app-icon-{}", icon.label()))), 0.95)
            .pt_2p5()
            .px_1()
            .pb_2()
            .squircle(ui::RADIUS_LG)
            .flex()
            .flex_col()
            .items_center()
            .gap_1p5()
            .cursor_pointer()
            .text_size(ui::TEXT_XS)
            .font_weight(FontWeight::NORMAL)
            .text_color(if on { palette::strong(cx) } else { palette::text(cx) })
            .when(on, |d| d.bg(palette::selected(cx)).shadow(vec![inset_ring(palette::accent_mark(), 2.)]))
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .child(img(icon.asset()).size(px(size)))
            .child(ui::line(name).max_w_full())
    }
}
