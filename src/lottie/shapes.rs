// A shape layer at one moment: its outlines placed, trimmed, rounded and repeated, and the fills and strokes
// that paint them, front to back.
use std::ops::Range;

use tiny_skia::Transform;

use super::{
    contour::{Contour, kept, trim},
    model::{Item, Paint, Repeat, Stroke},
    render::{Stop, Work},
};

const MOST_COPIES: f32 = 256.;
// Across a layer, repeaters in repeaters included.
const MOST_OUTLINES: usize = 20_000;

#[derive(Clone)]
pub(super) struct Outline {
    pub(super) contours: Vec<Contour>,
    pub(super) to_layer: Transform,
}

#[derive(Clone)]
pub(super) struct Draw<'a> {
    pub(super) brush: Brush<'a>,
    pub(super) alpha: f32,
    pub(super) to_layer: Transform,
    pub(super) outlines: Range<usize>,
}

#[derive(Clone, Copy)]
pub(super) enum Brush<'a> {
    Fill(&'a Paint, bool),
    Stroke(&'a Stroke),
}

#[derive(Default)]
pub(super) struct Scene<'a> {
    pub(super) outlines: Vec<Outline>,
    pub(super) draws: Vec<Draw<'a>>,
}

impl<'a> Scene<'a> {
    pub(super) fn add(&mut self, items: &'a [Item], t: f32, work: &mut Work) -> Result<(), Stop> {
        let (first, first_draw) = (self.outlines.len(), self.draws.len());
        for item in items {
            work.spend(1)?;
            match item {
                Item::Group(items, place) => {
                    let (outline, draw) = (self.outlines.len(), self.draws.len());
                    self.add(items, t, work)?;
                    let (matrix, alpha) = (place.matrix(t, false), place.opacity.at(t).clamp(0., 100.) / 100.);
                    self.moved(outline, draw, matrix, alpha);
                }
                Item::Path(shape, reversed) => self.outline(shape.at(t), *reversed, work)?,
                Item::Rect { center, size, radius, reversed } => self.outline(Contour::rect(center.at(t), size.at(t), radius.at(t)), *reversed, work)?,
                Item::Ellipse { center, size, reversed } => self.outline(Contour::ellipse(center.at(t), size.at(t)), *reversed, work)?,
                Item::Star(star) => {
                    let inner = star.inner.as_ref().map(|(radius, round)| [radius.at(t), round.at(t)]);
                    self.outline(Contour::star(star.center.at(t), star.points.at(t), star.turn.at(t), [star.outer.0.at(t), star.outer.1.at(t)], inner), star.reversed, work)?;
                }
                Item::Fill { paint, opacity, even_odd } => self.draw(Brush::Fill(paint, *even_odd), opacity.at(t), first),
                Item::Stroke(stroke) => self.draw(Brush::Stroke(stroke), stroke.opacity.at(t), first),
                Item::Trim { start, end, offset, one_by_one } => {
                    let spans = kept(start.at(t) / 100., end.at(t) / 100., offset.at(t) / 360.);
                    self.trim(first, &spans, *one_by_one);
                }
                Item::Round(radius) => {
                    let radius = radius.at(t);
                    for outline in &mut self.outlines[first..] {
                        outline.contours = std::mem::take(&mut outline.contours).into_iter().map(|c| c.rounded(radius)).collect();
                    }
                }
                Item::Repeat(repeat) => self.repeat(repeat, t, first, first_draw, work)?,
            }
        }
        Ok(())
    }

    fn outline(&mut self, contour: Contour, reversed: bool, work: &mut Work) -> Result<(), Stop> {
        work.spend(contour.vertices.len())?;
        let contour = if reversed { contour.reversed() } else { contour };
        self.outlines.push(Outline { contours: vec![contour], to_layer: Transform::identity() });
        Ok(())
    }

    fn draw(&mut self, brush: Brush<'a>, opacity: f32, first: usize) {
        self.draws.push(Draw { brush, alpha: opacity.clamp(0., 100.) / 100., to_layer: Transform::identity(), outlines: first..self.outlines.len() });
    }

    fn moved(&mut self, outline: usize, draw: usize, matrix: Transform, alpha: f32) {
        for outline in &mut self.outlines[outline..] {
            outline.to_layer = matrix.pre_concat(outline.to_layer);
        }
        for draw in &mut self.draws[draw..] {
            draw.to_layer = matrix.pre_concat(draw.to_layer);
            draw.alpha *= alpha;
        }
    }

    fn trim(&mut self, first: usize, spans: &[(f32, f32)], one_by_one: bool) {
        let outlines = &mut self.outlines[first..];
        if !one_by_one {
            for outline in outlines {
                outline.contours = trim(&outline.contours, spans);
            }
            return;
        }
        // Laid end to end: each keeps the part of the whole's spans that falls on it.
        let lengths: Vec<f32> = outlines.iter().map(|o| o.contours.iter().map(Contour::length).sum()).collect();
        let total: f32 = lengths.iter().sum();
        let mut passed = 0.;
        for (outline, length) in outlines.iter_mut().zip(lengths) {
            if length <= 0. {
                continue;
            }
            let local = |at: f32| ((at * total - passed) / length).clamp(0., 1.);
            let spans: Vec<_> = spans.iter().map(|(a, b)| (local(*a), local(*b))).filter(|(a, b)| b > a).collect();
            outline.contours = trim(&outline.contours, &spans);
            passed += length;
        }
    }

    fn repeat(&mut self, repeat: &'a Repeat, t: f32, first: usize, first_draw: usize, work: &mut Work) -> Result<(), Stop> {
        let copies = repeat.copies.at(t).clamp(0., MOST_COPIES).ceil() as usize;
        let (outlines, draws) = (self.outlines.split_off(first), self.draws.split_off(first_draw));
        if first + outlines.len() * copies > MOST_OUTLINES || first_draw + draws.len() * copies > MOST_OUTLINES {
            return Err(Stop);
        }
        let points: usize = outlines.iter().flat_map(|o| &o.contours).map(|c| c.vertices.len()).sum();
        work.spend((points + draws.len()) * copies)?;
        let (offset, fade_from, fade_to) = (repeat.offset.at(t), repeat.fades.0.at(t), repeat.fades.1.at(t));
        for i in 0..copies {
            // Front to back: a copy set above the one before it comes first.
            let copy = if repeat.above { copies - 1 - i } else { i };
            let matrix = repeat.place.step(t, copy as f32 + offset);
            let along = if copies > 1 { copy as f32 / (copies - 1) as f32 } else { 0. };
            let alpha = (fade_from + (fade_to - fade_from) * along).clamp(0., 100.) / 100.;
            let (outline, draw) = (self.outlines.len(), self.draws.len());
            self.outlines.extend_from_slice(&outlines);
            self.draws.extend(draws.iter().cloned().map(|mut d| {
                d.outlines = d.outlines.start - first + outline..d.outlines.end - first + outline;
                d
            }));
            self.moved(outline, draw, matrix, alpha);
        }
        Ok(())
    }
}
