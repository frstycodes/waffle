// The winter layer: one cached view over the columns that draws the composer's cast and steps the reindeer. Each
// step that changes what's drawn notifies this view alone, so a resting reindeer costs nothing. It stops stepping the
// moment the window loses focus (gpui redraws every view on a focus change, so this render sees it) or motion is
// reduced, and the reindeer then stands still.
use std::time::{Duration, Instant};

use gpui_kit::{AnyElement, Context, IntoElement, Render, Task, Window, div, img, prelude::*, px};

use super::{
    deer::{Deer, Pose, Rng, Sheet},
    sprite,
};

// How often the reindeer steps on the move: enough for a small figure whose legs change every 7px or so.
const FRAME: Duration = Duration::from_millis(33);
// How often it looks round while it rests, to blink, fidget or see the pointer leave. Nothing redraws unless it does.
const REST: Duration = Duration::from_millis(100);

// The cast's sizes, px, each no taller than super::SHELF.
const DEER: f32 = 48.;
// Where its hooves are in a cell, from the top.
const DEER_FEET: f32 = 0.95;
const TREE: (f32, f32) = (39., 52.);
const SNOWMAN: (f32, f32) = (33., 44.);
const DECOR: f32 = 24.;
// How far the tree and snowman stand in from the composer's ends.
const END_INSET: f32 = 8.;
// How far a figure sinks into the composer's edge, so it stands on it rather than floats.
const SINK: f32 = 3.;

pub struct Winter {
    deer: Option<Deer>,
    rng: Rng,
    // Where the cast stands: the composer's left, top and right.
    ground: (f32, f32, f32),
    // Steps the reindeer; dropping it (on blur, or with the view) cancels it.
    tick: Option<Task<()>>,
}

impl Winter {
    pub fn new(cx: &mut Context<Self>) -> Self {
        super::LAYER.with(|l| *l.borrow_mut() = Some(cx.entity().downgrade()));
        Self { deer: None, rng: Rng::new(0x5EED), ground: (0., 0., 0.), tick: None }
    }

    // The reindeer as drawn, its place to the half pixel.
    fn shown(&self) -> Option<(Pose, bool, i32)> {
        self.deer.as_ref().map(|deer| (deer.pose(self.ground.1), deer.face < 0., (deer.x * 2.).round() as i32))
    }

    // Steps the reindeer `dt` seconds on, and says how long until the next step.
    fn step(&mut self, dt: f32, pointer: (f32, f32), cx: &mut Context<Self>) -> Duration {
        let before = self.shown();
        let (left, _, right) = self.ground;
        let Some(deer) = &mut self.deer else { return REST };
        deer.step(dt, pointer, (left + DEER / 2., right - DEER / 2.), &mut self.rng);
        let wait = if deer.moving() { FRAME } else { REST };
        if self.shown() != before {
            cx.notify();
        }
        wait
    }

    fn walk(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let (mut wait, mut last) = (FRAME, Instant::now());
            loop {
                cx.background_executor().timer(wait).await;
                let dt = last.elapsed().as_secs_f32();
                last = Instant::now();
                let stepped = this.update_in(cx, |this, window, cx| {
                    let pointer = window.mouse_position();
                    this.step(dt, (f32::from(pointer.x), f32::from(pointer.y)), cx)
                });
                let Ok(next) = stepped else { return };
                wait = next;
            }
        })
    }

    // The tree, the gingerbread, the cane, the snowman and the reindeer, standing on the composer's top edge `top`
    // between `left` and `right`.
    fn cast(&self, (left, top, right): (f32, f32, f32)) -> Vec<AnyElement> {
        let stand = |h: f32| top - h + SINK;
        let width = right - left;
        let mut out = vec![
            img(TREE_ART).absolute().left(px(left + END_INSET)).top(px(stand(TREE.1))).w(px(TREE.0)).h(px(TREE.1)).into_any_element(),
            sprite(DECOR_ART, GINGERBREAD, 6, DECOR, DECOR, left + width * 0.3, stand(DECOR)).into_any_element(),
            sprite(DECOR_ART, CANDY_CANE, 6, DECOR, DECOR, left + width * 0.74, stand(DECOR)).into_any_element(),
            img(SNOWMAN_ART).absolute().left(px(right - END_INSET - SNOWMAN.0)).top(px(stand(SNOWMAN.1))).w(px(SNOWMAN.0)).h(px(SNOWMAN.1)).into_any_element(),
        ];
        if let Some(deer) = &self.deer {
            let pose = deer.pose(top);
            let left_facing = deer.face < 0.;
            let path = match (pose.sheet, left_facing) {
                (Sheet::Run, false) => "illustrations/winter/reindeer-run.png",
                (Sheet::Walk, false) => "illustrations/winter/reindeer-walk.png",
                (Sheet::Poses, false) => "illustrations/winter/reindeer-poses.png",
                (Sheet::Play, false) => "illustrations/winter/reindeer-play.png",
                (Sheet::Run, true) => "illustrations/winter/reindeer-run-left.png",
                (Sheet::Walk, true) => "illustrations/winter/reindeer-walk-left.png",
                (Sheet::Poses, true) => "illustrations/winter/reindeer-poses-left.png",
                (Sheet::Play, true) => "illustrations/winter/reindeer-play-left.png",
            };
            // A left-facing sheet is the right-facing one mirrored, so its cells run backwards.
            let cell = if left_facing { 5 - pose.cell } else { pose.cell };
            out.push(sprite(path, cell, 6, DEER, DEER, deer.x - DEER / 2., top + SINK - DEER * DEER_FEET).into_any_element());
        }
        out
    }
}

const DECOR_ART: &str = "illustrations/winter/decor.png";
// Cells in decor.png.
const CANDY_CANE: usize = 1;
const GINGERBREAD: usize = 3;
const TREE_ART: &str = "illustrations/winter/tree.png";
const SNOWMAN_ART: &str = "illustrations/winter/snowman.png";

impl Render for Winter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Winter");
        let (composer, cover) = (super::composer(), super::covered());
        let Some(bounds) = composer.filter(|_| super::active()) else {
            self.tick = None;
            return div().into_any_element();
        };
        let (left, top, right) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.right()));
        self.ground = (left, top, right);
        self.deer.get_or_insert_with(|| Deer::new(left + (right - left) * 0.5));
        match window.is_window_active() && !cx.reduce_motion() {
            true if self.tick.is_none() => self.tick = Some(Self::walk(window, cx)),
            true => {}
            false => self.tick = None,
        }
        // A side panel floating over the chat hides what stands behind it.
        let clip = div().absolute().top_0().bottom_0().left_0().overflow_hidden();
        let clip = match cover {
            Some(cover) => clip.w(cover.origin.x),
            None => clip.right_0(),
        };
        clip.children(self.cast((left, top, right))).into_any_element()
    }
}
