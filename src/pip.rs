// The floating windows over the whole app (design/voice-stage.html .pip, design/dm-call-panel.html): the call's
// streams and cameras while we look away from it (a stack of its own, stack.rs), and a DM call's or an
// activity's own window. Those rest in a corner of the window; dragged, they follow the pointer and on release
// spring to the nearest corner.
use std::{cell::Cell, time::Duration};

use gpui_kit::{Animation, AnimationExt, AnyElement, Context, MouseButton, Pixels, Point, SharedString, Window, div, prelude::*, px};

use crate::{Waffle, ui, voice::VideoSource};

pub(crate) mod card;
pub(crate) mod stack;


type Size = (f32, f32);
const MARGIN: f32 = 16.;
const SNAP: Duration = Duration::from_millis(260);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

#[derive(Default)]
pub(crate) struct Pip {
    corner: Corner,
    // Where the pointer took hold, inside the player.
    grab: Point<Pixels>,
    // Top-left within the window while carried.
    carried: Option<(f32, f32)>,
    // The window's size, from the last drag move.
    area: (f32, f32),
    // Where it was let go, and a count so each landing replays the snap.
    landed: Option<((f32, f32), usize)>,
    // The size of whichever window is floating, from its last render: the drag clamps and snaps by it.
    size: Cell<Size>,
    // The call's stack of streams and cameras, made on first draw.
    stack: Option<gpui_kit::Entity<stack::PipStack>>,
    // The picture in the DM call's window, made on first draw.
    pub(crate) dm_picture: std::cell::OnceCell<gpui_kit::Entity<crate::dm_call::CallPicture>>,
}

// The player being carried; the real one follows the pointer, so this draws nothing.
#[derive(Clone)]
pub(crate) struct PipDrag;

impl Render for PipDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

// Insets from the window's top and bottom edges. The top one clears the header, so the player never sits
// over a title bar or the window's own buttons.
type Insets = (f32, f32);
// Clear of the pane's header above and the composer below, so a floating window never covers either.
const INSETS: Insets = (crate::layout::HEADER_HEIGHT + MARGIN, 76.);

// Top-left of a `size` player resting in `corner` of an `area`-sized window.
fn rest(corner: Corner, size: Size, area: (f32, f32), insets: Insets) -> (f32, f32) {
    let x = match corner {
        Corner::TopLeft | Corner::BottomLeft => MARGIN,
        Corner::TopRight | Corner::BottomRight => area.0 - size.0 - MARGIN,
    };
    let y = match corner {
        Corner::TopLeft | Corner::TopRight => insets.0,
        Corner::BottomLeft | Corner::BottomRight => area.1 - size.1 - insets.1,
    };
    (x, y)
}

// The corner whose quarter of the window holds the player's centre.
fn nearest(at: (f32, f32), size: Size, area: (f32, f32)) -> Corner {
    let (left, top) = (at.0 + size.0 / 2. < area.0 / 2., at.1 + size.1 / 2. < area.1 / 2.);
    match (left, top) {
        (true, true) => Corner::TopLeft,
        (false, true) => Corner::TopRight,
        (true, false) => Corner::BottomLeft,
        (false, false) => Corner::BottomRight,
    }
}

fn pin_to<E: Styled>(d: E, corner: Corner, insets: Insets) -> E {
    let d = match corner {
        Corner::TopLeft | Corner::BottomLeft => d.left(px(MARGIN)),
        Corner::TopRight | Corner::BottomRight => d.right(px(MARGIN)),
    };
    match corner {
        Corner::TopLeft | Corner::TopRight => d.top(px(insets.0)),
        Corner::BottomLeft | Corner::BottomRight => d.bottom(px(insets.1)),
    }
}

impl Waffle {
    // The call's PiP, while looking away from the call: a stack of every stream and camera it shows (stack.rs),
    // its own view so its springs redraw it alone.
    pub(crate) fn stream_pip(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.call.as_ref()?;
        let (waffle, app) = (cx.weak_entity(), cx.entity());
        let area = stack::Area { size: None, top: INSETS.0, bottom: INSETS.1 };
        let view = self.pip.stack.get_or_insert_with(|| {
            let (source, act) = (waffle.clone(), waffle);
            // lint-allow(render-work): made once, on the first draw (get_or_insert_with), then kept.
            cx.new(|cx| {
                let mut stack = stack::PipStack::new(
                    "call",
                    area,
                    move |cx| source.upgrade().map(|w| w.read(cx).pip_cards(cx)).unwrap_or_default(),
                    move |a, window, cx| {
                        act.update(cx, |this, cx| this.pip_act(a, window, cx)).ok();
                    },
                );
                stack.watch(&app, cx);
                stack
            })
        });
        Some(view.clone().into_any_element())
    }

    // A new frame of `who`'s video that's already on screen: only what draws it redraws, up to 60 times a
    // second per picture. That's the call stage (the main column, its popped-out window, or the whole window in
    // fullscreen), pictures popped out on their own and, away from the call, the PiP or the DM call's window.
    pub(crate) fn redraw_video(&mut self, source: VideoSource, who: &str, cx: &mut Context<Self>) {
        match (self.call_view, self.stage_ui.popout.is_some()) {
            // lint-allow(global-notify): the fullscreen call lays out its tiles outside the columns, which aren't drawn then
            (true, false) if self.call_fullscreen => return cx.notify(),
            (true, false) => self.redraw_hover(crate::part::Column::Main, cx),
            (_, true) => self.redraw_call_popout(cx),
            (false, false) => {}
        }
        self.redraw_feed_popouts(cx);
        let kind = if source == VideoSource::GoLive { "stream" } else { "user" };
        self.redraw_overlay_video(&format!("{kind}:{who}"), cx);
        if self.call_view {
            return;
        }
        if let Some(picture) = self.pip.dm_picture.get() {
            picture.update(cx, |_, cx| cx.notify()); // lint-allow(global-notify): notifies the picture's own view alone
        }
        if let (Some(stack), Some((feeds, frame))) = (&self.pip.stack, self.pip_frame(source, who)) {
            stack.update(cx, |stack, cx| stack.show_frame(feeds, who, frame, cx));
        }
    }

    // The latest frame of a picture the PiP shows, and the kinds of card that show it.
    fn pip_frame(&self, source: VideoSource, who: &str) -> Option<([card::Feed; 2], std::sync::Arc<gpui_kit::RenderImage>)> {
        use card::Feed;
        let call = self.call.as_ref()?;
        let mine = self.me.as_ref().is_some_and(|m| m.id == who);
        match source {
            VideoSource::Camera => Some(([Feed::Camera, Feed::OwnCamera], call.cameras.get(who)?.clone())),
            VideoSource::GoLive if mine => Some(([Feed::OwnStream; 2], call.self_view.as_ref()?.0.clone())),
            VideoSource::GoLive => Some(([Feed::Stream; 2], call.watched(who)?.frame.clone()?)),
        }
    }

    // What the PiP shows, front first: the focused stream or camera, then every stream we watch, our own Go
    // Live and our camera; someone's camera only when it's focused or there's nothing else.
    fn pip_cards(&self, cx: &gpui_kit::App) -> Vec<card::Card> {
        use card::{Card, Feed};
        let Some(call) = self.call.as_ref() else { return Vec::new() };
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let channel = call.channel.name.clone();
        // Everyone we know, gathered once: `user_name` gathers them again on every call.
        let users = self.known_users(cx);
        let mut known: std::collections::HashMap<&str, &crate::discord::User> = std::collections::HashMap::new();
        for u in &users {
            known.entry(u.id.as_str()).or_insert(u);
        }
        let name = |id: &str| known.get(id).map_or_else(|| "Someone".to_owned(), |u| u.name.clone());
        let viewers = |id: &str| -> Vec<crate::call::Viewer> {
            let suffix = format!(":{id}");
            let ids = self.stream_viewers.iter().find(|(key, _)| key.ends_with(&suffix)).map(|(_, v)| v.as_slice()).unwrap_or_default();
            let viewer = |v: &String| crate::call::Viewer { name: name(v).into(), avatar: known.get(v.as_str()).map_or_else(|| crate::discord::avatar_url(v, None), |u| u.avatar.clone()) };
            ids.iter().filter(|v| *v != id).map(viewer).collect()
        };
        let stream = |id: &str| {
            let w = (me != Some(id)).then(|| call.watched(id)).flatten()?;
            let name = name(id);
            let waiting = w.frame.is_none().then(|| format!("Joining {name}'s stream…").into());
            Some(Card { viewers: viewers(id), frame: w.frame.clone(), waiting, ..Card::new(Feed::Stream, id.to_owned(), name, channel.clone()) })
        };
        let camera = |id: &str| {
            let frame = (me != Some(id)).then(|| call.cameras.get(id)).flatten()?;
            Some(Card { frame: Some(frame.clone()), ..Card::new(Feed::Camera, id.to_owned(), name(id), channel.clone()) })
        };
        let own_stream = || {
            let id = call.sharing.as_ref().and(me)?;
            let frame = call.self_view.as_ref().map(|(frame, _)| frame.clone());
            let waiting = frame.is_none().then(|| "You're live".into());
            Some(Card { viewers: viewers(id), frame, waiting, ..Card::new(Feed::OwnStream, id.to_owned(), name(id), channel.clone()) })
        };
        let own_camera = || {
            let id = call.camera_on.then_some(me).flatten()?;
            Some(Card { frame: call.cameras.get(id).cloned(), ..Card::new(Feed::OwnCamera, id.to_owned(), name(id), channel.clone()) })
        };
        let focused = match self.call_focus.as_deref().and_then(|k| k.split_once(':')) {
            Some(("stream", id)) if me == Some(id) => own_stream(),
            Some(("stream", id)) => stream(id),
            Some(("user", id)) if me == Some(id) => own_camera(),
            Some(("user", id)) => camera(id),
            _ => None,
        };
        let mut cards: Vec<Card> = focused.into_iter().chain(call.watching.iter().filter_map(|w| stream(&w.streamer_id))).chain(own_stream()).chain(own_camera()).collect();
        if cards.is_empty() {
            // The first camera in the call's order that is wanted: the one the call asks Discord for off screen.
            let shown = |id: &String| Some(id.as_str()) != me && !self.prefs.hidden_video.contains(id);
            cards.extend(self.participants().into_iter().filter(|p| p.camera).map(|p| p.user_id).filter(shown).find_map(|id| camera(&id)));
        }
        let mut seen = std::collections::HashSet::new();
        cards.retain(|c| seen.insert(c.key.clone()));
        cards
    }

    // A PiP card's controls: the card leads back to the call; stopping ends our stream or camera, or stops
    // watching theirs. Someone's camera has nothing to end: the stack just hides it.
    fn pip_act(&mut self, act: card::Act, window: &mut Window, cx: &mut Context<Self>) {
        use card::{Act, Feed};
        match act {
            Act::Open => {
                if let Some(channel) = self.call.as_ref().map(|c| c.channel.clone()) {
                    self.show_call(channel, window, cx);
                }
            }
            Act::Stop(Feed::OwnStream, _) => self.toggle_screen_share(cx),
            Act::Stop(Feed::OwnCamera, _) => self.toggle_camera(cx),
            Act::Stop(Feed::Stream, who) => self.unwatch_stream(&who, cx),
            Act::Stop(Feed::Camera, _) => {}
            Act::Settings(at) => self.open_stream_menu(at, cx),
        }
    }

    // Puts a floating window where it rests, follows the pointer while carried, or springs into its corner.
    // The window must hand its drag to `PipDrag` (see `floating_drag`).
    pub(crate) fn place_floating<E: IntoElement + Styled + 'static>(&self, player: E, size: Size) -> AnyElement {
        let pip = &self.pip;
        pip.size.set(size);
        let insets = INSETS;
        let placed: AnyElement = match (pip.carried, pip.landed) {
            (Some((x, y)), _) => player.left(px(x)).top(px(y)).into_any_element(),
            (None, Some((from, n))) => {
                let (corner, to) = (pip.corner, rest(pip.corner, size, pip.area, insets));
                player
                    .with_animation(SharedString::from(format!("pip-snap-{n}")), Animation::new(SNAP), move |d, t| {
                        if t >= 1. {
                            return pin_to(d, corner, insets);
                        }
                        let e = crate::motion::back_out(t);
                        d.left(px(from.0 + (to.0 - from.0) * e)).top(px(from.1 + (to.1 - from.1) * e))
                    })
                    .into_any_element()
            }
            _ => pin_to(player, pip.corner, insets).into_any_element(),
        };
        placed
    }

    // Lets a floating window be carried: the pointer's hold is kept so it hangs from where it was grabbed.
    pub(crate) fn floating_drag(&self, player: gpui_kit::Stateful<gpui_kit::Div>, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let this = cx.weak_entity();
        player.on_drag(PipDrag, move |drag, grab, _, cx| {
            this.update(cx, |this, _| this.pip.grab = grab).ok();
            cx.new(|_| drag.clone())
        })
    }

    // The drag's moves and drop, on the app's root: the player can go to any edge of the window.
    pub(crate) fn pip_drop_zone<E: InteractiveElement>(&self, zone: E, cx: &mut Context<Self>) -> E {
        zone.on_drag_move::<PipDrag>(cx.listener(|this, e: &gpui_kit::DragMoveEvent<PipDrag>, _, cx| {
            let area = (f32::from(e.bounds.size.width), f32::from(e.bounds.size.height));
            let at = e.event.position - e.bounds.origin - this.pip.grab;
            this.pip.area = area;
            let size = this.pip.size.get();
            // Never over the header and the window's own buttons.
            let top = crate::layout::HEADER_HEIGHT;
            this.pip.carried = Some((f32::from(at.x).clamp(0., (area.0 - size.0).max(0.)), f32::from(at.y).clamp(top, (area.1 - size.1).max(top))));
            cx.notify(); // lint-allow(global-notify): the PiP floats over every column
        }))
        .on_drop(cx.listener(|this, _: &PipDrag, _, cx| this.land_pip(cx)))
        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.land_pip(cx)))
    }

    fn land_pip(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.pip.carried.take() else { return };
        self.pip.corner = nearest(at, self.pip.size.get(), self.pip.area);
        let n = self.pip.landed.map_or(0, |(_, n)| n + 1);
        self.pip.landed = Some((at, n));
        cx.notify(); // lint-allow(global-notify): the PiP floats over every column
    }
}

// Who's watching our stream, top right: the stage's stack of faces, the list on hover under "Spectators" (the
// list adds its own count).
pub(crate) fn spectators(viewers: Vec<crate::call::Viewer>) -> Option<gpui_kit::Stateful<gpui_kit::Div>> {
    if viewers.is_empty() {
        return None;
    }
    let people: Vec<ui::Entry> = viewers.into_iter().map(|v| ui::Entry::person(v.avatar, v.name)).collect();
    let stage = crate::palette::stage::dock();
    let faces = ui::AvatarGroup::capped(&people, crate::call::VIEWER_FACES, ui::AVATAR_SM - 4., stage, crate::palette::stage::overlay(), crate::palette::stage::strong());
    Some(ui::HoverCard::new(faces.id("pip-spectators").flex_none(), "Spectators", people))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = ui::PIP_SIZE.0;
    const HEIGHT: f32 = ui::PIP_SIZE.1;

    #[test]
    fn lands_in_the_nearest_corner() {
        let area = (1000., 800.);
        let size = (WIDTH, HEIGHT);
        assert_eq!(nearest((10., 10.), size, area), Corner::TopLeft);
        assert_eq!(nearest((900., 20.), size, area), Corner::TopRight);
        assert_eq!(nearest((0., 700.), size, area), Corner::BottomLeft);
        assert_eq!(nearest((700., 600.), size, area), Corner::BottomRight);
        // Its centre decides: the left edge just past the middle still lands left.
        assert_eq!(nearest((500. - WIDTH / 2. - 1., 0.), size, area), Corner::TopLeft);
        assert_eq!(rest(Corner::BottomRight, size, area, (64., 120.)), (1000. - WIDTH - MARGIN, 800. - HEIGHT - 120.));
        assert_eq!(rest(Corner::TopLeft, size, area, (64., 120.)), (MARGIN, 64.));
        // A tall call window lands by its own centre and rests by its own height.
        let tall = (248., 400.);
        assert_eq!(nearest((10., 250.), tall, area), Corner::BottomLeft);
        assert_eq!(rest(Corner::BottomRight, tall, area, (16., 16.)), (1000. - 248. - MARGIN, 800. - 400. - 16.));
    }
}
