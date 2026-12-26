// Voice & Video > Streaming: what others see before they join your stream, and how loud the streams you watch are
// while people talk.
use gpui_kit::{Context, ParentElement, StatefulInteractiveElement, Window};

use super::{Section, Slider, SwitchRow, stack_row};
use crate::{Waffle, ui};

impl Waffle {
    pub(super) fn streaming_group(&self, window: &mut Window, cx: &mut Context<Self>) -> Section {
        let previews = ui::settings_choice(
            ui::Item::setting("stream-previews", false, cx).child(ui::settings_text("Show Stream Previews", Some("Allows others to see a preview of your stream before they join."), cx)),
            cx,
        )
        .child(ui::Switch::new("stream-previews-switch").checked(self.account_settings.stream_previews))
        .on_click(cx.listener(|this, _, _, cx| this.set_stream_previews(!this.account_settings.stream_previews, cx)));
        let on = self.prefs.stream_attenuation;
        let attenuation = self.switch_row(
            SwitchRow { id: "set-stream-attenuation", title: "Stream Attenuation", detail: Some("Automatically reduce stream volume when people are talking."), on, enabled: true, field: |p| &mut p.stream_attenuation },
            true,
            window,
            cx,
        );
        let mut card = ui::Card::new(cx).child(previews).child(attenuation);
        if on {
            let strength = format!("{}%", self.prefs.stream_attenuation_strength);
            card = card.child(stack_row("stream-attenuation-strength", true, cx).child(self.volume("Stream Attenuation Strength", &strength, Slider::StreamAttenuation, cx)));
        }
        Section::with_anchor("Streaming", ui::settings_group("Streaming", cx).child(card))
    }

    // Whether anyone sees a still of your stream before joining it. Off, none is uploaded.
    pub(crate) fn set_stream_previews(&mut self, on: bool, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        self.account_settings.stream_previews = on;
        self.save_settings_proto(before, super::proto::stream_previews(on), cx);
    }
}
