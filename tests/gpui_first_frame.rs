// A state change that lands through `window.defer` shows one frame late, and `simulate_event` settles
// before a test can look, so the stale frame never shows up there. `first_frame_bounds` reads the frame
// the user sees first. Hover re-fired after an overlay closes reaches views the same deferred way.
use gpui_kit::prelude::*;
use gpui_kit::{Context, MouseMoveEvent, TestAppContext, Window, div, point, px};

#[derive(Default)]
struct Card {
    lit: bool,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lit = self.lit.then(|| div().debug_selector(|| "lit".into()).size(px(10.)));
        div()
            .id("card")
            .size(px(100.))
            .on_mouse_move(cx.listener(|_, _: &MouseMoveEvent, window, cx| {
                let card = cx.entity();
                window.defer(cx, move |_, cx| card.update(cx, |card, cx| {
                    card.lit = true;
                    cx.notify();
                }));
            }))
            .children(lit)
    }
}

#[gpui_kit::test]
fn a_deferred_change_is_missing_from_the_first_frame_only(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Card::default());
    cx.run_until_parked();
    let pointer = MouseMoveEvent { position: point(px(50.), px(50.)), ..Default::default() };

    assert_eq!(cx.first_frame_bounds(pointer, "lit"), None);
    cx.run_until_parked();
    assert!(cx.debug_bounds("lit").is_some());
}
