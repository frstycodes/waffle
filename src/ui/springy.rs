// How floating surfaces arrive, and how glass ones answer the pointer.
use std::{cell::Cell, time::Duration};

use gpui_kit::{
    AbsoluteLength, Animation, AnimationElement, AnimationExt, AnyElement, App, AvailableSpace, Bounds, ContentMask, CornersRefinement, Div, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId,
    ParentElement, Overflow, Pixels, Point, RenderOnce, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window, div, point, px, relative, size,
};

use super::{DUR_HOVER, elastic, stretch};
use crate::motion;

// The one entrance of every floating surface (selects, menus, popovers, pickers, hover cards, tooltips): a fade with
// a slight grow from 0.97 over the hover timing, after `delay` (a submenu's intent delay). It grows from the top-left
// corner unless the caller set a `transform_origin` toward its trigger. No overshoot, no tilt, the same for glass.
// Keywords: rise, entrance, intro, popover animation, menu animation, select animation, fade in, open
pub fn rise<E: IntoElement + Styled + 'static>(el: E, id: impl Into<ElementId>, delay: Duration) -> AnimationElement<Rising<E>> {
    rise_from(el, id, delay, 0.97, DUR_HOVER, true)
}

pub(super) fn rise_from<E: IntoElement + Styled + 'static>(mut el: E, id: impl Into<ElementId>, delay: Duration, from: f32, over: Duration, resizes: bool) -> AnimationElement<Rising<E>> {
    if el.style().transform_origin.x.is_none() {
        el = el.transform_origin(point(relative(0.), relative(0.)));
    }
    let id = id.into();
    let lead = delay.as_secs_f32() / (delay + over).as_secs_f32();
    Rising { el, id: id.clone(), entrance: (1., 1.), resizes }.with_animation(id, Animation::new(delay + over), move |el, t| {
        let t = motion::ease_out().sample(((t - lead) / (1. - lead)).clamp(0., 1.));
        Rising { entrance: (t, from + (1. - from) * t), ..el }
    })
}

// An element on its way in, as `rise` builds it: it fades and grows from where it was opened.
// Keywords: entrance, fade in, grow in, menu opening
#[derive(IntoElement)]
pub struct Rising<E: IntoElement + Styled + 'static> {
    el: E,
    id: ElementId,
    // Opacity and scale.
    entrance: (f32, f32),
    // Whether it springs to a new height, or its caller does that itself.
    resizes: bool,
}

impl<E: IntoElement + Styled + 'static> RenderOnce for Rising<E> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (opacity, scale) = self.entrance;
        match self.el.style().glass {
            Some(_) => live(self.el, &self.id, self.entrance, self.resizes, window, cx),
            // Untransformed once settled, so a resting surface's text stays pixel-snapped and crisp.
            None if scale < 1. => self.el.opacity(opacity).scale(scale).into_any_element(),
            None => self.el.into_any_element(),
        }
    }
}

// Draws `el`'s glass apart from what's on it, so the glass can stretch and light up under the content.
fn live<E: IntoElement + Styled + 'static>(mut el: E, id: &ElementId, (entered, scale): (f32, f32), resizes: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let give = elastic::give(id, window, cx);
    let radius = f32::from(el.style().corner_radii.top_left.map_or(px(0.), |r| r.to_pixels(window.rem_size())));
    let skin = StyleRefinement { glass: el.style().glass.take(), corner_shape: el.style().corner_shape, ..Default::default() };
    let clips = matches!(el.style().overflow.y, Some(Overflow::Hidden | Overflow::Scroll));
    let opacity = el.style().opacity.unwrap_or(1.) * entered;
    let origin = el.style().transform_origin.clone();
    // Moved or scaled by the caller, the glass goes along.
    let moved = point(el.style().translate.x.unwrap_or_default(), el.style().translate.y.unwrap_or_default());
    let scale = scale * el.style().scale.width.unwrap_or(1.);
    // Untransformed at rest, so its text stays pixel-snapped and crisp.
    if scale < 1. {
        el = el.opacity(opacity).scale(scale);
    } else if !give.still() {
        el = stretch(el.transform_origin(point(relative(0.5), relative(0.5))), give.scale.0, give.scale.1).translate(moved + give.shift);
    }
    Live { child: el.into_any_element(), give, entering: (scale < 1.).then_some((scale, origin)), moved, skin, radius, opacity, resizes, clips, edges: [px(0.); 2], drawn: None }.into_any_element()
}

// A glass surface people act on (a toolbar, a menu, the composer), alive under the pointer as iOS's are: a soft light follows
// the pointer over it and brightens while it's held, and dragged past its edge it stretches after the pointer and springs
// back. Build on it as on the element it wraps; with glass off, or a solid fill, it is that element. In a list, `key` it.
// Keywords: interactive glass, elastic, stretch, drag, pointer glow, hover light, springy, rubber band
#[track_caller]
pub fn springy<E: IntoElement + Styled + 'static>(el: E) -> Springy<E> {
    Springy { el, id: ElementId::CodeLocation(*std::panic::Location::caller()) }
}

// What `springy` builds: the element it wraps, stretching and lit under the pointer while it's glass.
// Keywords: elastic surface, interactive glass, stretch
#[derive(IntoElement)]
pub struct Springy<E: IntoElement + Styled + 'static> {
    el: E,
    id: ElementId,
}

impl<E: IntoElement + Styled + 'static> Springy<E> {
    pub fn key(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl Springy<Div> {
    pub fn id(self, id: impl Into<ElementId>) -> Springy<Stateful<Div>> {
        let id = id.into();
        Springy { el: self.el.id(id.clone()), id }
    }
}

impl<E: IntoElement + Styled + 'static> RenderOnce for Springy<E> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.el.style().glass {
            Some(_) => live(self.el, &self.id, (1., 1.), true, window, cx),
            None => self.el.into_any_element(),
        }
    }
}

impl<E: IntoElement + Styled + 'static> Styled for Springy<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.el.style()
    }
}

impl<E: IntoElement + Styled + ParentElement + 'static> ParentElement for Springy<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.el.extend(elements);
    }
}

impl<E: IntoElement + Styled + InteractiveElement + 'static> InteractiveElement for Springy<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.el.interactivity()
    }
}

impl StatefulInteractiveElement for Springy<Stateful<Div>> {}

thread_local! {
    static ON_GLASS: Cell<bool> = const { Cell::new(false) };
}

// Whether what's being built now sits on a glass surface, where a wash made for a flat fill is lost.
pub(super) fn on_glass() -> bool {
    ON_GLASS.get()
}

fn on_glass_while<T>(build: impl FnOnce() -> T) -> T {
    let before = ON_GLASS.replace(true);
    let built = build();
    ON_GLASS.set(before);
    built
}

struct Live {
    child: AnyElement,
    give: elastic::Give,
    // The scale it's at on its way in, and the point it grows from.
    entering: Option<(f32, gpui_kit::PointRefinement<gpui_kit::DefiniteLength>)>,
    moved: Point<Pixels>,
    skin: StyleRefinement,
    radius: f32,
    opacity: f32,
    resizes: bool,
    // Whether what's on it is cut off at its edge, which then holds on the way to a new height too.
    clips: bool,
    edges: [Pixels; 2],
    drawn: Option<(AnyElement, Hitbox)>,
}

impl Live {
    // Where its glass is drawn: the box it was laid out in, as scaled as its content.
    fn shape(&self, at: Bounds<Pixels>, window: &Window) -> (Bounds<Pixels>, f32) {
        let at = at + self.moved;
        match &self.entering {
            Some((scale, origin)) => {
                let from = |side: &Option<gpui_kit::DefiniteLength>, length: Pixels| side.map_or(length / 2., |side| side.to_pixels(length.into(), window.rem_size())) * (1. - scale);
                let shift = point(from(&origin.x, at.size.width), from(&origin.y, at.size.height));
                (Bounds::new(at.origin + shift, at.size.map(|side| side * *scale)), self.radius * scale)
            }
            None => {
                let [top, bottom] = self.edges;
                let at = Bounds::from_corners(point(at.left(), at.top() + top), point(at.right(), (at.bottom() + bottom).max(at.top() + top)));
                let sides = size(at.size.width * self.give.scale.0, at.size.height * self.give.scale.1);
                (Bounds::centered_at(at.center() + self.give.shift, sides), self.radius)
            }
        }
    }
}

impl Live {
    fn mask(&self, at: Bounds<Pixels>, window: &Window) -> Option<ContentMask<Pixels>> {
        (self.clips && self.edges != [px(0.); 2]).then(|| ContentMask { bounds: self.shape(at, window).0 })
    }
}

impl Element for Live {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let layout = on_glass_while(|| self.child.request_layout(window, cx));
        (layout, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        match self.resizes && self.entering.is_none() {
            true => self.edges = self.give.resized(bounds, window, cx),
            false => self.give.placed(bounds, cx),
        }
        let (shape, radius) = self.shape(bounds, window);
        let mut corners = self.skin.clone();
        corners.corner_radii = all_corners(radius);
        let light = self.give.light(shape, &corners, cx);
        let skin = skinned(shape, radius, self.skin.clone(), light, self.opacity, window, cx);
        let mask = self.mask(bounds, window);
        window.with_content_mask(mask, |window| on_glass_while(|| _ = self.child.prepaint(window, cx)));
        // In front of what's on it, without taking the pointer from it.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.drawn = Some((skin, hitbox));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let Some((mut skin, hitbox)) = self.drawn.take() else { return };
        self.give.watch(hitbox, window);
        skin.paint(window, cx);
        let mask = self.mask(bounds, window);
        window.with_content_mask(mask, |window| self.child.paint(window, cx));
    }
}

fn all_corners(radius: f32) -> CornersRefinement<AbsoluteLength> {
    let radius = Some(px(radius).into());
    CornersRefinement { top_left: radius, top_right: radius, bottom_right: radius, bottom_left: radius }
}

// The bare glass at `bounds`, laid out and placed.
fn skinned(bounds: Bounds<Pixels>, radius: f32, skin: StyleRefinement, light: Option<Div>, opacity: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut glass = div();
    *glass.style() = skin;
    let mut glass = glass.w(bounds.size.width).h(bounds.size.height).rounded(px(radius).min(bounds.size.width.min(bounds.size.height) / 2.)).opacity(opacity).children(light).into_any_element();
    glass.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
    glass.prepaint_at(bounds.origin, window, cx);
    glass
}
