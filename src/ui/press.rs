// Menus and selects open as the button goes down, as the system's own do, and one press can go through: press, drag to
// a row, let go to choose it.
use std::{cell::Cell, rc::Rc};

use gpui_kit::{App, ClickEvent, MouseButton, MouseClickEvent, MouseDownEvent, MouseUpEvent, Pixels, Point, StatefulInteractiveElement, Window, px};

// How far the pointer goes before letting go chooses the row under it; nearer, the press only opened the menu.
const DRAGGED: Pixels = px(10.);

thread_local! {
    // Where the press that opened a menu went down, until a row takes it or the next press.
    static OPENED_AT: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
}

pub(super) type OnAct = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// What opens a menu or a select: `on_click`'s place and signature, but it answers the mouse going down. The keyboard
// still clicks it.
// Keywords: menu trigger, dropdown trigger, open on press, mouse down, pointer down, press and drag
pub trait OnPress: StatefulInteractiveElement {
    fn on_press(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        let handler = Rc::new(handler);
        let keyed = handler.clone();
        self.interactivity().on_mouse_down(MouseButton::Left, move |down, window, cx| {
            OPENED_AT.set(Some(down.position));
            handler(&click(down.clone(), down.position), window, cx);
        });
        self.interactivity().on_click(move |event, window, cx| {
            if !matches!(event, ClickEvent::Mouse(_)) {
                keyed(event, window, cx);
            }
        });
        self
    }
}

impl<E: StatefulInteractiveElement> OnPress for E {}

// A menu's row: chosen by letting go over it in the press that opened its menu, besides being clicked.
pub(super) fn takes_release<E: StatefulInteractiveElement>(row: E, act: OnAct) -> E {
    row.on_mouse_down(MouseButton::Left, |_, _, _| forget()).on_mouse_up(MouseButton::Left, move |up: &MouseUpEvent, window, cx| {
        let Some(from) = OPENED_AT.take().filter(|from| (up.position - *from).magnitude() >= f64::from(f32::from(DRAGGED))) else { return };
        act(&click(MouseDownEvent { button: MouseButton::Left, position: from, ..Default::default() }, up.position), window, cx);
    })
}

// The press ended somewhere that isn't the menu.
pub(super) fn forget() {
    OPENED_AT.set(None);
}

fn click(down: MouseDownEvent, at: Point<Pixels>) -> ClickEvent {
    let up = MouseUpEvent { button: down.button, position: at, modifiers: down.modifiers, click_count: down.click_count };
    ClickEvent::Mouse(MouseClickEvent { down, up })
}
