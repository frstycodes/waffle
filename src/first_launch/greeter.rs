// The big dog beside the first launch's pages, and the face of whoever is picked: it hops from its row onto the dog's
// nose, waits there while Discord connects, and is tossed into the user card of the window coming up. Its own view, so a
// frame of it redraws nothing else.
use std::time::Instant;

use gpui_kit::{App, Context, Hsla, IntoElement, Radians, Render, SharedString, Window, canvas, div, point, prelude::*, px};

use super::ease::{Spot, in_out, knock, mix, out, spring, swell, throw};
use crate::{
    login::frame,
    mascot::{Mood, dog::{self, Pose}, pose},
    palette,
    settings::first_run::preview::Setting,
    ui,
};

// Seconds: from the row to the nose, the least it stays there, the dip before the toss, from the nose to the user card,
// and until everything is still.
pub const HOP: f32 = 0.36;
pub const HOLD: f32 = 0.22;
pub const DUCK: f32 = 0.06;
pub const TOSS: f32 = 0.44;
pub const LANDED: f32 = 0.56;
// Between two barks.
const AGAIN: f32 = 0.23;
// The face on the nose, in the dog's units.
const FACE: f32 = 9.4;
// Where its feet are, below its box's top.
const FEET: f32 = 93.;

enum Flight {
    Hop { from: Spot, r: f32, at: Instant },
    Held { at: Instant },
    // `from` is where the face was let go, once that's drawn.
    Toss { t: f32, to: Setting, from: Option<Spot> },
}

pub struct Greeter {
    pub mood: Mood,
    born: Instant,
    ear: Option<Instant>,
    wag: Option<Instant>,
    bark: Option<Instant>,
    hit: Option<Instant>,
    face: SharedString,
    flight: Option<Flight>,
}

// How long ago, in seconds; long gone if it never was.
fn since(at: Option<Instant>) -> f32 {
    at.map_or(99., |at| at.elapsed().as_secs_f32())
}

impl Greeter {
    pub fn new() -> Self {
        Self { mood: Mood::Idle, born: Instant::now(), ear: None, wag: None, bark: None, hit: None, face: SharedString::default(), flight: None }
    }

    // Looks up at a row being pointed at.
    pub fn notice(&mut self) {
        if self.flight.is_none() && since(self.wag) > 0.6 {
            (self.ear, self.wag) = (Some(Instant::now()), Some(Instant::now()));
        }
    }

    // `from` is the middle of the face where it's sitting now, `r` its radius.
    pub fn catch(&mut self, face: SharedString, from: Spot, r: f32, cx: &mut Context<Self>) {
        self.ear = Some(Instant::now());
        self.face = face;
        self.flight = Some(Flight::Hop { from, r, at: Instant::now() });
        cx.notify();
    }

    pub fn drop_face(&mut self) {
        self.flight = None;
    }

    pub fn bark(&mut self, cx: &mut Context<Self>) {
        (self.bark, self.wag) = (Some(Instant::now()), Some(Instant::now()));
        cx.notify();
    }

    // `t` seconds into the toss, for a setup that will stand as `to` has it.
    pub fn toss(&mut self, t: f32, to: Setting) {
        let from = match &self.flight {
            Some(Flight::Toss { from, .. }) => *from,
            _ => None,
        };
        self.flight = Some(Flight::Toss { t, to, from });
    }

    // How much it's balancing something, 0 to 1.
    fn hold(&self) -> f32 {
        match &self.flight {
            Some(Flight::Held { at }) => in_out((at.elapsed().as_secs_f32() / HOLD).min(1.), 3),
            Some(Flight::Toss { t, .. }) => 1. - (t / 0.1).min(1.),
            _ => 0.,
        }
    }

    // Its pose, and how far off the ground a bark has it.
    fn posture(&self) -> (Pose, f32) {
        let t = self.born.elapsed().as_secs_f32();
        let period = self.mood.period().as_secs_f32();
        let (rest, up) = pose(self.mood, (t / period).fract());
        let (barked, land, hold) = (since(self.bark), knock(since(self.hit), 3., 7.), self.hold());
        let bark = knock(barked + 0.04, 2.4, 7.).max(0.) + knock(barked - AGAIN + 0.04, 2.4, 7.).max(0.);
        let sway = hold * (t * 4.2).sin();
        let pose = Pose {
            nod: rest.nod + 12. * land - 13. * bark + 1.8 * sway - 7. * hold,
            ear: rest.ear - 26. * knock(since(self.ear), 2.6, 5.) + 22. * land + 26. * bark,
            paw: 12. * bark,
            hind: -8. * bark,
            tail: rest.tail + 15. * swell(since(self.wag), 0., 1.1).powi(2) * (t * 34.).sin() + 5. * hold * (t * 9.).sin(),
            blink: rest.blink.max(swell(since(self.hit), 0., 0.2)),
            ..rest
        };
        (pose, up + 7.5 * bark)
    }
}

// The top of its nose in the window, wherever its head has got to.
fn nose([x, y, unit]: [f32; 3], (pose, lift): (Pose, f32)) -> Spot {
    const NECK: Spot = (66., 26.);
    const TIP: Spot = (15.6, -16.);
    let (s, c) = pose.nod.to_radians().sin_cos();
    (x + (NECK.0 + pose.x + TIP.0 * c - TIP.1 * s) * unit, y + (NECK.1 + pose.y - lift + TIP.0 * s + TIP.1 * c) * unit)
}

// How far below its place the setup's window still is, `t` into the toss, with `edge` its top edge there.
pub fn fallen(t: f32, edge: f32, window: &Window) -> f32 {
    (1. - spring(t, 2.7, 0.84)) * (f32::from(window.viewport_size().height) - edge)
}

// The dog on its way from the panel's middle to standing on the setup's window, which lifts it rather than running over it.
fn stepping(home: [f32; 3], pose: Pose, t: f32, to: &Setting, window: &Window) -> ([f32; 3], Pose) {
    // Room for its head over the window's edge.
    const HEAD: (f32, f32) = (24., 96.);
    let d = in_out((t / TOSS).min(1.), 3);
    let edge = to.edge + fallen(t, to.edge, window);
    let stand = to.dog;
    let unit = (home[2] * (stand.unit / home[2]).powf(d)).min(((edge - HEAD.0) / HEAD.1).max(stand.unit));
    let y = mix(home[1], stand.at.1, d).min(edge + 1.5 - FEET * unit);
    let pose = Pose { x: stand.pose.x * d.powf(1.6), y: stand.pose.y * d, bend: stand.pose.bend.powf(d.powf(0.8)), ..pose };
    ([mix(home[0], stand.at.0, d), y, unit], pose)
}

// The face, its middle and radius, and how far round it has turned in degrees.
type Place = (Spot, f32, f32);

impl Render for Greeter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Greeter");
        let still = cx.reduce_motion();
        if !still {
            window.request_animation_frame();
        }
        if let Some(Flight::Hop { at, .. }) = self.flight
            && super::held().unwrap_or(at.elapsed().as_secs_f32()) >= HOP
        {
            (self.hit, self.wag) = (Some(Instant::now()), Some(Instant::now()));
            self.flight = Some(Flight::Held { at: Instant::now() });
        }
        let home = frame::dog_place(frame::panel_rect(window));
        let (posture, lift) = if still { (Pose::REST, 0.) } else { self.posture() };
        let (mut at, mut stood) = (home, posture);
        let hold = self.hold();
        let resting = |lift: f32| {
            let (x, y) = nose(home, (posture, lift));
            (x, y, home[2] * FACE)
        };
        let face: Option<Place> = match &mut self.flight {
            None => None,
            Some(Flight::Hop { from, r, at }) => {
                let (x, y, ball) = resting(lift);
                let (t, end) = ((super::held().unwrap_or(at.elapsed().as_secs_f32()) / HOP).min(1.), (x, y - ball));
                let top = (from.1.min(end.1) - 90.).max(ball + 20.);
                Some((throw(*from, end, top.min(from.1).min(end.1), t), mix(*r, ball, out(t)), 360. * out(t)))
            }
            Some(Flight::Held { .. }) => {
                let (x, y, ball) = resting(lift);
                let sway = (self.born.elapsed().as_secs_f32() * 4.2 + 0.5).sin() * hold;
                let sunk = knock(since(self.hit), 3., 9.) * 0.22;
                Some(((x + 5. * sway, y - ball * (1. - sunk) + 2.), ball, 8. * sway))
            }
            Some(Flight::Toss { t, to, from }) => {
                let (x, y, ball) = resting(lift);
                let from = *from.get_or_insert((x, y - ball + 2.));
                let [fx, fy, size, _] = to.face;
                let k = (*t / TOSS).min(1.);
                let end = (fx + size / 2., fy + size / 2.);
                (at, stood) = stepping(home, posture, *t, to, window);
                Some((throw(from, end, (from.1 - 120.).max(60.).min(from.1).min(end.1), k), mix(ball, size / 2., in_out(k, 3)), -360. * k))
            }
        };
        let ink = palette::icon_inks().1;
        div().absolute().inset_0().child(standing(at, stood, lift, ink)).children(face.map(|place| self.flying(place, home[2] * FACE, cx)))
    }
}

fn standing([x, y, unit]: [f32; 3], pose: Pose, lift: f32, ink: Hsla) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, _| dog::paint(window, bounds.origin + point(px(x), px(y - lift * unit)), unit, ink, pose)).absolute().inset_0()
}

impl Greeter {
    // Drawn at its largest and scaled, so it stays one picture the whole way.
    fn flying(&self, ((x, y), r, turn): Place, largest: f32, _: &App) -> impl IntoElement {
        let size = (largest * 2.).max(r * 2.).round();
        div()
            .absolute()
            // lint-allow(raw-px): where the throw has got to
            .left(px(x - size / 2.))
            // lint-allow(raw-px): where the throw has got to
            .top(px(y - size / 2.))
            .size(px(size))
            .rotate(Radians(turn.to_radians()))
            .scale(r * 2. / size)
            .child(ui::Avatar::new(self.face.clone(), size))
    }
}
