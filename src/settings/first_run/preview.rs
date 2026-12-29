// The window beside the questions: Waffle at its real size in the settings picked so far, with the dog along its top
// edge, longer with every step. You are in it, with your own name and face; everybody else is made up.
use gpui_kit::{
    AnyElement, App, Context, Div, StyleRefinement, Window,
    base::{Transition, transition},
    div, prelude::*, px,
};

use super::Step;
use crate::{
    Waffle,
    layout::{CHANNELS_WIDTH, PANEL_HEIGHT, RAIL_WIDTH},
    login::frame,
    mascot::{Stretched, dog::Pose},
    motion, palette,
    part::Column,
    ui::{self, Squircle},
};

// The chat keeps this much width however narrow the window is; what doesn't fit runs past its edge.
const CHAT_LEAST: f32 = 340.;
// How much of the sidebar still shows beside the chat once it's up close: the chat's own inset on its other side.
const EDGE: f32 = 8.;
// AppKit's window buttons.
const LIGHT: f32 = 14.;
const LIGHT_GAP: f32 = 6.;
// Around the preview in its panel: its sides are a share of the panel's width.
const SIDE: (f32, f32) = (24., 0.06);
const ABOVE: f32 = 104.;
const BELOW: f32 = 44.;
// How far it moves down to make room for the notifications.
const ALERTS_ROOM: f32 = 52.;
// How much shorter it gets while the Dock is up under it.
const DOCK_ROOM: f32 = 48.;

// The dog's size, pixels to a unit, and how far along the edge its back feet stand.
const DOG: f32 = 0.8;
const DOG_FROM: f32 = 26.;
// Its feet, below its box's top, and how far the head drops as the body lies flat.
const FEET: f32 = 93.;
const HEAD_DROP: f32 = 36.;
// How much of the window's edge it covers at each step.
const REACH: [f32; 6] = [0.34, 0.47, 0.6, 0.73, 0.87, 1.];
// The user card's inset from the sidebar's edges, and its face, as `user_panel` has them.
const CARD_INSET: f32 = 8.;
const CARD_FACE: f32 = 32.;

// However short the window is.
const LEAST_HEIGHT: f32 = 208.;

type Rect = [f32; 4];

// The preview in its panel, moved down by `lowered` of the notifications' room and cut short by `docked` of the Dock's.
fn preview_rect(lowered: f32, docked: f32, window: &Window) -> Rect {
    let [x, y, w, h] = frame::panel_rect(window);
    let (side, down) = ((w * SIDE.1).max(SIDE.0), ALERTS_ROOM * lowered);
    [x + side, y + ABOVE + down, w - 2. * side, (h - ABOVE - BELOW - down - DOCK_ROOM * docked).max(LEAST_HEIGHT)]
}

// Your face on the user card of a Waffle drawn in `rect`, the preview's or the whole window's.
pub(super) fn card_face([x, y, _, h]: Rect) -> Rect {
    // The card's own padding, then the row's.
    [x + CARD_INSET + 10., y + h - CARD_INSET - PANEL_HEIGHT + (PANEL_HEIGHT - CARD_FACE) / 2., CARD_FACE, CARD_FACE]
}

// The dog standing along the top edge of `rect`, covering `reach` of it.
fn dog_on([x, y, w, _]: Rect, reach: f32) -> Stretched {
    let long = (((w - 2. * DOG_FROM) * reach / DOG) - FEET).max(30.);
    Stretched { at: (x + DOG_FROM, y - FEET * DOG + 1.5), unit: DOG, pose: Pose { x: long, y: HEAD_DROP, bend: (16. / long).min(0.18), ..Pose::REST } }
}

// What of the preview goes on into the last screen, and where each stood at `step`.
pub(crate) struct Setting {
    pub dog: Stretched,
    pub face: Rect,
    // The preview's top edge, which the dog stands on.
    pub edge: f32,
}

impl Setting {
    pub fn at(step: Step, window: &Window) -> Self {
        let rect = preview_rect(f32::from(step == Step::Alerts), f32::from(step.docked()), window);
        let mut face = card_face(rect);
        // With the chat close up the sidebar is off the preview's edge, so your face comes in from there.
        face[0] -= if step == Step::Comfort { RAIL_WIDTH + CHANNELS_WIDTH - EDGE } else { 0. };
        Self { dog: dog_on(rect, REACH[step as usize]), face, edge: rect[1] }
    }
}

impl Waffle {
    pub(super) fn first_run_preview(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let glide = |id: &'static str, to: f32, window: &mut Window, cx: &mut App| transition(id, to, Transition::new(super::GLIDE).easing(motion::ease_out()), window, cx);
        let lowered = glide("first-run-lowered", f32::from(step == Step::Alerts), window, cx);
        let reach = glide("first-run-reach", REACH[step as usize], window, cx);
        let docked = glide("first-run-docked", f32::from(step.docked()), window, cx);
        let rect = preview_rect(lowered, docked, window);
        let [panel, top, wide, _] = frame::panel_rect(window);
        let dog = div().absolute().inset_0().child(dog_on(rect, reach).still(palette::icon_inks().1));
        let shown = self.preview_window(step, rect, true, window, cx);
        div()
            .absolute()
            .inset_0()
            .child(shown)
            .child(dog)
            .child(self.toasts(step == Step::Alerts, top, window, cx))
            .child(self.first_run_dock(Some(step), panel + wide / 2., window, cx))
            .into_any_element()
    }

    // The preview without the dog and your face, which are on their way to the last screen: `fallen` down the window.
    pub(super) fn first_run_window(&mut self, step: Step, fallen: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut rect = preview_rect(f32::from(step == Step::Alerts), f32::from(step.docked()), window);
        let [panel, top, wide, _] = frame::panel_rect(window);
        rect[1] += fallen;
        let shown = self.preview_window(step, rect, false, window, cx);
        div().absolute().inset_0().child(shown).child(self.toasts(false, top, window, cx)).child(self.first_run_dock(None, panel + wide / 2., window, cx)).into_any_element()
    }

    // The app's own two columns, cropped to the preview's window and out of the pointer's reach.
    fn preview_window(&mut self, step: Step, [x, y, w, h]: Rect, face: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let slid = transition("first-run-slid", f32::from(step == Step::Comfort), Transition::new(super::GLIDE).easing(motion::ease_out()), window, cx);
        let nav = RAIL_WIDTH + CHANNELS_WIDTH;
        let chat = (w - nav + (nav - EDGE) * slid).max(CHAT_LEAST);
        let stand_in = self.stand_in(window, cx);
        if let Some(stand_in) = stand_in.clone().filter(|_| step == Step::Glass) {
            // Once the picture is laid out.
            window.on_next_frame(move |_, cx| stand_in.update(cx, |stand_in, cx| stand_in.pull_up_sunset(cx)));
        }
        let columns = stand_in.map(|stand_in| {
            stand_in.query(cx, |waffle, cx| {
                let column = |width: f32| StyleRefinement::default().w(px(width)).h_full().flex_none();
                let sidebar = waffle.part(Column::Nav, column(nav), cx);
                ui::row().items_stretch().size_full().child(sidebar).child(waffle.part(Column::Main, column(chat), cx))
            })
        });
        // Your face is on its way here or to the last screen: the card waits without it.
        let bare = (!face).then(|| {
            let [left, top, size, _] = card_face([0., 0., w, h]);
            let room = (PANEL_HEIGHT - size) / 2. - 1.;
            // lint-allow(raw-px, custom-mark): where the face stands on the card, not a mark: ui::badged needs the face it covers for
            div().absolute().left(px(left - room)).top(px(top - room)).size(px(size + 2. * room)).squircle(ui::RADIUS_LG).bg(ui::over(palette::surface(palette::Level::Sidebar, cx), crate::material::card(cx)))
        });
        let lights = crate::layout::traffic_lights_shown(window).then(|| lights(window.zoom()));
        let page = div()
            .absolute()
            .top_0()
            .bottom_0()
            // lint-allow(raw-px): the preview slides by how far the step has moved it
            .left(px(-(nav - EDGE) * slid))
            .w(px(nav + chat))
            .children(columns)
            .children(bare)
            .children(lights);
        ui::PopoverContent::new(cx)
            .absolute()
            // lint-allow(raw-px): worked out from the window's size
            .left(px(x))
            // lint-allow(raw-px): worked out from the window's size
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .p_0()
            .overflow_hidden()
            .squircle(ui::RADIUS_LG)
            .bg(palette::surface(palette::Level::Sidebar, cx))
            .text_size(ui::TEXT_MD)
            .child(page)
            // A picture of the app: nothing in it lights up or can be pressed.
            .child(div().id("first-run-glass").absolute().inset_0().occlude())
            .into_any_element()
    }
}

// The window buttons macOS would draw over the rail's strip, where Waffle puts its own.
fn lights(zoom: f32) -> Div {
    let at = crate::layout::traffic_lights(zoom);
    let light = |fill| div().size(px(LIGHT)).flex_none().rounded_full().bg(fill);
    // lint-allow(raw-px): AppKit's own size and place, not the design system's
    ui::row().absolute().left(at.x).top(at.y).gap(px(LIGHT_GAP)).children(palette::window_lights().map(light))
}
