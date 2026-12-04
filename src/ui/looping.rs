// An endless animation in a small view of its own, drawn cached at a fixed size. Each frame notifies that view
// alone, and gpui-fast draws it again inside the views around it from their last frame, so a spinner costs its own
// few elements per frame instead of the whole column it sits in.
use std::{
    any::Any,
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui_kit::{AnimationExt, AnyElement, App, Context, ElementId, Entity, GlobalElementId, Render, StyleRefinement, Window, div, prelude::*};

// Places not drawn for this long are forgotten, checked once the registry holds more than `SWEEP_ABOVE`.
const FORGET_AFTER: Duration = Duration::from_secs(30);
const SWEEP_ABOVE: usize = 64;

// An endless animation drawn in its own cached view: `frame(&props, t)` builds it `t` (0..1) through each `period`.
// `size` lays the view out: a cached view is sized by its style alone, never by its content.
// Keywords: looping animation, endless animation, spinner view, animation isolation, own view, repeat
pub struct Looping<P: Clone + PartialEq + 'static> {
    id: ElementId,
    size: StyleRefinement,
    period: Duration,
    props: P,
    frame: fn(&P, f32) -> AnyElement,
}

impl<P: Clone + PartialEq + 'static> Looping<P> {
    pub fn new(id: impl Into<ElementId>, size: StyleRefinement, period: Duration, props: P, frame: fn(&P, f32) -> AnyElement) -> Self {
        Self { id: id.into(), size, period, props, frame }
    }
}

// By hand: the derive doesn't take a generic struct.
impl<P: Clone + PartialEq + 'static> IntoElement for Looping<P> {
    type Element = gpui_kit::ViewElement<Self>;

    fn into_element(self) -> Self::Element {
        gpui_kit::ViewElement::new(self)
    }
}

impl<P: Clone + PartialEq + 'static> RenderOnce for Looping<P> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, size, period, props, frame } = self;
        let view = window.with_global_id(id, |place, _| placed(place, period, props, frame, cx));
        view.cached(size)
    }
}

// The view drawing the loop. The caller never reads it: a read would redraw the caller on every frame it draws.
struct Loop<P> {
    period: Duration,
    props: P,
    frame: fn(&P, f32) -> AnyElement,
}

impl<P: Clone + 'static> Render for Loop<P> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Looping");
        let (props, frame) = (self.props.clone(), self.frame);
        // lint-allow(endless-animation): runs only while the caller draws this view; dropped from the tree, it stops asking for frames
        div().size_full().with_animation("loop", gpui_kit::Animation::new(self.period).repeat(), move |el, t| el.child(frame(&props, t)))
    }
}

struct Placed<P: 'static> {
    view: Entity<Loop<P>>,
    props: P,
}

// When a place was last drawn, and its `Placed` (of whichever props type it loops with).
type Entry = (Instant, Box<dyn Any>);

thread_local! {
    // lint-allow(unbounded-growth): swept above SWEEP_ABOVE entries, forgetting places not drawn for FORGET_AFTER
    static PLACES: RefCell<HashMap<GlobalElementId, Entry>> = RefCell::default();
}

// The view for `place`, made on its first draw; new props reach it after this draw, so the caller doesn't write to
// an entity while it draws.
fn placed<P: Clone + PartialEq + 'static>(place: &GlobalElementId, period: Duration, props: P, frame: fn(&P, f32) -> AnyElement, cx: &mut App) -> Entity<Loop<P>> {
    PLACES.with(|places| {
        let mut places = places.borrow_mut();
        if places.len() > SWEEP_ABOVE {
            places.retain(|_, (used, _)| used.elapsed() < FORGET_AFTER);
        }
        // lint-allow(render-work): made once per place (or when a place changes what it loops), then taken from PLACES
        let fresh = |cx: &mut App| Box::new(Placed { view: cx.new(|_| Loop { period, props: props.clone(), frame }), props: props.clone() }) as Box<dyn Any>;
        let (used, placed) = places.entry(place.clone()).or_insert_with(|| (Instant::now(), fresh(cx)));
        if !placed.is::<Placed<P>>() {
            *placed = fresh(cx);
        }
        *used = Instant::now();
        let placed = placed.downcast_mut::<Placed<P>>().expect("a place holds this loop's type: replaced just above otherwise");
        if placed.props != props {
            placed.props = props.clone();
            let view = placed.view.clone();
            cx.defer(move |cx| {
                view.update(cx, |view, cx| {
                    view.props = props;
                    cx.notify();
                })
            });
        }
        placed.view.clone()
    })
}
