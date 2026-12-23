// Every stream and camera picture-in-picture shows, as one stack of cards over the app. Picked up, it lifts and
// trails the pointer on a spring, the cards behind trailing a step later each; thrown, it glides into the corner
// the throw points at without overshooting. Hovered, the cards behind fan out into tabs;
// click one to bring it to the front. Its own view, so its animation redraws it alone, not the columns.
use std::{cell::Cell, collections::HashSet, rc::Rc, sync::Arc, time::Duration};

use gpui_kit::{AnyElement, App, Context, DispatchPhase, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, RenderImage, SharedString, SizeRefinement, Window, canvas, div, point, prelude::*, px, relative};
use gpui_motion_kit::core::{MotionValue, Spring, Transition};

use super::card::{Act, Card, Feed, OnAct, card};
use crate::{drag::Carry, motion, ui};

// How far each card behind shows past the one in front: a sliver at rest, a tab with its label when fanned.
const PEEK: f32 = 8.;
const TAB: f32 = 36.;
// How much narrower each card behind is, per side.
const INSET: f32 = 10.;
// How far from the area's sides it rests.
const MARGIN: f32 = 16.;
// Held, it swells this much; thrown, it looks this far ahead of where it is (seconds of its speed) to pick a
// corner, and lands on a critically damped spring: no tilt, no bounce.
const LIFT: f32 = 1.04;
const THROW_AHEAD: f32 = 0.2;
const LAND: (f32, f32) = (700., 1.);
// The cards behind trail the front one, each a step looser than the one ahead of it, so a carried or
// landing stack staggers instead of moving as one slab.
const TRAIL: Duration = Duration::from_millis(90);
// How far the pointer moves with the button down before a press becomes a drag.
const DRAG_THRESHOLD: f32 = 3.;

// Where the stack may go: a fixed stage, or (no size) the whole window; and the room it keeps clear above and
// below, for a header and a composer.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    pub(crate) size: Option<(f32, f32)>,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
}

type Source = Box<dyn Fn(&mut App) -> Vec<Card>>;

struct Player {
    card: Card,
    // Its place in the stack (0 front), springing between whole places as the stack reorders.
    depth: MotionValue,
    // Where it is within the area, trailing the front card's place.
    trail: (MotionValue, MotionValue),
}

pub(crate) struct PipStack {
    // Keeps this stack's element ids apart from any other on screen.
    key: &'static str,
    source: Source,
    on_act: OnAct,
    area: Area,
    players: Vec<Player>,
    // Keys brought to the front, frontmost first; a card it doesn't know comes in front of them.
    order: Vec<SharedString>,
    // Cards stopped here, gone at once rather than when the call catches up; a key drops out when its card does.
    dismissed: HashSet<SharedString>,
    // The front card's top-left within the area: trails the pointer while held, springs into a corner after.
    carry: Carry,
    placed: bool,
    corner: (bool, bool),
    // The area's size when last drawn.
    size: (f32, f32),
    // 0 stacked, 1 fanned into tabs.
    spread: MotionValue,
    // Which way the cards behind show: -1 above the front one (a bottom corner), 1 below it (a top corner).
    lean: MotionValue,
    // The cards under the pointer: moving from one tab to the next leaves one and enters the other in either order.
    hovered: Vec<SharedString>,
    // Where the pointer holds the stack, from the front card's top-left, while carried, and where that puts
    // the front card: the spring trails it, so a throw is judged from here.
    grab: Option<(f32, f32)>,
    aim: (f32, f32),
    // Where the button went down on a card, in the area, until it comes up; and whether that press became a
    // drag, so the click that ends it doesn't also open or reorder.
    press: Option<(f32, f32)>,
    dragged: bool,
    // The area's top-left in the window, from its last paint, to turn the pointer into area coordinates.
    origin: Rc<Cell<(f32, f32)>>,
    epoch: std::time::Instant,
    // A still: held in one pose and drawn in place; it can't be dragged or fanned, but a tab still comes forward.
    still: bool,
    // The source is read again only when this is set: on first draw, when what it reads from changes (see
    // `watch`) and when the stack itself reorders. Its own animation frames reuse the cards it has.
    stale: bool,
    _watch: Option<gpui_kit::Subscription>,
}

impl PipStack {
    pub(crate) fn new(key: &'static str, area: Area, source: impl Fn(&mut App) -> Vec<Card> + 'static, on_act: impl Fn(Act, &mut Window, &mut App) + 'static) -> Self {
        Self {
            key,
            source: Box::new(source),
            on_act: Rc::new(on_act),
            area,
            players: Vec::new(),
            order: Vec::new(),
            dismissed: HashSet::new(),
            carry: Carry::new(gpui_kit::Point::default(), LIFT, 0.),
            placed: false,
            corner: (false, false),
            size: area.size.unwrap_or_default(),
            spread: MotionValue::new(0.),
            lean: MotionValue::new(-1.),
            hovered: Vec::new(),
            grab: None,
            aim: (0., 0.),
            press: None,
            dragged: false,
            origin: Rc::default(),
            epoch: std::time::Instant::now(),
            still: false,
            stale: true,
            _watch: None,
        }
    }

    // Held fanned (`spread` 1) or not, the cards behind showing above (`lean` -1) or below (1).
    pub(crate) fn still(mut self, spread: f64, lean: f64) -> Self {
        self.still = true;
        self.spread = MotionValue::new(spread);
        self.lean = MotionValue::new(lean);
        self
    }

    // Starts in this corner rather than the bottom right.
    pub(crate) fn corner(mut self, left: bool, top: bool) -> Self {
        self.corner = (left, top);
        self.lean = MotionValue::new(if top { 1. } else { -1. });
        self
    }

    // Reads the source again whenever `entity` notifies, which is when what it reads can have changed.
    pub(crate) fn watch<T: 'static>(&mut self, entity: &gpui_kit::Entity<T>, cx: &mut Context<Self>) {
        self._watch = Some(cx.observe(entity, |this, _, _| this.stale = true));
    }

    // Someone's next video frame, on their card alone: reading the source again gathers everyone we know. A
    // picture's first frame, whose card may not be there yet, comes with an app-wide redraw (see `watch`).
    pub(crate) fn show_frame(&mut self, feeds: [Feed; 2], who: &str, frame: Arc<RenderImage>, cx: &mut Context<Self>) {
        let Some(player) = self.players.iter_mut().find(|p| feeds.contains(&p.card.feed) && p.card.who == who) else { return };
        player.card.frame = Some(frame);
        cx.notify();
    }

    // Shows every card again, the ones stopped here included.
    pub(crate) fn restore(&mut self, cx: &mut Context<Self>) {
        self.dismissed.clear();
        self.stale = true;
        cx.notify();
    }

    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    fn id(&self, part: &str) -> ElementId {
        SharedString::from(format!("pip-stack-{}-{part}", self.key)).into()
    }

    // The source's cards, less the dismissed, in the stack's order; each keeps its springs across frames.
    fn sync(&mut self, cx: &mut App) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let mut cards = (self.source)(cx);
        let present: HashSet<SharedString> = cards.iter().map(|c| c.key.clone()).collect();
        self.dismissed.retain(|k| present.contains(k));
        self.order.retain(|k| present.contains(k));
        self.hovered.retain(|k| present.contains(k));
        cards.retain(|c| !self.dismissed.contains(&c.key));
        let rank = |c: &Card| self.order.iter().position(|k| *k == c.key).map_or(0, |i| i + 1);
        cards.sort_by_key(rank);
        let at = self.carry.at();
        let (x, y) = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
        let mut old = std::mem::take(&mut self.players);
        let now = self.now();
        self.players = cards
            .into_iter()
            .enumerate()
            .map(|(i, card)| match old.iter().position(|p| p.card.key == card.key) {
                Some(at) => {
                    let mut p = old.swap_remove(at);
                    p.depth.animate(i as f64, motion::snappy(), now);
                    p.card = card;
                    p
                }
                None => Player { card, depth: MotionValue::new(i as f64), trail: (MotionValue::new(x), MotionValue::new(y)) },
            })
            .collect();
    }

    fn bring_to_front(&mut self, key: SharedString, cx: &mut Context<Self>) {
        self.order = self.players.iter().map(|p| p.card.key.clone()).filter(|k| *k != key).collect();
        self.order.insert(0, key);
        self.stale = true;
        self.fan(cx);
    }

    fn dismiss(&mut self, key: SharedString, cx: &mut Context<Self>) {
        self.dismissed.insert(key);
        self.stale = true;
        self.fan(cx);
    }

    fn hover(&mut self, key: SharedString, hovered: bool, cx: &mut Context<Self>) {
        if self.hovered.contains(&key) == hovered {
            return;
        }
        match hovered {
            true => self.hovered.push(key),
            false => self.hovered.retain(|h| *h != key),
        }
        self.fan(cx);
    }

    fn fan(&mut self, cx: &mut Context<Self>) {
        if !self.still {
            let open = !self.hovered.is_empty() && self.grab.is_none();
            self.spread.animate(if open { 1. } else { 0. }, motion::snappy(), self.now());
        }
        cx.notify();
    }

    // gpui's own drag redraws the whole window on every pointer move (window.rs, while a drag is active), so the
    // stack tracks the pointer itself: a press on a card arms it, moving past the threshold picks it up.
    fn press_at(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let origin = self.origin.get();
        self.press = Some((f32::from(e.position.x) - origin.0, f32::from(e.position.y) - origin.1));
        self.dragged = false;
        cx.notify();
    }

    fn pointer_moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(press) = self.press else { return };
        let origin = self.origin.get();
        let at = (f32::from(e.position.x) - origin.0, f32::from(e.position.y) - origin.1);
        if self.grab.is_none() {
            if (at.0 - press.0).hypot(at.1 - press.1) < DRAG_THRESHOLD {
                return;
            }
            let front = self.carry.at();
            self.dragged = true;
            self.pick_up((press.0 - f32::from(front.x), press.1 - f32::from(front.y)), cx);
        }
        self.carry_to(at, cx);
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if self.press.take().is_none() {
            return;
        }
        self.land(cx);
        cx.notify();
    }

    fn pick_up(&mut self, grab: (f32, f32), cx: &mut Context<Self>) {
        self.grab = Some(grab);
        let at = self.carry.at();
        self.aim = (f32::from(at.x), f32::from(at.y));
        self.carry.hold();
        self.fan(cx);
    }

    fn carry_to(&mut self, pointer: (f32, f32), cx: &mut Context<Self>) {
        let Some(grab) = self.grab else { return };
        let (w, h) = self.size;
        let x = (pointer.0 - grab.0).clamp(0., (w - ui::PIP_SIZE.0).max(0.));
        let y = (pointer.1 - grab.1).clamp(self.area.top - MARGIN, (h - ui::PIP_SIZE.1).max(0.));
        if (x, y) == self.aim {
            return;
        }
        self.aim = (x, y);
        self.carry.follow(point(px(x), px(y)));
        self.lean.animate(if y + ui::PIP_SIZE.1 / 2. < h / 2. { 1. } else { -1. }, motion::snappy(), self.now());
        cx.notify();
    }

    // Lets go: where its speed would carry it picks the corner, and the landing spring starts at that speed.
    fn land(&mut self, cx: &mut Context<Self>) {
        if self.grab.take().is_none() {
            return;
        }
        let (vx, vy) = self.carry.velocity();
        let ahead = (self.aim.0 + vx * THROW_AHEAD, self.aim.1 + vy * THROW_AHEAD);
        let (w, h) = self.size;
        self.corner = (ahead.0 + ui::PIP_SIZE.0 / 2. < w / 2., ahead.1 + ui::PIP_SIZE.1 / 2. < h / 2.);
        self.aim = self.rest();
        self.carry.follow(point(px(self.aim.0), px(self.aim.1)));
        self.carry.land();
        self.lean.animate(if self.corner.1 { 1. } else { -1. }, motion::snappy(), self.now());
        self.fan(cx);
    }

    // The front card's top-left resting in its corner.
    fn rest(&self) -> (f32, f32) {
        let (w, h) = self.size;
        let x = if self.corner.0 { MARGIN } else { w - ui::PIP_SIZE.0 - MARGIN };
        let y = if self.corner.1 { self.area.top } else { h - ui::PIP_SIZE.1 - self.area.bottom };
        (x, y)
    }

    // Steps every spring to now, asking for the next frame while any still moves.
    fn sample(&mut self, window: &mut Window, cx: &App) -> Layout {
        if !self.still {
            let viewport = window.viewport_size();
            self.size = self.area.size.unwrap_or((f32::from(viewport.width), f32::from(viewport.height)));
            // At rest it keeps to its corner as the window resizes; held, it keeps to the pointer.
            if self.grab.is_none() {
                let (x, y) = self.rest();
                if !self.placed {
                    self.carry = Carry::new(point(px(x), px(y)), LIFT, 0.).landing_spring(LAND);
                    self.carry.land();
                    self.placed = true;
                }
                self.carry.follow(point(px(x), px(y)));
            }
        }
        let (now, reduced) = (self.now(), cx.reduce_motion());
        let mut moving = !self.carry.step();
        let mut take = |v: &mut MotionValue| {
            let f = v.sample(now, reduced);
            moving |= f.is_animating();
            f.value() as f32
        };
        let spread = take(&mut self.spread);
        let lean = take(&mut self.lean);
        let depths: Vec<f32> = self.players.iter_mut().map(|p| take(&mut p.depth)).collect();
        let at = self.carry.at();
        let at = (f32::from(at.x), f32::from(at.y));
        let lags: Vec<(f32, f32)> = self
            .players
            .iter_mut()
            .enumerate()
            .map(|(i, p)| {
                let (x, y) = &mut p.trail;
                match i {
                    0 => {
                        x.jump(at.0.into(), now);
                        y.jump(at.1.into(), now);
                    }
                    _ => {
                        x.animate(at.0.into(), trail(i), now);
                        y.animate(at.1.into(), trail(i), now);
                    }
                }
                (take(x) - at.0, take(y) - at.1)
            })
            .collect();
        if moving {
            window.request_animation_frame();
        }
        Layout { at, gap: PEEK + (TAB - PEEK) * spread, lean, depths, lags, spread }
    }
}

// What one frame of the stack looks like.
struct Layout {
    at: (f32, f32),
    gap: f32,
    lean: f32,
    depths: Vec<f32>,
    // How far each card trails the front one's place.
    lags: Vec<(f32, f32)>,
    spread: f32,
}

impl Layout {
    fn offset(&self, depth: f32) -> f32 {
        depth * self.gap * self.lean
    }

    // How far the cards behind reach above and below the front one.
    fn reach(&self) -> (f32, f32) {
        let deepest = self.depths.iter().copied().fold(0., f32::max);
        let off = self.offset(deepest);
        ((-off).max(0.), off.max(0.))
    }
}

// The `i`th card's trailing spring: critically damped, slower the deeper it sits.
fn trail(i: usize) -> Transition {
    Transition::Spring(Spring::visual(TRAIL * i as u32, 0.).expect("valid spring"))
}

impl Render for PipStack {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("PipStack");
        self.sync(cx);
        let frame = self.sample(window, cx);
        let (above, below) = frame.reach();
        let height = ui::PIP_SIZE.1 + above + below;
        let cards: Vec<AnyElement> = (0..self.players.len()).rev().map(|i| self.player(i, &frame, above, window, cx)).collect();
        // Swells evenly about where it's held (a speed squash would read as a bounce); at rest, about its middle.
        let (sx, sy) = self.carry.scale();
        let lift = (sx + sy) / 2.;
        let pivot = self.grab.map_or((0.5, 0.5), |(gx, gy)| (gx / ui::PIP_SIZE.0, (gy + above) / height));
        let mut stack = ui::col()
            .relative()
            .flex_none()
            .w(px(ui::PIP_SIZE.0))
            .h(px(height))
            .transform_origin(point(relative(pivot.0), relative(pivot.1)))
            .children(cards);
        stack.style().scale = SizeRefinement { width: Some(lift), height: Some(lift) };
        if self.still {
            return stack.into_any_element();
        }
        let stack = stack.absolute().left(px(frame.at.0)).top(px(frame.at.1 - above));
        // The area's place in the window, and while a card is pressed, the pointer's moves and release wherever
        // it goes: element listeners hear only while their element is hovered. It takes no pointer of its own, so
        // what's under it keeps its hover and clicks.
        let (origin, held, this) = (self.origin.clone(), self.press.is_some(), cx.weak_entity());
        let tracker = canvas(
            move |bounds, _, _| origin.set((f32::from(bounds.origin.x), f32::from(bounds.origin.y))),
            move |_, _, window, _| {
                if !held {
                    return;
                }
                let moved = this.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        moved.update(cx, |this, cx| this.pointer_moved(e, cx)).ok();
                    }
                });
                let released = this.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        released.update(cx, |this, cx| this.released(cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        // lint-allow(raw-floating): a transparent full-window layer must not occlude; each card in it occludes itself
        div().absolute().inset_0().child(tracker).when(!self.players.is_empty(), |s| s.child(stack)).into_any_element()
    }
}

impl PipStack {
    fn player(&self, i: usize, frame: &Layout, above: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.players[i];
        let (key, depth, front) = (p.card.key.clone(), frame.depths[i], i == 0);
        let inset = depth * INSET;
        let offset = frame.offset(depth);
        let id = self.id(&key);
        let shown = ui::pip_reveal(&id, self.hovered.contains(&key) && self.grab.is_none(), window, cx);
        // Stopping what a card shows takes it off the stack at once, then asks the owner to end it.
        let (this, outer, dismissed) = (cx.weak_entity(), self.on_act.clone(), key.clone());
        let on_act: OnAct = Rc::new(move |act, window, cx| {
            if matches!(act, Act::Stop(..)) {
                this.update(cx, |this, cx| this.dismiss(dismissed.clone(), cx)).ok();
            }
            outer(act, window, cx);
        });
        // Whose it is shows on the hovered card, and on every tab while the stack is fanned; on a tab fanned
        // below the front card it sits on the edge that shows.
        let label = shown.max(frame.spread);
        let (hover_key, front_key, open) = (key.clone(), key, self.on_act.clone());
        card(id, &p.card, shown, label, !front && frame.lean > 0., Some(on_act), cx)
            .absolute()
            .left(px(inset + frame.lags[i].0))
            .top(px(above + offset + frame.lags[i].1))
            .w(px(ui::PIP_SIZE.0 - inset * 2.))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.hover(hover_key.clone(), *hovered, cx)))
            .on_click(cx.listener(move |this, _, window, cx| match (this.dragged, front) {
                (true, _) => {}
                (false, true) => open(Act::Open, window, cx),
                (false, false) => this.bring_to_front(front_key.clone(), cx),
            }))
            .when(!self.still, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| this.press_at(e, cx))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_toward_its_lean() {
        let frame = Layout { at: (0., 0.), gap: PEEK, lean: -1., depths: vec![0., 1., 2.], lags: vec![(0., 0.); 3], spread: 0. };
        assert_eq!(frame.reach(), (PEEK * 2., 0.));
        let below = Layout { lean: 1., ..frame };
        assert_eq!(below.reach(), (0., PEEK * 2.));
    }
}
