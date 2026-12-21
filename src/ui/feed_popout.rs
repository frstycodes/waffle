// A feed card opened: who did it, the thing itself over its own art, what you can do with it, and a way to answer.
use std::{ops::Range, rc::Rc};

use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, HighlightStyle, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText,
    Window, component::Icon, div, img, linear_color_stop, linear_gradient, prelude::FluentBuilder, px,
};

use super::{AVATAR_SM, AvatarGroup, Button, ButtonSize, ButtonVariant, FeedMeta, ICON_XL, LINE_SM, PopoverContent, RADIUS_SM, RADIUS_XS, Squircle, TEXT_MD, TEXT_SM, col, line, row};
use crate::palette::{self, stage};

type OnReact = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;
type OnHover = Box<dyn Fn(&bool, &mut Window, &mut App)>;

// Discord's popout width.
pub const FEED_POPOUT_WIDTH: f32 = 348.;
const ART: f32 = 72.;
// A cover is box art, 3:4.
const COVER_HEIGHT: f32 = 96.;
// The hero's wash: the art's colour at its top left, deepening toward the media scrim at its bottom right.
const WASH_DEPTH: f32 = 0.55;
// An emoji in the reactions row, as Discord sizes them.
pub const FEED_REACTION: f32 = 28.;
const REACTION_BUTTON: f32 = 44.;
// The brand mark's tile in the hero's top right corner, light over the dark art.
const MARK_WASH: f32 = 0.14;

// The card a feed card opens (`FeedCard`): faces and a one-line headline ("juniper played"), then a hero washed in
// its art's colour, the 72px art (3:4 for a game's cover), a title of up to three lines clear of the
// brand mark, a subtitle, its facts wrapped, and the actions (`ButtonScope::Art`); under it a row of quick
// reactions and a reply field. The hero keeps light ink in both themes, since the art sets its tone.
// Keywords: feed popout, activity popout, activity card open, now playing popout, played popout, reply to activity, react to activity, content popout
#[derive(IntoElement)]
pub struct FeedPopout {
    id: ElementId,
    faces: Vec<AnyElement>,
    headline: SharedString,
    strong: Vec<Range<usize>>,
    on_headline: Option<OnClick>,
    title: SharedString,
    subtitle: Option<SharedString>,
    meta: Vec<FeedMeta>,
    art: Option<SharedString>,
    cover: bool,
    tint: Option<gpui_kit::Hsla>,
    fallback: Icon,
    mark: Option<SharedString>,
    actions: Vec<AnyElement>,
    reactions: Option<(Vec<AnyElement>, OnReact)>,
    reply: Option<AnyElement>,
    on_hover: Option<OnHover>,
}

impl FeedPopout {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            faces: Vec::new(),
            headline: SharedString::default(),
            strong: Vec::new(),
            on_headline: None,
            title: title.into(),
            subtitle: None,
            meta: Vec::new(),
            art: None,
            cover: false,
            tint: None,
            fallback: Icon::new(crate::icons::Glyph::Game),
            mark: None,
            actions: Vec::new(),
            reactions: None,
            reply: None,
            on_hover: None,
        }
    }

    // Up to three faces before the headline.
    pub fn faces(mut self, faces: impl IntoIterator<Item = AnyElement>) -> Self {
        self.faces = faces.into_iter().take(3).collect();
        self
    }

    // The headline, muted, with the `strong` byte ranges (the names) in the strong ink.
    pub fn headline(mut self, text: impl Into<SharedString>, strong: Vec<Range<usize>>) -> Self {
        self.headline = text.into();
        self.strong = strong;
        self
    }

    // Clicking the faces or headline (to open whose it is).
    pub fn on_headline_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_headline = Some(Rc::new(handler));
        self
    }

    pub fn subtitle(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.subtitle = text.map(Into::into);
        self
    }

    pub fn meta(mut self, meta: impl IntoIterator<Item = FeedMeta>) -> Self {
        self.meta.extend(meta);
        self
    }

    pub fn art(mut self, url: Option<impl Into<SharedString>>, fallback: Icon) -> Self {
        self.art = url.map(Into::into);
        self.fallback = fallback;
        self
    }

    // The art is box art (a game's cover): drawn 3:4 rather than square.
    pub fn cover(mut self, cover: bool) -> Self {
        self.cover = cover;
        self
    }

    // The colour the hero takes from its art; a neutral dark until it's known.
    pub fn tint(mut self, tint: Option<gpui_kit::Hsla>) -> Self {
        self.tint = tint;
        self
    }

    // The source's mark (a platform, Spotify) in the hero's corner: an SVG path, drawn in the hero's ink.
    pub fn mark(mut self, path: Option<impl Into<SharedString>>) -> Self {
        self.mark = path.map(Into::into);
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> Self {
        self.actions.extend(actions);
        self
    }

    // Quick reactions, each drawn by the caller at `FEED_REACTION`; `handler` gets the one's index.
    pub fn reactions(mut self, faces: Vec<AnyElement>, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.reactions = Some((faces, Rc::new(handler)));
        self
    }

    pub fn reply(mut self, field: impl IntoElement) -> Self {
        self.reply = Some(field.into_any_element());
        self
    }

    // The pointer entering or leaving the card, so a hover-opened card can stay open while it's under it.
    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for FeedPopout {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let child_id = |name: &'static str| ElementId::NamedChild(std::sync::Arc::new(id.clone()), name.into());
        let strong = palette::strong(cx);
        let highlight = HighlightStyle { color: Some(strong), font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
        let headline = StyledText::new(self.headline).with_highlights(self.strong.into_iter().map(|r| (r, highlight)));
        let on_headline = self.on_headline;
        let head = row()
            .id(child_id("head"))
            .gap_2()
            .text_size(TEXT_SM)
            .text_color(palette::muted(cx))
            .when(!self.faces.is_empty(), |r| r.child(AvatarGroup::stacked(self.faces, AVATAR_SM, palette::surface(palette::Level::Overlay, cx)).flex_none()))
            .child(div().flex_1().min_w_0().truncate().child(headline))
            .when_some(on_headline, |r, handler| r.cursor_pointer().on_click(move |_, window, cx| handler(window, cx)));
        let art_height = if self.cover { COVER_HEIGHT } else { ART };
        let art = match self.art {
            Some(url) => img(url).w(px(ART)).h(px(art_height)).flex_none().object_fit(gpui_kit::ObjectFit::Cover).squircle(RADIUS_SM).into_any_element(),
            None => row().size(px(ART)).flex_none().justify_center().squircle(RADIUS_SM).bg(stage::strong().opacity(MARK_WASH)).text_color(stage::strong()).child(self.fallback.size(ICON_XL)).into_any_element(),
        };
        let facts = row().flex_wrap().gap_x_2().gap_y_1().children(self.meta.into_iter().enumerate().map(|(i, meta)| meta.render(ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("hero-meta-{i}").into()), stage::text(), stage::online())));
        let body = col()
            .flex_1()
            .child(div().pr_9().line_clamp(3).text_ellipsis().text_size(TEXT_MD).line_height(LINE_SM).font_weight(FontWeight::MEDIUM).text_color(stage::strong()).child(self.title))
            .children(self.subtitle.map(|s| line(s).text_size(TEXT_SM).text_color(stage::text())))
            .child(facts.pt_2());
        let scrim = palette::media_scrim();
        let tint = self.tint.unwrap_or(palette::stage::bg());
        let hero = col()
            .relative()
            .p_3()
            .gap_3()
            .squircle(RADIUS_XS)
            .bg(linear_gradient(135., linear_color_stop(tint, 0.), linear_color_stop(super::mix(tint, scrim, WASH_DEPTH), 1.)))
            .child(row().gap_4().child(art).child(body))
            .when(!self.actions.is_empty(), |h| h.child(row().gap_2().children(self.actions)))
            .children(self.mark.map(|mark| row().absolute().top_3().right_3().size_7().justify_center().squircle(RADIUS_XS).bg(stage::strong().opacity(MARK_WASH)).child(gpui_kit::svg().path(mark).size(super::ICON_MD).text_color(stage::strong()))));
        let reactions = self.reactions.map(|(faces, handler)| {
            row().justify_between().children(faces.into_iter().enumerate().map(|(i, face)| {
                let handler = handler.clone();
                Button::new(ElementId::NamedChild(std::sync::Arc::new(id.clone()), format!("react-{i}").into()))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Square(REACTION_BUTTON))
                    .child(face)
                    .on_click(move |_, window, cx| handler(i, window, cx))
            }))
        });
        let on_hover = self.on_hover;
        PopoverContent::new(cx)
            .id(id.clone())
            .occlude()
            .w(px(FEED_POPOUT_WIDTH))
            .p_3()
            .gap_3()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(on_hover, |c, handler| c.on_hover(handler))
            .child(head)
            .child(hero)
            .children(reactions)
            .children(self.reply)
    }
}
