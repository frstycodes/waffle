// Outlines as Lottie holds them, vertices with tangents, and what its path tools do to them: trimming to a
// share of the length and rounding corners.
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use kurbo::{CubicBez, ParamCurve, ParamCurveArclen};
use serde_json::Value;
use tiny_skia::{PathBuilder, Point, Transform};

use super::value::{Blend, Vec2, mix};

// How far a circle's tangents reach, as a share of its radius.
const ROUND: f32 = 0.5519;
const ARC_ACCURACY: f64 = 0.1;
const MOST_STAR_POINTS: f32 = 200.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Vertex {
    pub(super) into: Vec2,
    pub(super) at: Vec2,
    pub(super) out: Vec2,
}

impl Vertex {
    fn corner(at: Vec2) -> Self {
        Self { into: at, at, out: at }
    }

    fn smooth(at: Vec2, reach: Vec2) -> Self {
        Self { into: [at[0] - reach[0], at[1] - reach[1]], at, out: [at[0] + reach[0], at[1] + reach[1]] }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Contour {
    pub(super) vertices: Vec<Vertex>,
    pub(super) closed: bool,
}

impl Blend for Contour {
    fn read(v: &Value) -> Option<Self> {
        let points = |name: &str| v[name].as_array();
        let (at, into, out) = (points("v")?, points("i")?, points("o")?);
        let vertices = at.iter().zip(into).zip(out).map(|((at, into), out)| {
            let (at, into, out) = (Vec2::read(at)?, Vec2::read(into)?, Vec2::read(out)?);
            Some(Vertex { into: [at[0] + into[0], at[1] + into[1]], at, out: [at[0] + out[0], at[1] + out[1]] })
        });
        Some(Self { vertices: vertices.collect::<Option<_>>()?, closed: v["c"].as_bool().unwrap_or(false) })
    }

    fn blend(&self, to: &Self, e: &dyn Fn(usize) -> f32) -> Self {
        let e = e(0);
        let point = |a: Vec2, b: Vec2| [mix(a[0], b[0], e), mix(a[1], b[1], e)];
        let vertices = self.vertices.iter().zip(&to.vertices).map(|(a, b)| Vertex { into: point(a.into, b.into), at: point(a.at, b.at), out: point(a.out, b.out) });
        Self { vertices: vertices.collect(), closed: self.closed }
    }
}

fn away(from: Vec2, towards: Vec2, by: f32) -> Vec2 {
    [mix(from[0], towards[0], by), mix(from[1], towards[1], by)]
}

impl Contour {
    pub(super) fn ellipse(center: Vec2, size: Vec2) -> Self {
        let ([x, y], [rx, ry]) = (center, [size[0] / 2., size[1] / 2.]);
        let vertices = vec![
            Vertex::smooth([x, y - ry], [rx * ROUND, 0.]),
            Vertex::smooth([x + rx, y], [0., ry * ROUND]),
            Vertex::smooth([x, y + ry], [-rx * ROUND, 0.]),
            Vertex::smooth([x - rx, y], [0., -ry * ROUND]),
        ];
        Self { vertices, closed: true }
    }

    pub(super) fn rect(center: Vec2, size: Vec2, radius: f32) -> Self {
        let ([x, y], [w, h]) = (center, [size[0] / 2., size[1] / 2.]);
        let corners = [[x + w, y - h], [x + w, y + h], [x - w, y + h], [x - w, y - h]].map(Vertex::corner);
        let mut rect = Self { vertices: corners.to_vec(), closed: true }.rounded(radius.min(w.abs()).min(h.abs()));
        // Lottie starts a rounded rectangle after its top right corner, which is where a trim starts.
        if rect.vertices.len() > 4 {
            rect.vertices.rotate_left(1);
        }
        rect
    }

    // A star, or a polygon without `inner` (its radius and roundness).
    pub(super) fn star(center: Vec2, points: f32, turn: f32, outer: Vec2, inner: Option<Vec2>) -> Self {
        let points = points.clamp(0., MOST_STAR_POINTS).floor() as usize;
        let count = if inner.is_some() { points * 2 } else { points };
        let start = turn.to_radians() - FRAC_PI_2;
        let vertices = (0..count).map(|i| {
            let [radius, round] = inner.filter(|_| i % 2 == 1).unwrap_or(outer);
            let angle = start + TAU * i as f32 / count as f32;
            let reach = if inner.is_some() { PI } else { FRAC_PI_2 } * radius / count as f32 * round / 100.;
            Vertex::smooth([center[0] + radius * angle.cos(), center[1] + radius * angle.sin()], [-angle.sin() * reach, angle.cos() * reach])
        });
        Self { vertices: vertices.collect(), closed: true }
    }

    pub(super) fn reversed(mut self) -> Self {
        self.vertices.reverse();
        for v in &mut self.vertices {
            std::mem::swap(&mut v.into, &mut v.out);
        }
        // The first vertex stays first.
        if self.closed && !self.vertices.is_empty() {
            self.vertices.rotate_right(1);
        }
        self
    }

    pub(super) fn rounded(self, radius: f32) -> Self {
        let count = self.vertices.len();
        if radius <= 0. || count < 2 {
            return self;
        }
        let mut vertices = Vec::with_capacity(count * 2);
        for (i, v) in self.vertices.iter().enumerate() {
            let end = !self.closed && (i == 0 || i == count - 1);
            if end || v.into != v.at || v.out != v.at {
                vertices.push(*v);
                continue;
            }
            let mut side = |other: Vec2, before: bool| {
                let length = (other[0] - v.at[0]).hypot(other[1] - v.at[1]);
                let by = if length > 0. { radius.min(length / 2.) / length } else { 0. };
                let at = away(v.at, other, by);
                let tangent = away(at, v.at, ROUND);
                vertices.push(if before { Vertex { into: at, at, out: tangent } } else { Vertex { into: tangent, at, out: at } });
            };
            side(self.vertices[(i + count - 1) % count].at, true);
            side(self.vertices[(i + 1) % count].at, false);
        }
        Self { vertices, closed: self.closed }
    }

    fn curves(&self) -> impl Iterator<Item = CubicBez> {
        let count = self.vertices.len();
        let curves = if self.closed { count } else { count.saturating_sub(1) };
        let point = |p: Vec2| (f64::from(p[0]), f64::from(p[1]));
        (0..curves).map(move |i| {
            let (a, b) = (&self.vertices[i], &self.vertices[(i + 1) % count]);
            CubicBez::new(point(a.at), point(a.out), point(b.into), point(b.at))
        })
    }

    pub(super) fn length(&self) -> f32 {
        self.curves().map(|c| c.arclen(ARC_ACCURACY)).sum::<f64>() as f32
    }

    fn from_curves(curves: &[CubicBez]) -> Self {
        let point = |p: kurbo::Point| [p.x as f32, p.y as f32];
        let mut vertices: Vec<Vertex> = curves.first().map(|c| Vertex::corner(point(c.p0))).into_iter().collect();
        for curve in curves {
            if let Some(last) = vertices.last_mut() {
                last.out = point(curve.p1);
            }
            vertices.push(Vertex { into: point(curve.p2), at: point(curve.p3), out: point(curve.p3) });
        }
        Self { vertices, closed: false }
    }

    pub(super) fn draw(&self, to: Transform, path: &mut PathBuilder) {
        let place = |p: Vec2| {
            let mut p = Point::from_xy(p[0], p[1]);
            to.map_point(&mut p);
            p
        };
        let Some(first) = self.vertices.first() else { return };
        let start = place(first.at);
        path.move_to(start.x, start.y);
        let count = self.vertices.len();
        for i in 1..count + usize::from(self.closed && count > 1) {
            let (a, b) = (&self.vertices[i - 1], &self.vertices[i % count]);
            let end = place(b.at);
            if a.out == a.at && b.into == b.at {
                path.line_to(end.x, end.y);
            } else {
                let (out, into) = (place(a.out), place(b.into));
                path.cubic_to(out.x, out.y, into.x, into.y, end.x, end.y);
            }
        }
        if self.closed {
            path.close();
        }
    }
}

// The spans of a length-1 path that a trim keeps, in drawing order.
pub(super) fn kept(start: f32, end: f32, offset: f32) -> Vec<(f32, f32)> {
    let (start, end) = (start.clamp(0., 1.), end.clamp(0., 1.));
    let (start, length) = (start.min(end), (end - start).abs());
    if length >= 1. {
        return vec![(0., 1.)];
    }
    if length <= 0. {
        return Vec::new();
    }
    let start = (start + offset).rem_euclid(1.);
    match start + length {
        end if end > 1. => vec![(start, 1.), (0., end - 1.)],
        end => vec![(start, end)],
    }
}

// Cuts the contours, laid end to end, down to `spans` of their whole length.
pub(super) fn trim(contours: &[Contour], spans: &[(f32, f32)]) -> Vec<Contour> {
    if spans == [(0., 1.)] {
        return contours.to_vec();
    }
    let measured: Vec<Vec<(CubicBez, f64)>> = contours.iter().map(|c| c.curves().map(|curve| (curve, curve.arclen(ARC_ACCURACY))).collect()).collect();
    let total: f64 = measured.iter().flatten().map(|(_, length)| length).sum();
    if spans.is_empty() || total <= 0. {
        return Vec::new();
    }
    // Which contour each piece came from, and its curves.
    let mut pieces: Vec<(usize, Vec<CubicBez>)> = Vec::new();
    for (n, &(from, until)) in spans.iter().enumerate() {
        let (from, until) = (f64::from(from) * total, f64::from(until) * total);
        let mut passed = 0.;
        for (i, curves) in measured.iter().enumerate() {
            let mut piece = Vec::new();
            for &(curve, length) in curves {
                let (a, b) = (from - passed, until - passed);
                passed += length;
                if b <= 0. || a >= length || length <= 0. {
                    continue;
                }
                let (a, b) = (if a <= 0. { 0. } else { curve.inv_arclen(a, ARC_ACCURACY) }, if b >= length { 1. } else { curve.inv_arclen(b, ARC_ACCURACY) });
                piece.push(curve.subsegment(a..b));
            }
            if piece.is_empty() {
                continue;
            }
            // A trim that wraps past a closed outline's start stays one line, with no cap at the seam.
            match pieces.last_mut() {
                Some((last, curves)) if n > 0 && contours.len() == 1 && contours[i].closed && *last == i => curves.extend(piece),
                _ => pieces.push((i, piece)),
            }
        }
    }
    pieces.iter().map(|(_, curves)| Contour::from_curves(curves)).collect()
}
