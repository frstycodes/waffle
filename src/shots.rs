//! `--features shots`: WAFFLE_SHOT=<file.png> draws the window to that file after WAFFLE_SHOT_WAIT
//! seconds (default 3) and quits. It renders off screen, so it works with the display asleep or locked,
//! where a screen capture of the window has nothing to read.
//! WAFFLE_SHOT_HOVER=x,y moves a synthetic pointer there (window points) and WAFFLE_SHOT_TAB=n presses
//! Tab n times, both after the first draw, so hover reveals and focus rings show without a real pointer.
//! WAFFLE_SHOT_SCROLL=x,y,d scrolls what is at that point down by d points.
//! WAFFLE_SHOT_STEPS="down 40,50; wait 120; shot /tmp/held.png; up 40,50; wait 60; shot /tmp/after.png" plays a pointer
//! after those (`move`, `down`, `up`, `right` for a right press, then `wait` in ms, drawing all the while), so what moves can be caught mid-way.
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
        play(window, cx).await;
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

const FRAME: Duration = Duration::from_millis(8);

async fn play(window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::AsyncApp) {
    let Ok(steps) = std::env::var("WAFFLE_SHOT_STEPS") else { return };
    let (mut taken, mut held) = (Vec::new(), false);
    let began = std::time::Instant::now();
    for step in steps.split(';').map(str::trim) {
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        let at = rest.split_once(',').and_then(|(x, y)| Some(gpui_kit::point(gpui_kit::px(x.trim().parse().ok()?), gpui_kit::px(y.trim().parse().ok()?))));
        let button = gpui_kit::MouseButton::Left;
        let input = match (verb, at) {
            ("move", Some(position)) => Some(gpui_kit::PlatformInput::MouseMove(gpui_kit::MouseMoveEvent { position, pressed_button: held.then_some(button), ..Default::default() })),
            ("down", Some(position)) => Some(gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent { position, button, click_count: 1, ..Default::default() })),
            ("right", Some(position)) => Some(gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent { position, button: gpui_kit::MouseButton::Right, click_count: 1, ..Default::default() })),
            ("up", Some(position)) => Some(gpui_kit::PlatformInput::MouseUp(gpui_kit::MouseUpEvent { position, button, click_count: 1, ..Default::default() })),
            _ => None,
        };
        held = verb == "down" || (held && verb != "up");
        let until = std::time::Instant::now() + Duration::from_millis(if verb == "wait" { rest.parse().unwrap_or(0) } else { 0 });
        loop {
            let input = input.clone();
            let image = cx.update_window(window, |_, window, cx| {
                if let Some(input) = input {
                    window.dispatch_event(input, cx);
                }
                // lint-allow(full-refresh): a hidden window has no frame loop to notify its cached views, and this is the capture hook
                window.refresh();
                window.draw(cx).clear(cx);
                (verb == "shot").then(|| window.render_to_image())
            });
            if let Ok(Some(Ok(image))) = image {
                eprintln!("[shots] {rest} at {}ms", began.elapsed().as_millis());
                taken.push((rest.to_string(), image));
            }
            if std::time::Instant::now() >= until {
                break;
            }
            cx.background_executor().timer(FRAME).await;
        }
    }
    for (path, image) in taken {
        if let Err(e) = image.save(&path) {
            eprintln!("[shots] {path}: {e}");
        }
    }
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
    let scroll = std::env::var("WAFFLE_SHOT_SCROLL").ok();
    let parts: Vec<f32> = scroll.iter().flat_map(|v| v.split(',')).filter_map(|n| n.trim().parse().ok()).collect();
    if let [x, y, down] = parts[..] {
        let at = |x: f32, y: f32| gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y));
        let event = gpui_kit::ScrollEvent { position: at(x, y), delta: gpui_kit::ScrollDelta::Pixels(at(0., -down)), ..Default::default() };
        window.dispatch_event(gpui_kit::PlatformInput::Scroll(event), cx);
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
