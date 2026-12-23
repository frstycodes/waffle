// Icons page.
use crate::ui::Icon;
use super::*;

const TILE: f32 = 48.;

thread_local! {
    // Each drawing's glyphs, one per state.
    static DRAWINGS: std::rc::Rc<Vec<Vec<Glyph>>> = {
        let mut drawings: Vec<Vec<Glyph>> = Vec::new();
        for glyph in Glyph::ALL {
            let (drawing, state) = glyph.drawing();
            match drawings.iter_mut().find(|d| std::ptr::eq(d[0].drawing().0, drawing)) {
                Some(states) if states.iter().any(|g| g.drawing().1 == state) => {}
                Some(states) => states.push(glyph),
                None => drawings.push(vec![glyph]),
            }
        }
        std::rc::Rc::new(drawings)
    };
}

// Every drawing once: hover plays it, a click turns it into its next state.
pub(super) fn icons(window: &mut Window, cx: &mut App) -> impl IntoElement {
    let drawings = DRAWINGS.with(Clone::clone);
    let tiles: Vec<_> = drawings.iter().enumerate().map(|(i, states)| {
        let shown = window.use_keyed_state(("icon-state", i), cx, |_, _| 0_usize);
        let (glyph, more) = (states[*shown.read(cx) % states.len()], states.len() > 1);
        ui::Button::new(("icon-tile", i))
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Square(TILE))
            .tooltip_text(format!("{glyph:?}"))
            .child(Icon::new(glyph).size(ui::ICON_XL))
            .when(more, |b| b.on_click(move |_, _, cx| shown.update(cx, |at, cx| {
                *at += 1;
                cx.notify();
            })))
    }).collect();
    section("Icons", "Waffle's own family: rounded solids and 2.25 strokes on a 24 grid. Each has its own hover motion, except everyday marks (plus, cross, arrows), which hold still, and an icon with states morphs between them (click one). Drawn in design/icon-set.js.", cx)
        .child(board(cx).child(row().flex_wrap().gap_2().text_color(palette::text(cx)).children(tiles)))
}

pub(super) fn illustrations(cx: &App) -> impl IntoElement {
    let card = |el: Div| div().squircle(ui::RADIUS_LG).bg(palette::surface(Level::Page, cx)).child(el);
    section("Illustration / Art", "Polished stylised objects from Waffle's breakfast-and-café world; every piece reads on both surfaces.", cx).child(board(cx).child(row().gap_4().children(crate::illustration::Illustration::ALL.map(|art| card(div().child(gpui_kit::img(art.path()).w(px(ART_SIZE.0)).h(px(ART_SIZE.1))))))))
}
