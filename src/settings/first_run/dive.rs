// The setup's last screen, over the whole window: the dog, pulled as long as it needs to be, with the places you open
// most riding on its back. The preview's own dog and your own face travel here from the setup, and the place you pick
// opens under a hole that grows from its tile, so nothing between the two is ever swapped.
use std::time::{Duration, Instant};

use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, FontWeight, Hsla, PathBuilder, Pixels, Point, Window, WindowControlArea, base::Easing, canvas, div, point, prelude::*, px};

use super::{
    Step,
    opening::{self, Opening},
    places::{Kind, Place},
    preview::Setting,
};
use crate::{
    Waffle,
    login::frame,
    mascot::{
        Mood, Stretched,
        dog::{Pose, back_at},
    },
    motion, palette,
    sidebar::TILE,
    ui::{self, Squircle},
};

pub(super) const MOST: usize = 6;

// How long arriving takes, with everything landed, and leaving.
const ENTER: f32 = 1.3;
const LEAVE: f32 = 0.4;
// The colour has filled the window, and the preview is off it.
const FILLED: f32 = 0.42;
// Leaving's timer starts at the click; its drawing starts a frame or two later, when the app under it first shows.
const SLACK: f32 = 0.2;
// The hills are gone this soon into leaving, before the hole gets to them.
const LEVELLED: f32 = 0.08;

// At a 1200 by 760 window: pixels to a unit of the dog, a tile's size, the face over the question. They follow the
// window's size, within these limits.
const UNIT: f32 = 3.;
const TILE_SIZE: f32 = 92.;
const FACE: f32 = 68.;
const DRAWN_AT: (f32, f32) = (1200., 760.);
const SCALES: (f32, f32) = (0.66, 1.5);
// Smaller than this the question steps down a size.
const ROOMY: f32 = 0.85;
// Larger than this and the names go up a size.
const BIG: f32 = 1.15;
// Shares of the window's height, from the top to the face and from the button to the foot.
const ABOVE: f32 = 0.1;
const BELOW: f32 = 0.07;
// Room round a tile for its name, and at the window's sides.
const NAME_ROOM: f32 = 34.;
const EDGE: f32 = 40.;

// The dog, in its own units: where its back begins to be level, what tail and head take, its shortest, its feet.
const RUMP: f32 = 30.;
const ENDS: f32 = 106.;
const LEAST: f32 = 72.;
const FEET: f32 = 93.;
const HEAD_DROP: f32 = 34.;
// Where the ear lies, back from the nape: nobody sits past it.
const EAR: f32 = 24.;
// Its feet, down the window.
const GROUND: f32 = 0.77;

pub(super) struct Dive {
    pub places: Vec<Place>,
    // The step it was reached from, for where the preview stood.
    from: Step,
    start: Option<Instant>,
    leaving: Option<Leave>,
}

struct Leave {
    // The tile picked; none for the button.
    by: Option<usize>,
    drawn: bool,
    start: Option<Instant>,
    // The wave and the glow the app opens on; none with reduced motion.
    opening: Option<Entity<Opening>>,
}

impl Dive {
    pub fn new(from: Step, places: Vec<Place>) -> Self {
        Self { places, from, start: None, leaving: None }
    }

    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }
}

// Everything's place in a window this size.
struct Scene {
    size: (f32, f32),
    scale: f32,
    tile: f32,
    face: f32,
    dog: Stretched,
    // Each tile's middle, and the back under it.
    seats: Vec<(f32, f32)>,
}

impl Scene {
    // Where the app opens from: the tile picked, or the button.
    fn mouth(&self, by: Option<usize>) -> Rect {
        match by.and_then(|i| self.seats.get(i)) {
            Some(&(x, y)) => [x - self.tile / 2., y - self.tile, self.tile, self.tile],
            None => [self.size.0 / 2. - 60., self.size.1 * (1. - BELOW) - ui::CONTROL_LG, 120., ui::CONTROL_LG],
        }
    }
}

fn scene(size: (f32, f32), places: usize) -> Scene {
    let scale = (size.0 / DRAWN_AT.0).min(size.1 / DRAWN_AT.1).clamp(SCALES.0, SCALES.1);
    let (unit, tile) = (UNIT * scale, (TILE_SIZE * scale).round());
    let slot = (tile + NAME_ROOM) / unit;
    let room = ((size.0 - 2. * EDGE) / unit - ENDS) / slot;
    let seated = places.min(room.max(0.) as usize);
    let level = (seated as f32 * slot).max(LEAST);
    let long = level - (EAR - RUMP);
    let pose = Pose { x: long, y: HEAD_DROP, bend: (16. / long).min(0.18), ..Pose::REST };
    let at = ((size.0 - (100. + long) * unit) / 2., size.1 * GROUND - FEET * unit);
    let first = RUMP + (level - seated as f32 * slot) / 2.;
    let seats = (0..seated)
        .map(|i| {
            let x = first + (i as f32 + 0.5) * slot;
            (at.0 + x * unit, at.1 + back_at(pose, x) * unit)
        })
        .collect();
    Scene { size, scale, tile, face: (FACE * scale).round(), dog: Stretched { at, unit, pose }, seats }
}

// One frame of the way in or out: seconds in, the tile picked and seconds out, and how far off the dog has trotted.
#[derive(Clone, Copy)]
struct Moment {
    t: f32,
    leaving: Option<(Option<usize>, f32)>,
    gone: f32,
}

type Rect = [f32; 4];

fn between(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn blend(from: Rect, to: Rect, t: f32) -> Rect {
    std::array::from_fn(|i| between(from[i], to[i], t))
}

fn eased(curve: Easing, t: f32, over: f32) -> f32 {
    curve.sample((t / over).clamp(0., 1.))
}

impl Waffle {
    // Asks Discord's own count which places you open most, once it's here.
    pub(crate) fn note_frequent_places(&mut self, settings: &str, cx: &mut Context<Self>) {
        if self.first_run.is_none() {
            return;
        }
        let frequent = super::places::frequent(settings, crate::store::now_ms());
        let places = self.usual_places(&frequent, MOST);
        let Some(run) = &mut self.first_run else { return };
        run.frequent = frequent;
        // Already on the last screen with nothing to offer: they come aboard now.
        if let Some(dive) = run.dive.as_mut().filter(|dive| dive.places.is_empty() && !dive.leaving()) {
            dive.places = places;
            // lint-allow(global-notify): the setup fills the window; no column is drawn under it
            cx.notify();
        }
    }

    // `by` is the tile picked, or none for just the app.
    fn leave_dive(&mut self, by: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let still = cx.reduce_motion();
        let Some(run) = &mut self.first_run else { return };
        let muted = run.muted;
        let Some(dive) = run.dive.as_mut().filter(|dive| !dive.leaving()) else { return };
        if !muted {
            crate::first_launch::play_open();
        }
        let size = window.viewport_size();
        let size = (f32::from(size.width), f32::from(size.height));
        let [x, y, w, h] = scene(size, dive.places.len()).mouth(by);
        let opening = (!still).then(|| cx.new(|_| Opening::new(point(px(x + w / 2.), px(y + h / 2.)))));
        dive.leaving = Some(Leave { by, drawn: false, start: None, opening });
        let place = by.and_then(|i| dive.places.get(i)).cloned();
        // The sound check, drawn again on the way here, borrowed the settings window's state once more.
        self.leave_sound_check();
        match place {
            Some(Place { id, kind: Kind::Server { .. }, .. }) => {
                self.drag_motion.awaited = Some(format!("rail-{id}").into());
                self.open_guild(Some(id), window, cx);
            }
            Some(Place { id, kind: Kind::Dm(channel), .. }) => {
                self.drag_motion.awaited = Some(id.into());
                self.open_guild(None, window, cx);
                self.open_channel(*channel, window, cx);
            }
            None => {
                if let Some(before) = self.first_run.as_mut().and_then(|run| run.keyboard.as_mut()?.before.take()) {
                    window.focus(&before, cx);
                }
            }
        }
        let over = if still { Duration::ZERO } else { Duration::from_secs_f32(opening::LENGTH + SLACK) };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(over).await;
            this.update_in(cx, |this, window, cx| {
                window.set_post_effect(None);
                this.first_run = None;
                this.drag_motion.stop_awaiting();
                this.greet(cx);
                // lint-allow(global-notify): the setup is gone and the whole app shows
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): one timer of under two seconds, then it ends
        .detach();
        // lint-allow(global-notify): the whole app starts showing under the setup
        cx.notify();
    }

    // `questions` is the setup as it was left, still showing while the colour spreads over it.
    pub(super) fn render_dive(&mut self, focus: &FocusHandle, questions: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> AnyElement, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let still = cx.reduce_motion();
        let now = Instant::now();
        let dive = self.first_run.as_mut()?.dive.as_mut()?;
        let since = |start: Instant| now.duration_since(start).as_secs_f32();
        let t = if still { ENTER } else { since(*dive.start.get_or_insert(now)) };
        let leaving = dive.leaving.as_mut().map(|leave| {
            // The clock waits for the app's first frame under it, which takes the longest to draw.
            if leave.drawn {
                leave.start.get_or_insert(now);
            }
            leave.drawn = true;
            (leave.by, leave.start.map_or(0., since))
        });
        let opening = dive.leaving.as_ref().filter(|leave| leave.start.is_some()).and_then(|leave| leave.opening.clone());
        // Everything of this screen has gone; the glow outlasts it.
        if leaving.is_some_and(|(_, t)| t >= LEAVE) {
            return opening.map(IntoElement::into_any_element);
        }
        let (from, places) = (dive.from, dive.places.clone());
        if (t < ENTER || leaving.is_some()) && !still {
            window.request_animation_frame();
        }

        let size = (f32::from(window.viewport_size().width), f32::from(window.viewport_size().height));
        let scene = scene(size, places.len());
        let set = Setting::at(from, window);
        let filled = t >= FILLED || leaving.is_some();
        let whole = [0., 0., size.0, size.1];
        let (ground, ink) = palette::icon_inks();

        let under = (!filled).then(|| questions(self, window, cx));
        let falling = (!filled).then(|| self.first_run_window(from, size.1 * (t / 0.36).powi(2), window, cx));
        let spread = blend(frame::panel_rect(window), whole, eased(motion::ease_out(), t, FILLED));
        let hole = leaving.map(|(by, t)| {
            let open = eased(motion::ease_out(), t - LEVELLED / 2., LEAVE - LEVELLED / 2.);
            (blend(scene.mouth(by), whole, open), ui::RADIUS_LG * (1. - open))
        });
        let backdrop = backdrop(spread, if filled { 0. } else { ui::RADIUS_XL }, hole, ground);

        let risen = motion::spring_at(t - 0.12, 0.55, 0.1) * leaving.map_or(1., |(_, t)| (1. - t / LEVELLED).max(0.));
        let hills = hills(&scene, if leaving.is_some() { 1. } else { risen }, [ui::mix(ground, ink, 0.05), ui::mix(ground, ink, 0.1)].map(|shade| shade.opacity(if leaving.is_some() { risen } else { 1. })));

        // Off to the right, quicker as it goes.
        let gone = leaving.map_or(0., |(_, t)| size.0 * 1.3 * (t / LEAVE).powf(1.7));
        let words = leaving.map_or(1., |(_, t)| (1. - t / 0.12).clamp(0., 1.));
        let moment = Moment { t, leaving, gone };
        let dog = dive_dog(&scene, set.dog, moment, ink, cx);
        let riders: Vec<AnyElement> = scene.seats.iter().zip(&places).enumerate().map(|(i, (&seat, place))| self.rider(i, place, seat, &scene, moment, cx)).collect();
        let face = self.dive_face(&scene, set.face, t, leaving.map(|(_, t)| t), cx);

        let shown = |from: f32| ((t - from) / 0.2).clamp(0., 1.);
        let rise = |from: f32| 14. * (1. - eased(motion::ease_out(), t - from, 0.3));
        let name = self.me.as_ref().map(|me| me.name.split_whitespace().next().unwrap_or(&me.name).to_owned());
        let comma = name.map_or(String::new(), |name| format!(", {name}"));
        let (title, detail) = match (places.is_empty(), self.first_run.as_ref().is_some_and(|run| run.frequent.is_empty())) {
            (true, _) => (format!("You're all set{comma}!"), "Waffle's ready when you are."),
            (false, true) => (format!("Where to first{comma}?"), "Your latest chats and servers are on board."),
            (false, false) => (format!("Where to first{comma}?"), "The places you open most are on board."),
        };
        let roomy = scene.scale >= ROOMY;
        let heading = ui::col()
            .absolute()
            .left_10()
            .right_10()
            // lint-allow(raw-px): under the face, which is placed from the window's height
            .top(px(size.1 * ABOVE + scene.face + if roomy { 20. } else { 10. } + rise(0.18)))
            .items_center()
            .gap_1p5()
            .opacity(shown(0.18) * words)
            .text_color(ink)
            .child(ui::truncating("dive-title", title).max_w_full().text_center().text_size(if roomy { ui::TEXT_DISPLAY } else { ui::TEXT_XL }).line_height(gpui_kit::relative(ui::LEADING_TIGHT)).font_weight(FontWeight::BOLD))
            .child(ui::line(detail).max_w_full().text_size(ui::TEXT_MD).opacity(0.8));
        let open = ui::Button::new("dive-open")
            .variant(if places.is_empty() { ui::ButtonVariant::Default } else { ui::ButtonVariant::Secondary })
            .size(ui::ButtonSize::Lg)
            .scope(ui::ButtonScope::Themed { rest: ink, hover: ui::mix(ink, ground, 0.16), ink: ground, ink_hover: ground })
            .child("Open Waffle")
            .on_click(cx.listener(|this, _, window, cx| this.leave_dive(None, window, cx)));
        let foot = ui::row()
            .absolute()
            .left_0()
            .right_0()
            // lint-allow(raw-px): a share of the window's height
            .bottom(px(size.1 * BELOW - rise(0.5)))
            .justify_center()
            .opacity(shown(0.5) * words)
            .child(open);

        Some(
            // lint-allow(raw-floating): ui::Popover::floating places a card; this is the whole window, and it lets the app under it have the pointer once it's leaving
            div()
                .id("dive")
                .track_focus(focus)
                .absolute()
                .inset_0()
                .overflow_hidden()
                .text_size(ui::TEXT_SM)
                .when(leaving.is_none(), |d| d.occlude())
                .children(under)
                .child(backdrop)
                .child(hills)
                .children(falling)
                // lint-allow(titlebar-clearance): a strip that only drags; everything on this screen starts far below it
                .when(leaving.is_none(), |d| d.child(div().absolute().top_0().left_0().right_0().h_10().window_control_area(WindowControlArea::Drag)))
                .child(dog)
                .child(heading)
                .child(foot)
                .children(riders)
                .children(face)
                .children(opening)
                .into_any_element(),
        )
    }

    // One place on the dog's back, its name on the dog's side under it.
    fn rider(&self, i: usize, place: &Place, (x, back): (f32, f32), scene: &Scene, Moment { t, leaving, gone }: Moment, cx: &mut Context<Self>) -> AnyElement {
        let (ground, ink) = palette::icon_inks();
        let size = scene.tile;
        let hop = t - 0.26 - 0.045 * i as f32;
        let landed = motion::spring_at(hop, 0.4, 0.34);
        let picked = leaving.filter(|(by, _)| *by == Some(i)).map(|(_, t)| t);
        // Where the picked one goes: its own place in the app, once that has been drawn.
        let home = picked.and_then(|_| self.drag_motion.awaited_spot()).map(|spot| {
            let (w, h) = (f32::from(spot.size.width), f32::from(spot.size.height));
            let (left, to) = match place.kind {
                Kind::Server { .. } => ((w - TILE) / 2., TILE),
                Kind::Dm(_) => (ROW_PAD, ui::AVATAR_LG),
            };
            [f32::from(spot.origin.x) + left, f32::from(spot.origin.y) + (h - to) / 2., to, to]
        });
        let seat = [x - size / 2., back - size + 1., size, size];
        let [left, top, now, _] = match (picked, home) {
            (Some(t), Some(home)) => blend(seat, home, eased(motion::ease_out(), t, LEAVE)),
            (Some(_), None) => seat,
            (None, _) => [seat[0] + gone, seat[1] - 46. * (1. - landed), size, size],
        };
        // With nowhere to go it grows with the hole and lets the app through.
        let through = picked.filter(|_| home.is_none()).map_or(1., |t| 1. - t / (LEAVE / 2.)).clamp(0., 1.);
        let shape = match place.kind {
            Kind::Server { .. } => ui::Shape::Tile,
            Kind::Dm(_) => ui::Shape::Round,
        };
        let art = match &place.kind {
            // Drawn at its own size and scaled on its way, so the picture never reloads.
            Kind::Server { icon: Some(icon) } => ui::server_tile(Some(icon), &place.name, size, cx),
            // On the coat's colour in either theme, so it takes its inks from there.
            Kind::Server { icon: None } => ui::initials_tile(&place.name, size, ui::mix(ground, gpui_kit::white(), 0.55), ink).into_any_element(),
            Kind::Dm(channel) => ui::dm_face(&channel.face(), size, ground),
        };
        let count = if leaving.is_none() { place.mentions } else { 0 };
        let art = ui::badged(art, size, shape, ground).count(count);
        let named = ((t - 0.5 - 0.03 * i as f32) / 0.18).clamp(0., 1.);
        let (width, group) = (size + NAME_ROOM - 6., gpui_kit::SharedString::from(format!("dive-{}", place.id)));
        let lit = ui::mix(ink, ground, 0.14);
        let name = div()
            .w_full()
            .px_1()
            .py_1()
            .squircle(ui::RADIUS_XS)
            .text_center()
            .text_color(ground)
            .text_size(if scene.scale > BIG { ui::TEXT_MD } else { ui::TEXT_SM })
            .font_weight(FontWeight::SEMIBOLD)
            .opacity(if picked.is_some() { 0. } else { named })
            .group_hover(group.clone(), move |s| s.bg(lit))
            .child(ui::truncating(format!("dive-name-{}", place.id), place.name.clone()));
        // The tile and its name are one button, so one click target and one Tab stop.
        ui::pressable(div().id(group.clone()).group(group), 0.95)
            // Half of it lies over the hill's colour and half over the dog's.
            .focus_inks([ink, ground])
            .absolute()
            .squircle(ui::RADIUS_SM)
            // lint-allow(raw-px): a seat on the dog's back, worked out from the window's size
            .left(px(left - (size - now) / 2. - (width - size) / 2.))
            // lint-allow(raw-px): a seat on the dog's back, worked out from the window's size
            .top(px(top - (size - now) / 2.))
            .w(px(width))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7. * scene.dog.unit)) // lint-allow(raw-px): from the dog's back down to the middle of its side
            .cursor_pointer()
            .opacity((hop / 0.1).clamp(0., 1.) * through)
            .child(div().size(px(size)).flex_none().scale(now / size * between(0.7, 1., landed)).child(art))
            .child(name)
            .when(leaving.is_none(), |d| d.on_click(cx.listener(move |this, _, window, cx| this.leave_dive(Some(i), window, cx))))
            .into_any_element()
    }

    // Your face, from the preview's user card to over the question, and on to the real one's place.
    fn dive_face(&self, scene: &Scene, from: Rect, t: f32, leaving: Option<f32>, _: &App) -> Option<AnyElement> {
        let me = self.me.as_ref()?;
        let size = scene.face;
        let over = [(scene.size.0 - size) / 2., scene.size.1 * ABOVE, size, size];
        let [x, y, now, _] = match leaving {
            Some(t) => blend(over, super::preview::card_face([0., 0., scene.size.0, scene.size.1]), eased(motion::ease_out(), t, LEAVE)),
            None => blend(from, over, motion::spring_at(t - 0.03, 0.34, 0.14)),
        };
        // Drawn at its largest and scaled, so it stays one picture the whole way.
        Some(
            div()
                .absolute()
                // lint-allow(raw-px): between two places worked out from the window's size
                .left(px(x - (size - now) / 2.))
                // lint-allow(raw-px): between two places worked out from the window's size
                .top(px(y - (size - now) / 2.))
                .scale(now / size)
                .child(ui::Avatar::new(me.avatar.clone(), size))
                .into_any_element(),
        )
    }
}

// From the preview's edge to the middle of the window, one dog all the way.
fn dive_dog(scene: &Scene, from: Stretched, Moment { t, leaving, gone }: Moment, ink: Hsla, cx: &App) -> AnyElement {
    let to = scene.dog;
    if t >= ENTER && leaving.is_none() {
        return div().absolute().inset_0().child(to.lively("dive-dog", Mood::Idle, ink, cx)).into_any_element();
    }
    let t = motion::spring_at(t - 0.03, 0.52, 0.16);
    let pose = Pose { x: between(from.pose.x, to.pose.x, t), y: between(from.pose.y, to.pose.y, t), bend: between(from.pose.bend, to.pose.bend, t), ..Pose::REST };
    let at = (between(from.at.0, to.at.0, t) + gone, between(from.at.1, to.at.1, t));
    let dog = Stretched { at, unit: between(from.unit, to.unit, t), pose };
    div().absolute().inset_0().child(dog.still(ink)).into_any_element()
}

// A DM row's own padding, before its avatar.
const ROW_PAD: f32 = 8.;

// Two rises for the dog to stand on, `risen` of the way up from under the window.
fn hills(scene: &Scene, risen: f32, shades: [Hsla; 2]) -> AnyElement {
    let ((w, h), scale) = (scene.size, scene.scale);
    let under = (1. - risen) * h * (1. - GROUND + 0.1);
    // The far one's top is off to the right; the near one's is under the dog, so its feet meet it.
    let tops = [(w * 0.78, h * GROUND - 44. * scale), (w * 0.44, h * GROUND - 5. * scale)];
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y + under));
        for ((x, y), shade) in tops.into_iter().zip(shades) {
            let sunk = y + 70. * scale;
            let mut path = PathBuilder::fill();
            path.move_to(at(0., h + 2.));
            path.line_to(at(0., sunk));
            path.cubic_bezier_to(at(x, y), at(x * 0.4, sunk - 20. * scale), at(x * 0.6, y));
            path.cubic_bezier_to(at(w, sunk), at(x + (w - x) * 0.4, y), at(x + (w - x) * 0.6, sunk - 20. * scale));
            path.line_to(at(w, h + 2.));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, shade);
            }
        }
    })
    .absolute()
    .inset_0()
    .into_any_element()
}

// The coat's colour over `rect`, with the hole the app shows through.
fn backdrop([x, y, w, h]: Rect, radius: f32, hole: Option<(Rect, f32)>, color: Hsla) -> AnyElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let mut path = PathBuilder::fill();
        round_rect(&mut path, bounds.origin, [x, y, w, h], radius);
        if let Some((hole, radius)) = hole {
            round_rect(&mut path, bounds.origin, hole, radius);
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    })
    .absolute()
    .inset_0()
    .into_any_element()
}

fn round_rect(path: &mut PathBuilder, origin: Point<Pixels>, [x, y, w, h]: Rect, radius: f32) {
    let r = radius.min(w / 2.).min(h / 2.).max(0.1);
    let at = |x: f32, y: f32| origin + point(px(x), px(y));
    let corner = point(px(r), px(r));
    path.move_to(at(x + r, y));
    for (line, arc) in [((x + w - r, y), (x + w, y + r)), ((x + w, y + h - r), (x + w - r, y + h)), ((x + r, y + h), (x, y + h - r)), ((x, y + r), (x + r, y))] {
        path.line_to(at(line.0, line.1));
        path.arc_to(corner, Pixels::ZERO, false, true, at(arc.0, arc.1));
    }
    path.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_the_window() {
        for size in [(940., 520.), (1200., 760.), (1920., 1080.)] {
            for places in 0..=MOST {
                let scene = scene(size, places);
                let (dog, tile) = (scene.dog, scene.tile);
                assert!(dog.at.0 >= 0. && dog.at.0 + (100. + dog.pose.x) * dog.unit <= size.0, "{size:?} {places}");
                assert!(scene.seats.iter().all(|seat| seat.1 - tile > size.1 * ABOVE + scene.face), "{size:?} {places}");
                assert!(scene.seats.windows(2).all(|two| two[1].0 - two[0].0 >= tile));
                assert!(size.1 * (GROUND + BELOW) + ui::CONTROL_LG < size.1);
            }
        }
        assert_eq!(scene((1200., 760.), 6).seats.len(), 6);
    }
}
