// The Game overlay page's per-game list: every game played here, each with a switch for the overlay over it.
// The page's other rows come from the registry.
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, prelude::FluentBuilder as _, px};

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

const MAX_USERS: u8 = 25;
const RECORDER_BASIS: f32 = 300.;

impl Waffle {
    pub(super) fn overlay_games_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        vec![self.overlay_lock_section(cx), self.voice_scale_section(cx), self.overlay_users_section(cx), self.overlay_games_section(cx)]
    }

    // The same binding Keybinds lists; one is always there (`Prefs` adds it back).
    fn overlay_lock_section(&self, cx: &mut Context<Self>) -> Section {
        let setting = registry::SETTINGS.iter().find(|s| s.id == "overlay-lock").expect("the overlay's shortcut is in the registry");
        let index = self.prefs.keybinds.iter().position(|k| k.action == crate::hotkeys::Action::ToggleGameOverlay);
        let recorder = index.map(|i| self.keybind_recorder(i, cx).flex_basis(px(RECORDER_BASIS)).flex_shrink(1.));
        let row = ui::Item::setting(setting.id, false, cx).child(ui::settings_text(setting.title, setting.caption, cx)).children(recorder);
        Section::keyed(setting.group, ui::settings_group(setting.group, cx).child(ui::Card::new(cx).child(row)))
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

    // Discord's Max Users Displayed: 0 to 25, everyone at 0.
    fn overlay_users_section(&self, cx: &mut Context<Self>) -> Section {
        let max = self.prefs.game_overlay.max_users.min(MAX_USERS);
        let this = cx.weak_entity();
        let slider = ui::Slider::new("overlay-max-users-slider").value(f32::from(max) / f32::from(MAX_USERS)).on_value_change(move |v, _, cx| {
            let max = (v.clamp(0., 1.) * f32::from(MAX_USERS)).round() as u8;
            this.update(cx, |this, cx| {
                if this.prefs.game_overlay.max_users != max {
                    this.update_prefs(cx, |p| p.game_overlay.max_users = max);
                }
            })
            .ok();
        });
        let setting = registry::SETTINGS.iter().find(|s| s.id == "overlay-max-users").expect("the voice roster's length is in the registry");
        let shown = if max == 0 { "Off".to_owned() } else { max.to_string() };
        let row = slider_row(setting, None, shown, slider.into_any_element(), marks(["Off", "25"].map(|m| (SharedString::from(m), false)), cx), false, cx);
        Section::keyed("Max Users Displayed", ui::settings_group("Max Users Displayed", cx).child(ui::Card::new(cx).child(row)))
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
