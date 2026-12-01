// The Game overlay page's per-game list: every game played here, each with a switch for the overlay over it.
// The page's other rows come from the registry.
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, prelude::FluentBuilder as _};

use super::{
    Page, Section,
    accessibility::{marks, slider_row},
    registry,
};
use crate::{
    Waffle,
    game_overlay::{VOICE_SCALE_MAX, VOICE_SCALE_MIN},
    ui,
};

impl Waffle {
    pub(super) fn overlay_games_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        vec![self.voice_scale_section(cx), self.overlay_games_section(cx)]
    }

    // Any size between the ends, not fixed stops: the slider's every move lands.
    fn voice_scale_section(&self, cx: &mut Context<Self>) -> Section {
        let scale = self.prefs.game_overlay.voice_scale.clamp(VOICE_SCALE_MIN, VOICE_SCALE_MAX);
        let this = cx.weak_entity();
        let slider = ui::Slider::new("overlay-voice-scale-slider").value((scale - VOICE_SCALE_MIN) / (VOICE_SCALE_MAX - VOICE_SCALE_MIN)).on_value_change(move |v, _, cx| {
            let scale = VOICE_SCALE_MIN + v.clamp(0., 1.) * (VOICE_SCALE_MAX - VOICE_SCALE_MIN);
            this.update(cx, |this, cx| this.update_prefs(cx, |p| p.game_overlay.voice_scale = scale)).ok();
        });
        let setting = registry::SETTINGS.iter().find(|s| s.id == "overlay-voice-scale").expect("the voice roster size is in the registry");
        let ends = marks(["50%", "100%", "150%", "200%"].map(|m| (SharedString::from(m), false)), cx);
        let row = slider_row(setting, None, format!("{}%", (scale * 100.).round()), slider.into_any_element(), ends, false, cx);
        Section::keyed("Voice roster size", ui::settings_group("Voice roster size", cx).child(ui::Card::new(cx).child(row)))
    }

    fn overlay_games_section(&self, cx: &mut Context<Self>) -> Section {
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
        Section::keyed("Games", ui::settings_group("Games", cx).child(list).child(ui::settings_caption("The overlay shows over these games while they run.", cx)))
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
