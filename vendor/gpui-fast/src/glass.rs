//! Waffle patch: a surface that samples what is drawn behind it, bends, blurs and tints it (see [`Glass`]).
use crate::fast::beyond_window::bands::{self, BAND_SHIFT};
use crate::scene::{DrawOrder, PaintOperation, Primitive};
use crate::{Bounds, DevicePixels, PaintSurface, Pixels, ScaledPixels, Scene, Size};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Waffle patch: how a glass surface looks. Every value belongs to the app; the framework holds none. Lengths are in
/// pixels, shares are of the shape's shorter side. Every renderer draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Glass {
    /// The backdrop's blur, as a Gaussian sigma.
    pub blur: f32,
    /// How much of the backdrop is its blurred copy, at the middle and at the edge.
    pub frost: [f32; 2],
    /// How colourful the backdrop stays: 1 leaves it as it is.
    pub saturation: f32,
    /// The colour laid over the backdrop, straight sRGB with its strength.
    pub tint: [f32; 4],
    /// The least and most relative luminance the surface may have, so ink on it keeps its contrast.
    pub luminance: [f32; 2],
    /// How the edge bends what's behind.
    pub bend: GlassBend,
    /// A second bend shown along the edge, of what lies just outside; its strength follows.
    pub mirror: GlassBend,
    /// How strongly the second bend shows.
    pub mirror_opacity: f32,
    /// How far red and blue part, how far in they do, and the turn between them in radians.
    pub dispersion: [f32; 3],
    /// The lit edges: their strength at the very edge, their width, the share of the strength left at that width, and how
    /// much of the light is lost where the glass is white already.
    pub rim: [f32; 4],
    /// The share of the lit edges' light that the ones between them keep.
    pub wrap: f32,
    /// The dark line round the outside: its strength along the light, its width, and how much of it is lost over white.
    pub side: [f32; 3],
    /// Colour split off along the diagonals of the edge: its strength, how far in it goes and its softness.
    pub iris: [f32; 3],
    /// The soft light inside the lit edges: its strength and how far in it fades.
    pub glow: [f32; 2],
    /// The unit vector the light runs along. Edges facing either way along it are lit; the ones between are dark.
    pub light: [f32; 2],
    /// The shadow's drop, softness and opacity.
    pub shadow: [f32; 3],
    /// The dark line's strength outside the lit edges.
    pub outline: f32,
    /// How opaque the glass is where nothing it can read lies behind it: a clear window, or a native view under an overlay.
    pub bare: f32,
}

/// Waffle patch: a bend's depth in from the edge and how far it moves what it shows, each a share of the shape's
/// shorter side kept within a range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlassBend {
    /// The depth's share, least and most.
    pub depth: [f32; 3],
    /// The move's share, least and most; negative moves inward.
    pub pull: [f32; 3],
}

impl GlassBend {
    /// The depth and the move for a shape whose shorter side is `short`.
    pub fn resolve(&self, short: f32) -> [f32; 2] {
        let within = |[share, least, most]: [f32; 3]| (share * short).max(least).min(most);
        [within(self.depth), within(self.pull)]
    }
}

/// Waffle patch: a [`Glass`] placed in a scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintGlass {
    /// The look.
    pub glass: Glass,
    /// The corners' radius.
    pub radius: ScaledPixels,
    /// See [`crate::CornerShape::exponent`].
    pub corner_exponent: f32,
    /// The element's opacity.
    pub opacity: f32,
    /// Device pixels per pixel.
    pub scale: f32,
}

impl PaintGlass {
    /// How far past its bounds the glass draws: its shadow and hairline.
    pub fn overhang(&self) -> ScaledPixels {
        let [drop, soft, _] = self.glass.shadow;
        ScaledPixels(((drop.abs() + 3. * soft).max(self.glass.side[1] + 1.) * self.scale).ceil())
    }

    /// How far past its bounds the glass reads: its shadow's reach, the blur's tail and the second bend.
    pub fn reach(&self, bounds: Bounds<ScaledPixels>) -> ScaledPixels {
        let short = bounds.size.width.0.min(bounds.size.height.0) / self.scale;
        let outward = |bend: &GlassBend| bend.resolve(short)[1].max(0.);
        let read = outward(&self.glass.bend).max(outward(&self.glass.mirror)) + 3. * self.glass.blur + self.glass.dispersion[0] + 1.;
        ScaledPixels((read * self.scale).ceil()).max(self.overhang())
    }
}

/// Copies are a multiple of this many pixels a side, so a surface easing in or resizing reuses its textures.
const STEP: usize = 64;
const MAX_LEVELS: u32 = 8;

/// Waffle patch: what one or more pieces of glass read: copy `region` of the frame, then halve it `levels` times and
/// back with taps `offset` texels apart.
#[derive(Clone, Copy, Debug)]
pub struct GlassBackdrop {
    /// The copy's origin and size on the frame.
    pub region: [usize; 4],
    /// How many times the copy is halved.
    pub levels: u32,
    /// The taps' distance going down, in source texels; half of it coming up.
    pub offset: f32,
}

/// Waffle patch: how a renderer draws a run of glass (see [`glass_run`]): make every backdrop, then draw each shape from
/// the backdrop its index names.
#[derive(Clone, Debug, Default)]
pub struct GlassDraws {
    /// The copies to make first.
    pub backdrops: Vec<GlassBackdrop>,
    /// Each shape's backdrop and what the shaders read.
    pub shapes: Vec<(usize, GlassUniforms)>,
}

impl GlassDraws {
    /// Glass off the frame is left out. Neighbours with the same blur share a backdrop: making one costs far more than
    /// the pixels between them.
    pub fn new(run: &[PaintSurface], viewport: Size<DevicePixels>) -> Self {
        let mut reads: Vec<(Bounds<ScaledPixels>, f32, (u32, f32))> = Vec::new();
        let mut draws = Self::default();
        for surface in run {
            let Some(glass) = surface.glass() else { continue };
            let read = surface.bounds.dilate(glass.reach(surface.bounds));
            if region(&read, viewport).is_none() {
                continue;
            }
            let Some(uniforms) = GlassUniforms::new(surface, glass, viewport) else { continue };
            let blur = levels(glass.glass.blur * glass.scale);
            let area = |bounds: &Bounds<ScaledPixels>| bounds.size.width.0 * bounds.size.height.0;
            let shared = reads.iter().position(|(with, alone, same)| *same == blur && area(&with.union(&read)) <= MOST_SPARE * (alone + area(&read)));
            let index = shared.unwrap_or(reads.len());
            match shared {
                Some(index) => {
                    let (with, alone, _) = &mut reads[index];
                    *with = with.union(&read);
                    *alone += area(&read);
                }
                None => reads.push((read, area(&read), blur)),
            }
            draws.shapes.push((index, uniforms));
        }
        draws.backdrops = reads
            .iter()
            .filter_map(|(read, _, (levels, offset))| Some(GlassBackdrop { region: region(read, viewport)?, levels: *levels, offset: *offset }))
            .collect();
        for (index, uniforms) in &mut draws.shapes {
            uniforms.region = draws.backdrops[*index].region.map(|v| v as f32);
        }
        draws
    }
}

/// How much larger than its pieces' own a shared backdrop may be.
const MOST_SPARE: f32 = 2.;

/// Waffle patch: how many of `surfaces` from the first can be drawn at once: all glass or none, no glass over another.
pub fn glass_run(surfaces: &[PaintSurface]) -> usize {
    let is_glass = surfaces.first().is_some_and(|surface| surface.glass().is_some());
    let mut end = 1;
    while end < surfaces.len() && surfaces[end].glass().is_some() == is_glass && !(is_glass && overlaps(&surfaces[..end], &surfaces[end])) {
        end += 1;
    }
    end.min(surfaces.len())
}

/// Waffle patch: pieces of glass drawn together, so that they can share a backdrop.
pub(crate) struct GlassGroup {
    order: DrawOrder,
    /// Where in the scene's paint operations the first was painted.
    start: usize,
    shapes: Vec<Bounds<ScaledPixels>>,
}

/// The draw order of glass in `shape`, whose shadow and reading spread over `bounds` and which the bounds tree gave
/// `order`: that of the glass before it when nothing was painted where the two could tell, else over all painted so far.
/// Neighbours then read what was there before any of them. The tree gets the bounds again until its order for them is no
/// lower, which leaves it as true as painting there again would.
pub(crate) fn lift(scene: &mut Scene, shape: Bounds<ScaledPixels>, bounds: Bounds<ScaledPixels>, mut order: DrawOrder) -> DrawOrder {
    if !scene.fast_top_level() {
        return order;
    }
    let index = scene.paint_operations.len();
    let band = order >> BAND_SHIFT;
    let joined = scene.glass_group.as_ref().filter(|group| {
        group.order >> BAND_SHIFT == band
            && !group.shapes.iter().any(|other| other.intersects(&shape))
            && !scene.paint_operations[group.start..].iter().any(|operation| match operation {
                PaintOperation::Primitive(Primitive::Surface(surface)) if surface.glass().is_some() => false,
                PaintOperation::Primitive(primitive) => primitive.clipped_bounds().intersects(&shape),
                _ => false,
            })
    });
    let to = match joined {
        Some(group) => group.order,
        None => (band << BAND_SHIFT) + scene.primitive_bounds.highest() + 1,
    };
    while order < to {
        order = bands::order(scene, bounds, index);
    }
    match &mut scene.glass_group {
        Some(group) if group.order == to => group.shapes.push(shape),
        group => *group = Some(GlassGroup { order: to, start: index, shapes: vec![shape] }),
    }
    to
}

/// The fewest halvings whose taps stay within two texels of each other for a Gaussian of `sigma`, and the taps' distance.
fn levels(sigma: f32) -> (u32, f32) {
    (1..=MAX_LEVELS)
        .find_map(|n| {
            let squared = (3. * sigma * sigma / ((1u32 << (2 * n)) - 1) as f32 - 0.85) / (11. / 6.);
            (squared <= 4.).then(|| (n, squared.max(0.).sqrt()))
        })
        .unwrap_or((MAX_LEVELS, 2.))
}

/// The copy's rectangle on the frame: what the glass reads, grown to a whole `STEP` where the frame has room.
fn region(read: &Bounds<ScaledPixels>, viewport: Size<DevicePixels>) -> Option<[usize; 4]> {
    let span = |from: f32, to: f32, most: i32| {
        let most = most.max(0) as usize;
        let from = (from.floor().max(0.) as usize).min(most);
        let to = (to.ceil().max(0.) as usize).min(most);
        let length = to.saturating_sub(from).next_multiple_of(STEP).min(most);
        (from.min(most - length), length)
    };
    let (x, width) = span(read.left().0, read.right().0, viewport.width.0);
    let (y, height) = span(read.top().0, read.bottom().0, viewport.height.0);
    (width > 0 && height > 0).then_some([x, y, width, height])
}

/// Waffle patch: what the glass shaders read, the same in every renderer; the fields are described in shaders.metal.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct GlassUniforms {
    pub quad: [f32; 4],
    pub viewport: [f32; 4],
    pub shape: [f32; 4],
    pub region: [f32; 4],
    pub corner: [f32; 4],
    pub bend: [f32; 4],
    pub split: [f32; 4],
    pub tint: [f32; 4],
    pub body: [f32; 4],
    pub line: [f32; 4],
    pub drop: [f32; 4],
    pub edge: [f32; 4],
    pub ease: [f32; 4],
    pub iris: [f32; 4],
}

impl GlassUniforms {
    fn new(surface: &PaintSurface, paint: &PaintGlass, viewport: Size<DevicePixels>) -> Option<Self> {
        let (bounds, glass, scale) = (surface.bounds, &paint.glass, paint.scale);
        let quad: Bounds<ScaledPixels> = bounds.dilate(paint.overhang()).intersect(&surface.content_mask.bounds);
        if quad.is_empty() {
            return None;
        }
        let half = [bounds.size.width.0 / 2., bounds.size.height.0 / 2.];
        let short = 2. * half[0].min(half[1]) / scale;
        let [[depth, pull], [mirror_depth, mirror_pull]] = [glass.bend.resolve(short), glass.mirror.resolve(short)];
        let [fan, fan_depth, turn] = glass.dispersion;
        let [drop, soft, shade] = glass.shadow;
        Some(Self {
            quad: [quad.left().0, quad.top().0, quad.right().0, quad.bottom().0],
            viewport: [viewport.width.0 as f32, viewport.height.0 as f32, paint.opacity, scale],
            shape: [bounds.left().0 + half[0], bounds.top().0 + half[1], half[0], half[1]],
            region: [0.; 4],
            corner: [paint.radius.0, paint.corner_exponent, glass.frost[0], glass.frost[1]],
            bend: [depth * scale, pull * scale, mirror_depth * scale, mirror_pull * scale],
            split: [glass.mirror_opacity, fan * scale, fan_depth * scale, turn],
            tint: glass.tint,
            body: [glass.saturation, glass.luminance[0], glass.luminance[1], glass.outline],
            line: [glass.rim[0], glass.rim[1] * scale, glass.light[0], glass.light[1]],
            drop: [drop * scale, soft * scale, shade, glass.glow[1] * scale],
            edge: [glass.rim[2], glass.side[0], glass.side[1] * scale, glass.glow[0]],
            ease: [glass.rim[3], glass.side[2], glass.bare, glass.wrap],
            iris: [glass.iris[0], glass.iris[1] * scale, glass.iris[2] * scale, 0.],
        })
    }
}

fn overlaps(run: &[PaintSurface], next: &PaintSurface) -> bool {
    run.iter().any(|surface| surface.bounds.intersects(&next.bounds))
}

impl crate::Window {
    /// Waffle patch: paints `glass` in the shape of `bounds` with corners of `radius`, over what's drawn so far.
    pub fn paint_glass(&mut self, bounds: Bounds<Pixels>, radius: Pixels, glass: &Glass) {
        self.insert_glass(bounds, radius, glass);
    }
}

#[cfg(test)]
mod tests {
    use super::levels;

    #[test]
    fn blur_levels_grow_with_sigma() {
        assert_eq!(levels(0.).0, 1);
        let mut last = 0;
        for sigma in [1., 3., 8., 20., 60.] {
            let (count, offset) = levels(sigma);
            assert!(count >= last && (0. ..=2.).contains(&offset));
            last = count;
        }
    }
}
