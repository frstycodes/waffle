// Appearance's app icon picker: the icons as tiles, the current one ringed in the accent.
use gpui_kit::{AnyElement, Context, FontWeight, SharedString, div, img, prelude::*, px};

use super::meter::inset_ring;
use crate::{Waffle, palette, ui::{self, Squircle}};

// An app icon tile's width and its picture.
const ICON_TILE_WIDTH: f32 = 88.;
const ICON_PICTURE: f32 = 56.;

impl Waffle {
    pub(super) fn app_icon_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.prefs.app_icon;
        let tiles = crate::app_icon::AppIcon::ALL.map(|icon| {
            let on = icon == current;
            let hover = palette::hover(cx);
            ui::pressable(div().id(SharedString::from(format!("app-icon-{}", icon.label()))), 0.95)
                .w(px(ICON_TILE_WIDTH))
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
                .when(on, |d| d.bg(palette::selected(cx)).shadow(vec![inset_ring(palette::accent(), 2.)]))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .child(img(icon.asset()).size(px(ICON_PICTURE)))
                .child(icon.label())
                // lint-allow(raw-margin): an optical nudge that tucks the Default note up under its name, tighter than the tile's gap
                .children((icon == crate::app_icon::AppIcon::default()).then(|| div().mt_neg_1().font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)).child("Default")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_prefs(cx, |prefs| prefs.app_icon = icon);
                    icon.apply();
                }))
        });
        ui::row().items_stretch().flex_wrap().gap_2().children(tiles).into_any_element()
    }
}
