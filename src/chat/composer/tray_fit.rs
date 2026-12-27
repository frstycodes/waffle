// A waiting file's second line: its size, or how compressing it is going and how it came out.
use super::*;
use crate::ui::Icon;
use crate::attachments::{Fit, Look, PendingFile, watch::Tier};

pub(super) fn size_line(i: usize, file: &PendingFile, limit: u64, cx: &App) -> AnyElement {
    let limit = format_size(limit);
    let line = ui::row()
        .id(SharedString::from(format!("tray-fit-{i}")))
        .gap_1()
        .text_size(ui::TEXT_XS)
        .text_color(palette::faint(cx));
    match file.fit {
        Fit::Original => line.child(format_size(file.size)).into_any_element(),
        Fit::Compressing { done } => {
            let label = if done > 0 { format!("Compressing… {done}%") } else { "Compressing…".into() };
            line.child(ui::Spinner::new(SharedString::from(format!("tray-compressing-{i}")), palette::faint(cx), 10.))
                .child(label)
                .into_any_element()
        }
        Fit::Compressed { from, look: Some(look) } if look.tier <= Tier::Blurry => line
            .text_color(palette::warning_ink(cx))
            .tooltip(ui::Tooltip::text(format!("Compressed to fit your {limit} upload limit, so it may be hard to watch. Clip it to keep it sharp, or send the original with your cloud storage.")))
            .child(Icon::new(Glyph::Warning).size(ui::ICON_XS))
            .child(ui::line(describe(look)))
            .child(div().text_color(palette::faint(cx)).child(format!("· {}", format_size(from))))
            .into_any_element(),
        Fit::Compressed { from, look } => {
            let how = look.map(|l| format!(" It looks {}.", describe(l).to_lowercase())).unwrap_or_default();
            line.tooltip(ui::Tooltip::text(format!("Compressed to fit your {limit} upload limit. The original is too big to send.{how}")))
                .child(format_size(from))
                .child(Icon::new(Glyph::ArrowRight).size(ui::ICON_XS))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette::accent_ink(cx))
                        .child(format_size(file.size)),
                )
                .into_any_element()
        }
        // Its storage was unlinked while it waited; a linked one draws its own line (cloud/pick.rs).
        Fit::Cloud => line.child(format_size(file.size)).child(ui::line("· no storage linked")).into_any_element(),
        #[cfg(feature = "p2p")]
        Fit::P2p => line
            .text_color(palette::accent_ink(cx))
            .tooltip(ui::Tooltip::text(format!("Over your {limit} upload limit, so it goes from your computer with Waffle P2P. People download it from you, and from each other.")))
            .child(Icon::new(Glyph::P2p).size(ui::ICON_XS))
            .child(ui::line(format!("Waffle P2P · {}", format_size(file.size))))
            .into_any_element(),
        Fit::TooLong => line
            .text_color(palette::danger_ink(cx))
            .tooltip(ui::Tooltip::text(format!("Even at the lowest quality it won't fit your {limit} upload limit. Clip it, or send the original with your cloud storage.")))
            .child(Icon::new(Glyph::WarningCircle).size(ui::ICON_XS))
            .child(ui::line("Too long to fit"))
            .into_any_element(),
    }
}

// "Soft · 360p"
fn describe(look: Look) -> String {
    format!("{} · {}p", look.tier.label(), look.short_side)
}

// A picture or video over the limit goes either way: compressed to upload, or as it is to your own storage (or with
// Waffle P2P).
pub(super) fn original_switch(i: usize, file: &PendingFile, cx: &mut Context<Waffle>) -> Vec<AnyElement> {
    if !crate::attachments::compressible(file) {
        return Vec::new();
    }
    let button = |key: &str, glyph: Glyph, tip: &'static str| ui::Button::new(SharedString::from(format!("{key}-{i}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(glyph).tooltip_text(tip);
    if file.fit.elsewhere() {
        return vec![button("compress-file", Glyph::FullscreenExit, "Compress Instead").on_click(cx.listener(move |this, _, _, cx| this.compress_instead(i, cx))).into_any_element()];
    }
    if file.fit == Fit::Original {
        return Vec::new();
    }
    let mut ways = Vec::new();
    if crate::cloud::rclone::supported() {
        let source = file.source.clone();
        ways.push(button("cloud-file", Glyph::Cloud, "Send Original with Cloud Storage").on_click(cx.listener(move |this, _, window, cx| this.send_with_cloud(&source, window, cx))).into_any_element());
    }
    #[cfg(feature = "p2p")]
    ways.push(button("p2p-file", Glyph::P2p, "Send Original with Waffle P2P").on_click(cx.listener(move |this, _, _, cx| this.send_original(i, Fit::P2p, cx))).into_any_element());
    ways
}
