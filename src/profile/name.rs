// A person's name in their display-name style (font, effect colours) on one line that ends in an ellipsis.
use std::rc::Rc;

use gpui_kit::{Div, Hsla, ParentElement, SharedString, Stateful, Styled};

use crate::{
    chat::readable_on,
    discord::{NameEffect, NameStyle},
    palette,
    ui::{self, TextEffect},
};

// How much of a style shows: its font always, its effect still or playing. Discord keeps names in a feed plain until
// their row is hovered.
#[derive(Clone)]
pub(crate) enum NameShow {
    Plain,
    Still,
    Playing(SharedString),
}

// Toon's letters stand on their own dark outline, so they're read against this (#333), not the surface.
const TOON_GROUND: u32 = 0x333333;

// `name` in `style` over `ground`, which the colours are kept readable against. A name with no style is plain
// text; the caller colours and sizes the line.
pub(crate) fn styled_name(name: &str, style: Option<&NameStyle>, ground: Hsla, show: NameShow) -> Div {
    let effect = style.and_then(|style| effect(style, ground));
    // Gummy's letters keep their own width, as each moves alone.
    let apart = matches!(effect, Some(TextEffect::Gummy(_)));
    let line = match (effect, show) {
        (None, _) | (_, NameShow::Plain) => ui::line(name.to_owned()),
        (Some(effect), show) => {
            let text = ui::EffectText::new(name.to_owned(), effect);
            let text = match show {
                NameShow::Playing(key) => text.playing(key),
                NameShow::Plain | NameShow::Still => text,
            };
            ui::row().child(text)
        }
    };
    let line = if apart { line.font_features(ui::unkerned()) } else { line };
    crate::name_fonts::styled(line, style)
}

// `styled_name` that shows the whole name in a tooltip when it's cut.
pub(crate) fn styled_name_truncating(key: impl Into<SharedString>, name: &str, style: Option<&NameStyle>, ground: Hsla, show: NameShow) -> Stateful<Div> {
    crate::name_fonts::styled(ui::truncating_line(key, name.to_owned(), styled_name(name, style, ground, show)), style)
}

// A style's effect in its own colours or Discord's defaults, each stepped until it reads on `ground` as Discord's
// client does (3:1, 2.5:1 for the multi-colour fills). None for solid without a colour, which is plain text.
fn effect(style: &NameStyle, ground: Hsla) -> Option<TextEffect> {
    let colors = if style.colors.is_empty() { default_colors(style.effect) } else { &style.colors };
    let ratio = if matches!(style.effect, NameEffect::Gradient | NameEffect::Glow | NameEffect::Prism) { 2.5 } else { 3. };
    let ground = if style.effect == NameEffect::Toon { palette::data_color(TOON_GROUND) } else { ground };
    let inks: Rc<[Hsla]> = colors.iter().map(|c| readable_on(palette::data_color(*c), ground, ratio)).collect();
    let main = *inks.first()?;
    let lit = |by: f32| Hsla { l: (main.l * by).min(1.), ..main };
    Some(match style.effect {
        NameEffect::Solid => TextEffect::Solid(main),
        NameEffect::Gradient | NameEffect::Glow => TextEffect::Gradient(inks),
        NameEffect::Prism => TextEffect::Prism(inks),
        NameEffect::Gummy => TextEffect::Gummy(inks),
        NameEffect::Neon => TextEffect::Neon {
            main,
            flicker: Hsla { s: (main.s * 1.1 + 0.1).min(1.), l: 0.85, ..main },
            outline: Hsla { s: (main.s * 1.2).min(1.), l: (main.l + 0.1).min(0.6), ..main },
        },
        NameEffect::Toon => TextEffect::Toon { main, lighter: lit(1.2), lightest: lit(1.6), outline: Hsla { l: (main.l * 0.4).max(0.12), ..main } },
        NameEffect::Pop => TextEffect::Pop { main, lighter: lit(1.2), outline: lit(0.2) },
    })
}

// A style sent without colours draws its effect's defaults (Discord's web client, 2026-11-19); solid's is
// the theme's own text colour.
fn default_colors(effect: NameEffect) -> &'static [u32] {
    match effect {
        NameEffect::Solid => &[],
        NameEffect::Gradient | NameEffect::Glow => &[0x2AAEA6, 0xFFC490],
        NameEffect::Gummy => &[0xE9A9D5, 0xA9DDF0, 0xB9A7EE, 0xB9EACB],
        NameEffect::Prism => &[0xFE9242, 0x35EC7E, 0xFFE047, 0xFF4CD2, 0x5865F2],
        NameEffect::Toon => &[0xF42098],
        NameEffect::Neon => &[0x691DED],
        NameEffect::Pop => &[0x0FCF86],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(kind: NameEffect, colors: Vec<u32>, ground: u32) -> Option<TextEffect> {
        effect(&NameStyle { font: 11, effect: kind, colors }, palette::data_color(ground))
    }

    #[test]
    fn a_style_keeps_readable_and_falls_back_to_its_defaults() {
        let light = palette::data_color(0xFFFFFF);
        let Some(TextEffect::Solid(ink)) = drawn(NameEffect::Solid, vec![0xFFFF00], 0xFFFFFF) else { panic!("solid") };
        assert!(palette::contrast(ink, light) >= 3., "yellow darkened on white");
        assert!(drawn(NameEffect::Solid, vec![], 0x1E1F22).is_none(), "solid without colours keeps the theme's");
        let Some(TextEffect::Prism(inks)) = drawn(NameEffect::Prism, vec![], 0x1E1F22) else { panic!("prism") };
        assert_eq!(inks.len(), 5);
    }

    #[test]
    fn toon_is_read_against_its_own_outline() {
        assert!(drawn(NameEffect::Toon, vec![0xFFE047], 0xFFFFFF) == drawn(NameEffect::Toon, vec![0xFFE047], 0x1E1F22));
    }
}
