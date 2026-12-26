// Signing in with the phone: Discord's code painted as squircles, how to scan it, and the person who did.
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Bounds, Corners, Div, FontWeight, HighlightStyle, Pixels, StyledText,
    canvas, div, fill, point, prelude::*, px, size, svg,
};

use super::Modules;
use crate::ui::Icon;
use crate::{
    discord::User,
    icons::{self, Glyph},
    motion, palette,
    ui::{self, Squircle},
};

// The code card: 160 square with 12 of white around the modules.
const QR_SIDE: f32 = 160.;
const QR_PAD: f32 = 12.;
// Finder patterns are 7 modules square.
const FINDER: usize = 7;

// The code card while Discord prepares a code: its final size, shimmering.
pub(super) fn blank_card() -> AnyElement {
    ui::Skeleton::new("qr-shimmer").radius(ui::RADIUS_LG).size(px(QR_SIDE)).flex_none().into_any_element()
}

// Graphite ink squircles on white, finder patterns as rounded rings, the waffle mark in the cleared centre.
// lint-allow(custom-component): ui::Card::interactive is a clickable raised card; this is the sign-in QR code painted on white in both themes.
pub(crate) fn qr_card(modules: Rc<Modules>, cx: &App) -> AnyElement {
    let inner = QR_SIDE - 2. * QR_PAD;
    let module = inner / modules.width as f32;
    let clear = centre_clear(modules.width);
    // Only a hairline: a soft shadow would be cut off by the column's scrolling edge.
    let shadow = vec![ui::shadow(palette::line_strong(cx), 0., 0., 0., 1., false)];
    let mark = (clear.end - clear.start) as f32 * module * 0.78;
    let code = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ink = palette::qr_ink();
            let at = |x: f32, y: f32, side: f32| gpui_kit::Bounds::new(point(bounds.origin.x + px(x * module), bounds.origin.y + px(y * module)), size(px(side * module), px(side * module)));
            let w = modules.width;
            for (i, _) in modules.dark.iter().enumerate().filter(|(_, dark)| **dark) {
                let (x, y) = (i % w, i / w);
                if in_finder(x, y, w) || (clear.contains(&x) && clear.contains(&y)) {
                    continue;
                }
                // A hair under a module, so neighbours read as separate squircles.
                let inset = 0.06;
                window.paint_quad(fill(at(x as f32 + inset, y as f32 + inset, 1. - 2. * inset), ink).corner_radii(Corners::all(px(module * 0.32))));
            }
            for (fx, fy) in [(0, 0), (w - FINDER, 0), (0, w - FINDER)] {
                let ring = gpui_kit::quad(at(fx as f32, fy as f32, FINDER as f32), Corners::all(px(module * 2.3)), gpui_kit::transparent_black(), px(module), ink, gpui_kit::BorderStyle::Solid);
                window.paint_quad(ring);
                window.paint_quad(fill(at(fx as f32 + 2., fy as f32 + 2., 3.), ink).corner_radii(Corners::all(px(module * 1.1))));
            }
        },
    )
    .size(px(inner));
    // lint-allow(custom-surface): ui::PopoverContent::new is the theme's overlay fill; the code sits on white in both themes so phones can read it.
    div()
        .relative()
        .size(px(QR_SIDE))
        .p(px(QR_PAD))
        .squircle(ui::RADIUS_LG)
        .bg(gpui_kit::white())
        .shadow(shadow)
        .child(code)
        .child(ui::row().absolute().inset_0().justify_center().child(svg().path(icons::MARK).size(px(mark)).text_color(palette::logo_on_light())))
        .into_any_element()
}

fn in_finder(x: usize, y: usize, width: usize) -> bool {
    let near = |v: usize| v < FINDER;
    let far = |v: usize| v >= width - FINDER;
    (near(x) && near(y)) || (far(x) && near(y)) || (near(x) && far(y))
}

// The module rows and columns left blank for the mark: an odd span about a fifth of the code.
fn centre_clear(width: usize) -> std::ops::Range<usize> {
    let span = ((width as f32 / 5.).round() as usize) | 1;
    let start = (width - span) / 2;
    start..start + span
}

// Where the scanner lives in Discord's app.
pub(super) fn steps(cx: &App) -> Div {
    let strong = palette::strong(cx);
    let step = |n: &'static str, before: &'static str, bold: &'static str, after: &'static str| {
        let text = format!("{before}{bold}{after}");
        let range = before.len()..before.len() + bold.len();
        ui::row()
            .items_start()
            .gap_2()
            .child(ui::Badge::empty().colors(palette::selected(cx), strong).size_5().flex_none().justify_center().child(n))
            .child(div().flex_1().min_w_0().line_height(ui::LINE_SM).child(StyledText::new(text).with_highlights([(range, HighlightStyle { color: Some(strong), font_weight: Some(FontWeight::MEDIUM), ..Default::default() })])))
    };
    ui::col()
        .gap_3()
        .text_color(palette::text(cx))
        .child(step("1", "In Discord, open ", "Settings", ""))
        .child(step("2", "Choose ", "Scan QR Code", " and point it here"))
}

// The mini wave and what it waits on.
pub(super) fn waiting(id: &'static str, text: &'static str, cx: &App) -> Div {
    ui::row().gap_2().font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)).child(ui::Spinner::new(id, palette::accent_mark(), 12.)).child(text)
}

// The account that scanned springs in from half size, the phone it's approving on badged at its foot.
pub(super) fn avatar_pop(user: &User, seat: Rc<Cell<Bounds<Pixels>>>, away: bool, cx: &App) -> AnyElement {
    // lint-allow(custom-mark, custom-surface): ui::badged marks a corner with a count or a status; this is the 32px phone chip, ringed by a hairline.
    let badge = ui::row()
        .absolute()
        .right_neg_0p5()
        .bottom_neg_0p5()
        .size_8()
        .rounded_full()
        .bg(palette::surface(palette::Level::Page, cx))
        .text_color(palette::strong(cx))
        .shadow(vec![ui::shadow(palette::line_strong(cx), 0., 0., 0., 1., false)])
        .justify_center()
        .child(Icon::new(Glyph::DeviceMobile).size(ui::ICON_LG));
    let spring = motion::ease_spring();
    div()
        .relative()
        .size_24()
        .child(crate::first_launch::seated(ui::Avatar::new(user.avatar.clone(), 96.), 96., away, seat, cx))
        .child(badge)
        .with_animation("avatar-pop", Animation::new(Duration::from_millis(320)).with_easing(move |t| spring.sample(t)), |avatar, t| avatar.scale(0.5 + 0.5 * t).opacity(t.clamp(0., 1.)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centre_clear_is_odd_and_centred() {
        for width in [21, 25, 33, 41] {
            let clear = centre_clear(width);
            assert_eq!((clear.end - clear.start) % 2, 1);
            assert_eq!(clear.start, width - clear.end, "centred in {width}");
            assert!(clear.start >= FINDER, "clear of the finders in {width}");
        }
    }
}
