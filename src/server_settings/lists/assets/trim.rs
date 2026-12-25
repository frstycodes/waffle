// The stretch of a picked sound that goes up: its waveform under two handles, a play button, and the cut itself.
use std::{sync::Arc, time::Duration};

use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Task, canvas, div, px};

use super::dialog::{AssetForm, SOUND_SECONDS};
use crate::{
    audio,
    audio_player::{PITCH, WAVE_HEIGHT, paint_waveform, resample},
    icons::Glyph,
    palette, sounds, ui,
    voice::Resampler,
    voice_message::ogg_file,
};

const RATE: usize = 48_000;
// 20 ms, Opus's usual packet.
const FRAME: usize = RATE / 50;
const BITRATE: i32 = 128_000;
const PACKET_MAX: usize = 4000;
// One level per 10 ms, fine enough for any width the strip has.
const LEVEL: usize = RATE / 100;
const PREVIEW_KEY: &str = "asset-preview";
// The shortest cut the handles allow.
const SHORTEST: f32 = 0.1;

pub(super) struct Trim {
    samples: Arc<Vec<f32>>,
    levels: Vec<u8>,
    // The part kept, as shares of the whole.
    range: (f32, f32),
    // Playing the part, until it ends.
    playing: Option<Task<()>>,
}

impl Trim {
    // Blocking: decodes the whole file. None when it isn't a sound.
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        let (stereo, rate) = audio::decode(bytes).ok()?.stereo();
        let stereo = Resampler::new(rate, RATE as u32).process(&stereo);
        let samples: Vec<f32> = stereo.as_chunks::<2>().0.iter().map(|[l, r]| (l + r) / 2.).collect();
        let peak = |chunk: &[f32]| (chunk.iter().fold(0f32, |top, s| top.max(s.abs())).min(1.).sqrt() * 255.) as u8;
        let levels = samples.chunks(LEVEL).map(peak).collect();
        let seconds = samples.len() as f32 / RATE as f32;
        (seconds > 0.).then(|| Self { samples: Arc::new(samples), levels, range: (0., (SOUND_SECONDS / seconds).min(1.)), playing: None })
    }

    fn seconds(&self) -> f32 {
        self.samples.len() as f32 / RATE as f32
    }

    pub(super) fn whole(&self) -> bool {
        self.range == (0., 1.)
    }

    fn part(&self) -> std::ops::Range<usize> {
        let at = |share: f32| ((share * self.samples.len() as f32) as usize).min(self.samples.len());
        at(self.range.0)..at(self.range.1)
    }

    // The part, ready to be written as a file off the UI thread.
    pub(super) fn cut(&self) -> impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static + use<> {
        let (samples, part) = (self.samples.clone(), self.part());
        move || encode(&samples[part])
    }
}

fn encode(samples: &[f32]) -> Result<Vec<u8>, String> {
    let mut encoder = opus::Encoder::new(RATE as u32, opus::Channels::Mono, opus::Application::Audio).map_err(|e| e.to_string())?;
    encoder.set_bitrate(opus::Bitrate::Bits(BITRATE)).map_err(|e| e.to_string())?;
    let packets: Result<Vec<Vec<u8>>, _> = samples
        .chunks(FRAME)
        .map(|chunk| {
            let mut frame = chunk.to_vec();
            frame.resize(FRAME, 0.);
            encoder.encode_vec_float(&frame, PACKET_MAX)
        })
        .collect();
    Ok(ogg_file(&packets.map_err(|e| e.to_string())?, FRAME))
}

// The range as dragged, no longer than Discord takes: the end that stayed put follows the one that moved.
fn within(was: (f32, f32), now: (f32, f32), longest: f32) -> (f32, f32) {
    if now.1 - now.0 <= longest {
        return now;
    }
    if now.0 == was.0 { (now.1 - longest, now.1) } else { (now.0, now.0 + longest) }
}

impl Drop for Trim {
    fn drop(&mut self) {
        if self.playing.is_some() {
            sounds::stop_clip(PREVIEW_KEY.into());
        }
    }
}

impl AssetForm {
    fn set_range(&mut self, now: (f32, f32), cx: &mut Context<Self>) {
        let Some(trim) = &mut self.trim else { return };
        let range = within(trim.range, now, SOUND_SECONDS / trim.seconds());
        if range != trim.range {
            trim.range = range;
            self.stop_sound();
            cx.notify();
        }
    }

    fn stop_sound(&mut self) {
        if self.trim.as_mut().is_some_and(|t| t.playing.take().is_some()) {
            sounds::stop_clip(PREVIEW_KEY.into());
        }
    }

    fn play_sound(&mut self, cx: &mut Context<Self>) {
        if self.trim.as_ref().is_some_and(|t| t.playing.is_some()) {
            self.stop_sound();
            return cx.notify();
        }
        let volume = self.volume;
        let Some(trim) = &mut self.trim else { return };
        let (cut, length) = (trim.cut(), Duration::from_secs_f32(trim.part().len() as f32 / RATE as f32));
        trim.playing = Some(cx.spawn(async move |form, cx| {
            let made = cx.background_executor().spawn(async move { cut() }).await;
            if let Ok(bytes) = made {
                sounds::play_clip(PREVIEW_KEY.into(), bytes.into(), volume);
                cx.background_executor().timer(length).await;
            }
            form.update(cx, |form, cx| {
                if let Some(trim) = &mut form.trim {
                    trim.playing = None;
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(super) fn trimmer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let trim = self.trim.as_ref()?;
        let (levels, ink) = (trim.levels.clone(), palette::muted(cx));
        let wave = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let bars = (f32::from(bounds.size.width) / PITCH).floor() as usize;
                paint_waveform(bounds, &resample(&levels, bars), 0., ink, ink, window);
            },
        )
        .size_full();
        let form = cx.weak_entity();
        let strip = ui::SliderRange::new("asset-trim").value(trim.range).min_gap((SHORTEST / trim.seconds()).min(1.)).content(wave).on_value_change(move |value, _, cx| drop(form.update(cx, |form, cx| form.set_range(value, cx))));
        let playing = trim.playing.is_some();
        let play = ui::Button::new("asset-play")
            .variant(ui::ButtonVariant::Secondary)
            .size(ui::ButtonSize::IconLg)
            .icon(if playing { Glyph::Pause } else { Glyph::Play })
            .tooltip_text(if playing { "Stop" } else { "Play" })
            .on_click(cx.listener(|form, _, _, cx| form.play_sound(cx)));
        let kept = trim.part().len() as f32 / RATE as f32;
        let detail = if trim.seconds() > SOUND_SECONDS { format!("{kept:.1} of {SOUND_SECONDS} seconds. Drag the handles to pick the part to keep.") } else { format!("{kept:.1} seconds") };
        let row = ui::row()
            .gap_3()
            .child(div().flex_none().child(play))
            .child(div().flex_1().min_w_0().h(px(WAVE_HEIGHT)).child(strip)); // lint-allow(raw-px): the waveform's own height, shared with the audio player
        Some(ui::Field::new("Sound", cx).child(row).child(ui::FieldDescription::new(detail, None, cx)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_that_stayed_follows_the_one_dragged_too_far() {
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.001 && (a.1 - b.1).abs() < 0.001;
        assert!(near(within((0., 0.5), (0., 0.7), 0.5), (0.2, 0.7)));
        assert!(near(within((0.5, 1.), (0.3, 1.), 0.5), (0.3, 0.8)));
        assert!(near(within((0., 0.5), (0.1, 0.5), 0.5), (0.1, 0.5)));
    }

    #[test]
    fn a_long_sound_is_cut_to_what_discord_takes() {
        let tone: Vec<f32> = (0..RATE * 8).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
        let trim = Trim::read(&encode(&tone).unwrap()).unwrap();
        assert!(!trim.whole());
        let made = trim.cut()().unwrap();
        let length = audio::decode(&made).unwrap().duration().as_secs_f32();
        assert!((length - SOUND_SECONDS).abs() < 0.05, "{length}");
        assert!(Trim::read(b"hello").is_none());
    }
}
