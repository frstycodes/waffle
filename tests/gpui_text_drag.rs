// Checks the vendored gpui patch that lets text and links be dragged in: upstream takes files only.
use std::{cell::RefCell, rc::Rc};

use gpui_kit::{Context, ExternalPaths, ExternalText, FileDropEvent, InputEvent, IntoElement, Render, TestAppContext, Window, div, point, prelude::*, px};

struct Target {
    words: Rc<RefCell<Vec<ExternalText>>>,
    files: Rc<RefCell<usize>>,
}

impl Render for Target {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (words, files) = (self.words.clone(), self.files.clone());
        div()
            .id("target")
            .size_full()
            .on_drop(move |drag: &ExternalText, _, _| words.borrow_mut().push(drag.clone()))
            .on_drop(move |_: &ExternalPaths, _, _| *files.borrow_mut() += 1)
    }
}

#[gpui_kit::test]
fn dragged_text_lands_as_text_and_leaving_drops_nothing(cx: &mut TestAppContext) {
    let (words, files) = (Rc::<RefCell<Vec<ExternalText>>>::default(), Rc::<RefCell<usize>>::default());
    let window = cx.add_window(|_, _| Target { words: words.clone(), files: files.clone() });
    let drag = ExternalText { text: "https://waffle.example".into(), html: None, picture: None };
    let position = point(px(20.), px(20.));
    cx.update_window(window.into(), |_, window, cx| {
        window.draw(cx).clear(cx);
        let mut send = |event: FileDropEvent| {
            window.dispatch_event(event.to_platform_input(), cx);
            cx.has_active_drag()
        };
        assert!(send(FileDropEvent::TextEntered { position, text: drag.clone() }));
        assert!(!send(FileDropEvent::Exited));
        assert!(send(FileDropEvent::TextEntered { position, text: drag.clone() }));
        assert!(send(FileDropEvent::Pending { position }));
        assert!(!send(FileDropEvent::Submit { position }));
    })
    .expect("the window is open");
    assert_eq!(*words.borrow(), [drag]);
    assert_eq!(*files.borrow(), 0);
}
