// What goes out: Discord's two presets, or Custom's own resolution and frame rate.
use super::*;
use crate::call::{CLEARER, SMOOTHER, quality_label};

const RESOLUTIONS: [(u32, &str); 5] = [(480, "480p"), (720, "720p"), (1080, "1080p"), (1440, "1440p"), (0, "Source")];
const RATES: [(u32, &str); 4] = [(5, "5 fps"), (15, "15 fps"), (30, "30 fps"), (60, "60 fps")];
const PRESETS: [&str; 3] = ["Smoother Video", "Clearer Text", "Custom"];
const CUSTOM: usize = 2;

// Which tab the saved quality is; Custom stays once picked, though its values match a preset's.
fn preset(quality: (u32, u32), custom: bool) -> usize {
    match quality {
        _ if custom => CUSTOM,
        SMOOTHER => 0,
        CLEARER => 1,
        _ => CUSTOM,
    }
}

// One option of the window: its name and what it does at the left edge; the caller adds its control, which ends at
// the right one.
pub(super) fn option_row(name: &'static str, caption: Option<SharedString>, cx: &gpui_kit::App) -> Div {
    let name = div().font_weight(FontWeight::NORMAL).text_color(palette::strong(cx)).child(name);
    let caption = caption.map(|text| ui::line(text).text_size(ui::TEXT_XS).text_color(palette::muted(cx)));
    ui::row().min_h_8().gap_3().child(ui::col().flex_1().child(name).children(caption))
}

impl Waffle {
    pub(super) fn share_quality(&self, picker: &SharePicker, cx: &mut Context<Self>) -> impl IntoElement {
        let quality = (self.prefs.stream_resolution, self.prefs.stream_fps);
        let chosen = preset(quality, picker.custom);
        let this = cx.weak_entity();
        let presets = ui::Tabs::new("share-preset").labels(&PRESETS).value(chosen).on_value_change(move |i, _, cx| {
            _ = this.update(cx, |this, cx| {
                if let Some(picker) = &mut this.share_picker {
                    picker.custom = i == CUSTOM;
                }
                let (resolution, fps) = [SMOOTHER, CLEARER].get(i).copied().unwrap_or((this.prefs.stream_resolution, this.prefs.stream_fps));
                this.update_prefs(cx, |p| (p.stream_resolution, p.stream_fps) = (resolution, fps));
                cx.notify(); // lint-allow(global-notify): the picker is an overlay, which only follows the app
            });
        });
        let caption = (chosen != CUSTOM).then(|| quality_label(quality.0, quality.1).into());
        let head = ui::col().gap_2().child(option_row("Stream Quality", caption, cx).child(presets));
        if chosen != CUSTOM {
            return head;
        }
        let (this, that) = (cx.weak_entity(), cx.weak_entity());
        let resolutions = ui::Tabs::new("share-resolution").labels(&RESOLUTIONS.map(|(_, l)| l)).value(RESOLUTIONS.iter().position(|(v, _)| *v == quality.0).unwrap_or(2)).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| this.update_prefs(cx, |p| p.stream_resolution = RESOLUTIONS[i].0)).ok();
        });
        let rates = ui::Tabs::new("share-rate").labels(&RATES.map(|(_, l)| l)).value(RATES.iter().position(|(v, _)| *v == quality.1).unwrap_or(2)).on_value_change(move |i, _, cx| {
            that.update(cx, |this, cx| this.update_prefs(cx, |p| p.stream_fps = RATES[i].0)).ok();
        });
        head.child(option_row("Resolution", None, cx).child(resolutions)).child(option_row("Frame rate", None, cx).child(rates))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_shows_until_custom_is_picked() {
        assert_eq!(preset(SMOOTHER, false), 0);
        assert_eq!(preset(CLEARER, false), 1);
        assert_eq!(preset(SMOOTHER, true), CUSTOM);
        assert_eq!(preset((1080, 30), false), CUSTOM);
    }
}
