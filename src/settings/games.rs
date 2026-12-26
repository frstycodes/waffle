// Registered games, as Discord's Activity settings page lays it out: what's playing now (or "No game
// detected" with Add it!, which lists running programs to add as a game), then every game seen here,
// each with its detection switch. Added programs can be renamed in place and removed.
use gpui_kit::{AppContext as _, Context, Entity, Focusable, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, component::input::{Input, InputEvent, InputState}, div, prelude::FluentBuilder as _};

use super::Section;
use crate::ui::Icon;
use crate::{
    Waffle,
    games::{Added, Seen},
    icons::Glyph,
    palette,
    ui::{self},
};

// The longest name an added game takes.
const NAME_MAX: usize = 128;

// An added game's name, edited in its row: Enter or leaving the field keeps it.
pub(super) struct Renaming {
    path: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

fn game_name(typed: &str) -> Option<String> {
    let name: String = typed.trim().chars().take(NAME_MAX).collect();
    (!name.is_empty()).then_some(name)
}

impl Waffle {
    pub(super) fn games_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let now = chrono::Utc::now().timestamp_millis();
        let mut card = ui::Card::new(cx);
        // Add it! stays offered while a game runs, for a second program the scan doesn't know.
        let add = ui::Button::new("game-add-it").variant(ui::ButtonVariant::Secondary).child("Add it!").on_click(cx.listener(|this, _, _, cx| {
            let open = this.settings.as_ref().is_some_and(|s| s.adding_game.is_some());
            if let Some(view) = &mut this.settings {
                view.adding_game = (!open).then(crate::games::addable);
            }
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }));
        let playing = match &self.games.mine {
            Some(game) => ui::Item::setting("registered-games", false, cx).child(ui::settings_text(format!("Now playing: {}", game.name), Some("Not your game? Add the one you're playing."), cx)).child(add),
            None => ui::Item::setting("registered-games", false, cx).child(ui::settings_text("No game detected", Some("Not seeing your game?"), cx)).child(add),
        };
        card = card.child(playing);
        if let Some(programs) = self.settings.as_ref().and_then(|s| s.adding_game.clone()) {
            if programs.is_empty() {
                card = card.child(ui::Item::setting("game-add-none", true, cx).child(ui::settings_text("No programs running that could be a game", None::<&str>, cx)));
            }
            for (i, (path, name)) in programs.into_iter().enumerate() {
                let added = Added { path: path.clone(), name: name.clone() };
                let row = ui::settings_choice(ui::Item::setting(SharedString::from(format!("game-add-{i}")), true, cx), cx)
                    .child(ui::settings_text(name, Some(path), cx))
                    .child(div().text_color(palette::faint(cx)).child(Icon::new(Glyph::Plus).size(ui::ICON_MD)))
                    .on_click(cx.listener(move |this, _, _, cx| this.add_game(added.clone(), cx)));
                card = card.child(row);
            }
        }
        let mut seen = self.prefs.games_seen.clone();
        seen.sort_by_key(|s| std::cmp::Reverse(s.last));
        let mut list = ui::Card::new(cx);
        let any = !seen.is_empty();
        for (i, game) in seen.into_iter().enumerate() {
            list = list.child(self.seen_row(i, game, now, window, cx));
        }
        let caption = "Turning a game off stops Waffle detecting it here; it won't show as your activity.";
        vec![Section::keyed(
            "Registered games",
            ui::settings_group("Registered games", cx).child(card).when(any, |d| d.child(ui::settings_group("Added games", cx).child(list))).child(ui::settings_caption(caption, cx)),
        )]
    }

    fn seen_row(&self, i: usize, game: Seen, now: i64, _window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let on = !self.prefs.games_off.contains(&game.id);
        let added = self.prefs.games_added.iter().any(|a| a.path == game.id);
        let playing = self.games.mine.as_ref().is_some_and(|g| g.app_id == game.id);
        let detail = match (playing, added) {
            (true, _) => "Now playing!".to_owned(),
            (false, true) => format!("Added by you · last played {}", ui::ago(now - game.last).to_lowercase()),
            (false, false) => format!("Last played {}", ui::ago(now - game.last).to_lowercase()),
        };
        let id = game.id.clone();
        let switch = ui::Switch::new(SharedString::from(format!("game-detect-{i}"))).checked(on).on_click(cx.listener(move |this, _, _, cx| this.toggle_game_detection(&id, cx)));
        let remove = (added || !playing).then(|| {
            let path = game.id.clone();
            ui::Button::new(SharedString::from(format!("game-remove-{i}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Remove game").on_click(cx.listener(move |this, _, _, cx| this.remove_game(&path, cx)))
        });
        // One Discord knows is called what Discord calls it; one you added is yours to name.
        let field = self.settings.as_ref().and_then(|s| s.renaming_game.as_ref()).filter(|r| r.path == game.id).map(|r| r.input.clone());
        let rename = (added && field.is_none()).then(|| {
            let (path, name) = (game.id.clone(), game.name.clone());
            ui::Button::new(SharedString::from(format!("game-rename-{i}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text("Rename game").on_click(cx.listener(move |this, _, window, cx| {
                this.edit_game_name(path.clone(), name.clone(), window, cx);
            }))
        });
        let verified = (!added).then(|| {
            div().id(SharedString::from(format!("game-verified-{i}"))).flex_none().text_color(palette::positive_ink(cx)).child(Icon::new(Glyph::CheckCircle).size(ui::ICON_MD)).tooltip(ui::Tooltip::text("Verified"))
        });
        let text = match field {
            Some(input) => div().flex_1().min_w_0().child(ui::Input::new("game-name", Input::new(&input).appearance(false), &input.read(cx).focus_handle(cx))),
            None => ui::settings_text(game.name, Some(detail), cx),
        };
        ui::Item::setting(SharedString::from(format!("game-seen-{i}")), i > 0, cx).when(added, |r| r.tooltip(ui::Tooltip::text(game.id))).child(text).children(verified).children(rename).children(remove).child(switch).when(!on, |r| r.opacity(0.7))
    }

    fn add_game(&mut self, added: Added, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.settings {
            view.adding_game = None;
        }
        self.update_prefs(cx, |p| {
            if !p.games_added.contains(&added) {
                p.games_added.push(added.clone());
            }
            p.games_off.retain(|id| *id != added.path);
            if !p.games_seen.iter().any(|s| s.id == added.path) {
                p.games_seen.push(Seen { id: added.path.clone(), name: added.name.clone(), last: chrono::Utc::now().timestamp_millis() });
            }
        });
    }

    fn edit_game_name(&mut self, path: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.keep_game_name(cx);
            }
        });
        input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        if let Some(view) = &mut self.settings {
            view.renaming_game = Some(Renaming { path, input, _subscription: subscription });
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    fn keep_game_name(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.settings.as_mut().and_then(|s| s.renaming_game.take()) else { return };
        match game_name(&edit.input.read(cx).value()) {
            Some(name) => self.rename_game(&edit.path, &name, cx),
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            None => cx.notify(),
        }
    }

    // Esc leaves the name as it was.
    pub(super) fn cancel_game_rename(&mut self, cx: &mut Context<Self>) -> bool {
        let renaming = self.settings.as_mut().and_then(|s| s.renaming_game.take()).is_some();
        if renaming {
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        }
        renaming
    }

    fn rename_game(&mut self, path: &str, name: &str, cx: &mut Context<Self>) {
        self.update_prefs(cx, |p| {
            p.games_added.iter_mut().filter(|a| a.path == path).for_each(|a| a.name = name.to_owned());
            p.games_seen.iter_mut().filter(|s| s.id == path).for_each(|s| s.name = name.to_owned());
        });
    }

    fn remove_game(&mut self, path: &str, cx: &mut Context<Self>) {
        self.update_prefs(cx, |p| {
            p.games_added.retain(|a| a.path != path);
            p.games_seen.retain(|s| s.id != path);
            p.games_off.retain(|id| id != path);
        });
    }

    fn toggle_game_detection(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.update_prefs(cx, |p| match p.games_off.contains(&id) {
            true => p.games_off.retain(|g| *g != id),
            false => p.games_off.push(id),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_keeps_a_name_and_never_an_endless_one() {
        assert_eq!(game_name("  Waffle Quest "), Some("Waffle Quest".into()));
        assert_eq!(game_name("   "), None);
        assert_eq!(game_name(&"é".repeat(200)).map(|n| n.chars().count()), Some(NAME_MAX));
    }
}
