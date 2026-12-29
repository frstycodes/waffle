// Pieces the app had rebuilt by hand in many places, now one component each: the dialog header, section
// labels, labels over media, list rows and the floating toolbar.
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Hsla, InteractiveElement, Interactivity, IntoElement, ParentElement, RenderOnce, SharedString, Stateful, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};

use super::{Button, ButtonSize, ButtonVariant, Control, LINE_LG, RADIUS_SM, RADIUS_XS, Squircle, TEXT_LG, TEXT_SM, TEXT_XS, col, line, menu_row, row};
use crate::{icons::Glyph, palette};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

// A dialog's header: its title, with an optional lead before it (an app's tile) and a muted line under it,
// and the close button at the end.
// Keywords: modal title, dialog title, close button, header, heading, x
#[derive(IntoElement)]
pub struct DialogHeader {
    id: ElementId,
    title: SharedString,
    subtitle: Option<AnyElement>,
    lead: Option<AnyElement>,
    on_close: Option<OnClick>,
}

// A dialog's title row with its close button; see `DialogHeader`.
// Keywords: modal title, dialog title, close button, header, heading, x
pub fn dialog_header(id: impl Into<ElementId>, title: impl Into<SharedString>) -> DialogHeader {
    DialogHeader { id: id.into(), title: title.into(), subtitle: None, lead: None, on_close: None }
}

impl DialogHeader {
    // The muted line under the title: a channel's name, what the dialog is for.
    pub fn subtitle(mut self, subtitle: impl IntoElement) -> Self {
        self.subtitle = Some(subtitle.into_any_element());
        self
    }

    // Before the title: an app's or server's tile.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    pub fn on_close(mut self, on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Box::new(on_close));
        self
    }
}

impl RenderOnce for DialogHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let close = self.on_close.map(|on_close| Button::new(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "close".into())).variant(ButtonVariant::Ghost).size(ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Close").on_click(on_close));
        row()
            .items_start()
            .gap_3()
            .children(self.lead.map(|lead| div().flex_none().child(lead)))
            .child(
                col()
                    .flex_1()
                    .gap_0p5()
                    .child(div().text_size(TEXT_LG).line_height(LINE_LG).font_weight(FontWeight::SEMIBOLD).text_color(strong).child(self.title))
                    .children(self.subtitle.map(|s| div().text_size(TEXT_SM).text_color(muted).child(s))),
            )
            .children(close)
    }
}

// How much a section label stands out: the usual muted small caps-weight label, a fainter one in dense
// lists, or a strong one that heads a form group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    Muted,
    Faint,
    Strong,
}

// A small heading over a group of things (a list section, a form group, a picker's category); the caller
// can add a lead glyph or a trailing count as children.
// Keywords: section heading, group label, caption, subheading, eyebrow, category title, form label
pub fn section_label(text: impl Into<SharedString>, kind: Heading, cx: &App) -> Div {
    let label = row().gap_1p5().font_weight(FontWeight::SEMIBOLD);
    let label = match kind {
        Heading::Muted => label.text_size(TEXT_XS).text_color(palette::muted(cx)),
        Heading::Faint => label.text_size(TEXT_XS).text_color(palette::faint(cx)),
        Heading::Strong => label.text_size(TEXT_SM).text_color(palette::strong(cx)),
    };
    label.child(text.into())
}

// A label over an image or video (a duration, GIF, a muted mark): white on the media scrim, whatever the theme.
// Keywords: duration, gif label, video badge, overlay label, on media, scrim label
pub fn media_label() -> Div {
    div().h(px(20.)).px(px(7.)).flex_none().squircle(RADIUS_XS).bg(palette::media_scrim().opacity(0.72)).text_color(gpui_kit::white()).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).flex().items_center().gap_1()
}

// A chip over a picture or video for what must read on any of them: a call tile's name, its mute and deafen marks.
// White on 65% black; `small` is for a compact tile.
// Keywords: name chip, name tag, tile label, mute mark, call tile, media chip, on media, over video, overlay chip
pub fn media_chip(small: bool) -> Div {
    let chip = super::row().gap_1p5().squircle(RADIUS_XS).bg(gpui_kit::black().opacity(0.65)).text_color(gpui_kit::white());
    match small {
        true => chip.h_6().px_1p5().text_size(super::TEXT_XS),
        false => chip.h_7().px_2().text_size(super::TEXT_SM),
    }
}

// A fade along a box's top or bottom edge: `ink` at the edge, held for `hold` of the way in, then clear. It
// grounds labels over a picture, or shows where clipped content runs on.
// Keywords: edge fade, fade, scrim, gradient, text over video, label over media, more below, clipped
pub fn edge_fade(top: bool, height: f32, ink: Hsla, hold: f32) -> Div {
    let ground = gpui_kit::linear_gradient(if top { 180. } else { 0. }, gpui_kit::linear_color_stop(ink, hold), gpui_kit::linear_color_stop(ink.opacity(0.), 1.));
    let strip = div().absolute().left_0().right_0().h(px(height)).bg(ground);
    if top { strip.top_0() } else { strip.bottom_0() }
}

// How tall a list row is: dense (36, a picker), default (48, a member), tall (60, a friend with a status line),
// fitted to its content (a message, a template; pad it yourself) or an exact height (a density-scaled row).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum RowHeight {
    Dense,
    #[default]
    Default,
    Tall,
    Fit,
    Exact(f32),
}

// What a row's title is: plain text, or an element (a name with its matched letters marked).
enum Title {
    Text(SharedString),
    Element(AnyElement),
}

// A row for a person or thing in a list: a lead (avatar, tile, icon), its name with a muted line under it,
// and trailing actions; it fills on hover. Keeps the builder chain (`.on_click`, `.toggled`, layout).
// Keywords: person row, member row, friend row, user row, list item, avatar name subtitle, result row, message row, timestamp, request row, activity row
#[derive(IntoElement)]
pub struct ListRow {
    control: Control,
    title: Title,
    title_ink: Option<Hsla>,
    title_weight: FontWeight,
    stamp: Option<SharedString>,
    lead: Option<AnyElement>,
    subtitle: Option<AnyElement>,
    body: Option<AnyElement>,
    top: bool,
    trailing: Vec<AnyElement>,
    height: RowHeight,
}

// A list row for a person or thing: lead, name, muted line, trailing actions; see `ListRow`.
// Keywords: person row, member row, friend row, user row, list item, avatar name subtitle, result row, message row, timestamp, request row, activity row
pub fn list_row(id: impl Into<ElementId>, title: impl Into<SharedString>, cx: &App) -> ListRow {
    ListRow {
        control: menu_row(id, cx).gap_3(),
        title: Title::Text(title.into()),
        title_ink: None,
        title_weight: FontWeight::MEDIUM,
        stamp: None,
        lead: None,
        subtitle: None,
        body: None,
        top: false,
        trailing: Vec::new(),
        height: RowHeight::Default,
    }
}

impl ListRow {
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    pub fn subtitle(mut self, subtitle: impl IntoElement) -> Self {
        self.subtitle = Some(subtitle.into_any_element());
        self
    }

    // Under the title, running over as many lines as it needs (a message's text, a template's channels); the
    // caller clamps it. Pair it with `.top()` and `RowHeight::Fit`.
    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }

    // The title as an element, for text with marks in it (the letters a search matched).
    pub fn title_element(mut self, title: impl IntoElement) -> Self {
        self.title = Title::Element(title.into_any_element());
        self
    }

    // The title in an ink other than strong (a playing activity's accent).
    pub fn title_ink(mut self, ink: Hsla) -> Self {
        self.title_ink = Some(ink);
        self
    }

    // A time beside the title, faint, kept on its line.
    pub fn stamp(mut self, stamp: impl Into<SharedString>) -> Self {
        self.stamp = Some(stamp.into());
        self
    }

    // The lead sits at the row's top instead of its middle, for a row whose text runs to several lines.
    pub fn top(mut self) -> Self {
        self.top = true;
        self
    }

    // After the text: actions, a count, a time.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing.push(trailing.into_any_element());
        self
    }

    pub fn height(mut self, height: RowHeight) -> Self {
        self.height = height;
        self
    }

    // The row's own control, for its options (`.toggled`, `.highlighted`, `.danger`).
    pub fn control(mut self, f: impl FnOnce(Control) -> Control) -> Self {
        self.control = f(self.control);
        self
    }
}

impl Styled for ListRow {
    fn style(&mut self) -> &mut StyleRefinement {
        self.control.style()
    }
}

impl InteractiveElement for ListRow {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.control.interactivity()
    }
}

impl StatefulInteractiveElement for ListRow {}

impl RenderOnce for ListRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (strong, muted, faint) = (palette::strong(cx), palette::muted(cx), palette::faint(cx));
        let control = match self.height {
            RowHeight::Dense => self.control.h(px(36.)),
            RowHeight::Default => self.control.h(px(48.)),
            RowHeight::Tall => self.control.h(px(60.)),
            RowHeight::Fit => self.control.h_auto(),
            RowHeight::Exact(height) => self.control.h(px(height)),
        };
        let (ink, weight) = (self.title_ink.unwrap_or(strong), self.title_weight);
        let title = match self.title {
            Title::Text(text) => line(text).font_weight(weight).text_color(ink).into_any_element(),
            Title::Element(el) => div().min_w_0().font_weight(weight).text_color(ink).child(el).into_any_element(),
        };
        let head = match self.stamp {
            Some(stamp) => row().items_baseline().gap_2().child(title).child(div().flex_none().text_size(TEXT_XS).font_weight(FontWeight::NORMAL).text_color(faint).child(stamp)).into_any_element(),
            None => title,
        };
        control
            .when(self.top, |c| c.items_start())
            .children(self.lead.map(|lead| div().flex_none().child(lead)))
            .child(
                col()
                    .min_h_0()
                    .flex_1()
                    .child(head)
                    .children(self.subtitle.map(|s| div().min_w_0().truncate().text_size(TEXT_XS).text_color(muted).child(s)))
                    .children(self.body),
            )
            .when(!self.trailing.is_empty(), |r| r.child(row().flex_none().gap_1().children(self.trailing)))
    }
}

// A small floating bar of icon buttons (a message's hover actions, an image's tools): the overlay surface,
// tight around its buttons, with room for the rim round the end ones on glass. It occludes, so what's under it never takes its hover.
// Keywords: hover actions, action bar, floating toolbar, icon bar, message actions
pub fn toolbar(id: impl Into<ElementId>, cx: &App) -> super::Springy<Stateful<Div>> {
    super::capsule(toolbar_row(super::glazed(super::springy(div()), super::GlassVariant::Regular, cx), id), RADIUS_SM).when(super::glass_on(), |bar| bar.p_1())
}

// `toolbar` over something that is glass already (a file in the composer's tray): solid whatever the setting.
// Keywords: solid toolbar, action bar on glass, nested toolbar
pub fn solid_toolbar(id: impl Into<ElementId>, cx: &App) -> super::Springy<Stateful<Div>> {
    toolbar_row(super::solid(super::springy(div()), cx), id)
}

fn toolbar_row(bar: super::Springy<Div>, id: impl Into<ElementId>) -> super::Springy<Stateful<Div>> {
    bar.id(id).occlude().flex().items_center().gap_0p5().p_0p5().squircle(RADIUS_SM)
}
