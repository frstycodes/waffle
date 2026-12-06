// Shown again after hiding, Waffle redraws a window whose images were freed. Presenting that frame at
// once flashes them in as they decode, so `hold_presents` keeps the old frame on screen: the new one
// is drawn but stays unpresented until the hold is released or runs out.
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{Context, TestAppContext, Window, div};

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn a_held_frame_is_drawn_but_presented_only_once_released(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Blank);
    cx.run_until_parked();

    cx.update(|window, _| {
        window.hold_presents(Some(Instant::now() + Duration::from_secs(60)));
        window.refresh();
    });
    cx.simulate_frame_request();
    assert!(cx.has_unpresented_frame(), "a held frame must stay unpresented");

    cx.update(|window, _| window.hold_presents(None));
    cx.simulate_frame_request();
    assert!(!cx.has_unpresented_frame(), "the frame request after release must present it");
}
