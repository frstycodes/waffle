// shadcn/ui's Sonner: what just happened, rising in and leaving by itself.
#![allow(unused_imports)]
use gpui_kit::*;

use super::*;
use crate::{icons::Glyph, illustration::Illustration, palette};

// A toast: one line (and an optional detail) on the floating surface, rising in over 240ms from 8px lower
// and 0.97. GAP: the design also un-blurs it from 4px (`filter: blur`); gpui has no element blur.
// Keywords: text toast, plain toast, snackbar, one line message, shadcn
pub struct Sonner;

impl Sonner {
    // A toast: one line (and an optional detail) on the floating surface, rising in over 240ms from 8px lower
    // and 0.97. GAP: the design also un-blurs it from 4px (`filter: blur`); gpui has no element blur.
    pub fn toast(id: impl Into<ElementId>, glyph: Glyph, ink: Hsla, title: impl Into<SharedString>, detail: Option<SharedString>, cx: &App) -> AnyElement {
        Self::toast_with(id, glyph, ink, title, detail, None, cx)
    }

    // A toast with its one action (Undo) at the end.
    pub fn toast_with(id: impl Into<ElementId>, glyph: Glyph, ink: Hsla, title: impl Into<SharedString>, detail: Option<SharedString>, action: Option<AnyElement>, cx: &App) -> AnyElement {
        toast(id, Icon::new(glyph).size(px(20.)).text_color(ink), title, detail, action, cx)
    }

    // A toast for something still under way: the spinner leads it, and it stays until the outcome replaces it.
    // Keywords: loading toast, progress toast, verifying, working, spinner, pending
    pub fn loading(id: impl Into<ElementId>, title: impl Into<SharedString>, cx: &App) -> AnyElement {
        toast(id, Spinner::new("toast-loading", palette::muted(cx), 14.), title, None, None, cx)
    }

    // A toast of one line of text, with no lead glyph, rising in like `ui::toast`.
    // Keywords: text toast, plain toast, snackbar, one line message
    pub fn text(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> AnyElement {
        super::toast_text(id, text, cx)
    }
}

fn toast(id: impl Into<ElementId>, lead: impl IntoElement, title: impl Into<SharedString>, detail: Option<SharedString>, action: Option<AnyElement>, cx: &App) -> AnyElement {
    let (strong, muted) = (palette::strong(cx), palette::muted(cx));
    div()
        .relative()
        .w_full()
        .max_w(px(380.))
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(10.))
        .pr(px(10.))
        .pl(px(14.))
        .squircle(RADIUS_LG)
        .bg(palette::surface(palette::Level::Overlay, cx))
        .shadow(shadow_pop(cx))
        .child(row().flex_none().size(px(20.)).justify_center().child(lead))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .text_size(TEXT_SM)
                .line_height(LINE_SM)
                .font_weight(FontWeight::NORMAL)
                .text_color(strong)
                .child(title.into())
                .when_some(detail, |d, detail| d.child(div().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(muted).child(detail))),
        )
        .children(action)
        .with_animation(id, Animation::new(Duration::from_millis(240)).with_easing(|t| motion::ease_out().sample(t)), |toast, t| toast.opacity(t).translate_y(px(8. * (1. - t))).scale(0.97 + 0.03 * t))
        .into_any_element()
}
