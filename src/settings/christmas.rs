// Appearance's Christmas section: Waffle's winter edition.
use gpui_kit::{Context, ParentElement, Window};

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
        let card = ui::Card::new(cx).child(self.switch_row(look, false, window, cx));
        Section::keyed("Christmas", ui::settings_group("Christmas", cx).child(card).child(ui::settings_caption("From 1 December to 6 January. The reindeer holds still while Waffle isn't the window in front.", cx)))
    }
}
