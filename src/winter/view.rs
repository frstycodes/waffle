// The winter layer: one cached view over the columns that draws the composer's cast and steps the reindeer. Each
// frame notifies this view alone; it stops asking for frames the moment the window loses focus (gpui redraws every
// view on a focus change, so this render sees it) or motion is reduced, and then draws the reindeer still.
use std::time::{Duration, Instant};

use gpui_kit::{AnyElement, Context, IntoElement, Render, Task, Window, div, img, prelude::*, px};

use super::{
    deer::{Deer, Rng, Sheet},
    sprite,
};

// The longest step: a frame that comes late doesn't throw the reindeer forward.
const MAX_DT: f32 = 0.05;
// The reindeer needs no more than 60 frames a second; asking gpui for every display frame drew it twice a frame.
const FRAME: Duration = Duration::from_micros(16_667);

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
    last: Option<Instant>,
    // The next frame; dropping it (on blur, or with the view) cancels it.
    tick: Option<Task<()>>,
}

impl Winter {
    pub fn new(cx: &mut Context<Self>) -> Self {
        super::LAYER.with(|l| *l.borrow_mut() = Some(cx.entity().downgrade()));
        Self { deer: None, rng: Rng::new(0x5EED), last: None, tick: None }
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
        let composer = super::composer();
        let Some(bounds) = composer.filter(|_| super::active()) else {
            self.last = None;
            self.tick = None;
            return div().into_any_element();
        };
        let (left, top, right) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.right()));
        let deer = self.deer.get_or_insert_with(|| Deer::new(left + (right - left) * 0.5));
        if window.is_window_active() && !cx.reduce_motion() {
            let now = Instant::now();
            let dt = self.last.map_or(0., |t| (now - t).as_secs_f32()).min(MAX_DT);
            self.last = Some(now);
            let pointer = window.mouse_position();
            deer.step(dt, (f32::from(pointer.x), f32::from(pointer.y)), (left + DEER / 2., right - DEER / 2.), &mut self.rng);
            self.tick = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FRAME).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        } else {
            self.last = None;
            self.tick = None;
        }
        div().absolute().inset_0().children(self.cast((left, top, right))).into_any_element()
    }
}
