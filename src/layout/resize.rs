// The grips on a column's edge that resize it, and the light they cast: on the frame beside them where there is
// one (ui::SidebarInset bends it round its corner), else as a bare line on the grip.
use gpui_kit::{Context, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Window, div, point, prelude::*, px};

use super::{CHANNELS_RANGE, SETTINGS_RANGE};
use crate::{Drag, Edge, Waffle, part::Column, ui};

impl Waffle {
    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if drag.edge == Edge::CallChat {
            self.prefs.save();
        }
        ui::EdgeLight::release(cx);
        cx.notify(); // lint-allow(global-notify): the root's layout sizes every column, so a finished drag redraws them all
    }

    pub(super) fn on_drag_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        let (edge, start_x, start_width) = (drag.edge, drag.start_x, drag.start_width);
        let dx = f32::from(event.position.x) - start_x;
        match edge {
            Edge::Channels if self.spotify.open => self.resize_library(start_width + dx),
            Edge::Channels => self.channels_width = (start_width + dx).clamp(CHANNELS_RANGE.0, CHANNELS_RANGE.1),
            // The member list grows leftward.
            Edge::Panel => self.resize_panel(start_width - dx, window),
            Edge::Settings => self.settings_width = (start_width + dx).clamp(SETTINGS_RANGE.0, SETTINGS_RANGE.1),
            Edge::CallChat => self.prefs.call_chat_width = crate::call::chat_width(start_width - dx, f32::from(window.viewport_size().width)),
        }
        // The light stays on the edge, which stops at the column's bounds while the pointer runs on.
        let grown = self.edge_width(edge, window) - start_width;
        let x = if grows_left(edge) { start_x - grown } else { start_x + grown };
        ui::EdgeLight::set(Some(ui::EdgeLight { at: point(px(x), event.position.y), phase: ui::Glow::Drag }), cx);
        cx.notify(); // lint-allow(global-notify): a dragged edge resizes columns the root's layout sizes, so all of them redraw
    }

    /// An 8px grab strip over a column's edge (.panel-grip). Resting on it lights the edge dimly, holding it lights
    /// it fully, peaking at the pointer; dragging it resizes the column.
    pub(crate) fn resize_handle(&self, edge: Edge, cx: &mut Context<Self>) -> impl IntoElement {
        let line = (!self.edge_has_frame(edge)).then(|| div().absolute().top_0().bottom_0().left_1().w_1().children(ui::EdgeLight::line(cx)));
        ui::row()
            .id(match edge {
                Edge::Channels => "resize-channels",
                Edge::Panel => "resize-panel",
                Edge::Settings => "resize-settings",
                Edge::CallChat => "resize-call-chat",
            })
            .absolute()
            .top_0()
            .bottom_0()
            .w_2()
            .when(!grows_left(edge), |h| h.right_neg_1())
            .when(grows_left(edge), |h| h.left_neg_1())
            .cursor_col_resize()
            .children(line)
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if this.drag.is_some() {
                    return;
                }
                match hovered {
                    true => this.light_edge(edge, window.mouse_position(), ui::Glow::Hover, cx),
                    false => {
                        ui::EdgeLight::release(cx);
                        this.relight(edge, cx);
                    }
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if this.drag.is_none() {
                    this.light_edge(edge, event.position, ui::Glow::Hover, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let start_width = this.edge_width(edge, window);
                    this.drag = Some(Drag { edge, start_x: f32::from(event.position.x), start_width });
                    ui::EdgeLight::set(Some(ui::EdgeLight { at: event.position, phase: ui::Glow::Drag }), cx);
                    cx.stop_propagation();
                    cx.notify(); // lint-allow(global-notify): a dragged edge resizes columns the root's layout sizes, so all of them redraw
                }),
            )
    }

    fn light_edge(&mut self, edge: Edge, at: Point<Pixels>, phase: ui::Glow, cx: &mut Context<Self>) {
        let light = Some(ui::EdgeLight { at, phase });
        if ui::EdgeLight::get(cx) == light {
            return;
        }
        ui::EdgeLight::set(light, cx);
        self.relight(edge, cx);
    }

    // Redraws what draws `edge`'s light: the frames beside it, or the grip's own line.
    fn relight(&mut self, edge: Edge, cx: &mut Context<Self>) {
        match edge {
            Edge::Channels if self.edge_has_frame(edge) => self.redraw_hover(Column::Main, cx),
            Edge::Channels => self.redraw_hover(Column::Nav, cx),
            // The chat frame is in Main; a thread beside it is a frame in the panel.
            Edge::Panel => {
                self.redraw_hover(Column::Main, cx);
                self.redraw_hover(Column::Panel, cx);
            }
            Edge::CallChat => self.redraw_hover(Column::Main, cx),
            Edge::Settings => cx.notify(), // lint-allow(global-notify): the settings views cover the window from the root, outside every column
        }
    }

    // Whether a frame (ui::SidebarInset) sits on the edge and carries its light.
    fn edge_has_frame(&self, edge: Edge) -> bool {
        match edge {
            Edge::Channels | Edge::Panel => !self.call_view,
            Edge::Settings | Edge::CallChat => false,
        }
    }

    fn edge_width(&self, edge: Edge, window: &Window) -> f32 {
        match edge {
            Edge::Channels if self.spotify.open => self.library_width(),
            Edge::Channels => self.channels_width,
            Edge::Panel => self.panel_column_width().unwrap_or(self.panel_width),
            Edge::Settings => self.settings_width,
            Edge::CallChat => self.call_chat_width(window),
        }
    }
}

fn grows_left(edge: Edge) -> bool {
    matches!(edge, Edge::Panel | Edge::CallChat)
}
