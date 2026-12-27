// Checks the vendored gpui patch for a scroll container inside a list's row (a tall code block in a chat): the
// list keeps its rows on a scroll layer, and a wheel that only stretches the container or starts it gliding has
// to draw the row again. The vendored crate's own tests don't build standalone.
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{Context, ListAlignment, ListState, Pixels, ScrollDelta, ScrollEvent, ScrollHandle, TestAppContext, TouchPhase, VisualTestContext, Window, canvas, div, list, point, px};

const ROW: f32 = 40.;
// The fifth row's middle, once the list is `SCROLLED` down.
const CODE_Y: f32 = 148.;
const SCROLLED: f32 = 32.;

struct Chat {
    rows: ListState,
    code: ScrollHandle,
    drawn_at: Rc<Cell<Pixels>>,
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (code, drawn_at) = (self.code.clone(), self.drawn_at.clone());
        list(self.rows.clone(), move |ix, _, _| {
            let row = div().h(px(ROW)).w(px(200.));
            if ix != 4 {
                return row.into_any_element();
            }
            let drawn_at = drawn_at.clone();
            row.id("code")
                .overflow_y_scroll()
                .track_scroll(&code)
                .child(canvas(move |bounds, _, _| drawn_at.set(bounds.origin.y), |_, _, _, _| {}).h(px(400.)).w(px(200.)))
                .into_any_element()
        })
        .size_full()
    }
}

fn wheel(cx: &mut VisualTestContext, y: f32, delta: ScrollDelta, touch_phase: TouchPhase) {
    cx.simulate_event(ScrollEvent { position: point(px(20.), px(y)), delta, touch_phase, ..Default::default() });
    cx.run_until_parked();
}

fn scrolled_chat(cx: &mut TestAppContext) -> (ScrollHandle, Rc<Cell<Pixels>>, &mut VisualTestContext) {
    let (code, drawn_at) = (ScrollHandle::new(), Rc::new(Cell::new(px(0.))));
    let (handle, drawn) = (code.clone(), drawn_at.clone());
    let (_, cx) = cx.add_window_view(|_, _| Chat { rows: ListState::new(300, ListAlignment::Top, px(200.)).measure_all(), code: handle, drawn_at: drawn });
    cx.run_until_parked();
    for _ in 0..8 {
        wheel(cx, 20., ScrollDelta::Pixels(point(px(0.), px(-SCROLLED / 8.))), TouchPhase::Moved);
    }
    (code, drawn_at, cx)
}

#[gpui_kit::test]
fn a_pull_stretches_a_container_inside_a_list_row(cx: &mut TestAppContext) {
    let (_, drawn_at, cx) = scrolled_chat(cx);
    wheel(cx, CODE_Y, ScrollDelta::Pixels(point(px(0.), px(0.))), TouchPhase::Started);
    wheel(cx, CODE_Y, ScrollDelta::Pixels(point(px(0.), px(60.))), TouchPhase::Moved);
    let at_rest = px(4. * ROW - SCROLLED);
    assert!(drawn_at.get() > at_rest && drawn_at.get() < at_rest + px(60.), "drawn at {:?}, {at_rest:?} at rest", drawn_at.get());
}

#[gpui_kit::test]
fn a_wheel_glides_a_container_inside_a_list_row(cx: &mut TestAppContext) {
    let (code, _, cx) = scrolled_chat(cx);
    wheel(cx, CODE_Y, ScrollDelta::Lines(point(0., -3.)), TouchPhase::Moved);
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(8));
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    assert!(code.offset().y < px(-50.), "stuck at {:?}", code.offset());
}
