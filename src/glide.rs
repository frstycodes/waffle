// The feed's jumps glide the way a browser's smooth scroll does (`scrollIntoView({ behavior: "smooth" })` in
// Chromium): from where the view is, along Chromium's curve, for √(distance in px) frames at 60fps, at most 1.5s.
// The list steps the glide at draw time (gpui-fast's `ListState::glide_by`, a Waffle patch), so it moves with the
// display. Rows not drawn yet have no height, so the way to a far message starts as an estimate from the rows on
// screen and is corrected, without a jump, as rows are measured. Wheel or trackpad input takes over. Reduce Motion
// snaps there.
use std::time::{Duration, Instant};

use gpui_kit::{Context, GlideCurve, ListOffset, Pixels, px};

use crate::{Waffle, part::Column};

// How often the glide checks how far is left; the list moves every frame on its own.
const CHECK: Duration = Duration::from_millis(16);
// Chromium's duration: √(distance) frames at this rate, capped (cc/animation/scroll_offset_animation_curve.cc).
const BROWSER_FPS: f32 = 60.;
const LONGEST_GLIDE: f32 = 1.5;
// Close enough to call it there.
const SETTLED: f32 = 0.5;
// How long the view may sit still before the glide stops where it is: a message near either end can't reach the
// middle of the view. Long enough for a slow frame (a busy machine, a debug build) not to look like one.
const STALLED: Duration = Duration::from_millis(300);
// Past its own duration plus this, the glide snaps (a feed still loading, a row that keeps growing).
const OVERTIME: Duration = Duration::from_millis(400);
// The scroll that turns the list's end anchor into a row and offset, too small to see.
const UNPIN: f32 = 0.01;
// A row's height to estimate with when none on screen has one yet.
const FALLBACK_ROW: f32 = 48.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Glide {
    // A message, brought to the middle of the view.
    Item(usize),
    // The newest message, at the feed's foot.
    End,
}

impl Waffle {
    pub(crate) fn glide(&mut self, to: Glide, cx: &mut Context<Self>) {
        // From an old window the newest message isn't loaded yet: straight to the present.
        if to == Glide::End && self.return_to_present(cx) {
            return;
        }
        self.unpin_from_end();
        let estimate = self.glide_estimate(to);
        let Some(first) = estimate.filter(|_| !cx.reduce_motion()) else {
            self.glide_task = None;
            return self.snap(to, cx);
        };
        let curve = GlideCurve(crate::motion::SCROLL_GLIDE);
        let duration = browser_duration(first);
        self.list.glide_by(first, duration, curve);
        self.redraw(Column::Main, cx);
        // Kept, not detached: a new jump drops this one where it is.
        self.glide_task = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            // Retargets can lengthen the glide; past the longest a browser runs, plus a margin, it snaps.
            let deadline = Duration::from_secs_f32(LONGEST_GLIDE) + OVERTIME;
            let (mut seen, mut moved) = (None, started);
            loop {
                cx.background_executor().timer(CHECK).await;
                let done = this.update(cx, |this, cx| {
                    // Wheel or trackpad input took over: the reader is scrolling now.
                    if this.list.glide_interrupted() {
                        return true;
                    }
                    // Pinned to the end again (the glide reached the bottom): nothing above can be measured from there,
                    // and the bottom is as far as it goes.
                    let Some(left) = this.glide_estimate(to) else {
                        this.list.stop_glide();
                        this.redraw(Column::Main, cx);
                        return true;
                    };
                    let gap = f32::from(left).abs();
                    let top = this.list.logical_scroll_top();
                    if seen != Some(top) {
                        (seen, moved) = (Some(top), Instant::now());
                    }
                    if gap <= SETTLED || started.elapsed() >= deadline {
                        this.land(to, left, cx);
                        return true;
                    }
                    if moved.elapsed() >= STALLED {
                        this.list.stop_glide();
                        this.redraw(Column::Main, cx);
                        return true;
                    }
                    // Aim again from here when the way has changed (an estimate made better by rows just measured, a row
                    // that grew): a new stretch for what's left, leaving at the speed it has, as a browser retargets.
                    // A glide that ran its course short of the mark (the estimate was off) starts on the rest.
                    let idle = !this.list.is_easing();
                    this.list.glide_by(left, browser_duration(left), curve);
                    if idle {
                        this.redraw(Column::Main, cx);
                    }
                    false
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        }));
    }

    // At the bottom the list keeps its place as "the end" rather than as a row, and measures nothing above it from
    // there; a hair's scroll turns that into the row and offset it stands for, so the glide can measure its way.
    pub(crate) fn unpin_from_end(&mut self) {
        if self.list.logical_scroll_top().item_ix >= self.list.item_count() {
            self.list.scroll_by(-px(UNPIN));
        }
    }

    // The last of the way, exactly.
    fn land(&mut self, to: Glide, left: Pixels, cx: &mut Context<Self>) {
        self.list.stop_glide();
        match to {
            Glide::Item(_) => self.list.scroll_by(left),
            Glide::End => {
                self.list.scroll_to_end();
                self.scrolled_up = false;
            }
        }
        self.redraw(Column::Main, cx);
    }

    // Straight there: the item at the view's top (no height known to centre it by), or the end.
    fn snap(&mut self, to: Glide, cx: &mut Context<Self>) {
        self.list.stop_glide();
        match to {
            Glide::Item(ix) => self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: Pixels::ZERO }),
            Glide::End => {
                self.list.scroll_to_end();
                self.scrolled_up = false;
            }
        }
        self.redraw(Column::Main, cx);
    }

    // How far the view has to move for `to`: a message to the middle of the view (or its top, when taller than the
    // view), the end to as far down as the list goes. Exact once its row is on screen (and, for the end, once every
    // row is measured); otherwise from the heights the list has measured, with rows it never drew counted at the
    // measured average.
    fn glide_estimate(&self, to: Glide) -> Option<Pixels> {
        let mut view = self.list.viewport_bounds();
        view.size.height -= self.feed_covered();
        let mean = self.list.measured_row_height().unwrap_or(px(FALLBACK_ROW));
        let (view_top, view_unmeasured) = self.list.view_top();
        let ix = match to {
            Glide::End => {
                let (max, unmeasured) = self.list.scroll_max();
                let below = unmeasured.saturating_sub(view_unmeasured) as f32;
                return Some((max - view_top + mean * below).max(Pixels::ZERO));
            }
            Glide::Item(ix) => ix.min(self.list.item_count().checked_sub(1)?),
        };
        let (top, height) = match self.list.bounds_for_item(ix) {
            Some(row) => (row.top() - view.top(), row.size.height),
            None => {
                let (row_top, row_unmeasured) = self.list.item_top(ix);
                let (row_end, end_unmeasured) = self.list.item_top(ix + 1);
                let height = match end_unmeasured > row_unmeasured {
                    true => mean,
                    false => row_end - row_top,
                };
                let unmeasured = row_unmeasured as f32 - view_unmeasured as f32;
                (row_top - view_top + mean * unmeasured, height)
            }
        };
        Some(top - (view.size.height - height).max(Pixels::ZERO) / 2.)
    }
}

// How long Chromium takes to smooth-scroll `distance`.
fn browser_duration(distance: Pixels) -> f32 {
    (f32::from(distance).abs().sqrt() / BROWSER_FPS).min(LONGEST_GLIDE)
}
