// The call stage in a window of its own, as Discord's Pop Out: the same stage, header and control bar, and the
// menus they open; the main window shows where the call went and the way back. Closing the window pops it back in.
use gpui_kit::{Entity, Render, Subscription, WeakEntity, WindowOptions, image_cache};

use super::*;
use crate::{images::Images, ui};

// The popped-out window opens at 16:9.
const POPOUT_SIZE: (f32, f32) = (1280., 720.);
// Room for the control bar and one menu.
const POPOUT_MIN: (f32, f32) = (480., 320.);

impl Waffle {
    // Pops the stage out into its own window, or back into the main one. The window opens and closes after the
    // click that asked for it: opening draws its first frame at once, and that frame renders the stage, which
    // can't happen while this click still holds the app.
    pub(crate) fn toggle_call_popout(&mut self, cx: &mut Context<Self>) {
        if self.stage_ui.popout.is_some() {
            return self.close_call_popout(cx);
        }
        let Some(title) = self.call.as_ref().map(|c| c.channel.name.clone()) else { return };
        let waffle = cx.entity();
        cx.defer(move |cx| {
            let place = waffle.read(cx).prefs.call_window_place.clone();
            let (window_bounds, display_id) = crate::window_place::opening(place.as_ref(), gpui_kit::size(px(POPOUT_SIZE.0), px(POPOUT_SIZE.1)), POPOUT_MIN, cx);
            let options = WindowOptions {
                window_bounds: Some(window_bounds),
                display_id,
                titlebar: Some(gpui_kit::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
                window_min_size: Some(gpui_kit::size(px(POPOUT_MIN.0), px(POPOUT_MIN.1))),
                focus: true,
                // Video keeps its frame rate while another app is in front.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let view_waffle = waffle.clone();
            let opened = cx.open_window(options, move |window, cx| {
                let back = view_waffle.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    let place = crate::window_place::of(window, cx);
                    _ = back.update(cx, |this, cx| {
                        this.prefs.call_window_place = Some(place);
                        this.prefs.save();
                        this.stage_ui.popout = None;
                        this.call_fullscreen = false;
                        this.rehome_game(cx);
                        this.redraw(Column::Main, cx);
                    });
                    true
                });
                cx.new(|cx| CallPopout { waffle: view_waffle.downgrade(), images: crate::images::new_cache(cx), _changes: redraw_with(&view_waffle, cx) })
            });
            cx.spawn(async move |cx| {
                let Ok(handle) = opened.await else { return };
                waffle.update(cx, |this, cx| {
                    this.stage_ui.popout_on_top = false;
                    this.stage_ui.popout = Some(handle.into());
                    // The call can have ended while its window opened.
                    if this.call.is_none() {
                        this.close_call_popout(cx);
                    }
                    this.rehome_game(cx);
                    this.redraw(Column::Main, cx);
                });
            })
            // lint-allow(detached-task): ends once the window is open
            .detach();
        });
    }

    // Whether the popped-out stage's window is the one in front: it draws the menus then, the main window otherwise.
    pub(crate) fn call_popout_active(&self, cx: &mut App) -> bool {
        self.stage_ui.popout.is_some_and(|handle| handle.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false))
    }

    // Whether `window` is the popped-out stage's, which has no rail or channel list beside the stage.
    pub(crate) fn is_call_popout(&self, window: &Window) -> bool {
        self.stage_ui.popout == Some(window.window_handle())
    }

    // Redraws the popped-out window alone, for stage state it draws (a hover, the chrome's fade).
    pub(crate) fn redraw_call_popout(&self, cx: &mut App) {
        if let Some(handle) = self.stage_ui.popout {
            _ = handle.update(cx, |view, _, cx| cx.notify(view.entity_id()));
        }
    }

    // Keeps the popped-out stage above other apps, or lets it go behind them.
    pub(super) fn toggle_popout_on_top(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.stage_ui.popout_on_top = !self.stage_ui.popout_on_top;
        crate::window_level::set_on_top(window, self.stage_ui.popout_on_top);
        self.redraw_popout_soon(cx);
    }

    // The same as `redraw_call_popout`, from a click in that window, which is busy until the click is done.
    fn redraw_popout_soon(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.stage_ui.popout else { return };
        cx.defer(move |cx| _ = handle.update(cx, |view, _, cx| cx.notify(view.entity_id())));
    }

    // Closes the popped-out window (Pop In, or the call ending), after whatever click or event asked for it: the
    // window may be the one handling it.
    pub(crate) fn close_call_popout(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.stage_ui.popout.take() else { return };
        // Full screen belonged to the window that goes.
        self.call_fullscreen = false;
        // Before its window goes.
        self.rehome_game(cx);
        let waffle = cx.weak_entity();
        cx.defer(move |cx| {
            let place = handle.update(cx, |_, window, cx| {
                window.remove_window();
                crate::window_place::of(window, cx)
            });
            _ = waffle.update(cx, |this, _| {
                this.prefs.call_window_place = place.ok().or(this.prefs.call_window_place.take());
                this.prefs.save();
            });
        });
        self.redraw(Column::Main, cx);
    }

    // What the popped-out window draws: the stage and its chat, and over them the menus and call popovers while it's in front.
    fn render_popped_call(&mut self, in_front: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // The main window decides this too, but not while it's minimized.
        self.sync_activity_frame(cx);
        let stage = self.call_and_chat(window, cx);
        let layer: Vec<AnyElement> = match in_front {
            true => self.render_call_overlays(window, cx).into_iter().chain(self.render_menu(window, cx)).collect(),
            false => Vec::new(),
        };
        div().relative().size_full().bg(stage::bg()).children(stage).children(layer).into_any_element()
    }

    // The main window's stage while the call is out: where it went, and Pop In.
    pub(super) fn popped_out_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let pop_in = ui::Button::new("call-pop-in").scope(ui::ButtonScope::Stage).icon(Glyph::Open).child("Pop In").on_click(cx.listener(|this, _, _, cx| this.toggle_call_popout(cx)));
        ui::col()
            .id("call-popped-out")
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(stage::bg())
            .text_center()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(stage::strong()).child("Your call is popped out"))
            .child(div().text_size(ui::TEXT_SM).text_color(stage::muted()).child("It's playing in its own window."))
            .child(pop_in)
            .into_any_element()
    }
}

// The popped-out window's view. It redraws whenever the app does, so it never shows older state than the stage
// would in the main window.
struct CallPopout {
    waffle: WeakEntity<Waffle>,
    images: Entity<Images>,
    _changes: Subscription,
}

impl Render for CallPopout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CallPopout");
        self.images.update(cx, |images, cx| images.next_frame(cx));
        let in_front = window.is_window_active();
        let content = self.waffle.upgrade().map_or_else(|| div().into_any_element(), |waffle| waffle.query(cx, |waffle, cx| waffle.render_popped_call(in_front, window, cx)));
        image_cache(self.images.clone()).size_full().child(content)
    }
}

// Redraws the view `cx` builds whenever `source` notifies.
pub(super) fn redraw_with<V: 'static, S: 'static>(source: &Entity<S>, cx: &mut Context<V>) -> Subscription {
    cx.observe(source, |_, _, cx| cx.notify())
}
