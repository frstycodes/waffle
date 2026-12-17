// The call stage in a window of its own, as Discord's Pop Out: the same stage, header and control bar, and the
// menus they open; the main window shows where the call went and the way back. Closing the window pops it back in.
use gpui_kit::{Entity, Render, Subscription, WeakEntity, WindowBounds, WindowOptions, image_cache};

use super::*;
use crate::{images::Images, ui};

// The popped-out window opens at 16:9.
const POPOUT_SIZE: (f32, f32) = (1280., 720.);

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
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::centered(None, gpui_kit::size(px(POPOUT_SIZE.0), px(POPOUT_SIZE.1)), cx))),
                titlebar: Some(gpui_kit::TitlebarOptions { title: Some(title.into()), ..Default::default() }),
                focus: true,
                // Video keeps its frame rate while another app is in front.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                let back = waffle.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    _ = back.update(cx, |this, cx| {
                        this.stage_ui.popout = None;
                        this.redraw(Column::Main, cx);
                    });
                    true
                });
                cx.new(|cx| CallPopout { waffle: waffle.downgrade(), images: crate::images::new_cache(cx), _changes: redraw_with(&waffle, cx) })
            });
            if let Ok(handle) = opened {
                waffle.update(cx, |this, cx| {
                    this.stage_ui.popout = Some(handle.into());
                    this.redraw(Column::Main, cx);
                });
            }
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

    // Closes the popped-out window (Pop In, or the call ending), after whatever click or event asked for it: the
    // window may be the one handling it.
    pub(crate) fn close_call_popout(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.stage_ui.popout.take() else { return };
        cx.defer(move |cx| {
            _ = handle.update(cx, |_, window, _| window.remove_window());
        });
        self.redraw(Column::Main, cx);
    }

    // What the popped-out window draws: the stage and its chat, and over them the menus and call popovers while it's in front.
    fn render_popped_call(&mut self, in_front: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
