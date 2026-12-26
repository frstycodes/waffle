// Waffle's own outline (design/rebrand/dogs.js): arcs round circles, joined where they touch, so every join is smooth
// whatever the pose. `Pose::REST` is the logo exactly, and every movement is a change to those circles, so the dog always
// settles back into it. In the logo's units: a 100-unit square, x to the right, y down.
use gpui_kit::{Hsla, PathBuilder, Pixels, Point, Window, point, px};

// How far the head has gone from where the logo has it (`x`, `y`); `bend` 1 is the logo's arc, less is straighter; `ear`,
// `tail`, `hind`, `paw` and `nod` are degrees; `blink` 0 is open, 1 shut; `eye` is its radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub bend: f32,
    pub ear: f32,
    pub tail: f32,
    pub hind: f32,
    pub paw: f32,
    pub nod: f32,
    pub blink: f32,
    pub eye: f32,
}

impl Pose {
    pub const REST: Pose = Pose { x: 0., y: 0., bend: 1., ear: 0., tail: 0., hind: 0., paw: 0., nod: 0., blink: 0., eye: 2.5 };
}

type Spot = (f64, f64);
type Circle = (f64, f64, f64);

#[derive(Clone, Copy)]
enum Piece {
    // A circle the outline goes round; a negative radius is a hollow it bends into.
    Round(Circle),
    // The radius of the arc joining the circles either side; without one the side is straight.
    Side(f64),
}

#[derive(Clone, Copy, Debug)]
pub enum Edge {
    Line(Spot),
    Arc { radius: f64, large: bool, sweep: bool, to: Spot },
}

pub struct Outline {
    pub from: Spot,
    pub edges: Vec<Edge>,
    pub eye: Spot,
}

const NECK: Spot = (66., 26.);
const DOME: Circle = (65.4, 19.4, 10.8);
const EAR: Circle = (33.4, 33.4, 11.8);
// Past this many degrees the ear would leave the skull from the front, so it stops there.
const EAR_UP: f64 = 66.;
// The front leg in the logo, and the lower one it eases into as the body flattens and the logo's would sit level under
// the chin: the hollow under the chin, 1 / the chest's radius, the paw, the hollow behind the leg, the shoulder.
const LEG: [(Circle, f64, Circle, Circle, Spot); 2] = [
    ((76.4, 33.4, -3.6), 1. / 400., (88.6, 41.4, 5.), (80.4, 55.4, -7.), (76.4, 38.)),
    ((78., 32.6, -3.8), 1. / 17., (90.8, 51.4, 4.9), (78.2, 60.6, -6.4), (73., 45.)),
];

fn spin((x, y, r): Circle, (cx, cy): Spot, degrees: f64) -> Circle {
    let (s, c) = degrees.to_radians().sin_cos();
    (cx + (x - cx) * c - (y - cy) * s, cy + (x - cx) * s + (y - cy) * c, r)
}

// The spot `ra` from one circle's centre and `rb` from the other's: the hollow between ear and skull keeps its distance
// to both, wherever the ear goes.
fn between((ax, ay, _): Circle, ra: f64, (bx, by, _): Circle, rb: f64) -> Spot {
    let (dx, dy) = (bx - ax, by - ay);
    let l = dx.hypot(dy);
    let t = (ra * ra - rb * rb + l * l) / (2. * l);
    let h = (ra * ra - t * t).max(0.).sqrt();
    (ax + dx / l * t + dy / l * h, ay + dy / l * t - dx / l * h)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn mix_circle(a: Circle, b: Circle, t: f64) -> Circle {
    (mix(a.0, b.0, t), mix(a.1, b.1, t), mix(a.2, b.2, t))
}

pub fn outline(pose: Pose) -> Outline {
    let [x, y, bend, ear, tail, hind, paw, nod] = [pose.x, pose.y, pose.bend, pose.ear, pose.tail, pose.hind, pose.paw, pose.nod].map(f64::from);
    // The angle the back leaves the hip at in the logo.
    let rest = 33.4_f64.atan2(35.4).to_degrees() + (0.5 * 48.67 / 58_f64).asin().to_degrees();
    let neck = (NECK.0 + x, NECK.1 + y);
    let fixed = |(a, b, r): Circle| (a + x, b + y, r);
    let at = |c: Circle| spin(fixed(c), neck, nod);
    let (slot, root) = (fixed((58., 23., -2.4)), (22.6, 56.4, -6.2));
    let (cx, cy) = (slot.0 - root.0, root.1 - slot.1);
    let chord = cx.hypot(cy);
    let back = chord * 58. / 48.67 / bend;
    let leaves = cy.atan2(cx).to_degrees() + (0.5 * chord / back).clamp(-1., 1.).asin().to_degrees();
    let (dome, lobe) = (at(DOME), spin(fixed(EAR), (slot.0, slot.1), (EAR_UP + nod).min(rest - leaves + ear)));
    let dip = between(lobe, 25.41, dome, 21.69);
    let hind_leg = |c: Circle| spin(c, (30., 80.), hind.clamp(-12., 9.));
    // As the body flattens the paw drops, so it still meets the belly in a hollow.
    let flat = (rest - leaves).max(0.);
    let low = (flat / 22.).min(1.);
    let [a, b] = LEG;
    let (chin, breast, foot) = (mix_circle(a.0, b.0, low), mix(a.1, b.1, low), mix_circle(a.2, b.2, low));
    let (chest, shoulder) = (fixed(mix_circle(a.3, b.3, low)), (mix(a.4.0, b.4.0, low) + x, mix(a.4.1, b.4.1, low) + y));
    let rear = (36., 91.2, -7.);
    let belly = (chest.0 - rear.0).hypot(chest.1 - rear.1) * 1.262 / bend;
    let (tip, stub) = (spin((15., 49.6, 2.5), (root.0, root.1), tail), (12.8, 70.6, -1.7));
    let curl = ((tip.0 - stub.0).hypot(tip.1 - stub.1) / 2. + 1.).max(11.5);
    let eye = at((70.2, 16.8, 2.5));
    use Piece::{Round, Side};
    let (from, edges) = belt(&[
        Round(dome),
        Round(at((78.4, 7.6, -3.4))),
        Side(60.),
        Round(at((85., 17.4, 6.4))),
        Side(34.),
        Round(fixed(chin)),
        Side(-1. / breast),
        Round(spin(fixed(foot), shoulder, (paw + flat * 0.22).clamp(-14., 12.))),
        Round(chest),
        Side(belly),
        Round(rear),
        Round(hind_leg((22.2, 88.4, 4.6))),
        Round(hind_leg((21.6, 78.8, -1.3))),
        Round(hind_leg((12.6, 80.4, 4.6))),
        Round(stub),
        Side(curl),
        Round(tip),
        Side(-8.5),
        Round(root),
        Side(-back),
        Round(slot),
        Side(30.),
        Round(lobe),
        Side(90.),
        Round((dip.0, dip.1, -10.4)),
    ]);
    Outline { from, edges, eye: (eye.0, eye.1) }
}

// How high the back is over `x`, for what stands on it: the arc that `outline` runs from the tail's root to the nape.
pub fn back_at(pose: Pose, x: f32) -> f32 {
    let (root, slot) = ((22.6, 56.4, 6.2), (58. + f64::from(pose.x), 23. + f64::from(pose.y), 2.4));
    let (dx, dy) = (slot.0 - root.0, slot.1 - root.1);
    let chord = f64::hypot(dx, dy);
    let radius = chord * 58. / 48.67 / f64::from(pose.bend);
    let (from_root, from_slot) = (radius - root.2, radius - slot.2);
    let along = (from_root * from_root - from_slot * from_slot + chord * chord) / (2. * chord);
    let up = (from_root * from_root - along * along).max(0.).sqrt();
    let (cx, cy) = (root.0 + dx / chord * along + dy / chord * up, root.1 + dy / chord * along - dx / chord * up);
    let across = (f64::from(x) - cx).clamp(-radius, radius);
    (cy + (radius * radius - across * across).sqrt()) as f32
}

// The outline as a belt pulled round the circles, clockwise. A bowed side becomes one more circle, the one that touches
// both its neighbours.
fn belt(pieces: &[Piece]) -> (Spot, Vec<Edge>) {
    let rounds: Vec<(Circle, Option<f64>)> = pieces
        .iter()
        .enumerate()
        .filter_map(|(i, piece)| match (piece, pieces.get(i + 1)) {
            (Piece::Round(c), Some(Piece::Side(r))) => Some((*c, Some(*r))),
            (Piece::Round(c), _) => Some((*c, None)),
            (Piece::Side(_), _) => None,
        })
        .collect();
    let mut circles = Vec::with_capacity(pieces.len());
    for (i, &(a, side)) in rounds.iter().enumerate() {
        circles.push(a);
        let Some(r) = side else { continue };
        let b = rounds[(i + 1) % rounds.len()].0;
        let (da, db, dx, dy) = ((r - a.2).abs(), (r - b.2).abs(), b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy);
        let t = (da * da - db * db + l * l) / (2. * l);
        let h = (da * da - t * t).max(0.).sqrt() * r.signum();
        circles.push((a.0 + dx / l * t - dy / l * h, a.1 + dy / l * t + dx / l * h, r));
    }
    // The straight line touching each circle and the next: its two ends and the way it faces.
    let sides: Vec<(Spot, Spot, f64)> = (0..circles.len())
        .map(|i| {
            let ((ax, ay, ar), (bx, by, br)) = (circles[i], circles[(i + 1) % circles.len()]);
            let (dx, dy) = (bx - ax, by - ay);
            let facing = dy.atan2(dx) - ((ar - br) / dx.hypot(dy)).clamp(-1., 1.).acos();
            let (ny, nx) = facing.sin_cos();
            ((ax + ar * nx, ay + ar * ny), (bx + br * nx, by + br * ny), facing)
        })
        .collect();
    let turn = std::f64::consts::TAU;
    let mut edges = Vec::with_capacity(sides.len() * 2);
    for (i, &(_, end, facing)) in sides.iter().enumerate() {
        edges.push(Edge::Line(end));
        let j = (i + 1) % sides.len();
        let ((to, _, next), radius) = (sides[j], circles[j].2);
        let sweep = if radius > 0. { (next - facing).rem_euclid(turn) } else { (facing - next).rem_euclid(turn) };
        if sweep > 1e-6 && sweep < turn - 1e-6 {
            edges.push(Edge::Arc { radius: radius.abs(), large: sweep > std::f64::consts::PI, sweep: radius > 0., to });
        }
    }
    (sides[0].0, edges)
}

// Paints the dog with the logo's origin at `origin` and `unit` pixels to one of its units.
pub fn paint(window: &mut Window, origin: Point<Pixels>, unit: f32, ink: Hsla, pose: Pose) {
    let Outline { from, edges, eye } = outline(pose);
    let place = |(x, y): Spot| origin + point(px(x as f32 * unit), px(y as f32 * unit));
    let mut path = PathBuilder::fill();
    path.move_to(place(from));
    for edge in edges {
        match edge {
            Edge::Line(to) => path.line_to(place(to)),
            Edge::Arc { radius, large, sweep, to } => {
                let r = px(radius as f32 * unit);
                path.arc_to(point(r, r), Pixels::ZERO, large, sweep, place(to));
            }
        }
    }
    path.close();
    cut_eye(&mut path, place(eye), px(pose.eye * unit), px((pose.eye * (1. - pose.blink)).max(0.35) * unit));
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

// The eye, a hole by the fill's even-odd rule.
pub fn cut_eye(path: &mut PathBuilder, at: Point<Pixels>, rx: Pixels, ry: Pixels) {
    let (left, right) = (at - point(rx, Pixels::ZERO), at + point(rx, Pixels::ZERO));
    path.move_to(left);
    path.arc_to(point(rx, ry), Pixels::ZERO, false, true, right);
    path.arc_to(point(rx, ry), Pixels::ZERO, false, true, left);
    path.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    // assets/brand/waffle-mark.svg is the logo as dogs.js writes it.
    #[test]
    fn at_rest_it_is_the_logo_exactly() {
        let svg = include_str!("../../assets/brand/waffle-mark.svg");
        let d = svg.split(" d=\"").nth(1).and_then(|d| d.split('"').next()).expect("the mark's path");
        let first: Vec<f64> = d[1..].split(['L', ' ']).take(2).map(|n| n.parse().expect("a number")).collect();
        let dog = outline(Pose::REST);
        assert!((dog.from.0 - first[0]).abs() < 0.002 && (dog.from.1 - first[1]).abs() < 0.002, "{:?} {first:?}", dog.from);
        let drawn = d.split('Z').next().expect("the body");
        let svg_ends: Vec<Spot> = drawn
            .split(['L', 'A'])
            .skip(1)
            .map(|part| {
                let n: Vec<f64> = part.split(' ').filter_map(|n| n.parse().ok()).collect();
                (n[n.len() - 2], n[n.len() - 1])
            })
            .collect();
        let ends: Vec<Spot> = dog.edges.iter().map(|e| match e { Edge::Line(to) | Edge::Arc { to, .. } => *to }).collect();
        assert_eq!(ends.len(), svg_ends.len());
        for (a, b) in ends.iter().zip(&svg_ends) {
            assert!((a.0 - b.0).abs() < 0.002 && (a.1 - b.1).abs() < 0.002, "{a:?} {b:?}");
        }
    }

    #[test]
    fn its_back_is_where_it_is_drawn() {
        for pose in [Pose::REST, Pose { x: 140., y: 36., bend: 0.11, ..Pose::REST }] {
            // The arc's two ends, by the tail's root and by the nape.
            let ends = outline(pose).edges.into_iter().filter(|e| {
                let (Edge::Line(at) | Edge::Arc { to: at, .. }) = *e;
                (20. ..60. + f64::from(pose.x)).contains(&at.0) && (f64::from(back_at(pose, at.0 as f32)) - at.1).abs() < 0.05
            });
            assert!(ends.count() >= 2, "{pose:?}");
        }
    }

    #[test]
    fn every_pose_it_takes_has_an_outline() {
        for step in -10..=10 {
            let a = step as f32 / 10.;
            for x in [0., 20., 80., 240.] {
                let pose = Pose { x, y: if x > 0. { 36. } else { 0. }, bend: if x > 0. { 0.12 } else { 1. }, ear: 16. * a, tail: 14. * a, nod: 5. * a, paw: 8. * a, hind: 6. * a, ..Pose::REST };
                let dog = outline(pose);
                assert!(dog.edges.iter().all(|e| match e { Edge::Line(to) | Edge::Arc { to, .. } => to.0.is_finite() && to.1.is_finite() && (-10. ..=x as f64 + 110.).contains(&to.0) }), "{pose:?}");
            }
        }
    }
}
