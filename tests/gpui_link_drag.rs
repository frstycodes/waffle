// Checks the vendored gpui-base patch that lets a link in running text be dragged: upstream only selects text there.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

use gpui_kit::{Context, Empty, IntoElement, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext, Window, base::text::set_link_drag, component::text::TextView, div, point, prelude::*, px};

const LINK: &str = "https://waffle.example/one/long/address/that/wraps/over/several/rows/of/a/narrow/column";

struct Dragged(String);

struct Page {
    text: String,
    clicks: Arc<AtomicUsize>,
    dropped: Rc<RefCell<Vec<String>>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (clicks, dropped) = (self.clicks.clone(), self.dropped.clone());
        let text = TextView::markdown("text", self.text.clone()).selectable(true).on_link_click(move |_, _, _, _| _ = clicks.fetch_add(1, Relaxed));
        div().id("page").size_full().on_drop(move |drag: &Dragged, _, _| dropped.borrow_mut().push(drag.0.clone())).child(div().w(px(160.)).child(text))
    }
}

fn page<'a>(text: &str, cx: &'a mut TestAppContext) -> (Arc<AtomicUsize>, Rc<RefCell<Vec<String>>>, &'a mut VisualTestContext) {
    cx.update(gpui_kit::init);
    set_link_drag(|part, url| part.on_drag(Dragged(url.to_owned()), |_, _, _, cx| cx.new(|_| Empty)));
    let (clicks, dropped) = (Arc::<AtomicUsize>::default(), Rc::<RefCell<Vec<String>>>::default());
    let page = Page { text: text.into(), clicks: clicks.clone(), dropped: dropped.clone() };
    let (_, cx) = cx.add_window_view(|_, _| page);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (clicks, dropped, cx)
}

fn drag_from(y: f32, cx: &mut VisualTestContext) {
    let from = point(px(12.), px(y));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for step in [6., 300.] {
        cx.simulate_mouse_move(from + point(px(step), px(0.)), Some(MouseButton::Left), Modifiers::default());
    }
    cx.simulate_mouse_up(from + point(px(300.), px(0.)), MouseButton::Left, Modifiers::default());
}

#[gpui_kit::test]
fn a_link_drags_from_every_row_and_still_opens(cx: &mut TestAppContext) {
    let (clicks, dropped, cx) = page(LINK, cx);
    drag_from(10., cx);
    assert_eq!(*dropped.borrow(), [LINK]);
    drag_from(36., cx);
    assert_eq!(*dropped.borrow(), [LINK, LINK], "the second row");
    assert_eq!(clicks.load(Relaxed), 0, "a drag opens nothing");
    for y in [10., 36.] {
        cx.simulate_click(point(px(12.), px(y)), Modifiers::default());
    }
    assert_eq!(clicks.load(Relaxed), 2);
}

#[gpui_kit::test]
fn words_beside_a_link_still_select(cx: &mut TestAppContext) {
    let (_, dropped, cx) = page("plain words before it\n\n[a](https://waffle.example)", cx);
    drag_from(10., cx);
    assert!(dropped.borrow().is_empty());
}
