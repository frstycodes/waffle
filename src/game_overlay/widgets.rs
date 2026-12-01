// The overlay open: the game dimmed, the toolbar at the top, and the voice and chat widgets as the app's own
// surfaces. Drag a widget's header to move it, its corner to resize it; where you leave it is kept.
use gpui_kit::{
    AnyElement, App, Context, Div, Focusable, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
    component::{Icon, input::Input},
    div, prelude::*, px,
};

use super::{Drag, GameOverlay, Line, Widget};
use crate::ui::prelude::*;

// How much the game dims while the overlay is open.
const DIM: f32 = 0.32;
const VOICE_WIDTH: f32 = 260.;
const CHAT_WIDTH: f32 = 340.;
const CHAT_HEIGHT: f32 = 320.;
// Room the toolbar takes at the top, and the widgets' inset from the window's edges.
const TOOLBAR_ROOM: f32 = 64.;
const EDGE: f32 = 16.;
// The smallest a widget can be pulled to.
const MIN_WIDTH: f32 = 220.;
const MIN_HEIGHT: f32 = 160.;
// The resize grip in a widget's bottom-right corner.
const GRIP: f32 = 16.;

impl GameOverlay {
    pub(super) fn open_layers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let backdrop = div()
            .id("overlay-backdrop")
            .absolute()
            .inset_0()
            .bg(palette::media_scrim().opacity(DIM))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.set_open(false, window, cx)))
            .into_any_element();
        let voice = self.show_voice.then(|| self.voice_widget(window, cx));
        let chat = self.show_chat.then(|| self.chat_widget(window, cx));
        [backdrop].into_iter().chain(voice).chain(chat).chain([self.toolbar(cx)]).collect()
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let game = self.snap.game.clone().unwrap_or_else(|| "Game".into());
        let voice = ui::Button::new("overlay-voice")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::VolumeHigh)
            .toggled(self.show_voice)
            .tooltip_text("Voice")
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_voice = !this.show_voice;
                cx.notify();
            }));
        let chat = ui::Button::new("overlay-chat")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::ChatRound)
            .toggled(self.show_chat)
            .tooltip_text("Text chat")
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_chat = !this.show_chat;
                cx.notify();
            }));
        let settings = ui::Button::new("overlay-settings")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::Settings)
            .tooltip_text("Overlay settings")
            .on_click(cx.listener(|this, _, window, cx| {
                this.set_open(false, window, cx);
                this.with_waffle(cx, |w, cx| w.open_overlay_settings(cx));
            }));
        let close = ui::Button::new("overlay-close")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::X)
            .tooltip_text("Close overlay")
            .on_click(cx.listener(|this, _, window, cx| this.set_open(false, window, cx)));
        let keys = (!self.snap.keys.is_empty()).then(|| ui::Kbd::new(self.snap.keys.clone()));
        let bar = ui::toolbar("overlay-toolbar", cx)
            .child(ui::line(game).px_2().max_w(px(VOICE_WIDTH)).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
            .child(ui::Separator::new().orientation(ui::Orientation::Vertical))
            .child(voice)
            .child(chat)
            .child(settings)
            .child(ui::Separator::new().orientation(ui::Orientation::Vertical))
            .children(keys)
            .child(close);
        ui::row().absolute().top_3().left_0().right_0().justify_center().child(bar).into_any_element()
    }

    fn voice_widget(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(voice) = self.snap.voice.as_ref() else {
            let header = header_text("Voice", None, cx);
            let body = ui::col().p_4().text_color(palette::muted(cx)).child("Join a voice channel to see who's here.").into_any_element();
            return self.widget(Widget::Voice, header.into_any_element(), body, None, window, cx);
        };
        let header = header_text(voice.channel.clone(), voice.place.clone(), cx);
        let header = ui::row().flex_1().min_w_0().gap_1().child(header).child(self.pin(Widget::Voice, self.snap.prefs.pin_voice, cx)).into_any_element();
        // lint-allow(unvirtualized-list): a voice channel's people, a few dozen at most
        let rows = voice.members.iter().map(|m| {
            let ring = m.talking.then(|| ui::speaking_ring(ui::AVATAR_LG, palette::status_in(crate::discord::Status::Online, cx)));
            let face = div().relative().flex_none().size(px(ui::AVATAR_LG)).child(ui::Avatar::new(m.avatar.clone(), ui::AVATAR_LG)).children(ring);
            let mark = match (m.ears_off, m.mic_off) {
                (true, _) => Some(Glyph::HeadphonesOff),
                (false, true) => Some(Glyph::MicOffFill),
                _ => None,
            };
            ui::row()
                .gap_2()
                .h_10()
                .px_2()
                .child(face)
                .child(ui::line(m.name.clone()).flex_1().text_color(palette::strong(cx)))
                .children(mark.map(|g| Icon::new(g).size(ui::ICON_MD).text_color(palette::danger_ink(cx))))
        });
        let list = ui::col().id("overlay-voice-list").p_1p5().gap_0p5().children(rows);
        let body = ui::ScrollArea::new(list, &self.voice_scroll).into_any_element();
        let (muted, deafened) = (voice.muted, voice.deafened);
        let mute = ui::Button::new("overlay-mute")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(if muted { Glyph::MicOff } else { Glyph::Mic })
            .toggled(muted)
            .tooltip_text(if muted { "Unmute" } else { "Mute" })
            .on_click(cx.listener(|this, _, _, cx| this.with_waffle(cx, |w, cx| w.toggle_mute(cx))));
        let deafen = ui::Button::new("overlay-deafen")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(if deafened { Glyph::HeadphonesOff } else { Glyph::Headphones })
            .toggled(deafened)
            .tooltip_text(if deafened { "Undeafen" } else { "Deafen" })
            .on_click(cx.listener(|this, _, _, cx| this.with_waffle(cx, |w, cx| w.toggle_deafen(cx))));
        let leave = ui::Button::new("overlay-leave")
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Icon)
            .icon(Glyph::CallEnd)
            .tooltip_text("Disconnect")
            .text_color(palette::danger_ink(cx))
            .on_click(cx.listener(|this, _, _, cx| this.with_waffle(cx, |w, cx| w.leave_voice(cx))));
        let footer = ui::row().w_full().gap_1().child(mute).child(deafen).child(div().flex_1()).child(leave).into_any_element();
        self.widget(Widget::Voice, header, body, Some(footer), window, cx)
    }

    fn chat_widget(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(voice) = self.snap.voice.as_ref() else {
            let header = header_text("Text chat", None, cx);
            let body = ui::col().p_4().text_color(palette::muted(cx)).child("Join a voice channel to chat in it.").into_any_element();
            return self.widget(Widget::Chat, header.into_any_element(), body, None, window, cx);
        };
        let header = header_text(format!("#{}", voice.channel), voice.place.clone(), cx);
        let header = ui::row().flex_1().min_w_0().gap_1().child(header).child(self.pin(Widget::Chat, self.snap.prefs.pin_chat, cx)).into_any_element();
        // GAP: no scrollback; the newest lines sit at the foot and older ones clip off the top.
        let body = match self.snap.chat.is_empty() {
            true => ui::col().p_4().text_color(palette::muted(cx)).child("Messages in this call's chat show up here.").into_any_element(),
            // lint-allow(unvirtualized-list): the call chat's last lines, CHAT_LINES (30) at most
            false => ui::col().size_full().justify_end().overflow_hidden().p_1p5().gap_0p5().children(self.snap.chat.iter().map(|l| chat_line(l, cx))).into_any_element(),
        };
        let focus = self.input.read(cx).focus_handle(cx);
        let field = ui::Input::new("overlay-chat-field", Input::new(&self.input).appearance(false), &focus);
        let footer = div().w_full().child(field).into_any_element();
        self.widget(Widget::Chat, header, body, Some(footer), window, cx)
    }

    fn pin(&self, widget: Widget, pinned: bool, cx: &mut Context<Self>) -> AnyElement {
        ui::Button::new(SharedString::from(format!("overlay-pin-{widget:?}")))
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::IconSm)
            .icon(if pinned { Glyph::Pin } else { Glyph::PinSlash })
            .toggled(pinned)
            .tooltip_text(if pinned { "Unpin: hide while playing" } else { "Pin: keep while playing" })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.with_waffle(cx, |w, cx| {
                    w.update_prefs(cx, |p| match widget {
                        Widget::Voice => p.game_overlay.pin_voice = !pinned,
                        Widget::Chat => p.game_overlay.pin_chat = !pinned,
                    })
                })
            }))
            .into_any_element()
    }

    // A widget's card at its rect: the header drags it, the corner grip resizes it.
    fn widget(&self, widget: Widget, header: AnyElement, body: AnyElement, footer: Option<AnyElement>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let [x, y, w, h] = self.rect(widget, window);
        let head = ui::row()
            .id(SharedString::from(format!("overlay-head-{widget:?}")))
            .h_11()
            .pl_3()
            .pr_1p5()
            .gap_1()
            .cursor_grab()
            .child(header)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.start_drag(widget, false, e, window, cx)));
        let grip = div()
            .id(SharedString::from(format!("overlay-grip-{widget:?}")))
            .absolute()
            .right_0()
            .bottom_0()
            .size(px(GRIP))
            .cursor_nwse_resize()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.start_drag(widget, true, e, window, cx)));
        ui::PopoverContent::new(cx)
            .id(SharedString::from(format!("overlay-widget-{widget:?}")))
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .when(h > 0., |d| d.h(px(h)))
            .max_h(window.viewport_size().height - px(TOOLBAR_ROOM + EDGE))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(head)
            .child(div().flex_1().min_h_0().child(body))
            .children(footer.map(|f| ui::row().p_1p5().child(f)))
            .child(grip)
            .into_any_element()
    }

    // Where a widget sits: while dragged, the live rect; then where you left it; else its default corner.
    // A height of 0 sizes it to its content.
    fn rect(&self, widget: Widget, window: &Window) -> [f32; 4] {
        if let Some((_, rect)) = self.live.filter(|(w, _)| *w == widget) {
            return rect;
        }
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let stored = match widget {
            Widget::Voice => self.snap.prefs.voice_at,
            Widget::Chat => self.snap.prefs.chat_at,
        };
        let rect = stored.unwrap_or(match widget {
            Widget::Voice => [EDGE, TOOLBAR_ROOM, VOICE_WIDTH, 0.],
            Widget::Chat => [vw - CHAT_WIDTH - EDGE, vh - CHAT_HEIGHT - EDGE, CHAT_WIDTH, CHAT_HEIGHT],
        });
        clamp(rect, vw, vh)
    }

    fn start_drag(&mut self, widget: Widget, resize: bool, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mut start = self.rect(widget, window);
        // A content-sized widget starts its resize from the smallest height.
        if resize && start[3] == 0. {
            start[3] = MIN_HEIGHT;
        }
        self.drag = Some(Drag { widget, resize, from: event.position, start });
        cx.stop_propagation();
    }

    pub(super) fn on_drag_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        let view = window.viewport_size();
        let (dx, dy) = (f32::from(event.position.x - drag.from.x), f32::from(event.position.y - drag.from.y));
        let [x, y, w, h] = drag.start;
        let next = match drag.resize {
            true => [x, y, (w + dx).max(MIN_WIDTH), (h + dy).max(MIN_HEIGHT)],
            false => [x + dx, y + dy, w, h],
        };
        let next = clamp(next, f32::from(view.width), f32::from(view.height));
        if self.live == Some((drag.widget, next)) {
            return;
        }
        self.live = Some((drag.widget, next));
        cx.notify();
    }

    pub(super) fn on_drag_end(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        let Some((widget, rect)) = self.live.take().filter(|(w, _)| *w == drag.widget) else { return };
        self.with_waffle(cx, |w, cx| {
            w.update_prefs(cx, |p| match widget {
                Widget::Voice => p.game_overlay.voice_at = Some(rect),
                Widget::Chat => p.game_overlay.chat_at = Some(rect),
            })
        });
    }
}

// Keeps a widget inside the window, clear of the toolbar.
fn clamp([x, y, w, h]: [f32; 4], vw: f32, vh: f32) -> [f32; 4] {
    let w = w.min(vw - 2. * EDGE);
    let x = x.clamp(EDGE, (vw - w - EDGE).max(EDGE));
    let y = y.clamp(TOOLBAR_ROOM, (vh - h.max(MIN_HEIGHT) - EDGE).max(TOOLBAR_ROOM));
    [x, y, w, h]
}

fn header_text(title: impl Into<SharedString>, detail: Option<SharedString>, cx: &App) -> Div {
    ui::col()
        .flex_1()
        .min_w_0()
        .child(ui::line(title.into()).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx)))
        .children(detail.map(|d| ui::line(d).text_size(ui::TEXT_XS).text_color(palette::muted(cx))))
}

fn chat_line(line: &Line, cx: &App) -> AnyElement {
    ui::row()
        .items_start()
        .gap_2()
        .px_2()
        .py_1()
        .child(ui::Avatar::new(line.avatar.clone(), ui::AVATAR_MD).flex_none())
        .child(ui::col().flex_1().min_w_0().child(ui::line(line.author.clone()).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx))).child(div().text_color(palette::text(cx)).child(line.text.clone())))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_stay_inside_the_window_and_under_the_toolbar() {
        assert_eq!(clamp([-50., 0., 260., 0.], 1280., 720.), [EDGE, TOOLBAR_ROOM, 260., 0.]);
        assert_eq!(clamp([5000., 5000., 340., 320.], 1280., 720.), [1280. - 340. - EDGE, 720. - 320. - EDGE, 340., 320.]);
        assert_eq!(clamp([0., 0., 4000., 320.], 1280., 720.)[2], 1280. - 2. * EDGE);
    }
}
