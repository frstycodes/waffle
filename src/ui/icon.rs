// Waffle's icons in motion. An icon on a button or a sidebar row plays its own motion when the pointer arrives, in a menu
// once per opening, and an everyday mark (a plus, a chevron) never, and one whose glyph changes to another state of the same drawing (Mic to MicOff) turns
// into it in place. A moving icon is a small cached view of its own, so its frames redraw it and not its column.
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Bounds, Context, DefiniteLength, Element, ElementId, Entity, EntityId, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, LayoutId, Length, MouseMoveEvent, Pixels, Radians, Render, RenderOnce,
    StyleRefinement, Styled, Transformation, Window, assets::IconNamed as _, div, prelude::*, svg,
};

use crate::icons::{Drawing, Glyph, Posed};

// The spring a state change runs on (design/icon-set.js).
const STIFFNESS: f32 = 420.;
const DAMPING: f32 = 30.;
const SPRING_STEP: f32 = 0.002;
// The most a late frame moves the spring on, so a stall doesn't skip the motion.
const LONGEST_FRAME: f32 = 0.04;
// A hover cut short eases back over this.
const EASE_BACK: Duration = Duration::from_millis(160);
// Motions are drawn at these steps, so the same moment is the same picture and the renderer keeps it once.
const STEPS_PER_SECOND: f32 = 60.;
const STEPS_PER_STATE: f32 = 100.;
// How far past its box a moving icon may reach (a lid lifting, a letter rising), as a share of its size.
const ROOM: f32 = 0.3;
// The renderer never lets go of a rendered SVG. Past this many bytes of frames, only ones it has are drawn.
const FRAMES_KEPT: usize = 64 * 1024 * 1024;

// One of Waffle's glyphs, at its text's size unless sized.
// Keywords: icon, glyph, symbol, svg, animated icon, hover icon
#[derive(IntoElement)]
pub struct Icon {
    glyph: Glyph,
    style: StyleRefinement,
    color: Option<Hsla>,
    turned: Option<Radians>,
}

impl Icon {
    pub fn new(glyph: Glyph) -> Self {
        Self { glyph, style: StyleRefinement::default(), color: None, turned: None }
    }

    pub fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }

    // Turned by its caller (a disclosure's chevron), it plays no motion of its own.
    pub fn rotate(mut self, turned: impl Into<Radians>) -> Self {
        self.turned = Some(turned.into());
        self
    }
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { glyph, mut style, color, turned } = self;
        let text = window.text_style();
        if style.size.width.is_none() && style.size.height.is_none() {
            style = style.size(text.font_size.to_pixels(window.rem_size()));
        }
        let side = match style.size.width {
            Some(Length::Definite(DefiniteLength::Absolute(side))) => side.to_pixels(window.rem_size()),
            _ => text.font_size.to_pixels(window.rem_size()),
        };
        if style.flex_shrink.is_none() {
            style.flex_shrink = Some(0.);
        }
        let moving = match turned {
            None => CURRENT.with_borrow(Clone::clone).and_then(|hover| moving(glyph, side, &hover, window, cx)),
            Some(_) => None,
        };
        match moving {
            Some(view) => match color {
                Some(color) => div().flex_none().text_color(color).child(view.cached(style)).into_any_element(),
                None => view.cached(style).into_any_element(),
            },
            None => {
                let mut still = svg().path(glyph.path());
                *still.style() = style;
                still.text_color(color.unwrap_or(text.color)).when_some(turned, |s, by| s.with_transformation(Transformation::rotate(by))).into_any_element()
            }
        }
    }
}

// What an icon was at its last draw, and the view that moves it once it has moved.
struct Held {
    glyph: Glyph,
    hovers: usize,
    view: Option<Entity<Moving>>,
}

fn moving(glyph: Glyph, side: Pixels, hover: &Hover, window: &mut Window, cx: &mut App) -> Option<Entity<Moving>> {
    let (n, hovers) = (hover.icons.get(), hover.hovers.get());
    hover.icons.set(n + 1);
    let held = window.use_keyed_state(ElementId::NamedInteger("waffle-icon".into(), n as u64), cx, |_, _| Held { glyph, hovers, view: None });
    let (was, seen, view) = held.read_with(cx, |h, _| (h.glyph, h.hovers, h.view.clone()));
    if was == glyph && seen == hovers {
        return view;
    }
    let ((drawing, state), (old, from)) = (glyph.drawing(), was.drawing());
    let same = std::ptr::eq(drawing, old);
    let plays = seen != hovers && drawing.runs_for(state) > 0.;
    let view = match view.filter(|_| same) {
        view if cx.reduce_motion() || !(plays || same && state != from) => view.filter(|_| was == glyph),
        Some(view) => Some(view),
        // lint-allow(render-work): made once, the first time this icon moves
        None => Some(cx.new(|_| Moving::new(if same { was } else { glyph }, side))),
    };
    held.update(cx, |h, _| (h.glyph, h.hovers, h.view) = (glyph, hovers, view.clone()));
    if let Some(view) = view.clone() {
        // After this draw, so the caller doesn't write to an entity while it draws.
        cx.defer(move |cx| {
            view.update(cx, |icon, cx| {
                icon.side = side;
                icon.turn(glyph);
                if plays {
                    icon.play();
                }
                cx.notify();
            })
        });
    }
    view
}

enum Motion {
    // `since` is its first drawn frame.
    Playing { state: usize, since: Option<Instant> },
    Leaving { from: Vec<Posed>, since: Instant },
}

struct Moving {
    glyph: Glyph,
    side: Pixels,
    // Each state's weight, and how fast it's changing.
    at: Vec<(f32, f32)>,
    motion: Option<Motion>,
    drawn: Option<Instant>,
}

impl Moving {
    fn new(glyph: Glyph, side: Pixels) -> Self {
        let (drawing, state) = glyph.drawing();
        Self { glyph, side, at: (1..=drawing.states()).map(|i| (goal(i, state), 0.)).collect(), motion: None, drawn: None }
    }

    // Plays once and always finishes; a second hover waits for the first.
    fn play(&mut self) {
        if self.motion.is_none() {
            self.motion = Some(Motion::Playing { state: self.glyph.drawing().1, since: None });
        }
    }

    fn turn(&mut self, glyph: Glyph) {
        if self.glyph == glyph {
            return;
        }
        let ((drawing, state), (_, from)) = (glyph.drawing(), self.glyph.drawing());
        self.glyph = glyph;
        self.drawn = None;
        if drawing.slashed(state) || drawing.slashed(from) {
            self.play();
        } else if let Some(Motion::Playing { state, since }) = &self.motion {
            let now = Instant::now();
            self.motion = since.map(|since| Motion::Leaving { from: drawing.posed(*state, millis(now - since)), since: now });
        }
    }

    // Moves the states on to `now`, and says whether they've arrived.
    fn settle(&mut self, state: usize, now: Instant) -> bool {
        let mut left = self.drawn.replace(now).map_or(0., |last| (now - last).as_secs_f32().min(LONGEST_FRAME));
        while left > 0. {
            let by = left.min(SPRING_STEP);
            left -= SPRING_STEP;
            for (i, (at, speed)) in self.at.iter_mut().enumerate() {
                *speed += ((goal(i + 1, state) - *at) * STIFFNESS - *speed * DAMPING) * by;
                *at += *speed * by;
            }
        }
        let there = self.at.iter().enumerate().all(|(i, (at, speed))| (goal(i + 1, state) - at).abs() < 0.001 && speed.abs() < 0.02);
        if there {
            self.at.iter_mut().enumerate().for_each(|(i, at)| *at = (goal(i + 1, state), 0.));
            self.drawn = None;
        }
        there
    }

    // Where the hover has the drawing's parts at `now`; `None` once it's over.
    fn posed(&mut self, drawing: &'static Drawing, now: Instant) -> Option<Vec<Posed>> {
        let step = |ms: f32| (ms * STEPS_PER_SECOND / 1000.).round() * 1000. / STEPS_PER_SECOND;
        let posed = match self.motion.as_mut()? {
            Motion::Playing { state, since } => {
                let ms = step(millis(now - *since.get_or_insert(now)));
                (ms < drawing.runs_for(*state)).then(|| drawing.posed(*state, ms))
            }
            Motion::Leaving { from, since } => {
                let t = step(millis(now - *since)) / millis(EASE_BACK);
                (t < 1.).then(|| drawing.eased(from, t))
            }
        };
        if posed.is_none() {
            self.motion = None;
        }
        posed
    }
}

fn goal(i: usize, state: usize) -> f32 {
    if i == state { 1. } else { 0. }
}

fn millis(time: Duration) -> f32 {
    time.as_secs_f32() * 1000.
}

impl Render for Moving {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Icon");
        let (drawing, state) = self.glyph.drawing();
        let now = Instant::now();
        let settled = self.settle(state, now);
        let posed = self.posed(drawing, now);
        let ink = window.text_style().color;
        let still = svg().path(self.glyph.path()).size_full().text_color(ink).into_any_element();
        if settled && posed.is_none() {
            return still;
        }
        window.request_animation_frame();
        let at: Vec<f32> = self.at.iter().map(|(at, _)| (at * STEPS_PER_STATE).round() / STEPS_PER_STATE).collect();
        // Whole pixels, so the drawing sits on the same grid as it does at rest.
        let room = (self.side * ROOM).ceil();
        let frame = drawing.frame(&at, &posed.unwrap_or_default(), room / self.side);
        match keeps(&frame, self.side + room * 2., window) {
            true => div().relative().size_full().child(svg().data(frame.as_bytes()).absolute().top(-room).left(-room).size(self.side + room * 2.).text_color(ink)).into_any_element(),
            false => still,
        }
    }
}

// Whether the renderer has this frame or room for it.
fn keeps(frame: &str, side: Pixels, window: &Window) -> bool {
    thread_local! {
        // lint-allow(unbounded-growth): capped by FRAMES_KEPT, a few thousand frames
        static KEPT: RefCell<(HashSet<u64>, usize)> = RefCell::default();
    }
    // Rendered at twice the display's scale, a byte a pixel.
    let side = (side * 2. * window.scale_factor()).as_f32() as usize;
    let mut hasher = DefaultHasher::new();
    (frame, side).hash(&mut hasher);
    KEPT.with_borrow_mut(|(kept, bytes)| {
        let new = !kept.contains(&hasher.finish());
        let fits = *bytes + side * side <= FRAMES_KEPT;
        if new && fits {
            kept.insert(hasher.finish());
            *bytes += side * side;
        }
        !new || fits
    })
}

// How often the icons in something hoverable play as the pointer arrives.
// Keywords: icon motion, hover motion, play once, still icon
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum IconPlay {
    #[default]
    Always,
    // The first time while it's on screen: a menu's rows, which start over each time it opens.
    Once,
    Never,
}

// How often the pointer has come onto something hoverable, for the icons inside it.
#[derive(Default)]
pub(super) struct Hover {
    over: Cell<bool>,
    hovers: Cell<usize>,
    // The icons drawn inside so far this frame, which tells them apart.
    icons: Cell<usize>,
}

impl Hover {
    // Whether that changed anything.
    pub(super) fn set(&self, over: bool, play: IconPlay) -> bool {
        let changed = self.over.replace(over) != over;
        let plays = match play {
            IconPlay::Always => true,
            IconPlay::Once => self.hovers.get() == 0,
            IconPlay::Never => false,
        };
        if changed && over && plays {
            self.hovers.set(self.hovers.get() + 1);
        }
        changed
    }
}

thread_local! {
    // What the element being laid out sits inside.
    static CURRENT: RefCell<Option<Rc<Hover>>> = const { RefCell::new(None) };
}

fn inside<R>(hover: &Rc<Hover>, f: impl FnOnce() -> R) -> R {
    let outer = CURRENT.replace(Some(hover.clone()));
    let out = f();
    CURRENT.set(outer);
    out
}

// Makes the icons in `child` play when the pointer comes onto it. Buttons and chips do this
// already; this is for one built by hand. `id` is its own.
// Keywords: icon hover, animate icon on hover, row hover, hover area, icon motion
pub fn icon_area(id: impl Into<ElementId>, child: impl IntoElement) -> IconArea {
    IconArea { id: id.into(), child: child.into_any_element() }
}

// What `icon_area` makes: its child, whose icons play when the pointer comes onto it.
// Keywords: icon hover area, icon motion wrapper
#[derive(IntoElement)]
pub struct IconArea {
    id: ElementId,
    child: AnyElement,
}

impl RenderOnce for IconArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = window.use_keyed_state(super::control::part(&self.id, "icon-area"), cx, |_, _| Rc::<Hover>::default()).read(cx).clone();
        Inside { id: Some(super::control::part(&self.id, "icons")), hover, child: self.child, watches: true }
    }
}

// `child`, its icons following `hover`.
pub(super) fn icons_follow(hover: Rc<Hover>, child: impl IntoElement) -> Inside {
    Inside { id: None, hover, child: child.into_any_element(), watches: false }
}

pub(super) struct Inside {
    id: Option<ElementId>,
    hover: Rc<Hover>,
    child: AnyElement,
    // Whether it watches the pointer itself; a Control already does.
    watches: bool,
}

impl Element for Inside {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.hover.icons.set(0);
        (inside(&self.hover, || self.child.request_layout(window, cx)), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, (): &mut (), window: &mut Window, cx: &mut App) -> Option<Hitbox> {
        // Before the child's, so what the child draws over it still takes the pointer.
        let hitbox = self.watches.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
        inside(&self.hover, || self.child.prepaint(window, cx));
        hitbox
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), hitbox: &mut Option<Hitbox>, window: &mut Window, cx: &mut App) {
        if let Some(hitbox) = hitbox.take() {
            let (hover, view): (_, EntityId) = (self.hover.clone(), window.current_view());
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                let over = phase.bubble() && hitbox.is_hovered(window);
                if phase.bubble() && hover.set(over, IconPlay::Always) && over {
                    cx.notify(view);
                }
            });
        }
        inside(&self.hover, || self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::{Hover, IconPlay};

    #[test]
    fn a_menu_row_plays_on_its_first_hover_only() {
        let plays = |play| {
            let hover = Hover::default();
            for over in [true, false, true] {
                hover.set(over, play);
            }
            hover.hovers.get()
        };
        assert_eq!([IconPlay::Always, IconPlay::Once, IconPlay::Never].map(plays), [2, 1, 0]);
    }
}
