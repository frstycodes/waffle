// Appearance's Christmas section: Waffle's winter edition and its sounds.
use gpui_kit::{Context, ParentElement, Window, prelude::*};

use super::{Section, SwitchRow};
use crate::{Waffle, ui};

impl Waffle {
    pub(super) fn christmas_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Section {
        let look = SwitchRow {
            id: "set-winter-look",
            title: "Winter edition",
            detail: Some("Everyone wears a hat, a reindeer and friends stand on the composer, and the chat gets the Christmas wallpaper"),
            on: self.prefs.winter_look,
            enabled: true,
            field: |p| &mut p.winter_look,
        };
        let sounds = SwitchRow {
            id: "set-winter-sounds",
            title: "Winter sounds",
            detail: Some("Sleigh bells and fairy dust on Waffle's sounds, and a ringtone that builds"),
            on: self.prefs.winter_sounds,
            enabled: true,
            field: |p| &mut p.winter_sounds,
        };
        let play = ui::Button::new("winter-intro-play")
            .variant(ui::ButtonVariant::Secondary)
            .child("Play")
            .disabled(!crate::winter::active())
            .on_click(cx.listener(|this, _, _, cx| this.play_winter_intro(cx)));
        let replay = ui::Item::setting("winter-intro", false, cx).child(ui::settings_text("Snow again", Some("Replay the welcome that opened the winter edition"), cx)).child(play);
        let card = ui::Card::new(cx).child(self.switch_row(look, true, window, cx)).child(self.switch_row(sounds, true, window, cx)).child(replay);
        let caption = "Both come out from 1 December to 6 January, and the reindeer holds still while Waffle isn't the window in front. Push to talk keeps its usual sound.";
        Section::keyed("Christmas", ui::settings_group("Christmas", cx).child(card).child(ui::settings_caption(caption, cx)))
    }
}
