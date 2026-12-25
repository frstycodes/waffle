//! How wide a menu's card has to be: its usual width, or more when a row's label needs it beside its key caps or its box.
use gpui_kit::{App, Window, component::ActiveTheme};

use super::*;

// A label past this truncates rather than stretching the card across the window.
const MOST: f32 = 400.;
// The same beside a box, where the label may be somebody's long role name.
const MOST_CHECKED: f32 = 320.;

// `usual`, widened until a row with its shortcut or a box at the end has room for the whole label.
pub(super) fn fitting(entries: &[Entry], usual: f32, window: &Window, cx: &App) -> f32 {
    let lead = if entries.iter().any(Entry::has_lead) { LEAD + ui::MENU_ROW_GAP } else { 0. };
    let needed = entries.iter().filter_map(|entry| {
        let Entry::Item(item) = entry else { return None };
        let (end, most) = match (item.shortcut, item.mark) {
            (Some(combo), _) => (caps_width(combo, window, cx), MOST),
            (None, Some(Mark::Check(_) | Mark::RadioButton(_))) => (ui::Checkbox::SIZE, MOST_CHECKED),
            (None, Some(Mark::Radio(_)) | None) => return None,
        };
        // One spare pixel, so rounding never cuts the last letter.
        Some(((2. * (f32::from(ui::HAIRLINE) + SURFACE_INSET + ui::MENU_ROW_PAD) + lead + label_width(&item.label, window, cx) + ui::MENU_ROW_GAP + end).ceil() + 1.).min(most))
    });
    needed.fold(usual, f32::max)
}

fn label_width(label: &SharedString, window: &Window, cx: &App) -> f32 {
    let mut style = window.text_style();
    style.font_family = cx.theme().font_family.clone();
    style.font_weight = FontWeight::NORMAL;
    window.text_system().layout_line(label, ui::TEXT_SM, &[style.to_run(label.len())], None).width.into()
}

fn caps_width(combo: &str, window: &Window, cx: &App) -> f32 {
    let keys: Vec<f32> = crate::feed_keys::platform_combo(combo).split('+').map(|key| ui::Kbd::width(&crate::settings::key_name(key), window, cx)).collect();
    keys.iter().sum::<f32>() + ui::KBD_GAP * keys.len().saturating_sub(1) as f32
}
