// Waffle's launch window: the dog on its app icon's colour, running for as long as the hidden main window signs in and
// loads, over the name and one line naming the real loading stage. When there's something to open it leaps into the
// logo. `Waffle` advances it and closes it, then brings the main window forward.
use gpui_kit::{
    App, AppContext, Bounds, Context, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    component::ActiveTheme, div, px, size, svg,
};

use crate::{
    icons,
    mascot::Runner,
    palette,
    ui::{self, Squircle},
};

// How long the dog stands still as the logo before Waffle opens.
pub const REST: std::time::Duration = std::time::Duration::from_millis(200);
// The splash never outstays this: the main window opens even if Discord is slow to answer.
pub const LIMIT: std::time::Duration = std::time::Duration::from_secs(25);
const DOG: f32 = 128.;
// The dog's strip of the window: room for the jump above it.
const STAGE_HEIGHT: f32 = 190.;
const NAME: (f32, f32) = (112., 32.92);
// The splash window's size.
const WINDOW_WIDTH: f32 = 320.;
const WINDOW_HEIGHT: f32 = 300.;
// How far to the left the dog runs in from, in the logo's units: just past the window's edge.
const RUN_IN_FROM: f32 = 190.;

pub struct Splash {
    stage: SharedString,
    dog: Runner,
}

impl Splash {
    pub fn set(&mut self, stage: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.stage = stage.into();
        cx.notify();
    }

    // The wait is over: the dog jumps into the logo, within `mascot::LANDING`.
    pub fn land(&mut self) {
        self.dog.land();
    }
}

pub fn open(stage: impl Into<SharedString>, cx: &mut App) -> Task<Option<WindowHandle<Splash>>> {
    let stage = stage.into();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx))),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        palette::sync(window, cx);
        cx.new(|_| Splash { stage, dog: Runner::new(RUN_IN_FROM) })
    });
    cx.spawn(async move |_| opened.await.ok())
}

impl Render for Splash {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("Splash");
        let (tile, ink) = palette::icon_inks();
        // Opened without gpui-kit's root view, so the app font is set here.
        div().size_full().font_family(cx.theme().font_family.clone()).child(
            ui::col()
                .size_full()
                .px_4()
                .squircle(ui::RADIUS_XL)
                .overflow_hidden()
                .bg(tile)
                .items_center()
                .child(div().w_full().h(px(STAGE_HEIGHT)).flex_none().pt_4().child(self.dog.draw(DOG, ink, window, cx)))
                .child(svg().path(icons::NAME).w(px(NAME.0)).h(px(NAME.1)).flex_none().text_color(ink))
                .child(ui::line(self.stage.clone()).pt_3().max_w_full().text_size(ui::TEXT_SM).font_weight(FontWeight::SEMIBOLD).text_color(ink)),
        )
    }
}
