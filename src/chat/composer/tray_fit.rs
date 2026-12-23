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
            .tooltip(ui::Tooltip::text(format!("Compressed to fit your {limit} upload limit, so it may be hard to watch. Clip it to keep it sharp, or send the original with Waffle P2P.")))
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
        Fit::P2p => line
            .text_color(palette::accent_ink(cx))
            .tooltip(ui::Tooltip::text(format!("Over your {limit} upload limit, so it goes from your computer with Waffle P2P. People download it from you, and from each other.")))
            .child(Icon::new(Glyph::P2p).size(ui::ICON_XS))
            .child(ui::line(format!("Waffle P2P · {}", format_size(file.size))))
            .into_any_element(),
        Fit::TooLong => line
            .text_color(palette::danger_ink(cx))
            .tooltip(ui::Tooltip::text(format!("Even at the lowest quality it won't fit your {limit} upload limit. Clip it, or send the original with Waffle P2P.")))
            .child(Icon::new(Glyph::WarningCircle).size(ui::ICON_XS))
            .child(ui::line("Too long to fit"))
            .into_any_element(),
    }
}

// "Soft · 360p"
fn describe(look: Look) -> String {
    format!("{} · {}p", look.tier.label(), look.short_side)
}

// A video over the limit goes either way: compressed to upload, or as it is with Waffle P2P.
pub(super) fn p2p_switch(i: usize, file: &PendingFile, cx: &mut Context<Waffle>) -> Option<AnyElement> {
    if !crate::attachments::clippable(&file.source) {
        return None;
    }
    let button = |key: &str, glyph: Glyph, tip: &'static str| ui::Button::new(SharedString::from(format!("{key}-{i}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconXs).icon(glyph).tooltip_text(tip);
    match file.fit {
        Fit::Original => None,
        Fit::P2p => Some(button("compress-file", Glyph::FullscreenExit, "Compress Instead").on_click(cx.listener(move |this, _, _, cx| this.compress_instead(i, cx))).into_any_element()),
        Fit::Compressing { .. } | Fit::Compressed { .. } | Fit::TooLong => {
            Some(button("p2p-file", Glyph::P2p, "Send Original with Waffle P2P").on_click(cx.listener(move |this, _, _, cx| this.send_with_p2p(i, cx))).into_any_element())
        }
    }
}
