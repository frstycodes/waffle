use gpui_kit::{
    App, Div, FocusHandle, Global, HitboxBehavior, InteractiveElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, PlatformInput, Point, Styled, Window, WindowId, canvas, point, px,
};

// How far a press travels before it moves the window rather than clicking what it landed on.
const GRAB_SLOP: f32 = 4.;

#[derive(Default)]
struct Grab {
    press: Option<(WindowId, Point<Pixels>)>,
    #[cfg(test)]
    moves: usize,
}

impl Global for Grab {}

/// Lets a title bar be dragged by its controls too: a click still clicks them, a press that travels moves the window.
/// Call it last, once the bar has all its children. `field` is a text field in the bar, whose drags select its text; it
/// must blur on a press outside it, since a drag while it is focused is taken as its own.
// Keywords: window drag, titlebar, header, move window, draggable, drag region, grab
pub fn drag_through(bar: Div, field: Option<FocusHandle>) -> Div {
    // Bubbling runs front to back, so this hears a press after the grip: only the bare bar, which the platform
    // already drags, is hovered here, since every control on it occludes it.
    bar.on_mouse_down(MouseButton::Left, |_, _, cx| cx.default_global::<Grab>().press = None).child(grip(field))
}

// Lies over the bar without blocking it, so it is hovered wherever the bar or a control on it is, and not under a
// menu or dialog that covers them.
fn grip(field: Option<FocusHandle>) -> impl gpui_kit::IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                    cx.default_global::<Grab>().press = Some((window.window_handle().window_id(), event.position));
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, _, cx| {
                if phase.capture() {
                    cx.default_global::<Grab>().press = None;
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let Some((id, from)) = cx.default_global::<Grab>().press else { return };
                if id != window.window_handle().window_id() {
                    return;
                }
                let held = event.pressed_button == Some(MouseButton::Left);
                if held && (event.position - from).magnitude() <= f64::from(GRAB_SLOP) {
                    return;
                }
                cx.default_global::<Grab>().press = None;
                let selecting = field.as_ref().is_some_and(|field| field.is_focused(window));
                if held && !selecting && !window.is_fullscreen() {
                    window.defer(cx, move_window);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn move_window(window: &mut Window, cx: &mut App) {
    if cx.has_active_drag() {
        return;
    }
    // The system's move swallows the button's release. Letting go outside the window first ends the control's press
    // without clicking it.
    let release = MouseUpEvent { button: MouseButton::Left, position: point(px(-1.), px(-1.)), modifiers: window.modifiers(), click_count: 1 };
    window.dispatch_event(PlatformInput::MouseUp(release), cx);
    start_move(window, cx);
}

#[cfg(test)]
fn start_move(_: &mut Window, cx: &mut App) {
    cx.default_global::<Grab>().moves += 1;
}

#[cfg(all(not(test), not(target_os = "windows")))]
fn start_move(window: &mut Window, _: &mut App) {
    window.start_window_move();
}

// gpui has no window move on Windows. Posted, not sent: the move runs its own message loop, which would re-enter gpui.
#[cfg(all(not(test), target_os = "windows"))]
fn start_move(window: &mut Window, _: &mut App) {
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::{
            Input::KeyboardAndMouse::ReleaseCapture,
            WindowsAndMessaging::{HTCAPTION, PostMessageW, SC_MOVE, WM_SYSCOMMAND},
        },
    };
    let Some(hwnd) = crate::tray::hwnd(window) else { return };
    unsafe {
        _ = ReleaseCapture();
        _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM((SC_MOVE | HTCAPTION) as usize), LPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, IntoElement, Modifiers, Render, StatefulInteractiveElement, TestAppContext, VisualTestContext, div};

    use super::*;

    struct Bar {
        clicks: usize,
        field: FocusHandle,
    }

    // A 300px bar: a button on its first 100px, a text field on the next, then bare.
    impl Render for Bar {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let button = div().id("button").size(px(100.)).occlude().on_click(cx.listener(|this, _, _, _| this.clicks += 1));
            let field = div().id("field").size(px(100.)).occlude().track_focus(&self.field).on_mouse_down_out(|_, window, cx| window.blur(cx));
            div().size_full().child(drag_through(div().flex().w(px(300.)).h(px(100.)).child(button).child(field), Some(self.field.clone())))
        }
    }

    fn press_and_move(cx: &mut VisualTestContext, from: f32, to: f32) {
        cx.simulate_mouse_down(point(px(from), px(50.)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(px(to), px(50.)), MouseButton::Left, Modifiers::default());
    }

    fn release(cx: &mut VisualTestContext, at: f32) {
        cx.simulate_mouse_up(point(px(at), px(50.)), MouseButton::Left, Modifiers::default());
    }

    #[gpui_kit::test]
    fn a_control_clicks_in_place_and_drags_the_window_once_the_press_travels(cx: &mut TestAppContext) {
        let (bar, cx) = cx.add_window_view(|_, cx| Bar { clicks: 0, field: cx.focus_handle() });
        let seen = |cx: &mut VisualTestContext| cx.update(|_, cx| (bar.read(cx).clicks, cx.default_global::<Grab>().moves));

        press_and_move(cx, 50., 52.);
        release(cx, 52.);
        assert_eq!(seen(cx), (1, 0), "a shaky click is still a click");

        press_and_move(cx, 50., 70.);
        assert_eq!(seen(cx), (1, 1), "a press that travels moves the window");
        release(cx, 70.);
        assert_eq!(seen(cx), (1, 1), "and clicks nothing when let go");

        press_and_move(cx, 150., 170.);
        release(cx, 170.);
        assert_eq!(seen(cx), (1, 1), "a drag in the field selects its text");

        press_and_move(cx, 250., 270.);
        release(cx, 270.);
        assert_eq!(seen(cx), (1, 1), "the platform moves the window by the bare bar itself");

        press_and_move(cx, 50., 500.);
        assert_eq!(seen(cx), (1, 2), "a fast drag that has already left the bar counts");
    }
}
