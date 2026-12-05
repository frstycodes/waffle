// The in-game overlay over a pretend game: in Lounge with Hades II detected, locked or opened, and with a
// message toast or an incoming DM call.
use super::*;

pub(super) const OVERLAY_SCENES: &[&str] = &["game-overlay", "game-overlay-open", "game-overlay-toasts"];

pub(super) fn demo_overlay_scene(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    demo_call(waffle);
    demo_games(waffle, cx);
    waffle.update_prefs(cx, |p| p.game_overlay.pin_chat = scene == "game-overlay-toasts");
    if scene == "game-overlay-toasts" {
        waffle.ringing_in = waffle.dms.first().map(|d| d.id.clone());
    }
    // The overlay window opens after this frame; opening it waits a beat more.
    let (open, toast) = (scene == "game-overlay-open", scene == "game-overlay-toasts");
    cx.spawn_in(window, async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
        this.update(cx, |this, cx| {
            if open {
                this.toggle_game_overlay(cx);
            }
            if let Some(message) = toast.then(|| this.feeds.get("general").and_then(|f| f.messages.last().cloned())).flatten() {
                this.overlay_message(&message, cx);
            }
        })
        .ok();
    })
    .detach(); // lint-allow(detached-task): one-shot fixture step; ends after one timer and update, or when the view is gone
}
