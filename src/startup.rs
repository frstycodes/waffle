//! Opening the main window, and the timers that give memory back while the app is idle or in the background.

use crate::*;

pub(crate) mod deep_links;

// The main window's opening size and the smallest it can be resized to.
const WINDOW_WIDTH: f32 = 1280.;
const WINDOW_HEIGHT: f32 = 820.;
const MIN_WIDTH: f32 = 940.;
const MIN_HEIGHT: f32 = 520.;

// An update downloaded in the background last run goes in before anything signs in, then this run
// relaunches as the new build. A failed install opens Waffle as usual.
pub(crate) fn install_then_open(staged: updater::Staged, signed_in: bool, cx: &mut gpui_kit::App) {
    let splash = boot::splash::open(format!("Installing {}…", staged.version), cx);
    cx.spawn(async move |cx| {
        let splash = splash.await;
        match cx.background_spawn(async move { updater::install(&staged) }).await {
            // Opens the new build once this process is gone, so the two never overlap.
            Ok(()) => return cx.update(|cx| cx.restart()),
            Err(e) => eprintln!("[updater] install failed: {e}"),
        }
        if signed_in {
            return cx.update(|cx| open_main(splash, cx)).await;
        }
        // Signing in happens in the main window, so the splash steps aside, after the main
        // window exists: on Windows gpui quits when its last window closes, and closing the
        // splash first left none open for a moment, so signed-out starts quit at once.
        cx.update(|cx| open_main(None, cx)).await;
        if let Some(splash) = splash {
            splash.update(cx, |_, window, _| window.remove_window()).ok();
        }
    })
    // lint-allow(detached-task): runs once to install the update, then the app restarts or opens the window
    .detach();
}

// WAFFLE_QUIET=1 (debug builds) opens windows without taking the keyboard from the app in front, for
// capturing demo scenes while someone works, and leaves the login item to the Waffle that owns it.
pub(crate) fn quiet_launch() -> bool {
    cfg!(debug_assertions) && std::env::var_os("WAFFLE_QUIET").is_some()
}

// WAFFLE_WINDOW=940x520 (debug builds) opens at that size, to check a scene at the minimum width.
pub(crate) fn opening_size(default: (f32, f32)) -> gpui_kit::Size<gpui_kit::Pixels> {
    let asked = cfg!(debug_assertions).then(|| std::env::var("WAFFLE_WINDOW").ok()).flatten();
    let parsed = asked.as_deref().and_then(|v| v.split_once('x')).and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)));
    let (width, height) = parsed.unwrap_or(default);
    size(px(width), px(height))
}

// The splash while the main window loads behind it when `with_splash`, then the main window.
pub(crate) fn open_behind_splash(with_splash: bool, cx: &mut gpui_kit::App) {
    if !with_splash {
        return open_main(None, cx).detach(); // lint-allow(detached-task): ends once the window is open
    }
    let splash = boot::splash::open("Signing in…", cx);
    cx.spawn(async move |cx| {
        let splash = splash.await;
        cx.update(|cx| open_main(splash, cx)).await;
    })
    // lint-allow(detached-task): ends once the window is open
    .detach();
}

fn open_main(splash: Option<gpui_kit::WindowHandle<boot::splash::Splash>>, cx: &mut gpui_kit::App) -> gpui_kit::Task<()> {
    let (window_bounds, display_id) = window_place::main_opening(opening_size((WINDOW_WIDTH, WINDOW_HEIGHT)), (MIN_WIDTH, MIN_HEIGHT), cx);
    let options = WindowOptions {
        show: splash.is_none(),
        focus: splash.is_none() && !quiet_launch(),
        window_bounds: Some(window_bounds),
        display_id,
        window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
        titlebar: Some(TitlebarOptions { title: Some("Waffle".into()), appears_transparent: true, traffic_light_position: Some(layout::TRAFFIC_LIGHTS) }),
        window_background: material::window_background(),
        // Every drag area moves the window and zooms on double click itself; AppKit's own titlebar
        // handling covers only its 28pt strip and changed between macOS 26 and 27.
        app_owns_titlebar_drag: true,
        // A 60 fps stream is watched beside the game or document that has the focus.
        inactive_frame_interval: None,
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        palette::sync(window, cx);
        if quiet_launch() {
            material::show_behind(window);
        }
        #[cfg(target_os = "windows")]
        tray::install(window, cx);
        #[cfg(target_os = "macos")]
        keep_running_in_dock(window, cx);
        cx.new(|cx| shell::Shell::new(window, splash, cx))
    });
    cx.spawn(async move |cx| {
        let (window, _) = opened.await.expect("open window");
        cx.update(|cx| main_opened(window, cx));
    })
}

fn main_opened(window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::App) {
    if material::supported() {
        // gpui-component's root paints the theme background over the whole window, hiding the
        // backdrop; Root's own style is applied last, so it can clear that.
        window
            .downcast::<gpui_kit::base::Root>()
            .expect("kit root")
            .update(cx, |root, _, _| {
                use gpui_kit::{Refineable as _, prelude::*};
                root.style().refine(&gpui_kit::StyleRefinement::default().bg(gpui_kit::transparent_black()));
            })
            .expect("clear root background");
    }
    if autostart::take_minimized_start() {
        window.update(cx, |_, window, _| window.minimize_window()).ok();
    } else if !quiet_launch() {
        cx.activate(true);
    }
    background_watch(window, cx);
    idle_sweep(cx);
    deep_links::start(cx);
    #[cfg(feature = "shots")]
    crate::shots::schedule(window, cx);
}

// In view, images are only swept when a column redraws, so what was browsed before the window went
// still would stay decoded. Sweeps on a timer and hands freed heap pages back when it let go of any.
const IDLE_SWEEP: Duration = Duration::from_secs(15);

fn idle_sweep(cx: &mut gpui_kit::App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(IDLE_SWEEP).await;
            if !cx.update(images::sweep_all) {
                continue;
            }
            // After the deferred image drops have run and the GPU has let go of the textures.
            cx.background_executor().timer(Duration::from_millis(100)).await;
            cx.background_executor().spawn(async { memory::compact() }).await;
        }
    })
    // lint-allow(detached-task): an app-lifetime sweep owned by the process, not a view
    .detach();
}

// Background mode, unless a video is playing: minimized or closed to the tray, the app gives memory
// back at once (frees decoded images and their GPU textures, then pages everything out). Unfocused or
// fully covered, it waits `BACKGROUND_AFTER` first: fully covered it does the same, merely unfocused it
// only compacts its heaps, since paging out a window still in view would make the next click hitch.
const BACKGROUND_AFTER: Duration = Duration::from_secs(5);
// While a video plays in the background nothing announces it stopping, so check this often.
const VIDEO_CHECK: Duration = Duration::from_secs(5);

// Runs on presence changes rather than a timer (see presence::changes): redraws so GIFs stop or start
// (see gif.rs), and releases memory as above. While minimized or in the tray it only waits.
// Fully covered with no video playing, the window also stops drawing frames, as it does minimized:
// gpui has no way to know a window is covered on Windows (`Window::suspend_frames`).
fn background_watch(window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::App) {
    let mut changes = presence::changes();
    cx.spawn(async move |cx| {
        // When the app went to the background, and the presence state memory was last released in:
        // each new out-of-sight state (covered, then minimized) releases again.
        let (mut since, mut released_in, mut compacted): (Option<Instant>, Option<u64>, bool) = (None, None, false);
        let mut suspended = false;
        loop {
            let video = cx.update(|cx| video::is_playing(cx));
            let suspend = presence::out_of_sight() && !video;
            if suspend != std::mem::replace(&mut suspended, suspend) {
                cx.update_window(window, |_, window, _| window.suspend_frames(suspend)).ok();
            }
            let state = presence::generation();
            let mut wait = None;
            if !presence::background() {
                (since, released_in, compacted) = (None, None, false);
            } else if video {
                since = None;
                wait = Some(VIDEO_CHECK);
            } else {
                let at = *since.get_or_insert_with(Instant::now);
                let left = BACKGROUND_AFTER.saturating_sub(at.elapsed());
                if presence::out_of_sight() && (presence::hidden() || left.is_zero()) {
                    if released_in != Some(state) {
                        released_in = Some(state);
                        release_memory(cx).await;
                    }
                } else if !left.is_zero() {
                    wait = Some(left);
                } else if !std::mem::replace(&mut compacted, true) {
                    cx.background_executor().spawn(async { memory::compact() }).await;
                }
            }
            let changed = match wait {
                None => match changes.next().await {
                    Some(()) => true,
                    None => return,
                },
                Some(wait) => {
                    let timer = cx.background_executor().timer(wait);
                    futures::select_biased! {
                        change = changes.next() => match change {
                            Some(()) => true,
                            None => return,
                        },
                        _ = futures::FutureExt::fuse(timer) => false,
                    }
                }
            };
            // Redraw so GIFs stop or start, but not for going out of sight: that would reload what was just freed.
            if changed && !presence::out_of_sight() {
                cx.update(|cx| cx.refresh_windows());
            }
        }
    })
    // lint-allow(detached-task): an app-lifetime watcher owned by the process; it returns when the presence channel closes
    .detach();
}

// Frees decoded images (RAM and GPU), lets GIF players notice and drop their frames, then pages the
// rest out. Downloaded image files stay cached; paging takes them out of RAM too.
async fn release_memory(cx: &mut gpui_kit::AsyncApp) {
    memory::log_step("background: before");
    cx.update(release_caches);
    cx.background_executor().timer(Duration::from_millis(100)).await;
    memory::log_step("background: caches released");
    cx.background_executor()
        .spawn(async {
            let before = memory::process().map_or(0, |p| p.private_working_set);
            memory::trim();
            let after = memory::process().map_or(0, |p| p.private_working_set);
            if std::env::var_os("WAFFLE_MEMORY").is_some() {
                eprintln!("background: gave back memory, {} MB -> {} MB", before >> 20, after >> 20);
            }
        })
        .await;
}

// The longest a window shown again keeps its old frame up while the new one's images decode.
#[cfg(target_os = "macos")]
const SHOW_WAIT: Duration = Duration::from_millis(300);
// Longer than any stay out of sight; showing the window lifts it.
#[cfg(target_os = "macos")]
const HIDDEN_HOLD: Duration = Duration::from_secs(365 * 24 * 60 * 60);
// How often the hold checks whether those images have landed: about a frame.
#[cfg(target_os = "macos")]
const SHOW_POLL: Duration = Duration::from_millis(8);

// Shown again after its images were freed: the old frame stays on screen until the new one has its
// images (decoded again from disk), at most `SHOW_WAIT`, instead of flashing them in.
#[cfg(target_os = "macos")]
fn show_without_flash(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let deadline = std::time::Instant::now() + SHOW_WAIT;
    window.hold_presents(Some(deadline));
    // Drawn empty while hidden, every animation lost its state: what was open shows finished, not entering.
    window.finish_new_animations(true);
    window.refresh();
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let mut loading = None;
        while std::time::Instant::now() < deadline && loading != Some(0) {
            cx.background_executor().timer(SHOW_POLL).await;
            loading = cx.update(images::loading);
            if loading.is_some() {
                cx.update_window(handle, |_, window, _| window.finish_new_animations(false)).ok();
            }
        }
        cx.update_window(handle, |_, window, _| {
            window.finish_new_animations(false);
            window.hold_presents(None);
        })
        .ok();
    })
    // lint-allow(detached-task): polls for at most SHOW_WAIT, then ends
    .detach();
}

// Decoded images and their GPU textures, and the downloaded files kept in memory; GIF players see them
// go and drop their frames, and a paused video goes back to its poster. Whatever is on screen reads its file
// from disk and decodes again when next drawn.
fn release_caches(cx: &mut gpui_kit::App) {
    images::clear_all(cx);
    downloads::forget_memory();
    video::unload_paused(cx);
}

// A hidden window draws no frames, so the last one (its element tree, every view's cached paint and
// two frames of text layouts) stays in memory. Out of sight the shell draws nothing, so drawing it
// twice, without presenting, replaces both. Showing the window again redraws from scratch.
#[cfg(target_os = "macos")]
fn drop_last_frame(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    if !presence::out_of_sight() {
        return;
    }
    // The empty frames must never be presented: a display tick while hidden would put them on screen,
    // and the window would come back blank. `show_without_flash` lifts this.
    window.hold_presents(Some(std::time::Instant::now() + HIDDEN_HOLD));
    for _ in 0..2 {
        window.draw(cx).clear(cx);
    }
}

// macOS: closing the window hides Waffle and keeps it signed in; the Dock icon or ⌘Tab brings it
// back and ⌘Q quits. Minimized, hidden or fully covered, it frees its caches and hands freed heap
// pages back (there is no working set to empty, the system compresses idle pages itself), unless a
// video is playing. Shown again, it redraws from scratch: the cached app view still points at the
// freed images' atlas tiles.
#[cfg(target_os = "macos")]
fn keep_running_in_dock(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    window.on_window_should_close(cx, |_, cx| {
        cx.hide();
        false
    });
    let released = std::rc::Rc::new(std::cell::Cell::new(false));
    window
        .observe_window_visibility(move |visibility, window, cx| {
            presence::set_out_of_sight(!visibility.is_visible());
            if visibility.is_visible() {
                if released.replace(false) {
                    show_without_flash(window, cx);
                }
                return;
            }
            if video::is_playing(cx) || released.replace(true) {
                return;
            }
            memory::log_step("hide: before");
            release_caches(cx);
            let handle = window.window_handle();
            cx.spawn(async move |cx| {
                // After the deferred image drops have run and the GPU has let go of the textures.
                cx.background_executor().timer(Duration::from_millis(100)).await;
                memory::log_step("hide: caches released");
                cx.update_window(handle, |_, window, cx| drop_last_frame(window, cx)).ok();
                memory::log_step("hide: last frame dropped");
                cx.background_executor().spawn(async { memory::compact() }).await;
                memory::log_step("hide: compacted");
                cx.background_executor().timer(Duration::from_secs(5)).await;
                memory::log_step("hide: settled");
                #[cfg(feature = "dhat-heap")]
                memory::finish_heap_profile();
            })
            // lint-allow(detached-task): one 100ms wait then a compaction, then the task ends
            .detach();
        })
        // lint-allow(detached-task): the Dock observer lives as long as the window and ends with it
        .detach();
}

