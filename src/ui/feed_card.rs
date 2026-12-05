// A feed card: who did something, what it was, a row of small facts about it, and its art on the right.
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, component::Icon, div, img, px,
    prelude::FluentBuilder,
};

use super::{AvatarGroup, Card, HAIRLINE, ICON_XL, ICON_XS, LINE_DETAIL, LINE_XS, RADIUS_MD, Squircle, TEXT_SM, TEXT_XS, TEXT_XXS, Tooltip, line, row};
use crate::{icons::Glyph, palette};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type OnHover = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

// The byline's faces, and the art's side: the card's height less its 4px inset, so the picture sits close to the
// edge while the words keep their 8px.
const FACE: f32 = 16.;
const ART: f32 = 56.;
// The art's gap inside the card's hairline. Its corner is the card's less this gap and the hairline, so the two
// curves run parallel.
const INSET: f32 = 4.;
// A card stacked in a narrow list: the large card radius reads too round at this height.
const RADIUS: f32 = RADIUS_MD;
// Where the facts start inside the card: its 8px leading padding and the 8px gap before the art.
const FACTS_START: Pixels = px(16.);
const FACT_GAP: Pixels = px(8.);
// A fact's glyph to its words (`gap_1`).
const ICON_GAP: Pixels = px(4.);
// Room kept for "+N": a 10px count in its 4px-padded pill.
const MORE_CHIP: Pixels = px(24.);
// "+N" over the faces names at most this many before counting the rest.
const MAX_NAMED: usize = 10;

// Someone's recent or current thing (a game, a show, a song) as a card: their faces and name over a one-line
// title, then a row of facts (`FeedMeta`, each a glyph and a few words, cut off where the card ends), and a 56px
// picture inset 4px from the card's edge, or a glyph on a tile when there is none. "+N" after the name counts the others who took part.
// Keywords: feed card, activity card, content card, recent activity, played, listened, watched, game card, member list activity, now playing card
#[derive(IntoElement)]
pub struct FeedCard {
    id: ElementId,
    faces: Vec<AnyElement>,
    name: SharedString,
    name_ink: Option<Hsla>,
    others: usize,
    other_names: Vec<SharedString>,
    title: SharedString,
    meta: Vec<FeedMeta>,
    art: Option<SharedString>,
    fallback: Icon,
    selected: bool,
    width: Option<Pixels>,
    on_click: Option<OnClick>,
    on_hover: Option<OnHover>,
}

impl FeedCard {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            faces: Vec::new(),
            name: name.into(),
            name_ink: None,
            others: 0,
            other_names: Vec::new(),
            title: title.into(),
            meta: Vec::new(),
            art: None,
            fallback: Icon::new(Glyph::Game),
            selected: false,
            width: None,
            on_click: None,
            on_hover: None,
        }
    }

    // Up to three faces lead the name, overlapped; pass them built (a photo, or a monogram when there is none).
    pub fn faces(mut self, faces: impl IntoIterator<Item = AnyElement>) -> Self {
        self.faces = faces.into_iter().take(3).collect();
        self
    }

    // The name in its own colour (a role's), instead of the muted ink.
    pub fn name_ink(mut self, ink: Option<Hsla>) -> Self {
        self.name_ink = ink;
        self
    }

    // How many others took part, and the names known of them, which "+N"'s tooltip lists.
    pub fn others(mut self, count: usize, names: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.others = count;
        self.other_names = names.into_iter().map(Into::into).collect();
        self
    }

    // The card's outer width: the facts that don't fit fold into a "+N" whose tooltip names them. Without it
    // the row clips at the art.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    pub fn meta(mut self, meta: impl IntoIterator<Item = FeedMeta>) -> Self {
        self.meta.extend(meta);
        self
    }

    // The picture on the right; `fallback` is the glyph its tile shows when there is none.
    pub fn art(mut self, url: Option<impl Into<SharedString>>, fallback: Icon) -> Self {
        self.art = url.map(Into::into);
        self.fallback = fallback;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for FeedCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let page = palette::surface(palette::Level::Page, cx);
        let (strong, muted) = (palette::strong(cx), palette::muted(cx));
        let byline = row()
            .h(LINE_DETAIL)
            .gap_1()
            .when(!self.faces.is_empty(), |r| r.child(AvatarGroup::stacked(self.faces, FACE, page).flex_none().mr_0p5()))
            .child(line(self.name).text_size(TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(self.name_ink.unwrap_or(muted)))
            .when(self.others > 0, |r| r.child(more_chip((self.id.clone(), "others"), self.others, others_tip(self.others, &self.other_names), strong, cx)));
        let title = line(self.title).h(LINE_DETAIL).text_size(TEXT_SM).font_weight(FontWeight::MEDIUM).text_color(palette::text(cx));
        let card_id = self.id.clone();
        let mut meta = self.meta;
        let hidden: Vec<SharedString> = match self.width {
            Some(width) => {
                let shown = fitting(&meta, width - px(ART + INSET + 2. * f32::from(HAIRLINE)) - FACTS_START, window);
                meta.split_off(shown).into_iter().map(|m| m.label).collect()
            }
            None => Vec::new(),
        };
        let facts = row()
            .h(LINE_XS)
            .gap_2()
            .overflow_hidden()
            .children(meta.into_iter().enumerate().map(|(i, meta)| meta.render(ElementId::NamedChild(std::sync::Arc::new(card_id.clone()), format!("meta-{i}").into()), muted, palette::positive_ink(cx))))
            .when(!hidden.is_empty(), |r| r.child(more_chip((card_id.clone(), "facts"), hidden.len(), hidden.join(" · "), strong, cx)));
        let art = match self.art {
            Some(url) => img(url).size(px(ART)).flex_none().object_fit(gpui_kit::ObjectFit::Cover).squircle(RADIUS - INSET - f32::from(HAIRLINE)).into_any_element(),
            None => row().size(px(ART)).flex_none().justify_center().squircle(RADIUS - INSET - f32::from(HAIRLINE)).bg(palette::selected(cx)).text_color(muted).child(self.fallback.size(ICON_XL)).into_any_element(),
        };
        let (on_click, on_hover) = (self.on_click, self.on_hover);
        Card::interactive(self.id, cx)
            .on_page(cx)
            .toggled(self.selected, cx)
            // Toggling drops a row's edge; the card keeps its hairline selected too.
            .bordered(cx)
            .squircle(RADIUS)
            .pl_2()
            .pr(px(INSET))
            .py(px(INSET))
            .gap_2()
            .child(super::col().flex_1().child(byline).child(title).child(facts))
            .child(art)
            .when_some(on_click, |card, handler| card.on_click(handler))
            .when_some(on_hover, |card, handler| card.on_hover(handler))
    }
}

// One fact on a feed card: a 12px glyph and a few words, in the positive ink while it is happening now, with an
// optional tooltip that says it in full ("Played 5 days in a row" over "5x Streak").
// Keywords: feed meta, card fact, activity badge, streak, trending, new player, timestamp row, party size
pub struct FeedMeta {
    icon: Icon,
    text: AnyElement,
    // The words as text: what's measured to fit the row, and what "+N" lists once it's folded away.
    label: SharedString,
    positive: bool,
    positive_icon: bool,
    tooltip: Option<SharedString>,
}

impl FeedMeta {
    pub fn new(icon: Icon, text: impl Into<SharedString>) -> Self {
        let label = text.into();
        Self::element(icon, div().child(label.clone()), label)
    }

    // Any element in place of the words (a clock that counts up), with the words it shows as `label`.
    pub fn element(icon: Icon, text: impl IntoElement, label: impl Into<SharedString>) -> Self {
        Self { icon, text: text.into_any_element(), label: label.into(), positive: false, positive_icon: false, tooltip: None }
    }

    // Happening now: the glyph and words in the positive ink.
    pub fn positive(mut self, positive: bool) -> Self {
        self.positive = positive;
        self
    }

    pub fn tooltip(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.tooltip = text.map(Into::into);
        self
    }

    // Only the glyph turns positive: "New Player" keeps muted words.
    pub fn positive_icon(mut self) -> Self {
        self.positive_icon = true;
        self
    }

    // Its drawn width: the glyph, its 4px gap, then the words.
    fn width(&self, window: &mut Window) -> Pixels {
        let style = window.text_style();
        let run = style.to_run(self.label.len());
        ICON_XS + ICON_GAP + window.text_system().layout_line(&self.label, TEXT_XS, &[run], None).width
    }

    // `positive` is the ink for what's happening now: the page's green, or a lighter one over art.
    pub(super) fn render(self, id: ElementId, muted: Hsla, positive: Hsla) -> AnyElement {
        let ink = if self.positive { positive } else { muted };
        let icon = if self.positive_icon { self.icon.text_color(positive) } else { self.icon };
        let fact = row().id(id).flex_none().gap_1().text_size(TEXT_XS).text_color(ink).child(icon.size(ICON_XS).flex_none()).child(div().whitespace_nowrap().child(self.text));
        match self.tooltip {
            Some(text) => fact.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx)).into_any_element(),
            None => fact.into_any_element(),
        }
    }
}

// How many facts fit `room` side by side 8px apart, leaving space for the "+N" that counts the rest; the first
// always shows.
fn fitting(meta: &[FeedMeta], room: Pixels, window: &mut Window) -> usize {
    let widths: Vec<Pixels> = meta.iter().map(|m| m.width(window)).collect();
    let span = |n: usize| widths[..n].iter().fold(px(0.), |sum, w| sum + *w) + FACT_GAP * n.saturating_sub(1) as f32;
    if span(widths.len()) <= room {
        return widths.len();
    }
    (1..widths.len()).rev().find(|&n| span(n) + FACT_GAP + MORE_CHIP <= room).unwrap_or(1)
}

// "+N" after the name or the facts: a pill whose tooltip says who or what it stands for.
fn more_chip(id: (ElementId, &'static str), count: usize, tip: String, ink: Hsla, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let tip = SharedString::from(tip);
    div()
        .id(ElementId::NamedChild(std::sync::Arc::new(id.0), id.1.into()))
        .flex_none()
        .px_1()
        .rounded_full()
        .bg(palette::selected(cx))
        .text_size(TEXT_XXS)
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .child(format!("+{count}"))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

// "Mira, Theo and 9 others": the names known, then a count of the rest.
fn others_tip(count: usize, names: &[SharedString]) -> String {
    let named: Vec<&str> = names.iter().take(count.min(MAX_NAMED)).map(SharedString::as_ref).collect();
    match (named.as_slice(), count - named.len()) {
        ([], rest) => format!("{rest} others"),
        ([one], 0) => (*one).to_owned(),
        (names, 0) => format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
        (names, 1) => format!("{} and 1 other", names.join(", ")),
        (names, rest) => format!("{} and {rest} others", names.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_others_tip_names_who_it_can_then_counts() {
        let names = |n: &[&str]| n.iter().map(|s| SharedString::from(*s)).collect::<Vec<_>>();
        assert_eq!(others_tip(1, &names(&["Mira"])), "Mira");
        assert_eq!(others_tip(2, &names(&["Mira", "Theo"])), "Mira and Theo");
        assert_eq!(others_tip(3, &names(&["Mira", "Theo"])), "Mira, Theo and 1 other");
        assert_eq!(others_tip(4, &[]), "4 others");
    }
}
