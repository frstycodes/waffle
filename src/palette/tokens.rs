// Each coat's colours by role, worked out once from its day and night shades.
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
    // The accent as a tint, which over the page gives the coat's own `tint`.
    pub(super) accent_soft: (u32, f32),
    pub(super) shade: u32,
    pub(super) shimmer: (u32, f32),
    pub(super) seg_track: (u32, f32),
    pub(super) seg_thumb: (u32, f32),
}

// How far a surface the coats don't name sits from the one it's worked out from, in OKLCH lightness.
const RAIL_STEP: f32 = 0.03;
const RAIL_STEP_LIGHT: f32 = 0.045;
const OVERLAY_STEP: f32 = 0.015;
const PRESS_STEP: f32 = 0.035;
// Past the hover by this much; further, and the darkest labels stop reading.
const PRESS_STEP_LIGHT: f32 = 0.012;
const TRACK_STEP: f32 = 0.07;
const TRACK_STEP_LIGHT: f32 = 0.09;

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

// How much of `fill` over `page` comes closest to `tint`, over the three channels.
fn share(fill: u32, page: u32, tint: u32) -> f32 {
    let (mut along, mut whole) = (0., 0.);
    for shift in [16, 8, 0] {
        let at = |color: u32| ((color >> shift) & 0xFF) as f32;
        let span = at(fill) - at(page);
        along += (at(tint) - at(page)) * span;
        whole += span * span;
    }
    (along / whole).clamp(0., 1.)
}

fn dye(s: &Shades, dark: bool) -> Tokens {
    let common = |t: Tokens| Tokens {
        sidebar: s.side,
        page: s.page,
        group: s.raise,
        strong: s.ink,
        text: between(s.ink, s.mute, 0.12),
        muted: s.mute,
        faint: between(s.mute, s.page, if dark { 0.1 } else { 0.02 }),
        accent: s.fill,
        accent_hover: s.fill_hover,
        on_accent: s.on_fill,
        accent_mark: s.mark,
        accent_ink: s.accent_ink,
        dog: s.dog,
        alert: s.alert,
        danger_ink: s.danger_ink,
        online: s.online,
        link: s.link,
        accent_soft: (s.fill, share(s.fill, s.page, s.tint)),
        ..t
    };
    if dark { common(night(s)) } else { common(day(s)) }
}

const BLANK: Tokens = Tokens {
    rail: 0,
    sidebar: 0,
    page: 0,
    raised: 0,
    group: 0,
    overlay: 0,
    strong: 0,
    text: 0,
    muted: 0,
    faint: 0,
    accent: 0,
    accent_hover: 0,
    accent_press: 0,
    on_accent: 0,
    accent_mark: 0,
    on_accent_mark: 0,
    accent_ink: 0,
    dog: 0,
    alert: 0,
    danger_ink: 0,
    online: 0,
    online_ink: 0,
    streaming_ink: 0,
    idle: 0,
    info_ink: 0,
    warning_ink: 0,
    link: 0,
    track: 0,
    ink_wash: 0,
    hover: 0.,
    press: 0.,
    selected: 0.,
    line: 0.,
    line_strong: 0.,
    accent_soft: (0, 0.),
    shade: 0,
    shimmer: (0, 0.),
    seg_track: (0, 0.),
    seg_thumb: (0, 0.),
};

fn night(s: &Shades) -> Tokens {
    Tokens {
        rail: lighter(s.side, -RAIL_STEP),
        raised: between(s.page, s.raise, 0.55),
        overlay: lighter(s.raise, OVERLAY_STEP),
        accent_press: lighter(s.fill, -PRESS_STEP),
        on_accent_mark: s.on_fill,
        online_ink: 0x59D38C,
        streaming_ink: 0xA98BFF,
        idle: 0xF2B036,
        info_ink: 0x65B4E9,
        warning_ink: 0xF3B94C,
        track: lighter(s.raise, TRACK_STEP),
        ink_wash: 0xFFFFFF,
        hover: 0.05,
        press: 0.09,
        selected: 0.09,
        line: 0.08,
        line_strong: 0.14,
        shade: 0x000000,
        shimmer: (0xFFFFFF, 0.06),
        seg_track: (0x000000, 0.3),
        seg_thumb: (0xFFFFFF, 0.15),
        ..BLANK
    }
}

fn day(s: &Shades) -> Tokens {
    Tokens {
        rail: lighter(s.side, -RAIL_STEP_LIGHT),
        // Lighter than the page, not darker: a dialog and a server's tile lift off what's under them.
        raised: 0xFEFEFF,
        overlay: 0xFEFEFF,
        accent_press: lighter(s.fill_hover, -PRESS_STEP_LIGHT),
        on_accent_mark: 0xFFFFFF,
        online_ink: 0x00723B,
        streaming_ink: 0x7C3AED,
        idle: 0xDA950B,
        info_ink: 0x0068A7,
        warning_ink: 0x8A5000,
        track: lighter(s.raise, -TRACK_STEP_LIGHT),
        ink_wash: s.ink,
        hover: 0.06,
        press: 0.1,
        selected: 0.1,
        line: 0.1,
        line_strong: 0.18,
        shade: s.ink,
        shimmer: (0xFFFFFF, 0.6),
        seg_track: (s.ink, 0.1),
        seg_thumb: (0xFFFFFF, 1.),
        ..BLANK
    }
}

// High contrast (Discord's "bold colors and sharp contrast"): secondary text steps up a rung (muted takes
// the text colour, faint takes muted), hairlines take the strong line, and fills and strong lines deepen.
const HIGH_CONTRAST_FILL: f32 = 1.75;

fn high_contrast(t: Tokens) -> Tokens {
    Tokens {
        muted: t.text,
        // A deeper chosen row needs deeper ink than the coat's quiet text to read on it.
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
