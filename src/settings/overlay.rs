// The Game overlay page's per-game list: every game played here, each with a switch for the overlay over it.
// The page's other rows come from the registry.
use gpui_kit::{Context, ParentElement, SharedString, StatefulInteractiveElement, Styled, prelude::FluentBuilder as _};

use super::{Page, Section};
use crate::{Waffle, ui};

impl Waffle {
    pub(super) fn overlay_games_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let mut seen = self.prefs.games_seen.clone();
        seen.sort_by_key(|s| std::cmp::Reverse(s.last));
        let mut list = ui::Card::new(cx);
        if seen.is_empty() {
            list = list.child(ui::Item::setting("overlay-games-none", false, cx).child(ui::settings_text("Games you play will show here", None::<&str>, cx)));
        }
        for (i, game) in seen.into_iter().enumerate() {
            let on = !self.prefs.game_overlay.off.contains(&game.id);
            let id = game.id.clone();
            let switch = ui::Switch::new(SharedString::from(format!("overlay-game-{i}"))).checked(on).on_click(cx.listener(move |this, _, _, cx| {
                let id = id.clone();
                this.update_prefs(cx, |p| match p.game_overlay.off.iter().position(|g| *g == id) {
                    Some(at) => _ = p.game_overlay.off.remove(at),
                    None => p.game_overlay.off.push(id),
                });
            }));
            list = list.child(ui::Item::setting(SharedString::from(format!("overlay-game-row-{i}")), i > 0, cx).child(ui::settings_text(game.name, None::<&str>, cx)).child(switch).when(!on, |r| r.opacity(0.7)));
        }
        vec![Section::keyed("Games", ui::settings_group("Games", cx).child(list).child(ui::settings_caption("The overlay shows over these games while they run.", cx)))]
    }

    // The overlay's gear: Settings on this page, in the main window, brought to the front.
    pub(crate) fn open_overlay_settings(&mut self, cx: &mut Context<Self>) {
        let (this, main) = (cx.weak_entity(), self.main_window);
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                window.activate_window();
                this.update(cx, |this, cx| this.open_settings(Page::GameOverlay, window, cx)).ok();
            })
            .ok();
        });
    }
}
