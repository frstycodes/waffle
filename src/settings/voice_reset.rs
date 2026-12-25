// Reset voice and video settings: asks, resets only those settings, and offers Undo.
use super::*;
use crate::ui::Icon;

const RESET_PROMPT_WIDTH: f32 = 200.;

impl Waffle {
    // Reset asks in place, naming what happens; once done it offers Undo for a few seconds.
    pub(super) fn reset_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let view = self.settings.as_ref().expect("settings are open");
        let (asking, done) = (view.asking == Some(Ask::Reset), view.reset_undo.is_some());
        let trigger = (!asking && !done).then(|| {
            ui::Button::new("reset-voice").variant(ui::ButtonVariant::Secondary).text_color(palette::danger_ink(cx)).child("Reset voice settings").on_click(cx.listener(|this, _, _, cx| this.set_ask(Some(Ask::Reset), cx)))
        });
        let ask = asking.then(|| {
            reveal(
                "reset-ask",
                ui::row()
                    .w_full()
                    .py_2p5()
                    .px_3()
                    .squircle(ui::RADIUS_MD)
                    .bg(palette::danger().opacity(0.1))
                    .flex_wrap()
                    .gap_2()
                    .child(div().flex_1().min_w(px(RESET_PROMPT_WIDTH)).font_weight(FontWeight::NORMAL).text_color(palette::strong(cx)).child("Resetting voice settings will clear all local mutes and local volumes. Are you sure you want to do this?"))
                    .child(
                        ui::row().items_stretch()
                            .gap_2()
                            .child(ui::Button::new("reset-keep").variant(ui::ButtonVariant::Secondary).child("Keep my settings").on_click(cx.listener(|this, _, _, cx| this.set_ask(None, cx))))
                            .child(ui::Button::new("reset-yes").variant(ui::ButtonVariant::Destructive).child("Reset voice settings").on_click(cx.listener(|this, _, _, cx| this.reset_voice(cx)))),
                    ),
            )
        });
        let done = done.then(|| {
            ui::row()
                .gap_1p5()
                .font_weight(FontWeight::NORMAL)
                .text_color(palette::positive_ink(cx))
                .child(Icon::new(Glyph::CheckCircle).size(ui::ICON_MD))
                .child("Voice and video settings reset")
                .child(div().pl_1().child(ui::Button::new("reset-undo").variant(ui::ButtonVariant::Link).child("Undo").on_click(cx.listener(|this, _, _, cx| this.undo_reset(cx)))))
        });
        ui::Item::setting("reset", false, cx)
            .flex_wrap()
            .child(ui::settings_text("Reset voice and video settings", Some("Puts devices, levels, processing and sounds back to their defaults, and clears local mutes and volumes."), cx))
            .children(trigger)
            .children(done)
            .children(ask)
    }

    pub(super) fn reset_voice(&mut self, cx: &mut Context<Self>) {
        let before = self.prefs.clone();
        self.update_prefs(cx, |p| p.take_voice(Prefs::default()));
        if let Some(view) = &mut self.settings {
            (view.asking, view.reset_undo) = (None, Some(before));
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            this.update(cx, |this, cx| {
                if let Some(view) = &mut this.settings {
                    view.reset_undo = None;
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    pub(super) fn undo_reset(&mut self, cx: &mut Context<Self>) {
        let Some(before) = self.settings.as_mut().and_then(|v| v.reset_undo.take()) else { return };
        self.update_prefs(cx, |p| p.take_voice(before));
    }
}

impl Prefs {
    // Every setting Reset covers, taken from `from`; all the others stay as they are.
    fn take_voice(&mut self, from: Prefs) {
        let message = |cue: &Cue| NOTIFY_CUES.iter().any(|(_, _, c)| c == cue);
        let mut silenced: Vec<Cue> = self.silenced_cues.iter().copied().filter(message).collect();
        silenced.extend(from.silenced_cues.into_iter().filter(|c| !message(c)));
        self.silenced_cues = silenced;
        self.input_device = from.input_device;
        self.output_device = from.output_device;
        self.camera = from.camera;
        self.input_volume = from.input_volume;
        self.output_volume = from.output_volume;
        self.soundboard_volume = from.soundboard_volume;
        self.input_profile = from.input_profile;
        self.sensitivity_auto = from.sensitivity_auto;
        self.sensitivity_db = from.sensitivity_db;
        self.advanced_voice_activity = from.advanced_voice_activity;
        self.noise_suppression = from.noise_suppression;
        self.noise_mode = from.noise_mode;
        self.echo_cancellation = from.echo_cancellation;
        self.auto_gain = from.auto_gain;
        self.attenuation = from.attenuation;
        self.attenuate_self = from.attenuate_self;
        self.attenuate_others = from.attenuate_others;
        self.stream_attenuation = from.stream_attenuation;
        self.stream_attenuation_strength = from.stream_attenuation_strength;
        self.switch_warning = from.switch_warning;
        self.device_suggestions = from.device_suggestions;
        self.quiet_devices = from.quiet_devices;
        self.silence_warning = from.silence_warning;
        self.qos = from.qos;
        self.push_to_talk = from.push_to_talk;
        self.ptt_release_ms = from.ptt_release_ms;
        self.always_preview_video = from.always_preview_video;
        self.user_volumes = from.user_volumes;
        self.local_mutes = from.local_mutes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_touches_voice_settings_only_and_undo_keeps_later_changes() {
        let keep = Prefs { account: Some("7".into()), zoom: 1.5, ui_font: "Menlo".into(), tts_command: false, silenced_cues: vec![Cue::Mention], ..Prefs::default() };
        let mut before = keep.clone();
        before.input_device = Some("usb".into());
        before.user_volumes.insert("9".into(), 0.4);
        before.local_mutes.push("9".into());
        before.silenced_cues.push(Cue::UserJoin);

        let mut prefs = before.clone();
        prefs.take_voice(Prefs::default());
        assert_eq!(prefs, keep, "everything else stays");

        prefs.zoom = 2.;
        prefs.take_voice(before.clone());
        assert_eq!(prefs, Prefs { zoom: 2., ..before });
    }
}
