// What our screen share is sending, beside its name in the voice panel: a view of its own, so its tick redraws
// this text and not the panel.
use gpui_kit::{AnyView, Render, WeakEntity};

use super::*;

const EVERY: Duration = Duration::from_secs(1);

struct LiveRate {
    waffle: WeakEntity<Waffle>,
    rate: u32,
    _tick: gpui_kit::Task<()>,
}

pub(super) fn live_rate(waffle: WeakEntity<Waffle>, window: &mut Window, cx: &mut App) -> AnyView {
    window.use_keyed_state("stream-live-rate", cx, |_, cx| LiveRate::new(waffle, cx)).into()
}

impl LiveRate {
    fn new(waffle: WeakEntity<Waffle>, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let alive = this.update(cx, |this, cx| {
                    let rate = this.waffle.upgrade().and_then(|w| Some(w.read(cx).call.as_ref()?.session.stream_bitrate())).unwrap_or(0);
                    if rate_text(rate) != rate_text(this.rate) {
                        this.rate = rate;
                        cx.notify(); // lint-allow(waffle-notify): `cx` is this small view's own, and it redraws only its text
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        Self { waffle, rate: 0, _tick: tick }
    }
}

impl Render for LiveRate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("LiveRate");
        ui::line(rate_text(self.rate).unwrap_or_default()).text_size(ui::TEXT_XS).text_color(palette::faint(cx)).font_features(tabular())
    }
}

// "2.4 Mbps", "640 kbps"; nothing while nothing goes out.
fn rate_text(bits: u32) -> Option<String> {
    match bits {
        0..1_000 => None,
        1_000..1_000_000 => Some(format!("{} kbps", bits / 1_000)),
        _ => Some(format!("{:.1} Mbps", f64::from(bits) / 1_000_000.)),
    }
}

#[cfg(test)]
mod tests {
    use super::rate_text;

    #[test]
    fn a_rate_reads_in_its_own_unit() {
        assert_eq!(rate_text(0), None);
        assert_eq!(rate_text(640_400).as_deref(), Some("640 kbps"));
        assert_eq!(rate_text(2_440_000).as_deref(), Some("2.4 Mbps"));
    }
}
