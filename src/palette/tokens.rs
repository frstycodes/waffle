// The app's colours by role: one set of greys, text and status colours a theme, and the coat's accent over them.
use std::sync::LazyLock;

use super::{from_oklch, to_oklch};
use crate::coat::{Coat, Shades};

// One theme's colours by role.
pub(super) struct Tokens {
    // Surfaces, deepest to highest: server rail, sidebar, page, raised (dialogs, cards), overlay (menus).
    pub(super) rail: u32,
    pub(super) sidebar: u32,
    pub(super) page: u32,
    pub(super) raised: u32,
    pub(super) group: u32,
    pub(super) overlay: u32,
    pub(super) strong: u32,
    pub(super) text: u32,
    pub(super) muted: u32,
    pub(super) faint: u32,
    pub(super) accent: u32,
    pub(super) accent_hover: u32,
    pub(super) accent_press: u32,
    pub(super) on_accent: u32,
    pub(super) accent_mark: u32,
    pub(super) on_accent_mark: u32,
    pub(super) accent_ink: u32,
    // The mark, and the dog in a picture.
    pub(super) dog: u32,
    pub(super) alert: u32,
    pub(super) danger_ink: u32,
    pub(super) online: u32,
    pub(super) online_ink: u32,
    pub(super) streaming_ink: u32,
    pub(super) idle: u32,
    pub(super) info_ink: u32,
    pub(super) warning_ink: u32,
    pub(super) link: u32,
    // The unfilled part of sliders, progress and switches; opaque so overlapping pieces never double up.
    pub(super) track: u32,
    // Translucent fills over any surface: white in the dark theme, ink in the light one.
    pub(super) ink_wash: u32,
    pub(super) hover: f32,
    pub(super) press: f32,
    pub(super) selected: f32,
    pub(super) line: f32,
    pub(super) line_strong: f32,
    // The accent as a tint.
    pub(super) accent_soft: (u32, f32),
    pub(super) shade: u32,
    pub(super) shimmer: (u32, f32),
    pub(super) seg_track: (u32, f32),
    pub(super) seg_thumb: (u32, f32),
}

// Past the hover by this much, in OKLCH lightness; further on light, and the darkest labels stop reading.
const PRESS_STEP: f32 = 0.035;
const PRESS_STEP_LIGHT: f32 = 0.012;

fn lighter(color: u32, by: f32) -> u32 {
    let (l, c, h) = to_oklch(color);
    from_oklch((l + by).clamp(0., 1.), c, h)
}

fn between(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |out, shift| {
        let (a, b) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        out | ((a + (b - a) * t).round() as u32) << shift
    })
}

const DARK: Tokens = Tokens {
    rail: 0x0A0B0D,
    sidebar: 0x111213,
    page: 0x17181A,
    raised: 0x202224,
    group: 0x25272A,
    overlay: 0x26282A,
    strong: 0xF3F5F8,
    text: 0xD4D8DD,
    muted: 0xA0A5AC,
    faint: 0x8B8F97,
    danger_ink: 0xFF7A8C,
    online: 0x3EC87D,
    online_ink: 0x59D38C,
    streaming_ink: 0xA98BFF,
    idle: 0xF2B036,
    info_ink: 0x65B4E9,
    warning_ink: 0xF3B94C,
    link: 0x6AABF1,
    track: 0x33353A,
    ink_wash: 0xFFFFFF,
    hover: 0.05,
    press: 0.09,
    selected: 0.08,
    line: 0.08,
    line_strong: 0.14,
    shade: 0x000000,
    shimmer: (0xFFFFFF, 0.06),
    seg_track: (0x000000, 0.3),
    seg_thumb: (0xFFFFFF, 0.15),
    alert: ALERT,
    on_accent_mark: 0,
    accent_soft: (0, 0.16),
    // The coat's, filled in by `dye`.
    accent: 0,
    accent_hover: 0,
    accent_press: 0,
    on_accent: 0,
    accent_mark: 0,
    accent_ink: 0,
    dog: 0,
};

const LIGHT: Tokens = Tokens {
    rail: 0xDEE0E3,
    sidebar: 0xECEEF0,
    page: 0xF8F9FB,
    raised: 0xFDFDFE,
    // Darker than the page, not lighter: a borderless group one step lighter than F8F9FB can't be seen.
    group: 0xF0F1F3,
    overlay: 0xFEFEFF,
    strong: 0x14161A,
    text: 0x2B2E32,
    muted: 0x55585E,
    faint: 0x5D6166,
    danger_ink: 0xB0182F,
    online: 0x00A159,
    online_ink: 0x00723B,
    streaming_ink: 0x7C3AED,
    idle: 0xDA950B,
    info_ink: 0x0068A7,
    warning_ink: 0x975800,
    link: 0x1F6BBF,
    track: 0xD1D4DA,
    ink_wash: 0x2B2E32,
    hover: 0.06,
    press: 0.1,
    selected: 0.09,
    line: 0.1,
    line_strong: 0.18,
    shade: 0x2B2E32,
    shimmer: (0xFFFFFF, 0.6),
    seg_track: (0x2B2E32, 0.1),
    seg_thumb: (0xFFFFFF, 1.),
    alert: ALERT,
    // A tick or a knob on the accent, which is deep in every coat's light look.
    on_accent_mark: 0xFFFFFF,
    // Deeper than dark's: these accents are light, and a thin tint of one is lost on a light page.
    accent_soft: (0, 0.24),
    // The coat's, filled in by `dye`.
    accent: 0,
    accent_hover: 0,
    accent_press: 0,
    on_accent: 0,
    accent_mark: 0,
    accent_ink: 0,
    dog: 0,
};

// What asks for you: counts, LIVE.
const ALERT: u32 = 0xDB2B33;

fn dye(s: &Shades, dark: bool) -> Tokens {
    let base = if dark { DARK } else { LIGHT };
    Tokens {
        accent: s.fill,
        accent_hover: s.fill_hover,
        accent_press: if dark { lighter(s.fill, -PRESS_STEP) } else { lighter(s.fill_hover, -PRESS_STEP_LIGHT) },
        on_accent: s.on_fill,
        accent_mark: s.mark,
        on_accent_mark: if dark { s.on_fill } else { base.on_accent_mark },
        accent_ink: s.accent_ink,
        dog: s.dog,
        accent_soft: (s.fill, base.accent_soft.1),
        ..base
    }
}

// High contrast (Discord's "bold colors and sharp contrast"): secondary text steps up a rung (muted takes
// the text colour, faint takes muted), hairlines take the strong line, and fills and strong lines deepen.
const HIGH_CONTRAST_FILL: f32 = 1.75;

fn high_contrast(t: Tokens) -> Tokens {
    Tokens {
        muted: t.text,
        // A deeper chosen row needs deeper ink than the quiet text to read on it.
        faint: between(t.strong, t.muted, 0.6),
        hover: t.hover * HIGH_CONTRAST_FILL,
        press: t.press * HIGH_CONTRAST_FILL,
        selected: t.selected * HIGH_CONTRAST_FILL,
        line: t.line_strong,
        line_strong: t.line_strong * 1.5,
        ..t
    }
}

// A coat's four looks.
pub(super) struct Wardrobe {
    pub(super) dark: Tokens,
    pub(super) light: Tokens,
    pub(super) dark_hc: Tokens,
    pub(super) light_hc: Tokens,
}

// In `Coat`'s order.
pub(super) static WARDROBE: LazyLock<[Wardrobe; Coat::ALL.len()]> = LazyLock::new(|| {
    let mut coats = Coat::ALL;
    coats.sort_by_key(|coat| *coat as usize);
    coats.map(|coat| {
        let of = |dark: bool| dye(coat.shades(dark), dark);
        Wardrobe { dark: of(true), light: of(false), dark_hc: high_contrast(of(true)), light_hc: high_contrast(of(false)) }
    })
});

pub(super) fn look(coat: Coat, dark: bool, high_contrast: bool) -> &'static Tokens {
    let wardrobe = &WARDROBE[coat as usize];
    match (dark, high_contrast) {
        (true, false) => &wardrobe.dark,
        (false, false) => &wardrobe.light,
        (true, true) => &wardrobe.dark_hc,
        (false, true) => &wardrobe.light_hc,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The roles design/tokens.css repeats for the default coat, under the names it gives them.
    fn mirrored(t: &Tokens) -> [(&'static str, u32); 24] {
        [
            ("bg-rail", t.rail),
            ("bg-sidebar", t.sidebar),
            ("bg-page", t.page),
            ("bg-raised", t.raised),
            ("bg-group", t.group),
            ("bg-overlay", t.overlay),
            ("text-strong", t.strong),
            ("text", t.text),
            ("text-muted", t.muted),
            ("text-faint", t.faint),
            ("logo", t.dog),
            ("accent", t.accent),
            ("accent-hover", t.accent_hover),
            ("accent-press", t.accent_press),
            ("on-accent", t.on_accent),
            ("accent-mark", t.accent_mark),
            ("accent-ink", t.accent_ink),
            ("link", t.link),
            ("alert", t.alert),
            ("danger-ink", t.danger_ink),
            ("online", t.online),
            ("online-ink", t.online_ink),
            ("idle", t.idle),
            ("track-rest", t.track),
        ]
    }

    #[test]
    fn the_design_tokens_mirror_the_default_coat() {
        let css = include_str!("../../design/tokens.css");
        for (dark, theme) in [(true, "[data-theme=\"dark\"]"), (false, "[data-theme=\"light\"]"), (false, ":root:not([data-theme])")] {
            let block = css.split(theme).nth(1).and_then(|rest| rest.split('}').next()).expect("the theme's block");
            let soft = format!("--accent-soft: rgb(from var(--accent) r g b / {:.2});", look(Coat::default(), dark, false).accent_soft.1);
            assert!(block.contains(&soft), "design/tokens.css {theme} should say {soft}");
            for (name, color) in mirrored(look(Coat::default(), dark, false)) {
                let line = format!("--{name}: #{color:06x};");
                assert!(block.contains(&line), "design/tokens.css {theme} should say {line}");
            }
        }
    }

    #[test]
    #[ignore = "prints what design/tokens.css should say"]
    fn print_the_design_tokens() {
        for dark in [true, false] {
            for (name, color) in mirrored(look(Coat::default(), dark, false)) {
                println!("TOK {dark} {name} #{color:06x}");
            }
        }
    }
}
