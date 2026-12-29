// Pressable controls: buttons, icon buttons, round media buttons, chips, colour swatches, choice and menu
// rows. Each is a RenderOnce that fades its fill, ink and edge over DUR_HOVER and eases its press scale over
// DUR_PRESS, the way the design's CSS transitions do (gpui's own `.hover` and `.active` styles swap in one
// frame), and keeps the caller's builder chain: `.child`, `.on_click`, `.tooltip`, layout. A fill, ink or
// corner the caller sets wins over the control's own.
use std::{rc::Rc, sync::Arc};

use gpui_kit::{CornerShape, 
    AnyElement, App, BoxShadow, Div, ElementId, FontWeight, Hsla, InteractiveElement, Interactivity, IntoElement, MouseButton, ParentElement, RenderOnce, SharedString,
    Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    base::{Easing, Transition, transition},
    div, point, prelude::FluentBuilder, px,
};

use super::{icon::{Hover, IconPlay, icons_follow}, CONTROL_LG, CONTROL_MD, CONTROL_SM, ButtonScope, ButtonSize, ButtonVariant, DUR_HOVER, DUR_PRESS, MENU_ROW_GAP, MENU_ROW_PAD, RADIUS_MD, RADIUS_SM, RADIUS_XS, SQUIRCLE, mix};
use super::Icon;
use crate::{icons::Glyph, motion, palette};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Button,
    Icon,
    Round(u8),
    Chip,
    Swatch,
    Tab(TabKind),
    Field,
    // Full-width rows (choices, menu items) and bare sides (the stepper's): they fill but never scale.
    Row,
}

// The options of a strip (`tabs.rs`): underline tabs, pill tabs, segmented options.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TabKind {
    Underline,
    Pill,
    Segment,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Size {
    Small,
    #[default]
    Medium,
    Large,
    // An exact square, for icon buttons the three sizes don't cover (a picker's 36px rail, the server rail's 44).
    Exact(u8),
}

// A control's colours at rest, hovered and pressed; each change fades over the hover timing.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub(super) rest: Hsla,
    pub(super) hover: Hsla,
    pub(super) press: Hsla,
    pub(super) ink: Hsla,
    pub(super) ink_hover: Hsla,
    pub(super) edge: Option<(Hsla, Hsla)>,
}

#[derive(IntoElement)]
pub struct Control {
    id: ElementId,
    base: Stateful<Div>,
    children: Vec<AnyElement>,
    kind: Kind,
    size: Size,
    look: Look,
    glyph: Option<Glyph>,
    disabled: bool,
    highlighted: bool,
    loading: Option<SharedString>,
    // In flight with its size kept: the content hidden under the mini wave (Discord's loading button).
    busy: bool,
    plays: IconPlay,
    ring: Option<Hsla>,
    // The focus ring's ink on a button wearing its own solid fill, where the accent could vanish.
    focus: Option<Hsla>,
    // How far a kind that holds still shrinks while held (a card that presses in).
    shrink: Option<f32>,
    // Glass: it swells, leans and lights up instead of shrinking (elastic.rs).
    glass: bool,
    pill: bool,
    // What a row does, for the press that opened its menu to be let go over it (press.rs).
    act: Option<super::press::OnAct>,
}

// `Button`'s control: its variant's look at its size, on the caller's builder chain.
#[allow(clippy::too_many_arguments)]
pub(super) fn button_control(id: ElementId, base: Stateful<Div>, variant: ButtonVariant, scope: ButtonScope, size: ButtonSize, disabled: bool, glyph: Option<Glyph>, tooltip: Option<SharedString>, cx: &App) -> Control {
    let (kind, size) = match size {
        ButtonSize::Default => (Kind::Button, Size::Medium),
        ButtonSize::Sm => (Kind::Button, Size::Small),
        ButtonSize::Lg => (Kind::Button, Size::Large),
        ButtonSize::IconXs => (Kind::Icon, Size::Small),
        ButtonSize::IconSm => (Kind::Icon, Size::Medium),
        ButtonSize::IconLg => (Kind::Icon, Size::Large),
        ButtonSize::Square(n) => (Kind::Icon, Size::Exact(n as u8)),
    };
    // A ghost icon button rests in the muted ink and strengthens on hover.
    let ghost_icon = kind == Kind::Icon && variant == ButtonVariant::Ghost;
    let look = scope.look().unwrap_or_else(|| match ghost_icon {
        true => Look { ink: palette::muted(cx), ink_hover: palette::strong(cx), ..variant.look(cx) },
        false => variant.look(cx),
    });
    let mut control = Control::new(id, kind, look);
    control.base = base;
    control.glyph = glyph;
    control.size = size;
    control.disabled = disabled;
    control.focus = matches!(scope, ButtonScope::Themed { rest, .. } if rest.a >= 1.).then_some(look.ink);
    let control = match tooltip {
        Some(text) => control.tooltip(move |window: &mut Window, cx: &mut App| super::Tooltip::new(text.clone()).build(window, cx)),
        None => control,
    };
    // A link is just its ink: no box, no padding, underlined on hover.
    match variant {
        ButtonVariant::Link => control.base_style(|b| b.h_auto().px_0().rounded(px(RADIUS_XS)).hover(|s| s.underline())),
        _ => control,
    }
}

// The × that takes a chip away (a picked member, a role on a profile), in the chip's own `ink`, `strong` under
// the pointer; the click stops at it, so the chip's own click doesn't fire.
// Keywords: remove x, chip close, dismiss chip, delete token, clear tag, remove role
pub fn chip_remove(id: impl Into<ElementId>, ink: Hsla, strong: Hsla, size: f32, remove: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .rounded_full()
        .text_color(ink)
        .cursor_pointer()
        .hover(move |s| s.text_color(strong))
        .child(Icon::new(Glyph::X).size(px(size)))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            remove(event, window, cx);
        })
}

// The × on a removable chip, and the smaller one on a role (Discord's 12px).
const REMOVE_GLYPH: f32 = 14.;
pub const REMOVE_GLYPH_SM: f32 = 12.;

// An icon button whose face is any element instead of a glyph (a server's tile in a picker's category rail, an
// svg nav icon): the same size, fills, hover and `.toggled` look as an icon `Button`. Add the face with `.child`.
// Keywords: icon slot, category tab, rail tab, tile button, custom icon button, picker tab
pub fn icon_slot(id: impl Into<ElementId>, tooltip: impl Into<SharedString>, cx: &App) -> Control {
    let look = Look { rest: gpui_kit::transparent_black(), hover: palette::hover(cx), press: palette::press(cx), ink: palette::muted(cx), ink_hover: palette::strong(cx), edge: None };
    let tooltip: SharedString = tooltip.into();
    Control::new(id, Kind::Icon, look).tooltip(move |window: &mut Window, cx: &mut App| super::Tooltip::new(tooltip.clone()).build(window, cx))
}

// A round icon button over video or the call stage (`size` 28 or 40).
pub fn round_button(id: impl Into<ElementId>, glyph: Glyph, tooltip: impl Into<SharedString>, size: f32) -> Control {
    let white = gpui_kit::white();
    let look = Look { rest: white.opacity(0.12), hover: white.opacity(0.2), press: white.opacity(0.28), ink: white, ink_hover: white, edge: None };
    let tooltip: SharedString = tooltip.into();
    let mut control = Control::new(id, Kind::Round(size as u8), look);
    control.glyph = Some(glyph);
    control.tooltip(move |window: &mut Window, cx: &mut App| super::Tooltip::new(tooltip.clone()).build(window, cx))
}

// A clickable card (a template, a post, a launcher entry, a theme): a quiet fill on the page that deepens on
// hover, rounded large; `.toggled` marks the chosen one and `.bordered` adds the hairline edge.
// Keywords: clickable card, choice card, option card, tile button, template, panel, preview card
pub fn card(id: impl Into<ElementId>, cx: &App) -> Control {
    let look = Look { rest: palette::surface(palette::Level::Raised, cx), hover: palette::hover(cx), press: palette::press(cx), ink: palette::text(cx), ink_hover: palette::text(cx), edge: None };
    // Content-tall: a row's 34px would crush the card's content into the next card.
    Control::new(id, Kind::Row, look).base_style(|b| b.h_auto().p_3().rounded(px(super::RADIUS_LG)).corner_shape(SQUIRCLE))
}

impl Control {
    // The hairline edge a card or chip takes on a surface the same tone as its fill.
    pub fn bordered(mut self, cx: &App) -> Self {
        let line = palette::line(cx);
        self.look.edge = Some((line, palette::line_strong(cx)));
        self
    }

    // No fill until hovered: a card that sits straight on its surface (a source tile, a template).
    pub fn flat(mut self) -> Self {
        self.look.rest = gpui_kit::transparent_black();
        self
    }

    // Presses in to `to` (0.98) while held, as buttons do: a card of choices.
    pub fn shrinks(mut self, to: f32) -> Self {
        self.shrink = Some(to);
        self
    }

    // The control in a scope's own colours (a themed profile card, the call stage): the fill at rest and
    // under the pointer, the ink at rest and under it.
    pub fn scoped(mut self, rest: Hsla, hover: Hsla, ink: Hsla, ink_hover: Hsla) -> Self {
        self.look = Look { rest, hover, press: hover, ink, ink_hover, edge: self.look.edge };
        self
    }

    // The control on the call stage: clear until the stage's wash comes up under the pointer.
    pub fn on_stage(self) -> Self {
        self.scoped(gpui_kit::transparent_black(), palette::stage::wash(0.05), palette::stage::text(), palette::stage::strong())
    }

    // Laid out as a column of its children, from the top, each the card's width.
    pub fn stacked(self) -> Self {
        self.flex_col().items_stretch().justify_start()
    }

    // A translucent ink wash for its fill, a touch off whatever surface is under it, deepening under the
    // pointer; no edge needed.
    pub fn washed(mut self, cx: &App) -> Self {
        self.look.rest = palette::hover(cx);
        self.look.hover = palette::press(cx);
        self
    }

    // Another fill, deepening a touch under the pointer (a card on a grouped surface).
    pub fn fill(mut self, color: Hsla, cx: &App) -> Self {
        let hover = mix(color, palette::strong(cx), 0.04);
        self.look.rest = color;
        self.look.hover = hover;
        self.look.press = hover;
        self
    }

    // An edge in `color`, hovered or not (a state's colour: nudged, wrong).
    pub fn edged(mut self, color: Hsla) -> Self {
        self.look.edge = Some((color, color));
        self
    }

    // The chosen card of a set (an option, an agreement): the accent tint and a half-accent edge.
    pub fn selected(mut self, on: bool, cx: &App) -> Self {
        if on {
            let (soft, ink, edge) = (palette::accent_soft(cx), palette::accent_ink(cx), palette::accent_mark().opacity(0.55));
            self.look = Look { rest: soft, hover: soft, press: soft, ink, ink_hover: ink, edge: Some((edge, edge)) };
        }
        self
    }
}

// `Toggle`'s control: off is a hairline pill, on the accent tint with a half-accent edge.
pub(super) fn toggle_control(id: ElementId, base: Stateful<Div>, on: bool, cx: &App) -> Control {
    let mut control = chip_look(id, on, cx);
    control.base = base;
    control
}

fn chip_look(id: ElementId, on: bool, cx: &App) -> Control {
    let look = if on {
        let soft = palette::accent_soft(cx);
        let edge = palette::accent_mark().opacity(0.5);
        Look { rest: soft, hover: soft, press: soft, ink: palette::accent_ink(cx), ink_hover: palette::accent_ink(cx), edge: Some((edge, edge)) }
    } else {
        let edge = palette::line_strong(cx);
        Look { rest: gpui_kit::transparent_black(), hover: palette::hover(cx), press: palette::press(cx), ink: palette::text(cx), ink_hover: palette::text(cx), edge: Some((edge, edge)) }
    };
    Control::new(id, Kind::Chip, look)
}

// A swatch lighter than this takes a dark tick.
const PALE: f32 = 0.55;

// A colour choice (role colours): a filled square, ringed and ticked when chosen. `ring` is the surface behind it.
pub fn swatch(id: impl Into<ElementId>, color: Hsla, on: bool, ring: Hsla) -> Control {
    let ink = if color.l > PALE { gpui_kit::black().opacity(0.8) } else { gpui_kit::white() };
    let look = Look { rest: color, hover: color, press: color, ink, ink_hover: ink, edge: None };
    let mut control = Control::new(id, Kind::Swatch, look);
    control.ring = on.then_some(ring);
    control.when(on, |c| c.child(Icon::new(Glyph::Checkmark).size(px(16.))))
}

// A row inside a floating surface (menu, popover, picker): no fill until hovered, then the hover fill and
// the strong ink fade in. Callers add the lead glyph, the label (`flex_1`) and any trailing mark;
// `.danger(cx)` makes it the destructive row.
// Keywords: list row, item, option, hover row
pub fn menu_row(id: impl Into<ElementId>, cx: &App) -> Control {
    let hover = palette::hover(cx);
    let look = Look { rest: gpui_kit::transparent_black(), hover, press: hover, ink: palette::text(cx), ink_hover: palette::strong(cx), edge: None };
    Control::new(id, Kind::Row, look).base_style(|b| b.w_full().h_auto().min_h(px(34.)).px(px(MENU_ROW_PAD)).py(px(6.)).gap(px(MENU_ROW_GAP)).justify_start().text_size(px(14.)).font_weight(FontWeight::NORMAL))
}

// `DropdownMenuTile`'s control: a glyph over a short name, sharing a row of a menu evenly with its neighbours.
pub(super) fn menu_tile(id: impl Into<ElementId>, glyph: Glyph, name: SharedString, cx: &App) -> Control {
    let look = Look { rest: gpui_kit::transparent_black(), hover: palette::hover(cx), press: palette::press(cx), ink: palette::text(cx), ink_hover: palette::strong(cx), edge: None };
    Control::new(id, Kind::Row, look)
        .base_style(|b| b.flex_1().min_w_0().h(px(super::MENU_TILE)).flex_col().justify_center().gap_1().px_0p5().rounded(px(RADIUS_SM)).corner_shape(SQUIRCLE).text_size(super::TEXT_XS).line_height(super::LINE_XS).font_weight(FontWeight::MEDIUM))
        .child(Icon::new(glyph).size(super::ICON_LG))
        .child(super::line(name).max_w_full())
}

// A bare control without glyph or tooltip, for callers that draw their own content (stepper sides).
pub(super) fn icon_control(id: impl Into<ElementId>, cx: &App) -> Control {
    let look = Look { rest: gpui_kit::transparent_black(), hover: palette::hover(cx), press: palette::press(cx), ink: palette::muted(cx), ink_hover: palette::strong(cx), edge: None };
    Control::new(id, Kind::Row, look)
}

// A field-shaped trigger (dropdowns): the page fill, an edge that firms on hover and takes the accent while open.
pub(super) fn field_trigger(id: impl Into<ElementId>, open: bool, cx: &App) -> Control {
    let page = palette::surface(palette::Level::Page, cx);
    let edge = if open { (palette::accent_mark(), palette::accent_mark()) } else { (palette::line_strong(cx), palette::faint(cx).opacity(0.6)) };
    let ink = palette::strong(cx);
    Control::new(id, Kind::Field, Look { rest: page, hover: page, press: page, ink, ink_hover: ink, edge: Some(edge) }).w_full().justify_start()
}

// A full-width row around a choice and its text (`ui::toggle_row`, `ui::pick_row`): no fill until hovered.
pub(super) fn choice(id: impl Into<ElementId>, cx: &App) -> Control {
    let clear = gpui_kit::transparent_black();
    let ink = palette::text(cx);
    Control::new(id, Kind::Row, Look { rest: clear, hover: palette::hover(cx), press: palette::press(cx), ink, ink_hover: ink, edge: None })
        .base_style(|b| b.w_full().h_auto().px(px(12.)).py(px(10.)).gap(px(12.)).rounded(px(RADIUS_MD)).justify_start().text_size(px(14.)))
}

// One option in a strip: muted ink that strengthens on hover; the strip draws the selection itself.
pub(super) fn tab_option(id: impl Into<ElementId>, kind: TabKind, on: bool, glyph: Option<Glyph>, cx: &App) -> Control {
    let clear = gpui_kit::transparent_black();
    let (muted, strong) = (palette::muted(cx), palette::strong(cx));
    let hover = if kind == TabKind::Pill && !on { palette::hover(cx) } else { clear };
    let ink = if on { strong } else { muted };
    let mut control = Control::new(id, Kind::Tab(kind), Look { rest: clear, hover, press: hover, ink, ink_hover: strong, edge: None });
    control.glyph = glyph;
    control
}

impl Control {
    fn new(id: impl Into<ElementId>, kind: Kind, look: Look) -> Self {
        let id = id.into();
        Self { base: div().id(id.clone()), id, children: Vec::new(), kind, size: Size::Medium, look, glyph: None, disabled: false, highlighted: false, loading: None, busy: false, plays: if kind == Kind::Row { IconPlay::Once } else { IconPlay::Always }, ring: None, focus: None, shrink: None, glass: false, pill: false, act: None }
    }

    fn base_style(mut self, f: impl FnOnce(Stateful<Div>) -> Stateful<Div>) -> Self {
        self.base = f(self.base);
        self
    }

    // Round ends at the width it has.
    pub(super) fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    // Round instead of square, at the size it has (an icon button over video, a call control).
    pub fn round(mut self) -> Self {
        let (height, _, _) = self.dimensions();
        self.kind = Kind::Round(height as u8);
        self
    }

    // An exact square size for an icon button (36 for a picker's category rail, 44 for the server rail).
    // The kind's small size (a 24px chip).
    pub(super) fn small(mut self) -> Self {
        self.size = Size::Small;
        self
    }

    // The kind's large size (a 36px chip).
    pub(super) fn large(mut self) -> Self {
        self.size = Size::Large;
        self
    }

    pub fn sized(mut self, size: f32) -> Self {
        self.size = Size::Exact(size as u8);
        self
    }

    // The action just worked (Copied): the positive ink until the caller clears it.
    pub fn succeeded(mut self, on: bool, cx: &App) -> Self {
        if on {
            let ink = palette::positive_ink(cx);
            self.look.ink = ink;
            self.look.ink_hover = ink;
        }
        self
    }

    // A chip that can be taken away (a picked member, a search token, an attached file): a small × after its
    // label calls `remove`, without the click reaching the chip.
    pub fn removable(self, remove: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> Self {
        let id = part(&self.id, "remove");
        self.child(chip_remove(id, palette::muted(cx), palette::strong(cx), REMOVE_GLYPH, remove))
    }

    // One ink at rest and under the pointer, over the look's own fill.
    pub fn inked(mut self, ink: Hsla) -> Self {
        (self.look.ink, self.look.ink_hover) = (ink, ink);
        self
    }

    // Clear glass over a picture in place of the look's own fill, while glass is on.
    pub fn clear_glass(self, cx: &App) -> Self {
        match super::glass_on() {
            true => self.glazed(super::GlassVariant::Clear, false, cx),
            false => self,
        }
    }

    // Glass under the control's washes; `own` tints it with the look's own fill.
    pub(super) fn glazed(mut self, variant: super::GlassVariant, own: bool, cx: &App) -> Self {
        (self.base, self.look) = super::glass::button_glass(self.base, variant, own.then_some(self.look.rest), self.look, cx);
        self.glass = super::glass_on();
        self
    }

    // A toolbar toggle that's on: its glyph stays bright, with no fill.
    pub fn lit(mut self, on: bool, cx: &App) -> Self {
        if on {
            let strong = palette::strong(cx);
            (self.look.ink, self.look.ink_hover) = (strong, strong);
        }
        self
    }

    // A toggle that's on: the accent tint for buttons, the selected fill for icon buttons.
    pub fn toggled(mut self, on: bool, cx: &App) -> Self {
        if !on {
            return self;
        }
        self.look = match self.kind {
            Kind::Icon => {
                let (fill, ink) = (palette::selected(cx), palette::strong(cx));
                Look { rest: fill, hover: fill, press: palette::press(cx), ink, ink_hover: ink, edge: None }
            }
            // The chosen radio row or option: a fill a step above hover, deeper again under the pointer.
            Kind::Row => {
                let strong = palette::strong(cx);
                let hover = strong.opacity(0.13);
                Look { rest: palette::press(cx), hover, press: hover, ink: strong, ink_hover: strong, edge: None }
            }
            _ => {
                let (soft, ink) = (palette::accent_soft(cx), palette::accent_ink(cx));
                Look { rest: soft, hover: soft, press: soft, ink, ink_hover: ink, edge: self.look.edge }
            }
        };
        self
    }

    // An icon button for something switched off (a muted mic): coral ink.
    pub fn off(mut self, off: bool, cx: &App) -> Self {
        if off {
            self.look.ink = palette::danger_ink(cx);
            self.look.ink_hover = palette::danger_ink(cx);
        }
        self
    }

    // The destructive row: danger ink, and on hover the danger fill under white ink.
    pub fn danger(mut self, cx: &App) -> Self {
        let fill = palette::danger();
        self.look = Look { hover: fill, press: fill, ink: palette::danger_ink(cx), ink_hover: gpui_kit::white(), ..self.look };
        self
    }

    // A field trigger whose value failed validation: the danger edge, hovered or not.
    pub fn invalid(mut self, invalid: bool, cx: &App) -> Self {
        if invalid {
            let ink = palette::danger_ink(cx);
            self.look.edge = Some((ink, ink));
        }
        self
    }

    // The menu's one accent row (Invite people): accent ink, and the accent tint on hover.
    pub fn accent(mut self, cx: &App) -> Self {
        let ink = palette::accent_ink(cx);
        self.look = Look { hover: palette::accent_soft(cx), press: palette::accent_soft(cx), ink, ink_hover: ink, ..self.look };
        self
    }

    // Shows the hover state without the pointer: the row a submenu flies out of, the keyboard's row.
    pub fn highlighted(mut self, on: bool) -> Self {
        self.highlighted = on;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    // Busy: the mini wave and `label` in place of the content, until the caller clears it.
    pub fn loading(mut self, label: Option<impl Into<SharedString>>) -> Self {
        self.loading = label.map(Into::into);
        self
    }

    // How often its icons play as the pointer arrives: always, or once for a row (a sidebar's says always).
    pub fn plays(mut self, plays: IconPlay) -> Self {
        self.plays = plays;
        self
    }

    // Busy without changing size: the content stays in place, invisible, under the mini wave.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    fn dimensions(&self) -> (f32, f32, f32) {
        // (height, radius, icon size); buttons size their width from padding.
        match (self.kind, self.size) {
            (Kind::Button, Size::Small) => (CONTROL_SM, RADIUS_XS, 16.),
            (Kind::Button, Size::Medium) => (CONTROL_MD, RADIUS_SM, 18.),
            (Kind::Button, Size::Large) => (CONTROL_LG, RADIUS_MD, 18.),
            (Kind::Icon, Size::Small) => (CONTROL_SM, RADIUS_XS, 16.),
            (Kind::Icon, Size::Medium) => (CONTROL_MD, RADIUS_SM, 20.),
            (Kind::Icon, Size::Large) => (CONTROL_LG, RADIUS_MD, 22.),
            (Kind::Icon, Size::Exact(n)) => (n as f32, if n < 28 { RADIUS_XS } else if n < 36 { RADIUS_SM } else { RADIUS_MD }, (n as f32 * 0.55).round()),
            (Kind::Button, Size::Exact(n)) => (n as f32, RADIUS_MD, 18.),
            (Kind::Round(size), _) => (size as f32, size as f32 / 2., size as f32 / 2.),
            (Kind::Chip, Size::Small) => (CONTROL_SM, RADIUS_XS, 14.),
            (Kind::Chip, Size::Large) => (CONTROL_LG, RADIUS_MD, 16.),
            (Kind::Chip, _) => (CONTROL_MD, RADIUS_SM, 16.),
            (Kind::Swatch, _) => (CONTROL_MD, RADIUS_SM, 16.),
            (Kind::Field, _) => (CONTROL_LG, RADIUS_MD, 18.),
            (Kind::Tab(TabKind::Underline), _) => (CONTROL_LG, 0., 16.),
            (Kind::Tab(TabKind::Pill), _) => (CONTROL_MD, RADIUS_SM, 16.),
            // The track's 3px inset on each side brings the segmented control to the 32 step.
            (Kind::Tab(TabKind::Segment), _) => (CONTROL_MD - 6., RADIUS_MD - 3., 16.),
            (Kind::Row, _) => (34., RADIUS_SM, 18.),
        }
    }

    // A pill has round ends, and so has a control made of glass and an icon button on glass; the rest keep their radius.
    fn on_glass(&self, height: f32, radius: f32) -> (f32, bool) {
        let on = super::springy::on_glass();
        match self.kind {
            Kind::Button | Kind::Icon | Kind::Chip if self.glass || self.pill => (height / 2., true),
            Kind::Icon if on => (height / 2., true),
            _ => (radius, false),
        }
    }

    // Horizontal padding, text size and weight by kind; `None` where the kind sets none.
    fn type_and_padding(&self) -> Option<(f32, f32, FontWeight)> {
        match (self.kind, self.size) {
            (Kind::Button, Size::Small) => Some((8., 12., FontWeight::MEDIUM)),
            (Kind::Button, Size::Medium) => Some((12., 14., FontWeight::MEDIUM)),
            (Kind::Button, Size::Large) => Some((16., 14., FontWeight::MEDIUM)),
            (Kind::Chip, Size::Small) => Some((8., 12., FontWeight::NORMAL)),
            (Kind::Chip, Size::Large) => Some((14., 14., FontWeight::NORMAL)),
            (Kind::Chip, _) => Some((12., 14., FontWeight::NORMAL)),
            (Kind::Field, _) => Some((12., 14., FontWeight::NORMAL)),
            (Kind::Tab(TabKind::Underline), _) => Some((0., 14., FontWeight::MEDIUM)),
            (Kind::Tab(_), _) => Some((12., 14., FontWeight::MEDIUM)),
            _ => None,
        }
    }

    // How far the design's `:active` scales the control, on which curve; `None` for kinds that hold still.
    fn press(&self) -> Option<(f32, Easing)> {
        if let Some(to) = self.shrink {
            return Some((to, motion::ease_out()));
        }
        match self.kind {
            Kind::Button | Kind::Chip => Some((0.97, motion::ease_out())),
            Kind::Icon | Kind::Round(_) => Some((0.92, motion::ease_out())),
            Kind::Swatch => Some((0.9, motion::ease_spring())),
            Kind::Tab(TabKind::Segment) => Some((0.96, motion::ease_out())),
            Kind::Tab(_) | Kind::Field | Kind::Row => None,
        }
    }
}

// Whether the pointer is over a control and holding it down, kept per control so its fill and scale ease
// rather than swap.
#[derive(Default)]
struct Pointer {
    hovered: bool,
    pressed: bool,
    // For the icons inside, which play when the pointer arrives.
    icons: Rc<Hover>,
}

// Whether the control `id` is held down, for parts that answer the whole control's press (a toggle row's
// switch swells while the row is held).
pub(super) fn pressed(id: &ElementId, window: &mut Window, cx: &mut App) -> bool {
    window.use_keyed_state(part(id, "pointer"), cx, |_, _| Pointer::default()).read(cx).pressed
}

impl RenderOnce for Control {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pointer = window.use_keyed_state(part(&self.id, "pointer"), cx, |_, _| Pointer::default());
        let (hovered, pressed, icons) = {
            let p = pointer.read(cx);
            ((p.hovered || self.highlighted) && !self.disabled, p.pressed && !self.disabled, p.icons.clone())
        };
        // A disabled row goes faint and still; other kinds fade to 0.45 below.
        let faint_row = self.disabled && self.kind == Kind::Row;
        let t = hover_fade(part(&self.id, "hover"), hovered, window, cx);
        let scale = self.press().filter(|_| !self.glass).map(|(to, curve)| press_scale(&self.id, pressed, to, curve, window, cx));
        let (height, radius, icon) = self.dimensions();
        let (radius, capsule) = self.on_glass(height, radius);
        let type_and_padding = self.type_and_padding();
        let mut look = if faint_row { faint_look(cx) } else { self.look };
        if self.kind == Kind::Row && super::springy::on_glass() {
            let dark = palette::is_dark(cx);
            [look.rest, look.hover, look.press] = [look.rest, look.hover, look.press].map(|wash| super::glass::firm(wash, dark));
        }
        let held = hover_fade(part(&self.id, "held"), pressed, window, cx);
        let (fill, ink) = (mix(mix(look.rest, look.hover, t), look.press, held), mix(look.ink, look.ink_hover, t));
        let mut base = match self.act.filter(|_| !self.disabled) {
            Some(act) => super::press::takes_release(self.base, act),
            None => self.base,
        };
        // Whatever the caller set on the builder chain wins over the kind's defaults.
        let caller = base.style().clone();
        // A glass button with an icon alone is a circle.
        let lone = self.glass && self.kind == Kind::Button && self.glyph.is_some() && self.children.is_empty() && self.loading.is_none();
        let square = lone || matches!(self.kind, Kind::Icon | Kind::Round(_) | Kind::Swatch);
        let round = matches!(self.kind, Kind::Round(_));
        let gap = match (self.kind, self.size) {
            (Kind::Chip, Size::Small) => 4.,
            (Kind::Chip | Kind::Tab(_), _) => 6.,
            _ => 8.,
        };
        base = base
            .when(caller.position.is_none(), |b| b.relative())
            .when(caller.flex_grow.is_none() && caller.flex_shrink.is_none(), |b| b.flex_none())
            .flex()
            .when(caller.align_items.is_none(), |b| b.items_center())
            .when(caller.justify_content.is_none(), |b| b.justify_center())
            .when(type_and_padding.is_some(), |b| b.whitespace_nowrap())
            .when(caller.size.height.is_none(), |b| b.h(px(height)))
            .when(square && caller.size.width.is_none(), |b| b.w(px(height)))
            .when(caller.corner_radii.top_left.is_none(), |b| b.rounded(px(radius)))
            .when(caller.corner_shape.is_none() && !round, |b| b.corner_shape(if capsule { CornerShape::Round } else { SQUIRCLE }))
            .when_some(scale.filter(|s| *s < 1.), |b, s| b.scale(s))
            .when(caller.gap.width.is_none(), |b| b.gap(px(gap)))
            .when_some(type_and_padding, |b, (pad, size, weight)| {
                b.when(caller.padding.left.is_none() && !lone, |b| b.px(px(pad)))
                    .when(caller.text.font_size.is_none(), |b| b.text_size(px(size)))
                    .when(caller.text.font_weight.is_none(), |b| b.font_weight(weight))
            })
            .when(caller.background.is_none(), |b| b.bg(fill))
            .when(caller.text.color.is_none(), |b| b.text_color(ink))
            // A swatch the colour of the surface behind it still shows where it is.
            .when_some(look.edge.or_else(|| matches!(self.kind, Kind::Swatch).then(|| (palette::line_strong(cx), palette::line_strong(cx)))), |b, (rest, hover)| b.border_1().border_color(mix(rest, hover, t)))
            .when_some(self.ring, |b, ring| b.shadow(halo(ring, look.rest)))
            .when(!self.disabled, |b| focus_stop(b.cursor_pointer(), match self.focus {
                Some(ink) => Ring::Inks([look.rest, ink]),
                None if look.rest.a < 1. => Ring::Inside,
                None => Ring::Outside,
            }))
            .when(self.disabled && !faint_row, |b| b.opacity(0.45));
        if self.glass {
            let shape = base.style().clone();
            base = super::elastic::feel(&self.id, pressed, t, held, &shape, window, cx).apply(base);
        }
        // Busy, it keeps its place in the Tab order but answers nothing, so an action can't be sent twice.
        let waiting = self.loading.is_some() || self.busy;
        let base = base.when(waiting, |b| {
            b.capture_key_down(|e, window, _| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    window.prevent_default();
                }
            })
        });
        let base = base.child(hit_area(&self.id, &pointer, self.disabled, waiting, self.plays, window)).when_some(self.glyph, |b, glyph| b.child(Icon::new(glyph).size(px(icon))));
        let bars = super::bars(part(&self.id, "busy"), ink, 12.);
        let base = match (self.loading, self.busy) {
            (Some(label), _) => base.child(bars).child(label),
            (None, true) => base
                .child(div().flex().items_center().gap(px(gap)).invisible().children(self.children))
                .child(div().absolute().inset_0().flex().items_center().justify_center().child(bars)),
            (None, false) => base.children(self.children),
        };
        icons_follow(icons, base)
    }
}

// How far a held element has shrunk toward `to`, eased over the press timing on `curve`.
fn press_scale(id: &ElementId, pressed: bool, to: f32, curve: Easing, window: &mut Window, cx: &mut App) -> f32 {
    let held = transition(part(id, "press"), if pressed { 1. } else { 0. }, Transition::new(DUR_PRESS).easing(curve), window, cx);
    1. - (1. - to) * held
}

// Any element with an id that shrinks to `to` while held, eased like a Control's press (gpui's `.active`
// style swaps in one frame). Keeps the caller's builder chain: `.child`, `.on_click`, `.hover`, layout.
pub fn pressable(base: Stateful<Div>, to: f32) -> Pressable {
    Pressable { base, to, ring: Ring::Inside, elastic: false }
}

#[derive(IntoElement)]
pub struct Pressable {
    base: Stateful<Div>,
    to: f32,
    ring: Ring,
    elastic: bool,
}

impl Pressable {
    // The focus ring in two inks, `[outer, inner]`, for an element lying over two colours that would each hide one.
    pub fn focus_inks(mut self, inks: [Hsla; 2]) -> Self {
        self.ring = Ring::Inks(inks);
        self
    }

    // Glass of its own: while glass is on it swells, leans and lights up as a glass button does, instead of shrinking.
    pub fn elastic(mut self) -> Self {
        self.elastic = super::glass_on();
        self
    }
}

impl RenderOnce for Pressable {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(id) = self.base.interactivity().element_id.clone() else { return self.base.into_any_element() };
        let pointer = window.use_keyed_state(part(&id, "pointer"), cx, |_, _| Pointer::default());
        let (hovered, pressed, icons) = pointer.read_with(cx, |p, _| (p.hovered, p.pressed, p.icons.clone()));
        let scale = if self.elastic { 1. } else { press_scale(&id, pressed, self.to, motion::ease_out(), window, cx) };
        let positioned = self.base.style().position.is_some();
        let shape = self.base.style().clone();
        let mut base = self.base;
        if self.elastic {
            let (hover, held) = (hover_fade(part(&id, "hover"), hovered, window, cx), hover_fade(part(&id, "held"), pressed, window, cx));
            base = super::elastic::feel(&id, pressed, hover, held, &shape, window, cx).apply(base);
        }
        let base = focus_stop(base, self.ring).when(!positioned, |b| b.relative()).when(scale < 1., |b| b.scale(scale)).child(hit_area(&id, &pointer, false, false, IconPlay::Always, window));
        icons_follow(icons, base).into_any_element()
    }
}

impl Styled for Pressable {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Pressable {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for Pressable {}

impl ParentElement for Pressable {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

// The transparent layer that tracks the pointer, so the caller keeps `on_hover` and the mouse handlers
// on the control itself. Disabled or waiting, it stops the press, so the control's own click never fires; it doesn't
// occlude, so the tooltip that says why still shows.
fn hit_area(id: &ElementId, pointer: &gpui_kit::Entity<Pointer>, disabled: bool, waiting: bool, plays: IconPlay, window: &mut Window) -> Stateful<Div> {
    div()
        .id(part(id, "hit"))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_hover(window.listener_for(pointer, move |p, hovered: &bool, _, cx| {
            p.hovered = *hovered;
            p.icons.set(*hovered && !disabled, plays);
            cx.notify();
        }))
        .map(|d| match disabled || waiting {
            true => d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
            false => d.on_mouse_down(MouseButton::Left, hold(pointer, true, window)),
        })
        // In the capture phase: a button inside the control stops the release from bubbling up to it.
        .capture_any_mouse_up(hold(pointer, false, window))
        .on_mouse_up_out(MouseButton::Left, hold(pointer, false, window))
        .when(waiting, |d| d.cursor_default())
        .when(disabled, |d| d.cursor_not_allowed())
}

// A mouse listener that records whether the control is held down.
fn hold<E: 'static>(pointer: &gpui_kit::Entity<Pointer>, held: bool, window: &Window) -> impl Fn(&E, &mut Window, &mut App) + 'static {
    window.listener_for(pointer, move |p: &mut Pointer, _: &E, _, cx| {
        if p.pressed != held {
            p.pressed = held;
            cx.notify();
        }
    })
}

fn faint_look(cx: &App) -> Look {
    let (clear, faint) = (gpui_kit::transparent_black(), palette::faint(cx));
    Look { rest: clear, hover: clear, press: clear, ink: faint, ink_hover: faint, edge: None }
}

// A Tab stop that shows the focus ring when it was reached from the keyboard. The element needs an id.
// A click must not take focus (it would pull it out of the composer), so mouse-down prevents gpui's
// focus-on-click; this listener runs before it because same-element listeners fire in reverse order.
// Keywords: focus ring, keyboard focus, tab stop, focus visible, accessibility, tab navigation
pub fn tab_stop<E: InteractiveElement>(element: E) -> E {
    focus_stop(element, Ring::Outside)
}

// Where the ring sits. gpui paints an outer shadow as a whole rectangle under the element, so it reads as a
// ring only under an opaque fill; an element with no fill of its own takes the ring inside its edge.
#[derive(Clone, Copy)]
pub(super) enum Ring {
    Outside,
    Inside,
    // Inside, as two bands: the outer ink, then the inner.
    Inks([Hsla; 2]),
}

pub(super) fn focus_stop<E: InteractiveElement>(element: E, ring: Ring) -> E {
    element.tab_index(0).focus_visible(move |s| s.shadow(focus_ring(ring))).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

// shadcn's `ring-[3px] ring-ring/50`, shown only when focus came from the keyboard. Inside, it is the
// ring at full strength and 2px, as a 50% band inside reads as a fill.
pub(super) fn focus_ring(ring: Ring) -> Vec<BoxShadow> {
    let band = super::FOCUS_RING - super::HAIRLINE;
    let (color, spread, inset) = match ring {
        Ring::Inks([outer, inner]) => {
            let shadow = |color, spread| BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: spread, inset: true };
            return vec![shadow(inner, band * 2.), shadow(outer, band)];
        }
        Ring::Outside => (super::theme::ring().opacity(0.5), super::FOCUS_RING, false),
        Ring::Inside => (super::theme::ring(), band, true),
    };
    vec![BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: spread, inset }]
}

// A 2px gap in the surface's colour, then a 2px ring in the control's: the chosen swatch.
fn halo(surface: Hsla, color: Hsla) -> Vec<BoxShadow> {
    let ring = |spread: f32, color: Hsla| BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(spread), inset: false };
    vec![ring(4., color), ring(2., surface)]
}

/// Whether `key`'s element is under the pointer, held beside it so a change redraws only the view that
/// draws it; pass the listener to that element's `on_hover`.
pub fn hover_state(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> (bool, impl Fn(&bool, &mut Window, &mut App) + 'static) {
    let state = window.use_keyed_state(key, cx, |_, _| false);
    let hovered = *state.read(cx);
    let state = state.downgrade();
    let listener = move |over: &bool, _: &mut Window, cx: &mut App| {
        let over = *over;
        state
            .update(cx, |hovered, cx| {
                if *hovered != over {
                    *hovered = over;
                    cx.notify();
                }
            })
            .ok();
    };
    (hovered, listener)
}

// How far `id`'s hover has faded in, 0 to 1, on the design's hover timing (150ms ease-out).
pub fn hover_fade(id: impl Into<gpui_kit::base::TransitionId>, hovered: bool, window: &mut Window, cx: &mut App) -> f32 {
    transition(id, if hovered { 1. } else { 0. }, Transition::new(DUR_HOVER).easing(motion::ease_out()), window, cx)
}

pub(super) fn part(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

impl Styled for Control {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Control {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for Control {
    // A dropdown's trigger answers the press, as a menu's own does (`OnPress`); a row can also be let go over.
    fn on_click(mut self, handler: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        match self.kind {
            Kind::Field => super::OnPress::on_press(self, handler),
            Kind::Row => {
                let act: super::press::OnAct = Rc::new(handler);
                self.act = Some(act.clone());
                self.interactivity().on_click(move |event, window, cx| act(event, window, cx));
                self
            }
            _ => {
                self.interactivity().on_click(handler);
                self
            }
        }
    }
}

impl ParentElement for Control {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}
