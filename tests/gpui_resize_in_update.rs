// AppKit resizes a window synchronously inside `setFrame:`, so a resize can arrive while app code holds the
// App (a window sized from inside an update). gpui-fast defers it until the update ends
// (`fast/misc/reentrant_window.rs`); without that the layout keeps the old size while the window has the new one.
use gpui_kit::prelude::*;
use gpui_kit::{Context, TestAppContext, Window, div, px, size};

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn a_resize_inside_an_update_reaches_the_window_after_it(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Blank);
    cx.run_until_parked();
    let resized = size(px(320.), px(240.));

    window.update(cx, |_, window, _| window.resize(resized)).unwrap();
    cx.run_until_parked();

    let viewport = window.update(cx, |_, window, _| window.viewport_size()).unwrap();
    assert_eq!(viewport, resized);
}
