// One picture-in-picture card, the same alone or in a stack, ours or anyone's. Hovered, whose it is (top
// left), the way back to the call (bottom left), who's watching (top right) and the card's own controls
// (bottom right) fade in. The controls only ever end what this card shows, never the call.
use std::{rc::Rc, sync::Arc};

use gpui_kit::{AnyElement, App, Div, ElementId, ImageSource, MouseButton, Pixels, Point, RenderImage, SharedString, Stateful, Window, div, prelude::*, px};

use crate::ui::Icon;
use crate::{
    call::Viewer,
    icons::Glyph,
    ui::{self, Squircle},
};

// A camera's face in the middle of its picture.
const CAMERA_FACE: f32 = 64.;
// The label's widest, so a long name stops short of the controls.
const LABEL_WIDTH: f32 = 200.;
// How far from 16:9 a frame may be and still fill the card edge to edge.
const FILL_SLACK: f32 = 0.02;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Feed {
    OwnStream,
    OwnCamera,
    Stream,
    Camera,
}

impl Feed {
    fn glyph(self) -> Glyph {
        match self {
            Feed::OwnStream | Feed::Stream => Glyph::Screen,
            Feed::OwnCamera | Feed::Camera => Glyph::Video,
        }
    }

    fn own(self) -> bool {
        matches!(self, Feed::OwnStream | Feed::OwnCamera)
    }

    // The one control that ends what this card shows: our stream or camera, or watching theirs.
    fn stop(self) -> (Glyph, &'static str) {
        match self {
            Feed::OwnStream => (Glyph::ScreenOff, "Stop Streaming"),
            Feed::OwnCamera => (Glyph::VideoOff, "Turn Off Camera"),
            Feed::Stream => (Glyph::ScreenOff, "Stop Watching"),
            Feed::Camera => (Glyph::VideoOff, "Hide Video"),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Card {
    // Stable across frames: what a stack orders, fans and dismisses by.
    pub(crate) key: SharedString,
    pub(crate) feed: Feed,
    // The user it shows.
    pub(crate) who: SharedString,
    pub(crate) name: SharedString,
    pub(crate) channel: SharedString,
    // Who watches it: a stream's, ours or theirs, shows them top right.
    pub(crate) viewers: Vec<Viewer>,
    pub(crate) frame: Option<Arc<RenderImage>>,
    // A line over the picture while it has no frame yet.
    pub(crate) waiting: Option<SharedString>,
}

impl Card {
    pub(crate) fn new(feed: Feed, who: impl Into<SharedString>, name: impl Into<SharedString>, channel: impl Into<SharedString>) -> Self {
        let who = who.into();
        let key = match feed {
            Feed::OwnStream => "own-stream".into(),
            Feed::OwnCamera => "own-camera".into(),
            Feed::Stream => format!("stream:{who}").into(),
            Feed::Camera => format!("camera:{who}").into(),
        };
        Self { key, feed, who, name: name.into(), channel: channel.into(), viewers: Vec::new(), frame: None, waiting: None }
    }
}

// What a card's controls ask for.
#[derive(Clone)]
pub(crate) enum Act {
    // Back to the call (the card itself).
    Open,
    // End what the card shows.
    Stop(Feed, SharedString),
    // Our stream's settings menu, at the pointer.
    Settings(Point<Pixels>),
}

pub(crate) type OnAct = Rc<dyn Fn(Act, &mut Window, &mut App)>;

// The card at `shown` (0 chrome hidden, 1 shown), its whose-label at `label` (shown while hovered, or while a
// stack is fanned) on the top edge or, as a tab fanned below the one in front, the bottom.
pub(crate) fn card(id: ElementId, c: &Card, shown: f32, label: f32, label_below: bool, on_act: Option<OnAct>, cx: &App) -> Stateful<Div> {
    // Over the chrome's shade, so whose it is never dims while the controls show.
    let tag = div().absolute().left_2().when(label_below, |d| d.bottom_2()).when(!label_below, |d| d.top_2()).opacity(label).child(whose(c));
    ui::pip_shaped(id.clone(), picture(c), chrome(&id, c, on_act), shown, ui::RADIUS_LG, cx).child(tag)
}

fn chrome(id: &ElementId, c: &Card, on_act: Option<OnAct>) -> ui::PipChrome {
    let part = |name: &str| SharedString::from(format!("{id}-{name}"));
    let (glyph, tip) = c.feed.stop();
    let stop_act = Act::Stop(c.feed, c.who.clone());
    let on_stop = on_act.clone();
    let stop = ui::pip_button(part("stop"), glyph, tip).on_click(move |_, window, cx| {
        cx.stop_propagation();
        if let Some(act) = &on_stop {
            act(stop_act.clone(), window, cx);
        }
    });
    let settings = (c.feed == Feed::OwnStream).then(|| {
        ui::pip_button(part("settings"), Glyph::StreamSettings, "Stream Settings")
            .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                cx.stop_propagation();
                if let Some(act) = &on_act {
                    act(Act::Settings(e.position), window, cx);
                }
            })
            .on_click(|_, _, cx| cx.stop_propagation())
    });
    let watching = matches!(c.feed, Feed::OwnStream | Feed::Stream).then(|| crate::pip::spectators(c.viewers.clone())).flatten();
    ui::PipChrome {
        top_left: None,
        top_right: watching.map(IntoElement::into_any_element),
        bottom_left: Some(ui::pip_title(c.channel.clone()).into_any_element()),
        bottom_right: Some(ui::row().flex_none().gap_1().children(settings).child(stop).into_any_element()),
    }
}

// The picture cut to the card's squircle; one that isn't 16:9 letterboxes on black, inside the corners. With no
// frame yet, the stream's ground: a camera shows their face in the middle, a stream on its way a line.
fn picture(c: &Card) -> AnyElement {
    if let Some(frame) = &c.frame {
        let size = frame.size(0);
        let fills = (size.width.0 as f32 / size.height.0.max(1) as f32 - ui::PIP_SIZE.0 / ui::PIP_SIZE.1).abs() < FILL_SLACK;
        let media = ui::media(ImageSource::Render(frame.clone()), ui::all(0.)).absolute().inset_0().size_full().object_fit(gpui_kit::ObjectFit::Contain).when(fills, |m| m.squircle(ui::RADIUS_LG));
        // lint-allow(custom-mark): ui::pip_shaped takes this as its picture layer; it fills the card as the letterbox ground, it marks no corner
        return div().absolute().inset_0().squircle(ui::RADIUS_LG).bg(gpui_kit::black()).child(media).into_any_element();
    }
    let face = (c.waiting.is_none() && matches!(c.feed, Feed::OwnCamera | Feed::Camera)).then(|| ui::AvatarFallback::new(&c.name, CAMERA_FACE));
    crate::call::stream_fill(ui::RADIUS_LG)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(ui::TEXT_XS)
        .text_color(gpui_kit::white().opacity(0.7))
        .children(face)
        .children(c.waiting.clone())
        .into_any_element()
}

// Whose and what: ours is the accent "You" badge, anyone else's their face and name; the glyph says camera or screen.
fn whose(c: &Card) -> AnyElement {
    if c.feed.own() {
        return ui::Badge::new("You").icon(c.feed.glyph()).into_any_element();
    }
    ui::media_label().max_w(px(LABEL_WIDTH)).child(Icon::new(c.feed.glyph()).size(ui::ICON_XS)).child(ui::AvatarFallback::new(&c.name, ui::AVATAR_XS)).child(ui::line(c.name.clone())).into_any_element()
}
