// Draws one frame: layers back to front, each through its masks, matte and blend mode.
use tiny_skia::{Color, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, MaskType, Paint, PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, Rect, Shader, SpreadMode, StrokeDash, Transform};

use super::{
    model::{Animation, Gradient, Kind, Layer, MaskMode, Matte, Paint as Ink},
    shapes::{Brush, Draw, Scene},
    value::Vec2,
};

// Compositions in compositions, and mattes of mattes.
const MOST_DEPTH: usize = 12;
const MOST_PARENTS: usize = 64;
const MOST_DASHES: f32 = 2000.;
// What one frame may cost, counted in pixels touched and points placed. The heaviest of 150 stickers tried takes
// under a third of it; past it the file is taken for one built to hang the app.
const MOST_WORK: usize = 400 << 20;
const POINT_COST: usize = 64;
// Outlines further out than this aren't drawn: the rasterizer's fixed-point maths ends there.
const FARTHEST: f32 = 30_000.;

// The frame costs too much to draw.
#[derive(Debug, PartialEq)]
pub(super) struct Stop;

pub(super) struct Work {
    left: usize,
}

impl Work {
    pub(super) fn spend(&mut self, points: usize) -> Result<(), Stop> {
        self.paint(points.saturating_mul(POINT_COST))
    }

    fn paint(&mut self, pixels: usize) -> Result<(), Stop> {
        self.left = self.left.checked_sub(pixels).ok_or(Stop)?;
        Ok(())
    }
}

struct Canvas<'a> {
    animation: &'a Animation,
    width: u32,
    height: u32,
    work: Work,
}

// The frame at `t`, in the animation's own time, fitted into a square of `side` pixels.
pub(super) fn draw(animation: &Animation, t: f32, side: u32) -> Result<Pixmap, Stop> {
    let [w, h] = animation.size;
    let scale = side as f32 / w.max(h);
    let (width, height) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
    let mut canvas = Canvas { animation, width, height, work: Work { left: MOST_WORK } };
    let mut out = canvas.surface()?;
    canvas.layers(&animation.layers, t, Transform::from_scale(width as f32 / w, height as f32 / h), None, 0, &mut out)?;
    Ok(out)
}

impl Canvas<'_> {
    fn surface(&mut self) -> Result<Pixmap, Stop> {
        self.work.paint(self.width as usize * self.height as usize)?;
        Pixmap::new(self.width, self.height).ok_or(Stop)
    }

    fn layers(&mut self, layers: &[Layer], t: f32, view: Transform, clip: Option<&Mask>, depth: usize, out: &mut Pixmap) -> Result<(), Stop> {
        if depth > MOST_DEPTH {
            return Ok(());
        }
        for layer in layers.iter().rev() {
            self.work.spend(1)?;
            if layer.unseen || !layer.shows.contains(&t) {
                continue;
            }
            let alpha = layer.place.opacity.at(t).clamp(0., 100.) / 100.;
            if alpha <= 0. {
                continue;
            }
            let apart = !layer.masks.is_empty() || layer.matte.is_some() || layer.blend != tiny_skia::BlendMode::SourceOver;
            if !apart && (alpha >= 1. || !matches!(layer.kind, Kind::Comp { .. } | Kind::Shapes(_))) {
                self.content(layer, layers, t, view, alpha, clip, depth, out)?;
                continue;
            }
            let Some(surface) = self.finished(layer, layers, t, view, depth)? else { continue };
            let paint = PixmapPaint { opacity: alpha, blend_mode: layer.blend, quality: FilterQuality::Nearest };
            self.work.paint(surface.pixels().len())?;
            out.draw_pixmap(0, 0, surface.as_ref(), &paint, Transform::identity(), clip);
        }
        Ok(())
    }

    // The layer alone on a canvas of its own, masked and matted, at full opacity.
    fn finished(&mut self, layer: &Layer, layers: &[Layer], t: f32, view: Transform, depth: usize) -> Result<Option<Pixmap>, Stop> {
        let mut surface = self.surface()?;
        self.content(layer, layers, t, view, 1., None, depth, &mut surface)?;
        if !layer.masks.is_empty() {
            let matrix = view.pre_concat(self.matrix(layer, layers, t)?);
            surface.apply_mask(&self.masks(layer, t, matrix)?);
        }
        let Some((kind, source)) = layer.matte else { return Ok(Some(surface)) };
        let inverted = matches!(kind, Matte::NotAlpha | Matte::NotLuma);
        let matte = match layers.get(source).filter(|m| depth < MOST_DEPTH && m.shows.contains(&t)) {
            Some(source) => self.finished(source, layers, t, view, depth + 1)?.map(|s| (s, source.place.opacity.at(t).clamp(0., 100.) / 100.)),
            None => None,
        };
        let Some((matte, alpha)) = matte else { return Ok(inverted.then_some(surface)) };
        self.work.paint(matte.pixels().len())?;
        let mut mask = Mask::from_pixmap(matte.as_ref(), if matches!(kind, Matte::Luma | Matte::NotLuma) { MaskType::Luminance } else { MaskType::Alpha });
        if alpha < 1. {
            mask.data_mut().iter_mut().for_each(|c| *c = (f32::from(*c) * alpha) as u8);
        }
        if inverted {
            mask.invert();
        }
        surface.apply_mask(&mask);
        Ok(Some(surface))
    }

    // The layer's place in its composition, through the layers it's parented to.
    fn matrix(&mut self, layer: &Layer, layers: &[Layer], t: f32) -> Result<Transform, Stop> {
        let mut matrix = layer.place.matrix(t, layer.follows_path);
        let mut parent = layer.parent;
        for _ in 0..MOST_PARENTS {
            let Some(above) = parent.and_then(|p| layers.get(p)) else { break };
            self.work.spend(1)?;
            matrix = above.place.matrix(t, above.follows_path).pre_concat(matrix);
            parent = above.parent;
        }
        Ok(matrix)
    }

    #[allow(clippy::too_many_arguments)]
    fn content(&mut self, layer: &Layer, layers: &[Layer], t: f32, view: Transform, alpha: f32, clip: Option<&Mask>, depth: usize, out: &mut Pixmap) -> Result<(), Stop> {
        let matrix = match layer.kind {
            Kind::Empty => return Ok(()),
            _ => view.pre_concat(self.matrix(layer, layers, t)?),
        };
        if !matrix.is_finite() {
            return Ok(());
        }
        match &layer.kind {
            Kind::Empty => {}
            Kind::Shapes(items) => {
                let mut scene = Scene::default();
                scene.add(items, t, &mut self.work)?;
                for draw in scene.draws.iter().rev() {
                    self.draw(draw, &scene, t, matrix, alpha, clip, out)?;
                }
            }
            Kind::Solid { size, color: [r, g, b] } => {
                let Some(rect) = Rect::from_xywh(0., 0., size[0], size[1]) else { return Ok(()) };
                self.work.paint(out.pixels().len())?;
                let paint = Paint { shader: Shader::SolidColor(color(&[*r, *g, *b], alpha)), ..Paint::default() };
                out.fill_path(&PathBuilder::from_rect(rect), &paint, FillRule::Winding, matrix, clip);
            }
            Kind::Image(index) => {
                let Some(image) = self.animation.images.get(*index) else { return Ok(()) };
                self.work.paint(out.pixels().len())?;
                let paint = PixmapPaint { opacity: alpha, quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
                out.draw_pixmap(0, 0, image.as_ref(), &paint, matrix, clip);
            }
            Kind::Comp { index, size } => {
                let Some(comp) = self.animation.comps.get(*index) else { return Ok(()) };
                let inner = match &layer.remap {
                    // The last frame holds: at the very end every layer inside would be over.
                    Some(remap) => match remap.at(t) * self.animation.rate {
                        at if at >= layer.shows.end => layer.shows.end - 1.,
                        at => at,
                    },
                    None => (t - layer.starts) / layer.stretch,
                };
                let bounds = self.clipped(*size, matrix, clip)?;
                self.layers(comp, inner, matrix, bounds.as_ref().or(clip), depth + 1, out)?;
            }
        }
        Ok(())
    }

    // A composition's own edges, when they cross the canvas.
    fn clipped(&mut self, [w, h]: Vec2, matrix: Transform, clip: Option<&Mask>) -> Result<Option<Mask>, Stop> {
        let Some(rect) = Rect::from_xywh(0., 0., w, h) else { return Ok(None) };
        let covers = matrix.invert().is_some_and(|back| {
            let mut corners = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(x, y)| Point::from_xy((x * self.width) as f32, (y * self.height) as f32));
            back.map_points(&mut corners);
            const SLACK: f32 = 0.5;
            corners.iter().all(|p| p.x >= -SLACK && p.y >= -SLACK && p.x <= w + SLACK && p.y <= h + SLACK)
        });
        if covers {
            return Ok(None);
        }
        self.work.paint(self.width as usize * self.height as usize)?;
        let path = PathBuilder::from_rect(rect);
        if let Some(clip) = clip {
            let mut mask = clip.clone();
            mask.intersect_path(&path, FillRule::Winding, true, matrix);
            return Ok(Some(mask));
        }
        let mut mask = Mask::new(self.width, self.height).ok_or(Stop)?;
        mask.fill_path(&path, FillRule::Winding, true, matrix);
        Ok(Some(mask))
    }

    fn masks(&mut self, layer: &Layer, t: f32, matrix: Transform) -> Result<Mask, Stop> {
        let mut whole = Mask::new(self.width, self.height).ok_or(Stop)?;
        // Add starts from nothing; the modes that take away start from everything.
        if layer.masks.first().is_some_and(|m| matches!(m.mode, MaskMode::Subtract | MaskMode::Intersect | MaskMode::Darken)) {
            whole.data_mut().fill(u8::MAX);
        }
        for mask in &layer.masks {
            let shape = mask.shape.at(t);
            self.work.spend(shape.vertices.len())?;
            self.work.paint(2 * whole.data().len())?;
            let mut one = Mask::new(self.width, self.height).ok_or(Stop)?;
            let mut path = PathBuilder::new();
            shape.draw(matrix, &mut path);
            if let Some(path) = path.finish().filter(near) {
                one.fill_path(&path, FillRule::Winding, true, Transform::identity());
            }
            let alpha = (mask.opacity.at(t).clamp(0., 100.) * 2.55).round() as u32;
            for (whole, one) in whole.data_mut().iter_mut().zip(one.data()) {
                let one = if mask.inverted { u8::MAX - one } else { *one };
                let (a, b) = (u32::from(*whole), u32::from(one) * alpha / 255);
                *whole = match mask.mode {
                    MaskMode::Add => a + b - a * b / 255,
                    MaskMode::Subtract => a * (255 - b) / 255,
                    MaskMode::Intersect => a * b / 255,
                    MaskMode::Lighten => a.max(b),
                    MaskMode::Darken => a.min(b),
                    MaskMode::Difference => a.abs_diff(b),
                } as u8;
            }
        }
        Ok(whole)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, draw: &Draw, scene: &Scene, t: f32, layer: Transform, alpha: f32, clip: Option<&Mask>, out: &mut Pixmap) -> Result<(), Stop> {
        let alpha = alpha * draw.alpha;
        if alpha <= 0. {
            return Ok(());
        }
        let to_canvas = layer.pre_concat(draw.to_layer);
        let outlines = &scene.outlines[draw.outlines.clone()];
        let mut path = PathBuilder::new();
        let mut trace = |to: Transform| -> Result<_, Stop> {
            for outline in outlines {
                for contour in &outline.contours {
                    self.work.spend(contour.vertices.len())?;
                    contour.draw(to.pre_concat(outline.to_layer), &mut path);
                }
            }
            Ok(std::mem::take(&mut path).finish().filter(near))
        };
        match draw.brush {
            Brush::Fill(ink, even_odd) => {
                let Some(path) = trace(layer)? else { return Ok(()) };
                let Some(shader) = shader(ink, t, alpha, to_canvas) else { return Ok(()) };
                self.work.paint(self.covered(path.bounds()))?;
                let paint = Paint { shader, ..Paint::default() };
                out.fill_path(&path, &paint, if even_odd { FillRule::EvenOdd } else { FillRule::Winding }, Transform::identity(), clip);
            }
            Brush::Stroke(stroke) => {
                // Drawn in its group's own space, so a stretched group stretches the line with it.
                let Some(back) = draw.to_layer.invert() else { return Ok(()) };
                let width = stroke.width.at(t);
                if width <= 0. || !width.is_finite() || to_canvas.invert().is_none() {
                    return Ok(());
                }
                let Some(path) = trace(back)? else { return Ok(()) };
                let Some(shader) = shader(&stroke.paint, t, alpha, Transform::identity()) else { return Ok(()) };
                let Some(bounds) = path.bounds().outset(width * stroke.miter, width * stroke.miter).and_then(|b| b.transform(to_canvas)) else { return Ok(()) };
                self.work.paint(self.covered(bounds))?;
                self.work.spend(path.len() * 4)?;
                let line = tiny_skia::Stroke { width, miter_limit: stroke.miter, line_cap: stroke.cap, line_join: stroke.join, dash: dash(stroke, t, outlines) };
                out.stroke_path(&path, &Paint { shader, ..Paint::default() }, &line, to_canvas, clip);
            }
        }
        Ok(())
    }

    fn covered(&self, bounds: Rect) -> usize {
        let span = |from: f32, to: f32, most: u32| (to.min(most as f32) - from.max(0.)).max(0.) as usize + 1;
        span(bounds.left(), bounds.right(), self.width) * span(bounds.top(), bounds.bottom(), self.height)
    }
}

fn near(path: &tiny_skia::Path) -> bool {
    let b = path.bounds();
    [b.left(), b.top(), b.right(), b.bottom()].iter().all(|side| side.abs() < FARTHEST)
}

fn dash(stroke: &super::model::Stroke, t: f32, outlines: &[super::shapes::Outline]) -> Option<StrokeDash> {
    if stroke.dashes.is_empty() {
        return None;
    }
    let mut lengths: Vec<f32> = stroke.dashes.iter().map(|d| d.at(t).max(0.)).collect();
    // An odd run repeats to make pairs of dash and gap.
    if lengths.len() % 2 == 1 {
        lengths.extend_from_within(..);
    }
    let period: f32 = lengths.iter().sum();
    let whole: f32 = outlines.iter().flat_map(|o| &o.contours).map(super::contour::Contour::length).sum();
    // Dashes too fine to see are a solid line.
    (period > 0. && whole / period < MOST_DASHES).then(|| StrokeDash::new(lengths, stroke.dash_offset.at(t)))?
}

fn color(rgb: &[f32], alpha: f32) -> Color {
    let part = |i: usize| rgb.get(i).copied().unwrap_or(0.).clamp(0., 1.);
    Color::from_rgba(part(0), part(1), part(2), alpha.clamp(0., 1.)).unwrap_or(Color::TRANSPARENT)
}

fn shader(ink: &Ink, t: f32, alpha: f32, to_canvas: Transform) -> Option<Shader<'static>> {
    let gradient = match ink {
        Ink::Color(rgb) => return Some(Shader::SolidColor(color(&rgb.at(t), alpha))),
        Ink::Gradient(gradient) => gradient,
    };
    let stops = stops(gradient, t, alpha);
    let last = stops.last().map(|s| Shader::SolidColor(s.1))?;
    let (from, to) = (gradient.from.at(t), gradient.to.at(t));
    let (from, to) = (Point::from_xy(from[0], from[1]), Point::from_xy(to[0], to[1]));
    let stops = stops.into_iter().map(|(at, color)| GradientStop::new(at, color)).collect();
    let drawn = match &gradient.highlight {
        None => LinearGradient::new(from, to, stops, SpreadMode::Pad, to_canvas),
        Some((share, angle)) => {
            let along = to - from;
            let radius = along.length();
            let angle = along.y.atan2(along.x) + angle.at(t).to_radians();
            let reach = radius * (share.at(t) / 100.).clamp(-0.99, 0.99);
            let focus = Point::from_xy(from.x + angle.cos() * reach, from.y + angle.sin() * reach);
            RadialGradient::new(focus, from, radius, stops, SpreadMode::Pad, to_canvas)
        }
    };
    // With no length there is no gradient, only what lies past its end.
    Some(drawn.unwrap_or(last))
}

// Colour stops and opacity stops, each with places of their own, as one run of stops.
fn stops(gradient: &Gradient, t: f32, alpha: f32) -> Vec<(f32, Color)> {
    let numbers = gradient.stops.at(t);
    let (colors, fades) = numbers.split_at((gradient.colors.saturating_mul(4)).min(numbers.len()));
    let (colors, fades): (Vec<&[f32]>, Vec<&[f32]>) = (colors.as_chunks::<4>().0.iter().map(|c| c.as_slice()).collect(), fades.as_chunks::<2>().0.iter().map(|f| f.as_slice()).collect());
    let mut places: Vec<f32> = colors.iter().map(|c| c[0]).chain(fades.iter().map(|f| f[0])).map(|at| at.clamp(0., 1.)).collect();
    places.sort_by(f32::total_cmp);
    if !fades.is_empty() {
        places.dedup();
    }
    if fades.is_empty() {
        return colors.iter().map(|c| (c[0].clamp(0., 1.), color(&c[1..], alpha))).collect();
    }
    places.into_iter().map(|at| (at, color(&between(&colors, at), alpha * between(&fades, at).first().copied().unwrap_or(1.)))).collect()
}

// What a run of `[place, values…]` reads at `at`.
fn between(run: &[&[f32]], at: f32) -> Vec<f32> {
    let next = run.partition_point(|stop| stop[0] <= at);
    let (before, after) = (next.checked_sub(1).and_then(|i| run.get(i)), run.get(next));
    match (before, after) {
        (Some(a), Some(b)) => {
            let e = (at - a[0]) / (b[0] - a[0]);
            a[1..].iter().zip(&b[1..]).map(|(a, b)| a + (b - a) * e).collect()
        }
        (Some(only), None) | (None, Some(only)) => only[1..].to_vec(),
        (None, None) => Vec::new(),
    }
}
