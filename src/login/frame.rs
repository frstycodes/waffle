// The first-run screens' layout: what's asked in a column on the left, and beside it a panel in the app icon's colour
// for the dog, or for what's being set up. Signing in and the setup after it both use it.
use std::time::Duration;

use gpui_kit::{Animation, AnimationExt, AnyElement, App, Context, Div, FontWeight, SharedString, Window, WindowControlArea, div, prelude::*, px, svg};

use crate::{
    Waffle, icons,
    layout::HEADER_HEIGHT,
    mascot::{self, Mood, portrait},
    motion, palette,
    ui::{self, Squircle},
};

// The left column: a share of the window, between what a form needs and what reads well.
const COLUMN: (f32, f32, f32) = (380., 0.36, 440.);
const NAME: (f32, f32) = (102., 30.);
// The space above the title grows from the first to the last as the window does from `SHORT.0` to `SHORT.1` tall, so the
// shortest window still shows the whole password form, its button included.
const LEAD: (f32, f32) = (0., 64.);
const SHORT: (f32, f32) = (520., 820.);
// Under this height the column gives up some of its edge too.
const TIGHT: f32 = 600.;

pub fn column_width(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) * COLUMN.1).clamp(COLUMN.0, COLUMN.2)
}

// The panel's inset from the window's edges.
const INSET: f32 = 12.;
// The name's own shape: units across, and its corner in the column (its padding, then the header's).
const NAME_UNITS: f32 = 304.5;
const NAME_LEFT: f32 = 36.;
const HEADER: f32 = 40.;

// The panel beside the column, in the window.
pub fn panel_rect(window: &Window) -> [f32; 4] {
    let size = window.viewport_size();
    let top = if cfg!(target_os = "windows") { HEADER_HEIGHT } else { INSET };
    let left = column_width(window);
    [left, top, f32::from(size.width) - left - INSET, f32::from(size.height) - top - INSET]
}

// The big dog's box on the panel: its corner, and pixels to a unit.
pub fn dog_place([x, y, w, h]: [f32; 4]) -> [f32; 3] {
    let unit = w.min(h) * mascot::PORTRAIT / mascot::LOGO;
    [x + (w - mascot::LOGO * unit) / 2., y + (h - mascot::LOGO * unit) / 2., unit]
}

// The name in the column's header, the same way.
pub fn name_place(window: &Window) -> [f32; 3] {
    let edge = if f32::from(window.viewport_size().height) < TIGHT { 32. } else { 40. };
    [NAME_LEFT, edge + (HEADER - NAME.1) / 2., NAME.0 / NAME_UNITS]
}

// How much of the screen shows, and how it comes in, while the first launch is still drawing part of it.
#[derive(Clone, Copy)]
pub struct Entrance {
    // The name and the panel, which the intro ends in.
    pub framed: bool,
    // The pieces come up one after another, once for each new number.
    pub rise: Option<usize>,
}

impl Entrance {
    pub const NONE: Entrance = Entrance { framed: true, rise: None };

    // One of the pieces, `order`th to come up.
    pub fn piece(self, order: f32, piece: impl IntoElement) -> AnyElement {
        const RISE: f32 = 18.;
        const OVER: f32 = 0.5;
        const APART: f32 = 0.07;
        let Some(visit) = self.rise else { return piece.into_any_element() };
        let whole = OVER + APART * order;
        let ease = motion::ease_out();
        div()
            .w_full()
            .child(piece)
            .with_animation(("rise", visit * 100 + (order * 10.) as usize), Animation::new(Duration::from_secs_f32(whole)), move |el, t| {
                let k = ease.sample(((t * whole - APART * order) / OVER).clamp(0., 1.));
                // lint-allow(raw-px): how much of the way up is left
                el.translate_y(px(RISE * (1. - k))).opacity(k)
            })
            .into_any_element()
    }
}

// What goes in the left column: `end` opposite the name, and `foot` at the bottom while the body scrolls.
pub struct Column {
    pub id: &'static str,
    pub end: Option<AnyElement>,
    pub body: AnyElement,
    pub foot: AnyElement,
}

pub fn columns(left: Column, panel: impl IntoElement, entrance: Entrance, window: &Window, cx: &mut Context<Waffle>) -> AnyElement {
    let left = column(left, entrance, window, cx);
    let page = palette::surface(palette::Level::Page, cx);
    ui::row().items_stretch().size_full().bg(page).text_size(ui::TEXT_SM).text_color(palette::text(cx)).child(left).when(entrance.framed, |row| row.child(panel)).into_any_element()
}

fn column(Column { id, end, body, foot }: Column, entrance: Entrance, window: &Window, cx: &mut Context<Waffle>) -> Div {
    let height = f32::from(window.viewport_size().height);
    let lead = LEAD.0 + (LEAD.1 - LEAD.0) * ((height - SHORT.0) / (SHORT.1 - SHORT.0)).clamp(0., 1.);
    let page = palette::surface(palette::Level::Page, cx);
    let name = svg().path(icons::NAME).w(px(NAME.0)).h(px(NAME.1)).flex_none().text_color(palette::logo_ink(cx));
    let header = ui::row()
        .h_10()
        .flex_none()
        .px_3()
        .justify_between()
        // lint-allow(titlebar-clearance): the left column's own header, under the traffic lights and far from the caption buttons
        .window_control_area(WindowControlArea::Drag)
        .child(name.when(!entrance.framed, |name| name.invisible()))
        .children(end);
    ui::col()
        .w(px(column_width(window)))
        .flex_none()
        .h_full()
        .pt_10()
        .px_6()
        .pb_8()
        .when(height < TIGHT, |left| left.pt_8().pb_4())
        .gap_2()
        .child(header)
        // lint-allow(raw-px): the title's lead grows with the window's height
        .child(ui::ScrollArea::fading(id, ui::col().size_full().px_3().pb_2().pt(px(lead)).child(body), page).flex_1().min_h_0().w_full())
        .child(div().flex_none().px_3().child(foot))
}

// The panel, clear of Windows' own buttons above it. It drags the window, as an empty title bar would.
pub fn panel(_window: &Window, _cx: &App) -> Div {
    div().flex_1().min_w_0().h_full().pr_3().pb_3().map(|panel| if cfg!(target_os = "windows") { panel.pt(px(HEADER_HEIGHT)) } else { panel.pt_3() })
}

// The panel's own surface, for what goes on it.
pub fn ground() -> Div {
    div().relative().size_full().overflow_hidden().squircle(ui::RADIUS_XL).bg(palette::icon_inks().0)
}

pub fn dog(id: &'static str, mood: Mood, cx: &App) -> AnyElement {
    // lint-allow(titlebar-clearance): a picture that only drags the window; `panel` keeps it below the caption buttons
    ground().window_control_area(WindowControlArea::Drag).child(portrait(id, mood, palette::icon_inks().1, cx)).into_any_element()
}

// The question, and why it's asked.
pub fn heading(title: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &App) -> Div {
    ui::col()
        .w_full()
        .pb_6()
        .gap_1p5()
        .child(div().w_full().text_size(ui::TEXT_XL).line_height(gpui_kit::relative(ui::LEADING_TIGHT)).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)).child(title.into()))
        .child(div().w_full().text_size(ui::TEXT_LEAD).line_height(ui::LINE_LEAD).text_color(palette::muted(cx)).child(detail.into()))
}
