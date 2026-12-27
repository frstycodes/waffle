// The card over your user card once an update has downloaded: the dog out on its hills with a ball (`scene`), and the
// restart that installs the update and reopens Waffle. Left alone, it installs on the next launch.
use gpui_kit::{Animation, AnimationExt, AnyElement, AppContext as _, Context, FontWeight, div, prelude::*, px};

use crate::{Waffle, motion, palette, ui, ui::Squircle, updater::Status};

mod scene;
pub use scene::Scene;

const HEIGHT: f32 = 132.;
// The space between it and the card under it.
const GAP: f32 = 8.;
// How far below its place it comes in from.
const RISE: f32 = 24.;

impl Waffle {
    // What it adds to the user area's height.
    pub(crate) fn update_card_height(&self) -> f32 {
        match self.updates.status {
            Status::Ready(_) | Status::Installing(_) => HEIGHT + GAP,
            _ => 0.,
        }
    }

    // In a call, the restart asks before leaving it.
    pub(crate) fn update_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (version, installing) = match &self.updates.status {
            Status::Ready(staged) => (staged.version.clone(), false),
            Status::Installing(version) => (version.clone(), true),
            _ => return None,
        };
        // lint-allow(render-work): made once, the first time the card shows
        let scene = self.updates.scene.get_or_insert_with(|| cx.new(|_| Scene::new(installing))).clone();
        let words = ui::col()
            .flex_1()
            .child(ui::line(format!("Waffle {version}")).text_size(ui::TEXT_SM).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)))
            .child(ui::line(if installing { "Be right back" } else { "Ready when you are" }).text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(scene::quiet_ink(cx)));
        let restart = ui::Button::new("restart-to-update");
        let restart = match installing {
            true => restart.child("Restarting"),
            false => restart
                .child("Restart")
                .tooltip(ui::Tooltip::text("Installs the update and reopens Waffle"))
                .on_click(cx.listener(|this, _, _, cx| this.request_restart(this.updates.staged().cloned(), cx))),
        };
        let card = div()
            .relative()
            .h(px(HEIGHT))
            .squircle(ui::RADIUS_LG)
            .overflow_hidden()
            .child(scene.cached(gpui_kit::StyleRefinement::default().absolute().inset_0()))
            .child(ui::row().absolute().top_2p5().left_4().right_2p5().gap_3().child(words).child(restart));
        let slot = div().relative().h(px(HEIGHT + GAP)).flex_none().child(card);
        Some(slot.with_animation("update-card-in", Animation::new(ui::DUR_PANEL), |slot, t| slot.opacity((t / 0.5).min(1.)).top(px(RISE * (1. - motion::back_out(t))))).into_any_element())
    }
}
