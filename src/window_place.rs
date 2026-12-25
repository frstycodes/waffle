//! Where a window was left: its size, place, display and whether it was maximised, for the main window and the
//! popped-out call. Reopened only where a display still shows it.
use gpui_kit::{App, Bounds, Context, DisplayId, Pixels, Window, WindowBounds, point, px, size};

use crate::{Waffle, settings::Prefs};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    // The display's own id, which survives a restart; the numbers below are in its coordinates.
    display: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

/// The widths and the panel left open or shut in the main window.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Columns {
    pub channels: f32,
    pub settings: f32,
    pub panel: f32,
    pub panel_open: bool,
    // The profile beside a direct message, apart from the member list.
    pub profile_open: bool,
    pub pins: f32,
    pub threads: f32,
    pub thread: f32,
}

impl Default for Columns {
    fn default() -> Self {
        let side = crate::panel::SideWidths::default();
        Self { channels: crate::layout::CHANNELS_WIDTH, settings: crate::ui::SETTINGS_NAV_WIDTH, panel: crate::layout::PANEL_WIDTH, panel_open: true, profile_open: true, pins: side.pins, threads: side.threads, thread: side.thread }
    }
}

// `place` inside `area`: no larger than it, no smaller than `min`, and wholly on it.
fn fitted(place: &Place, min: (f32, f32), area: Bounds<Pixels>) -> Bounds<Pixels> {
    let (left, top) = (f32::from(area.origin.x), f32::from(area.origin.y));
    let (room_x, room_y) = (f32::from(area.size.width), f32::from(area.size.height));
    let (width, height) = (place.width.min(room_x).max(min.0), place.height.min(room_y).max(min.1));
    let x = place.x.clamp(left, (left + room_x - width).max(left));
    let y = place.y.clamp(top, (top + room_y - height).max(top));
    Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
}

/// How to open a window left at `place`, else centred at `default`.
pub(crate) fn opening(place: Option<&Place>, default: gpui_kit::Size<Pixels>, min: (f32, f32), cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let centered = |size| WindowBounds::Windowed(Bounds::centered(None, size, cx));
    let Some(place) = place.filter(|p| [p.x, p.y, p.width, p.height].iter().all(|n| n.is_finite())) else { return (centered(default), None) };
    let display = cx.displays().into_iter().find(|d| d.uuid().ok().map(|id| id.to_string()) == place.display);
    let (bounds, id) = match display {
        Some(display) => (fitted(place, min, display.visible_bounds()), Some(display.id())),
        None => {
            let area = cx.primary_display().map_or(Bounds { origin: Default::default(), size: default }, |d| d.visible_bounds());
            (Bounds::centered(None, fitted(place, min, area).size, cx), None)
        }
    };
    (if place.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }, id)
}

/// Where `window` is now; full screen counts as the window under it.
pub(crate) fn of(window: &Window, cx: &App) -> Place {
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) | WindowBounds::Fullscreen(bounds) => (bounds, false),
        WindowBounds::Maximized(bounds) => (bounds, true),
    };
    // macOS reports the frame, title bar and all, and opens a window by its content: kept as reported, a window
    // with a title bar would come back taller each time.
    let bar = if cfg!(target_os = "macos") && !window.is_fullscreen() { bounds.size.height - window.viewport_size().height * window.zoom() } else { gpui_kit::Pixels::ZERO };
    let bounds = Bounds { size: size(bounds.size.width, bounds.size.height - bar), ..bounds };
    let display = window.display(cx).and_then(|d| d.uuid().ok()).map(|id| id.to_string());
    Place { display, x: bounds.origin.x.into(), y: bounds.origin.y.into(), width: bounds.size.width.into(), height: bounds.size.height.into(), maximized }
}

// Scenes and sized debug windows neither use nor change what you left.
pub(crate) fn remembered() -> bool {
    !(cfg!(debug_assertions) && ["WAFFLE_DEMO", "WAFFLE_WINDOW"].iter().any(|name| std::env::var_os(name).is_some()))
}

/// The main window's place, read before its view exists.
pub(crate) fn main_opening(default: gpui_kit::Size<Pixels>, min: (f32, f32), cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let place = remembered().then(|| Prefs::load().window_place).flatten();
    opening(place.as_ref(), default, min, cx)
}

impl Waffle {
    pub(crate) fn remember_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !remembered() {
            return;
        }
        let columns = self.prefs.columns;
        self.channels_width = columns.channels.clamp(crate::layout::CHANNELS_RANGE.0, crate::layout::CHANNELS_RANGE.1);
        self.settings_width = columns.settings.clamp(crate::layout::SETTINGS_RANGE.0, crate::layout::SETTINGS_RANGE.1);
        self.panel_width = columns.panel.clamp(crate::layout::PANEL_RANGE.0, crate::layout::PANEL_RANGE.1);
        self.panel_open = columns.panel_open;
        self.side_widths = crate::panel::SideWidths { pins: columns.pins, threads: columns.threads, thread: columns.thread };
        cx.observe_window_bounds(window, |this, window, cx| {
            let place = of(window, cx);
            if this.prefs.window_place.as_ref() != Some(&place) {
                this.prefs.window_place = Some(place);
                this.prefs.save();
            }
        })
        // lint-allow(detached-task): the bounds observer ends with the window
        .detach();
    }

    // After a column was dragged, or the member list shown or hidden.
    pub(crate) fn save_columns(&mut self) {
        // A thread or search closing isn't the member list being put away.
        let mut columns = self.prefs.columns;
        if matches!(self.right_panel, crate::RightPanel::Members) {
            *(if self.dm_recipient().is_some() { &mut columns.profile_open } else { &mut columns.panel_open }) = self.panel_open;
        }
        let side = &self.side_widths;
        let columns = Columns { channels: self.channels_width, settings: self.settings_width, panel: self.panel_width, pins: side.pins, threads: side.threads, thread: side.thread, ..columns };
        if remembered() && self.prefs.columns != columns {
            self.prefs.columns = columns;
            self.prefs.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
    }

    fn place(x: f32, y: f32, width: f32, height: f32) -> Place {
        Place { display: None, x, y, width, height, maximized: false }
    }

    #[test]
    fn a_window_reopens_where_it_was() {
        assert_eq!(fitted(&place(100., 80., 1200., 800.), (900., 500.), area(0., 25., 1728., 1050.)), area(100., 80., 1200., 800.));
    }

    #[test]
    fn a_window_from_a_larger_display_is_brought_back_on() {
        let small = area(0., 25., 1280., 700.);
        assert_eq!(fitted(&place(2000., -300., 1200., 600.), (900., 500.), small), area(80., 25., 1200., 600.), "wholly on it");
        assert_eq!(fitted(&place(0., 25., 2400., 1300.), (900., 500.), small), small, "and no larger");
    }
}
