// Stream Info Overlay: what a stream is delivering, over its tile while the pointer is on it. The tile redraws with
// every frame, so these need no tick of their own.
use super::*;

// "1920 × 1080 · 60 fps · 24 ms": the frame rate is what arrived in the last second.
fn line(size: Option<(i32, i32)>, fps: Option<usize>, sending: Option<u32>, ping: Option<u32>) -> String {
    let parts = [size.map(|(w, h)| format!("{w} × {h}")), fps.map(|fps| format!("{fps} fps")), sending.map(|bits| format!("{:.1} Mbps", f64::from(bits) / 1_000_000.)), ping.map(|ms| format!("{ms} ms"))];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl Waffle {
    pub(super) fn stream_info(&self, streamer: &str, me: bool, group: SharedString) -> Option<Div> {
        let call = self.call.as_ref().filter(|_| self.prefs.extras.stream_info)?;
        let watched = call.watched(streamer);
        let frame = if me { call.self_view.as_ref().map(|(frame, _)| frame) } else { watched.and_then(|w| w.frame.as_ref()) };
        let size = frame.map(|f| f.size(0)).map(|s| (s.width.0, s.height.0));
        let fps = watched.filter(|_| !me).map(|w| w.arrivals.iter().filter(|at| at.elapsed() < Duration::from_secs(1)).count());
        let said = line(size, fps, me.then(|| call.session.stream_bitrate()), call.stats.as_ref().map(|s| s.ping_ms));
        let label = ui::line(said).text_size(ui::TEXT_XS).text_color(stage::strong()).font_features(ui::tabular());
        // lint-allow(custom-badge): ui::Badge has no ink for text over a picture
        let chip = div().px_2().py_1().squircle(ui::RADIUS_SM).bg(gpui_kit::black().opacity(0.6)).child(label);
        Some(div().absolute().top_2().left_2().max_w_full().invisible().group_hover(group, |s| s.visible()).child(chip))
    }
}

#[cfg(test)]
mod tests {
    use super::line;

    #[test]
    fn only_what_is_known_is_said() {
        assert_eq!(line(Some((1920, 1080)), Some(60), None, Some(24)), "1920 × 1080 · 60 fps · 24 ms");
        assert_eq!(line(None, None, Some(2_440_000), None), "2.4 Mbps");
        assert_eq!(line(None, None, None, None), "");
    }
}
