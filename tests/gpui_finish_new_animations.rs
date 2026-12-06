// A window drawn empty while hidden loses every animation's state, so whatever was open when it hid
// (the media viewer, a popover) played its entrance again when shown. With `finish_new_animations`
// set for the first frame back, an animation without saved state draws finished instead.
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt, Context, TestAppContext, Window, div};

struct Fading {
    seen: Rc<Cell<f32>>,
}

impl Render for Fading {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let seen = self.seen.clone();
        div().with_animation("fade", Animation::new(Duration::from_millis(160)), move |el, t| {
            seen.set(t);
            el.opacity(t)
        })
    }
}

fn first_frame(finish: bool, cx: &mut TestAppContext) -> f32 {
    let seen = Rc::new(Cell::new(-1.));
    let (_, cx) = cx.add_window_view(|window, _| {
        window.finish_new_animations(finish);
        Fading { seen: seen.clone() }
    });
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    seen.get()
}

#[gpui_kit::test]
fn an_animation_mounted_while_finishing_draws_its_end(cx: &mut TestAppContext) {
    assert_eq!(first_frame(true, cx), 1.);
}

#[gpui_kit::test]
fn an_animation_mounted_normally_starts_at_the_beginning(cx: &mut TestAppContext) {
    assert!(first_frame(false, cx) < 0.5);
}
