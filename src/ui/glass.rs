// Liquid Glass: what floats over content bends, blurs and tints what is behind it. Glass is one layer: it goes on
// floating controls, never on content, and never on more glass (a button already sitting on glass is a plain fill).
// Lengths are points. Off, and where the renderer has no glass, each surface is the solid one it always was.
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{App, GlassBend, Hsla, Rgba, Styled};

use super::{Squircle, control::Look, mix, shadow_pop, shadow_pop_on};
use crate::palette::{self, Level};

static ON: AtomicBool = AtomicBool::new(true);

// Settings › Appearance's Liquid Glass; returns whether it changed.
// Keywords: glass setting, turn glass off, solid surfaces
pub fn set_glass(on: bool) -> bool {
    ON.swap(on, Ordering::Relaxed) != on
}

// Whether glass is drawn: switched on, and nothing asks for solid surfaces.
// Keywords: is glass on, solid surfaces, reduce transparency
pub fn glass_on() -> bool {
    ON.load(Ordering::Relaxed)
}

// What a piece of glass is for, as SwiftUI's regular and clear, with a denser regular for running text.
// Keywords: glass variant, regular glass, clear glass, material
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GlassVariant {
    // A small floating control: a button, a pill.
    #[default]
    Regular,
    // A larger surface people read or type on: the composer, a toast, a bar.
    Panel,
    // A menu, a popover, a picker: rows of text over someone else's text, so what's behind goes soft.
    Menu,
    // Over pictures and video, with white ink whatever the theme.
    Clear,
    // On the call stage, which is dark in both themes.
    Stage,
    // A menu over the call stage or over video.
    StageMenu,
}

// How deep the edge is round, for each point of the surface's padding. The curve eases off as it goes in, so nearly all of the
// bend stays inside the padding and the content sits on flat glass.
const LIP_REACH: f32 = 1.35;
// The same, as a share of a control too small to have that much padding round its label.
const LIP_SHARE: f32 = 0.3;
// How far the outermost line of the lip looks inward, for each point of padding.
const LIP_PULL: f32 = 4.25;
// The frost left at the edge, where what's behind has to stay sharp for its bend to show.
const EDGE_FROST: f32 = 0.45;
const CONTROL_LIP: f32 = 12.;
const PANEL_LIP: f32 = 10.;
const MEDIA_LIP: f32 = 6.;

const fn rounded(padding: f32) -> GlassBend {
    GlassBend { depth: [LIP_SHARE * LIP_REACH, 0., padding * LIP_REACH], pull: [-LIP_SHARE * LIP_PULL, -padding * LIP_PULL, 0.] }
}

const MIRROR: GlassBend = GlassBend { depth: [0.19, 15., f32::MAX], pull: [0.24, 15., f32::MAX] };
// Straight up and down: the top and bottom edges are lit alike, as on iOS 27, and the sides keep some of that light, so
// the rim closes round the shape. The same light in both themes and on every size, weaker the brighter what it falls on.
const LIGHT: [f32; 2] = [0., -1.];
const RIM: [f32; 4] = [0.32, 1., 0.2, 0.5];
const WRAP: f32 = 0.35;
const SIDE: [f32; 3] = [0.42, 0.5, 0.63];
// The knob's own, measured pixel by pixel off iOS 27's.
const KNOB_RIM: [f32; 4] = [0.227, 1., 0.23, 0.57];
const KNOB_SIDE: [f32; 3] = [0.88, 0.5, 0.63];
const OUTLINE: f32 = 0.28;
const GLOW: [f32; 2] = [0.05, 2.5];
// iOS 27's own menus, by how much a line of text behind one is left.
const MENU_BLUR: f32 = 9.;
// The luminance glass with text on it keeps to, light and dark: muted ink reads at 4.5:1 over anything behind it.
const PAPER: [f32; 2] = [0.62, 1.];
const NIGHT: [f32; 2] = [0., 0.043];
// Menus carry faint ink too (hints, section labels), at the same 4.5:1.
const MENU_PAPER: [f32; 2] = [0.7, 1.];
const MENU_NIGHT: [f32; 2] = [0., 0.02];

// The most a row's wash takes, past which its own text would start to go.
const FIRMEST: f32 = 0.2;

impl GlassVariant {
    // The padding a surface of this kind usually has; `lip` says another.
    fn lip(self) -> f32 {
        match self {
            Self::Regular => CONTROL_LIP,
            Self::Panel => PANEL_LIP,
            Self::Menu | Self::StageMenu => super::SURFACE_INSET,
            Self::Clear | Self::Stage => MEDIA_LIP,
        }
    }

    fn look(self, dark: bool) -> gpui_kit::Glass {
        let regular = gpui_kit::Glass {
            blur: 1.5,
            frost: [1., EDGE_FROST],
            saturation: 1.5,
            tint: [1., 1., 1., 0.45],
            luminance: [0.41, 1.],
            bend: rounded(self.lip()),
            mirror: MIRROR,
            mirror_opacity: 0.28,
            dispersion: [0.6, 19., 0.68],
            rim: RIM,
            wrap: WRAP,
            side: SIDE,
            iris: [0.; 3],
            glow: GLOW,
            light: LIGHT,
            shadow: [1., 4., 0.015],
            outline: OUTLINE,
            bare: 1.,
        };
        match (self, dark) {
            (Self::Regular, false) => regular,
            (Self::Regular, true) => gpui_kit::Glass { tint: [0.09, 0.094, 0.102, 0.38], luminance: [0., 0.09], outline: 0., ..regular },
            (Self::Panel, false) => gpui_kit::Glass { tint: [1., 1., 1., 0.5], luminance: PAPER, shadow: [2., 9., 0.06], ..regular },
            (Self::Panel, true) | (Self::Stage, _) => gpui_kit::Glass { tint: [0.2, 0.21, 0.225, 0.5], luminance: NIGHT, shadow: [2., 9., 0.08], outline: 0., ..regular },
            (Self::Menu, _) => gpui_kit::Glass { blur: MENU_BLUR, luminance: if dark { MENU_NIGHT } else { MENU_PAPER }, bend: rounded(self.lip()), ..Self::Panel.look(dark) },
            (Self::StageMenu, _) => gpui_kit::Glass { blur: MENU_BLUR, bend: rounded(self.lip()), ..Self::Stage.look(dark) },
            (Self::Clear, _) => gpui_kit::Glass {
                blur: 1.,
                saturation: 1.35,
                tint: [0.04, 0.043, 0.05, 0.28],
                luminance: [0., 0.095],
                mirror: GlassBend::default(),
                mirror_opacity: 0.,
                outline: 0.,
                bare: SCRIM,
                ..regular
            },
        }
    }
}

// Makes a floating element glass in its own corners, or the solid overlay surface when glass is off. The caller sets the
// shape and lays the content on it, with no fill of its own.
// Keywords: glass, liquid glass, material, translucent, frosted, floating surface, blur
pub fn glazed<E: Styled>(el: E, variant: GlassVariant, cx: &App) -> E {
    glazed_or(el, variant, cx, |el| match variant {
        GlassVariant::Clear => el.bg(gpui_kit::black().opacity(SCRIM)),
        GlassVariant::Stage | GlassVariant::StageMenu => el.bg(palette::stage::overlay()).shadow(shadow_pop_on(palette::stage::wash(0.14), cx)),
        GlassVariant::Regular | GlassVariant::Panel | GlassVariant::Menu => el.bg(palette::surface(Level::Overlay, cx)).shadow(shadow_pop(cx)),
    })
}

// `glazed` for a surface with a solid look of its own (the composer's card, the call's dock), which `solid` draws when
// glass is off.
// Keywords: glass or solid, glass fallback, liquid glass off
pub fn glazed_or<E: Styled>(el: E, variant: GlassVariant, cx: &App, solid: impl FnOnce(E) -> E) -> E {
    match glass_on() {
        true => el.glass(variant.look(palette::is_dark(cx))),
        false => solid(el),
    }
}

// A radius for each material: glass is rounder than the solid surface that stands in for it.
// Keywords: glass radius, corner radius, rounder glass, concentric
pub fn softer(glass: f32, solid: f32) -> f32 {
    if glass_on() { glass } else { solid }
}

// Round ends for a bar or a control in glass, as iOS's have, and its usual corners when glass is off.
// Keywords: capsule, pill, round ends, glass bar, corner radius
pub fn capsule<E: Styled>(el: E, solid: f32) -> E {
    round_ends(el, f32::MAX, solid)
}

// `capsule` for a bar that grows: its ends keep the `radius` they have at one line tall.
// Keywords: growing pill, multi-line capsule, composer corners, card corners
pub fn round_ends<E: Styled>(el: E, radius: f32, solid: f32) -> E {
    match glass_on() {
        true => el.rounded(gpui_kit::px(radius)).corner_shape(gpui_kit::CornerShape::Round),
        false => el.squircle(solid),
    }
}

// Rounds a glass surface's edge over its own padding, where that isn't its variant's usual one: flat from where the content
// starts. Nothing when glass is off.
// Keywords: glass edge, lip, bend, padding, rounded edge, refraction depth
pub fn lip<E: Styled>(mut el: E, padding: f32) -> E {
    if let Some(glass) = el.style().glass.as_mut() {
        glass.bend = rounded(padding);
    }
    el
}

// The solid overlay surface whatever the setting, for what floats over glass already (a picker opened inside a card):
// glass never sits on glass.
// Keywords: nested popover, solid surface, on glass, no glass
pub fn solid<E: Styled>(el: E, cx: &App) -> E {
    el.bg(palette::surface(Level::Overlay, cx)).shadow(shadow_pop(cx))
}

// A row's wash (hovered, chosen) on a glass surface, where what shows through would swallow the flat surface's own.
pub(super) fn firm(wash: Hsla, dark: bool) -> Hsla {
    let firmer = wash.a * if dark { 2.8 } else { 2.2 };
    if wash.a >= 0.5 { wash } else { Hsla { a: firmer.min(FIRMEST), ..wash } }
}

// The ground a floating surface gives what sits on it (the ring cut round a face or a status mark): clear on glass, the
// overlay fill when it's off.
// Keywords: cutout ring, ring colour, avatar ring, popover ground
pub fn float_ground(cx: &App) -> Hsla {
    match glass_on() {
        true => gpui_kit::transparent_black(),
        false => palette::surface(Level::Overlay, cx),
    }
}

// A switch's or slider's thumb while it's held: solid `ink` turning into a clear lens (`held`, 0 to 1), `body` of its ink left in it, that shows the track smaller than
// it is, as macOS 27's does: a dark line all round it, the colours parting at its corners.
pub(super) fn thumb_glass<E: Styled>(el: E, ink: Hsla, held: f32, body: f32) -> E {
    let held = held.clamp(0., 1.);
    let solid = gpui_kit::Rgba::from(ink);
    el.glass(gpui_kit::Glass {
        saturation: 1.,
        tint: [solid.r, solid.g, solid.b, solid.a * (1. - held * (1. - body))],
        luminance: [0., 1.],
        bend: GlassBend { depth: [0.85, 0., f32::MAX], pull: [0.3, 0., f32::MAX] },
        dispersion: [1.2 * held, 6., 0.68],
        rim: [KNOB_RIM[0] * held, KNOB_RIM[1], KNOB_RIM[2], KNOB_RIM[3]],
        side: [KNOB_SIDE[0] * held, 1., KNOB_SIDE[2]],
        iris: [0.7 * held, 1.7, 0.7],
        glow: [GLOW[0] * held, GLOW[1]],
        light: LIGHT,
        shadow: [6. * held, 2.5, 0.05 * held],
        outline: 0.57 * held,
        bare: 1.,
        ..gpui_kit::Glass::default()
    })
}

// The scrim that stands in for clear glass, the one media buttons wear.
const SCRIM: f32 = 0.6;

// How much of a prominent button is its colour; the rest is what shows through.
const PROMINENT: f32 = 0.86;

// A button's glass and the washes over it: tinted with `fill` where the variant has one of its own (SwiftUI's prominent
// glass), plain otherwise.
pub(super) fn button_glass<E: Styled>(el: E, variant: GlassVariant, fill: Option<Hsla>, look: Look, cx: &App) -> (E, Look) {
    let clear = variant == GlassVariant::Clear;
    let on = glass_on();
    let ink = match (fill, clear) {
        (Some(_), _) => look.ink,
        (None, true) => gpui_kit::white(),
        (None, false) => palette::strong(cx),
    };
    // Beside a bar, its glyph rests as the bar's own do.
    let rest = if fill.is_none() && variant == GlassVariant::Panel { palette::muted(cx) } else { ink };
    let el = match fill {
        Some(fill) if on => el.glass(tinted(variant.look(palette::is_dark(cx)), fill)),
        Some(_) => el.shadow(shadow_pop(cx)),
        None => glazed(el, variant, cx),
    };
    let wash = |share: f32| match on {
        true => ink.opacity(share),
        false if clear => gpui_kit::black().opacity(share),
        false => mix(palette::surface(Level::Overlay, cx), ink, share),
    };
    // On glass the light under the pointer says it (elastic.rs); hovered, light glass needs a little ink as well.
    let (hover, press) = match on {
        true if clear || fill.is_some() || palette::is_dark(cx) => (0., 0.),
        true => (0.04, 0.),
        false => (0.08, 0.14),
    };
    let look = match (fill, on) {
        // Solid, the variant's own fill already says it all.
        (Some(_), false) => look,
        _ => Look { rest: wash(0.), hover: wash(hover), press: wash(press), ink: rest, ink_hover: ink, edge: None },
    };
    (el, look)
}

fn tinted(glass: gpui_kit::Glass, fill: Hsla) -> gpui_kit::Glass {
    let Rgba { r, g, b, .. } = fill.into();
    gpui_kit::Glass { tint: [r, g, b, PROMINENT], luminance: [0., 1.], ..glass }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::{Theme, ThemeMode};

    use super::*;

    // What the renderer makes of a flat backdrop: the tint over it, then its luminance eased into the range.
    fn toned(glass: &gpui_kit::Glass, behind: f32) -> f32 {
        let [r, g, b, share] = glass.tint;
        let shown = palette::luminance(Rgba { r: behind + (r - behind) * share, g: behind + (g - behind) * share, b: behind + (b - behind) * share, a: 1. }.into());
        let under = |x: f32, limit: f32| x / (1. + (x / limit.max(1e-4)).powi(2)).sqrt();
        let [least, most] = glass.luminance;
        let shown = if most < 1. { under(shown, most) } else { shown };
        if least > 0. { 1. - under(1. - shown, 1. - least) } else { shown }
    }

    fn worst(glass: &gpui_kit::Glass, ink: Hsla) -> f32 {
        let ink = palette::luminance(ink);
        [0., 0.25, 0.5, 0.75, 1.]
            .map(|behind| {
                let shown = toned(glass, behind);
                (shown.max(ink) + 0.05) / (shown.min(ink) + 0.05)
            })
            .into_iter()
            .fold(f32::MAX, f32::min)
    }

    #[gpui_kit::test]
    fn ink_reads_over_any_backdrop(cx: &mut gpui_kit::TestAppContext) {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                let mut theme = Theme::default();
                theme.mode = mode;
                cx.set_global(theme);
                let dark = palette::is_dark(cx);
                assert_eq!(dark, mode == ThemeMode::Dark);
                let reads = |variant: GlassVariant, ink: Hsla| {
                    let seen = worst(&variant.look(dark), ink);
                    assert!(seen >= 4.5, "{variant:?}, dark: {dark}: {seen}");
                };
                reads(GlassVariant::Regular, palette::strong(cx));
                reads(GlassVariant::Panel, palette::muted(cx));
                reads(GlassVariant::Menu, palette::faint(cx));
                let row = firm(palette::hover(cx), dark);
                for behind in [0., 0.5, 1.] {
                    let shown = toned(&GlassVariant::Menu.look(dark), behind);
                    let grey = if shown <= 0.0031308 { shown * 12.92 } else { 1.055 * shown.powf(1. / 2.4) - 0.055 };
                    let ground = gpui_kit::hsla(0., 0., grey, 1.);
                    let hovered = ground.blend(row);
                    assert!(palette::contrast(hovered, palette::text(cx)) >= 4.5, "a hovered row's text, dark: {dark}");
                    assert!(palette::contrast(hovered, ground) >= 1.2, "a hovered row stands out, dark: {dark}: {}", palette::contrast(hovered, ground));
                }
            });
        }
        for variant in [GlassVariant::Stage, GlassVariant::StageMenu] {
            assert!(worst(&variant.look(true), palette::stage::muted()) >= 4.5, "{variant:?}");
        }
        assert!(worst(&GlassVariant::Clear.look(true), gpui_kit::white()) >= 4.5, "text on clear glass");
    }

    #[test]
    fn prominent_ink_reads_over_any_backdrop() {
        let plain = GlassVariant::Regular.look(true);
        for (fill, ink) in [(palette::accent(), palette::on_accent()), (palette::danger(), gpui_kit::white())] {
            let floor = palette::contrast(fill, ink).min(4.5);
            let seen = worst(&tinted(plain, fill), ink);
            assert!(seen >= floor, "{seen} under {floor}");
        }
    }
}
