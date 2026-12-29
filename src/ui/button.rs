// shadcn/ui's Button: `Button::new(id).variant(ButtonVariant::Secondary).size(ButtonSize::Sm)`. Looks live in
// `ButtonVariant::look`, the one place that says what each variant is, as cva's `variants` table does.
use gpui_kit::{
    prelude::FluentBuilder,
    SharedString, AnyElement, App, Div, ElementId, InteractiveElement, Interactivity, IntoElement, ParentElement, RenderOnce, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window, div,
};

use super::{control::{self, Look}, theme};
use crate::{icons::Glyph, palette};

// What a button is for, as shadcn's cva variants: default, secondary, destructive, ghost, link. No outline: a button is
// told apart by its fill.
// Keywords: button variant, button style, primary secondary destructive, cva, shadcn
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ButtonVariant {
    // The accent: the action the surface is for.
    #[default]
    Default,
    // The quiet fill: a labelled action beside the primary one, and an icon in a row of filled buttons.
    Secondary,
    Destructive,
    // No fill until hovered: icon buttons (close, more, back, a row's actions) and low-stakes text actions.
    Ghost,
    // Just the accent ink, underlined on hover.
    Link,
    // A header's tools: muted glyphs that brighten under the pointer; toggled on, the glyph stays bright with no fill.
    Toolbar,
    // Ink only: a muted glyph that strengthens under the pointer, never a fill. An action inside a row that already
    // washes on hover (a channel's invite and settings, a category's +).
    Plain,
}

// A button's size on the shared control scale: sm 24, default 32, lg 40, and the same three as icon squares.
// Keywords: button size, icon button size, square button, sm lg icon, shadcn
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum ButtonSize {
    #[default]
    Default,
    Sm,
    Lg,
    // Squares for an icon alone, on the same three steps: 24, 32 and 40.
    IconXs,
    IconSm,
    IconLg,
    // An exact square the four don't cover (the server rail's 44).
    Square(f32),
}

// Where the button sits. Page is the app's own surface; the rest keep their own ink over what is behind them.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum ButtonScope {
    #[default]
    Page,
    // Translucent black over video and images.
    Media,
    // Solid white over art and video: the one action there (Join Activity, Play).
    Art,
    // A wash of the stage's ink over the call stage, which keeps its own dark palette in both themes.
    Stage,
    // A confirming fill (Discord's Success component button).
    Success,
    // A profile's own colours (a themed card): fill at rest and under the pointer, ink at rest and under it.
    Themed { rest: gpui_kit::Hsla, hover: gpui_kit::Hsla, ink: gpui_kit::Hsla, ink_hover: gpui_kit::Hsla },
}

impl ButtonScope {
    // A plain button on a bar of clear glass: white ink and a wash under the pointer. `solid` is its scope with glass off,
    // where there is no bar.
    pub fn on_clear_glass(solid: Self) -> Self {
        let white = gpui_kit::white();
        match super::glass_on() {
            true => Self::Themed { rest: gpui_kit::transparent_black(), hover: white.opacity(0.14), ink: white, ink_hover: white },
            false => solid,
        }
    }

    // The scope's colours in place of the variant's; `None` on the page.
    pub(super) fn look(self) -> Option<Look> {
        let white = gpui_kit::white();
        if let Self::Themed { rest, hover, ink, ink_hover } = self {
            return Some(Look { rest, hover, press: hover, ink, ink_hover, edge: None });
        }
        let (rest, hover, press, ink) = match self {
            Self::Page | Self::Themed { .. } => return None,
            Self::Media => (gpui_kit::black().opacity(0.6), gpui_kit::black().opacity(0.75), gpui_kit::black().opacity(0.85), white),
            // Dark ink on white whatever the theme: the art behind it is what sets the tone.
            Self::Art => (white, super::mix(white, palette::stage::bg(), 0.12), super::mix(white, palette::stage::bg(), 0.2), palette::stage::bg()),
            Self::Success => (palette::success(), palette::success_hover(), palette::success_hover(), white),
            Self::Stage => {
                let ink = palette::stage::strong();
                (ink.opacity(0.1), ink.opacity(0.16), ink.opacity(0.22), ink)
            }
        };
        Some(Look { rest, hover, press, ink, ink_hover: ink, edge: None })
    }
}

impl ButtonVariant {
    pub(super) fn look(self, cx: &App) -> Look {
        let clear = gpui_kit::transparent_black();
        let flat = |rest, hover, press, ink| Look { rest, hover, press, ink, ink_hover: ink, edge: None };
        match self {
            Self::Default => flat(theme::primary(), palette::accent_hover(), palette::accent_press(), theme::primary_foreground()),
            Self::Secondary => flat(theme::secondary(cx), palette::press(cx), palette::press(cx), theme::secondary_foreground(cx)),
            Self::Destructive => flat(theme::destructive(), palette::danger_hover(), palette::danger_hover(), theme::destructive_foreground()),
            Self::Ghost => flat(clear, theme::accent_wash(cx), palette::press(cx), theme::foreground(cx)),
            Self::Link => flat(clear, clear, clear, palette::link(cx)),
            Self::Toolbar => Look { ink_hover: palette::strong(cx), ..flat(clear, theme::accent_wash(cx), palette::press(cx), palette::muted(cx)) },
            Self::Plain => Look { ink_hover: palette::strong(cx), ..flat(clear, clear, clear, palette::muted(cx)) },
        }
    }
}

// A text button for a verb and its object, in shadcn's variants and sizes; callers add the label and `.on_click`.
// Keywords: button, cta, action, primary, secondary, destructive, ghost, link, cva, shadcn
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    base: Stateful<Div>,
    children: Vec<AnyElement>,
    variant: ButtonVariant,
    size: ButtonSize,
    scope: ButtonScope,
    disabled: bool,
    toggled: bool,
    busy: bool,
    danger: bool,
    highlighted: bool,
    glyph: Option<Glyph>,
    tooltip: Option<SharedString>,
    off: bool,
    succeeded: bool,
    round: bool,
    pill: bool,
    quiet: bool,
    loading: Option<SharedString>,
    autofocus: bool,
    glass: Option<super::GlassVariant>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self { base: div().id(id.clone()), id, children: Vec::new(), variant: ButtonVariant::default(), size: ButtonSize::default(), scope: ButtonScope::default(), disabled: false, toggled: false, busy: false, danger: false, highlighted: false, glyph: None, tooltip: None, off: false, succeeded: false, round: false, pill: false, quiet: false, loading: None, autofocus: false, glass: None }
    }

    // The one close button: a ghost X at the top right of whatever it closes (dialog, panel, popover, settings).
    pub fn close(id: impl Into<ElementId>) -> Self {
        Self::new(id).variant(ButtonVariant::Ghost).size(ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close")
    }

    // The one way to ask again after a load failed, the same wherever it shows.
    pub fn retry(id: impl Into<ElementId>) -> Self {
        Self::new(id).variant(ButtonVariant::Secondary).child("Try again")
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    // The destructive row's look on a quiet button: danger ink, and on hover the danger fill under white ink.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    // Shows the hover state without the pointer: a row of states side by side, the keyboard's row.
    pub fn highlighted(mut self, on: bool) -> Self {
        self.highlighted = on;
        self
    }

    // The glyph of an icon button, sized for the button.
    pub fn icon(mut self, glyph: Glyph) -> Self {
        self.glyph = Some(glyph);
        self
    }

    // For a button the pointer crosses all day (a message's bar): its icon doesn't play on hover.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    // Names an icon button; every one has it.
    pub fn tooltip_text(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    // Something switched off (a muted mic): danger ink.
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    // The action just worked (Copied): the positive ink until the caller clears it.
    pub fn succeeded(mut self, on: bool) -> Self {
        self.succeeded = on;
        self
    }

    // A circle, for an icon alone.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    // Fully round ends at the width its content needs.
    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    pub fn scope(mut self, scope: ButtonScope) -> Self {
        self.scope = scope;
        self
    }

    // A toggle that's on: the accent tint.
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = on;
        self
    }

    // Busy without changing size: the content stays in place, invisible, under the mini wave.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    // Busy: the mini wave and `label` in place of the content, until the caller clears it.
    pub fn loading(mut self, label: Option<impl Into<SharedString>>) -> Self {
        self.loading = label.map(Into::into);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    // For a button floating over content: Liquid Glass, tinted with the variant's own colour where it has one (Default,
    // Destructive) and plain for the rest, clear over media. One already on glass stays without.
    pub fn glass(self) -> Self {
        self.glass_as(super::GlassVariant::Regular)
    }

    // The same glass as the bar it stands beside (the composer's +).
    pub fn glass_as(mut self, variant: super::GlassVariant) -> Self {
        self.glass = Some(variant);
        self
    }

    // Has the keyboard as its surface opens: a destructive confirm's Cancel, so Enter backs out.
    pub fn autofocus(mut self, on: bool) -> Self {
        self.autofocus = on;
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let base = match self.autofocus && !self.disabled {
            true => {
                let focus = window.use_keyed_state(control::part(&self.id, "autofocus"), cx, |window, cx| {
                    let focus = cx.focus_handle().tab_stop(true);
                    window.focus(&focus, cx);
                    focus
                });
                self.base.track_focus(focus.read(cx))
            }
            false => self.base,
        };
        // Over a picture the page's selected fill can't be told from the art: the scrim stays and the glyph turns honey.
        let on_media = matches!(self.scope, ButtonScope::Media);
        let control = control::button_control(self.id, base, self.variant, self.scope, self.size, self.disabled, self.glyph, self.tooltip, cx)
            .when_some(self.glass, |c, variant| {
                let own = matches!(self.variant, ButtonVariant::Default | ButtonVariant::Destructive) && !on_media;
                c.glazed(if on_media { super::GlassVariant::Clear } else { variant }, own, cx)
            })
            .toggled(self.toggled && self.variant != ButtonVariant::Toolbar && !on_media, cx)
            .when(self.toggled && on_media, |c| c.inked(palette::accent()))
            .lit(self.toggled && self.variant == ButtonVariant::Toolbar, cx)
            .highlighted(self.highlighted)
            .off(self.off, cx)
            .succeeded(self.succeeded, cx)
            .when(self.round, |c| c.round())
            .when(self.pill, |c| c.pill())
            .busy(self.busy)
            .when(self.quiet, |c| c.plays(super::IconPlay::Never))
            .when(self.danger, |c| c.danger(cx))
            .loading(self.loading);
        gpui_kit::ParentElement::children(control, self.children).render(window, cx)
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for Button {}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}
