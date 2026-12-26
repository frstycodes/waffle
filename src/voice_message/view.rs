use gpui_kit::{AnyElement, FontWeight, IntoElement, KeyDownEvent, Render, canvas, div, prelude::*, px};

use super::*;
use crate::{
    audio_player::{PITCH, WAVE_HEIGHT, paint_waveform, resample},
    palette,
    ui::{self, Icon},
};

// From here the clock blinks, then faster.
const WARN: Duration = Duration::from_millis(1_169_500);
const HURRY: Duration = Duration::from_millis(1_184_500);

// Whether the clock shows at `at`: always, until the last half minute.
fn clock_shows(at: Duration) -> bool {
    let beat = match at {
        at if at >= HURRY => 250,
        at if at >= WARN => 500,
        _ => return true,
    };
    (at.as_millis() / beat).is_multiple_of(2)
}

impl Waffle {
    /// The recorder in place of the text box, in the channel it was started in.
    pub(crate) fn voice_note_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let note = self.desk.voice_note.as_ref()?;
        (note.read(cx).channel_id == self.compose_channel()?.id).then(|| note.clone().cached(gpui_kit::StyleRefinement::default().w_full().h_12()).into_any_element())
    }
}

impl Render for VoiceNote {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("VoiceNote");
        let (recording, sending) = (self.stage == Stage::Recording, self.stage == Stage::Sending);
        let heard = self.recorder.heard.lock().ok().map(|heard| (length(heard.samples), heard.levels.clone()));
        let (at, levels) = match (&self.take, heard) {
            (Some(take), _) => (take.length, take.waveform.clone()),
            (None, Some(heard)) => heard,
            (None, None) => Default::default(),
        };
        let played = self.playback.as_ref().filter(|p| p.is_playing() || !p.position().is_zero() && !p.is_ended());
        let shown = played.map_or(at, |p| at.saturating_sub(p.position()));
        let fraction = played.map_or(0., |p| p.position().as_secs_f32() / at.as_secs_f32().max(0.1));
        let playing = self.playback.as_ref().is_some_and(AudioPlayback::is_playing);
        let discard = ui::Button::new("voice-note-discard").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text("Delete").disabled(sending).on_click(cx.listener(|this, _, _, cx| {
            let waffle = this.waffle.clone();
            cx.defer(move |cx| {
                waffle.update(cx, |waffle, cx| waffle.discard_voice_note(cx)).ok();
            });
        }));
        let turn = match self.stage {
            Stage::Recording | Stage::Stopping => ui::Button::new("voice-note-stop").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Stop).tooltip_text("Stop recording").disabled(!recording).on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            Stage::Held | Stage::Sending => ui::Button::new("voice-note-play")
                .variant(ui::ButtonVariant::Secondary)
                .size(ui::ButtonSize::IconSm)
                .icon(if playing { Glyph::Pause } else { Glyph::Play })
                .tooltip_text(if playing { "Pause voice message" } else { "Play voice message" })
                .disabled(sending)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx))),
        };
        let send = ui::Button::new("voice-note-send").size(ui::ButtonSize::IconSm).icon(Glyph::PaperPlane).tooltip_text("Send").busy(sending || self.send_when_ready).on_click(cx.listener(|this, _, _, cx| {
            let waffle = this.waffle.clone();
            cx.defer(move |cx| {
                waffle.update(cx, |waffle, cx| waffle.send_voice_note(cx)).ok();
            });
        }));
        let live = self.take.is_none();
        let (rest, ink) = match live {
            true => (palette::accent_ink(cx), palette::accent_ink(cx)),
            false => (palette::faint(cx), palette::accent_ink(cx)),
        };
        // While recording, the newest sound is at the right edge and moves left.
        let wave = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let bars = (f32::from(bounds.size.width) / PITCH).floor() as usize;
                let shown = match live {
                    true => {
                        let from = levels.len().saturating_sub(bars);
                        let mut out = vec![0.; bars - (levels.len() - from)];
                        out.extend(levels[from..].iter().map(|l| f32::from(*l) / 255.));
                        out
                    }
                    false => resample(&levels, bars),
                };
                paint_waveform(bounds, &shown, fraction, rest, ink, window);
            },
        )
        .size_full();
        let late = live && at >= WARN;
        let clock = div()
            .flex_none()
            .min_w_10()
            .text_right()
            .text_size(ui::TEXT_SM)
            .font_weight(FontWeight::MEDIUM)
            .font_features(crate::call::tabular())
            .text_color(if late { palette::danger_ink(cx) } else { palette::muted(cx) })
            .when(live && !clock_shows(at), |clock| clock.opacity(0.))
            .child(crate::playback::time_label(Duration::from_secs(shown.as_secs())));
        let rate = (!live).then(|| ui::Button::new("voice-note-rate").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).tooltip_text("Playback speed").child(format!("{}x", RATES[self.rate])).on_click(cx.listener(|this, _, _, cx| this.next_rate(cx))));
        ui::row()
            .id("voice-note")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let waffle = this.waffle.clone();
                match event.keystroke.key.as_str() {
                    "enter" => cx.defer(move |cx| {
                        waffle.update(cx, |waffle, cx| waffle.send_voice_note(cx)).ok();
                    }),
                    "space" if this.stage == Stage::Held => this.toggle_play(cx),
                    "space" => this.stop(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .size_full()
            .px_2()
            .gap_2()
            .child(discard)
            .child(turn)
            .when(recording, |row| row.child(Icon::new(Glyph::Record).size(ui::ICON_SM).flex_none().text_color(palette::danger_ink(cx))))
            .child(div().flex_1().min_w_0().h(px(WAVE_HEIGHT)).overflow_hidden().child(wave)) // lint-allow(raw-px): the waveform's own height, shared with the player that will show it
            .child(clock)
            .children(rate)
            .child(send)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_blinks_near_the_end() {
        assert!((0..20).all(|i| clock_shows(Duration::from_millis(1_000_000 + i * 250))));
        let blinks = |from: u64| (0..8).map(|i| clock_shows(Duration::from_millis(from + i * 250))).collect::<Vec<_>>();
        assert_eq!(blinks(1_170_000), [true, true, false, false, true, true, false, false]);
        assert_eq!(blinks(1_185_000), [true, false, true, false, true, false, true, false]);
    }
}
