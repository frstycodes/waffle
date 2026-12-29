// shadcn/ui's Popover: a floating surface for anything, ringed, shadowed, never behind the pointer.
#![allow(unused_imports)]
use gpui_kit::*;

use super::*;
use crate::{icons::Glyph, illustration::Illustration, palette};

// A bar that floats over a page's foot (unsaved changes, bulk actions): the overlay card at the settings
// column's width. It occludes, so the rows under it never take its hover or clicks.
// Keywords: popover, shadcn
pub struct Popover;

impl Popover {
    // A bar that floats over a page's foot (unsaved changes, bulk actions): the overlay card at the settings
    // column's width. It occludes, so the rows under it never take its hover or clicks.
    pub fn bar(id: impl Into<ElementId>, cx: &App) -> Springy<Stateful<Div>> {
        super::floating_bar(id, cx)
    }

    /// A surface floating over everything after it, placed by its parent's position and kept inside the
    /// window, under its title line. It occludes, so nothing under it lights up or takes its clicks.
    pub fn floating(id: impl Into<ElementId>, content: impl IntoElement) -> Deferred {
        super::floating(id, content)
    }

    /// `floating` with its `corner` pinned to the window point `at` (a click, a button's edge).
    pub fn floating_at(id: impl Into<ElementId>, at: Point<Pixels>, corner: Anchor, content: impl IntoElement) -> Deferred {
        super::floating_at(id, at, corner, content)
    }
}

// A floating surface (menu, popover, picker): rounded, ringed and shadowed, with its content inset so
// nothing reaches the rounded edge. A menu card is `surface(cx).w(px(248.))`.
// Keywords: popover, card, menu, panel, popup, picker, shadcn
pub struct PopoverContent;

impl PopoverContent {
    // A floating surface (menu, popover, picker): rounded, ringed and shadowed, with its content inset so
    // nothing reaches the rounded edge. A menu card is `surface(cx).w(px(248.))`.
    // Keywords: popover, card, menu, panel, popup, picker
    #[track_caller]
    pub fn new(cx: &App) -> Springy<Div> {
        super::surface(cx)
    }

    // A floating surface in a scope's own colours (the call stage's dark overlay and ring, a menu in its ink): the
    // kit's surface with its `fill` and the hairline `ring` the scope draws. Callers add placement and children.
    // Keywords: stage card, menu card, scoped surface, popover in stage colours, dark overlay card
    pub fn scoped(fill: Hsla, ring: Hsla, cx: &App) -> Div {
        super::surface_in(fill, ring, cx)
    }

    // The surface for what opens over a card or a picker that is glass already: solid whatever the setting.
    // Keywords: nested popover, popover in popover, solid popover, card inside card
    pub fn nested(cx: &App) -> Div {
        solid(col().squircle(RADIUS_LG), cx).p(px(SURFACE_INSET)).gap(px(1.))
    }

    // The surface over the call stage, which keeps its own dark palette in both themes.
    // Keywords: stage popover, stage menu, dark popover, call card
    #[track_caller]
    pub fn stage(cx: &App) -> Springy<Div> {
        glazed(springy(col()).squircle(RADIUS_LG), GlassVariant::StageMenu, cx).p(px(SURFACE_INSET)).gap(px(1.))
    }

    // A popup that rises from the top edge of the field it belongs to (the composer's mention list, its command
    // picker, a warning before sending): the parent's width, lifted clear of it, on the overlay fill. The parent is
    // `relative()`; callers add padding and children, then wrap it in `rising`.
    // Keywords: composer popup, autocomplete card, popup above field, anchored to parent, mention list, command picker
    pub fn above(id: impl Into<ElementId>, cx: &App) -> Springy<Stateful<Div>> {
        // lint-allow(raw-margin): `bottom` is the parent's full height, which can't also carry the pixel lift
        glazed(springy(col()), GlassVariant::Menu, cx).id(id).occlude().absolute().left_neg_px().right_neg_px().bottom(relative(1.)).mb(px(POPUP_LIFT))
            .squircle(RADIUS_LG).text_size(TEXT_SM)
    }

    // A popup's entrance: it grows from 95% at its bottom centre as it fades in.
    pub fn rising(card: Springy<Stateful<Div>>, key: impl Into<ElementId>) -> AnimationElement<Rising<Springy<Stateful<Div>>>> {
        super::springy::rise_from(card.transform_origin(point(relative(0.5), relative(1.))), key, Duration::ZERO, 0.95, DUR_POP, true)
    }
}

// How far a popup sits above the field it rises from.
const POPUP_LIFT: f32 = 8.;


