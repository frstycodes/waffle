//! `--features shots`: WAFFLE_SHOT=<file.png> draws the window to that file after WAFFLE_SHOT_WAIT
//! seconds (default 3) and quits. It renders off screen, so it works with the display asleep or locked,
//! where a screen capture of the window has nothing to read.
//! WAFFLE_SHOT_HOVER=x,y moves a synthetic pointer there (window points) and WAFFLE_SHOT_TAB=n presses
//! Tab n times, both after the first draw, so hover reveals and focus rings show without a real pointer.
//! WAFFLE_SHOT_OTHER=1 draws the scene's other window instead of the main one.

use std::time::Duration;

use gpui_kit::AppContext as _;

const DEFAULT_WAIT_SECS: f32 = 3.;
const SETTLE_DRAWS: usize = 4;
const SETTLE_GAP: Duration = Duration::from_millis(350);

pub(crate) fn schedule(window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::App) {
    let Ok(path) = std::env::var("WAFFLE_SHOT") else { return };
    let wait = std::env::var("WAFFLE_SHOT_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_WAIT_SECS);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs_f32(wait)).await;
        // A scene's other window (the game overlay, a popped-out call) instead of the main one.
        let other = std::env::var_os("WAFFLE_SHOT_OTHER").and_then(|_| cx.update(|cx| cx.windows().into_iter().rfind(|w| *w != window)));
        let window = other.unwrap_or(window);
        // A hidden window gets no frames, so an entrance animation would be caught at its first one:
        // draw a few times first, far enough apart for the longest entrance to finish.
        for draw in 0..SETTLE_DRAWS {
            cx.update_window(window, |_, window, cx| {
                // lint-allow(full-refresh): a hidden window has no frame loop to notify its cached views, and this is the capture hook
                window.refresh();
                window.draw(cx).clear(cx);
                // Input hit-tests the last frame's hitboxes, so it waits for the first draw.
                if draw == 0 {
                    synthetic_input(window, cx);
                }
            })
            .ok();
            cx.background_executor().timer(SETTLE_GAP).await;
        }
        let image = cx.update_window(window, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image()
        });
        match image {
            Ok(Ok(image)) => {
                if let Err(e) = image.save(&path) {
                    eprintln!("[shots] {path}: {e}");
                }
            }
            Ok(Err(e)) => eprintln!("[shots] render failed: {e}"),
            Err(e) => eprintln!("[shots] window gone: {e}"),
        }
        cx.update(|cx| cx.quit());
    })
    // lint-allow(detached-task): runs once, then quits the app
    .detach();
}

fn synthetic_input(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let hover = std::env::var("WAFFLE_SHOT_HOVER").ok();
    if let Some((x, y)) = hover.as_deref().and_then(|v| v.split_once(',')) {
        if let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>()) {
            let position = gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y));
            window.dispatch_event(
                gpui_kit::PlatformInput::MouseMove(gpui_kit::MouseMoveEvent { position, ..Default::default() }),
                cx,
            );
        }
    }
    let tabs = std::env::var("WAFFLE_SHOT_TAB").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    for _ in 0..tabs {
        let Ok(keystroke) = gpui_kit::Keystroke::parse("tab") else { return };
        let event = gpui_kit::KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
        // gpui's Tab binding needs a focused element to dispatch from, so with nothing focused the press
        // only marks input as keyboard; the first stop is taken directly, as the platform would.
        if window.focused(cx).is_none() {
            window.focus_next(cx);
        }
        window.dispatch_event(gpui_kit::PlatformInput::KeyDown(event), cx);
    }
}
