// Appearance's Christmas section: Waffle winter's sounds, and the seasonal look beside them as it lands.
use gpui_kit::{Context, ParentElement, Window};

use super::{Section, SwitchRow};
use crate::{Waffle, ui};

impl Waffle {
    pub(super) fn christmas_section(&self, window: &mut Window, cx: &mut Context<Self>) -> Section {
        let sounds = SwitchRow {
            id: "set-winter-sounds",
            title: "Winter sounds",
            detail: Some("Sleigh bells and fairy dust on Waffle's sounds, and a ringtone that builds"),
            on: self.prefs.winter_sounds,
            enabled: true,
            field: |p| &mut p.winter_sounds,
        };
        let card = ui::Card::new(cx).child(self.switch_row(sounds, false, window, cx));
        Section::keyed("Christmas", ui::settings_group("Christmas", cx).child(card).child(ui::settings_caption("Push to talk keeps its usual sound.", cx)))
    }
}
