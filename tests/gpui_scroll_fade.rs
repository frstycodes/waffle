// Checks the vendored framework's `scroll_fade` from outside the crate: which edges of a scrolling div or list fade,
// and how far, as the scene the renderers draw says. Drop with the patch once upstream ships an edge mask.
use gpui_kit::{Context, IntoElement, ListAlignment, ListState, Render, ScrollHandle, TestAppContext, VisualTestContext, Window, div, list, point, prelude::*, px, size};

const FADE: f32 = 32.;
const ROW: f32 = 40.;
const VIEW: f32 = 200.;

struct Scroller {
    handle: ScrollHandle,
    rows: usize,
}

impl Render for Scroller {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = (0..self.rows).map(|_| div().flex_none().h(px(ROW)).w_full().bg(gpui_kit::red()));
        div().id("scroller").w(px(VIEW)).h(px(VIEW)).flex().flex_col().overflow_y_scroll().scroll_fade(px(FADE)).track_scroll(&self.handle).children(rows)
    }
}

struct Rows(ListState);

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = list(self.0.clone(), |_, _, _| div().h(px(ROW)).w_full().bg(gpui_kit::red()).into_any_element());
        div().w(px(VIEW)).h(px(VIEW)).child(rows.size_full().scroll_fade(px(FADE)))
    }
}

// The fades the window last drew, in logical pixels: none when nothing fades.
fn fades(cx: &mut VisualTestContext) -> Vec<[f32; 2]> {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        window.painted_scene().clip_fades().into_iter().map(|fade| fade.map(|length| length / scale)).collect()
    })
}

fn scroller(rows: usize, scrolled: f32, cx: &mut TestAppContext) -> Vec<[f32; 2]> {
    let handle = ScrollHandle::new();
    let (_, cx) = cx.add_window_view(|_, _| Scroller { handle: handle.clone(), rows });
    cx.simulate_resize(size(px(400.), px(400.)));
    fades(cx);
    handle.set_offset(point(px(0.), px(-scrolled)));
    fades(cx)
}

#[gpui_kit::test]
fn a_div_fades_only_the_edges_it_runs_past(cx: &mut TestAppContext) {
    let end = 10. * ROW - VIEW;
    assert_eq!(scroller(3, 0., cx), Vec::<[f32; 2]>::new(), "rows that fit have nothing to fade");
    assert_eq!(scroller(10, 0., cx), [[0., FADE]]);
    assert_eq!(scroller(10, end / 2., cx), [[FADE, FADE]]);
    assert_eq!(scroller(10, end, cx), [[FADE, 0.]]);
}

#[gpui_kit::test]
fn a_fade_grows_with_the_scroll(cx: &mut TestAppContext) {
    let end = 10. * ROW - VIEW;
    assert_eq!(scroller(10, 10., cx), [[10., FADE]]);
    assert_eq!(scroller(10, end - 6., cx), [[FADE, 6.]]);
}

#[gpui_kit::test]
fn a_list_fades_past_rows_it_has_not_measured(cx: &mut TestAppContext) {
    let state = ListState::new(50, ListAlignment::Top, px(0.));
    let rows = state.clone();
    let (_, cx) = cx.add_window_view(|_, _| Rows(rows));
    cx.simulate_resize(size(px(400.), px(400.)));
    assert_eq!(fades(cx), [[0., FADE]]);
    state.scroll_by(px(12.));
    assert_eq!(fades(cx), [[12., FADE]]);
    state.scroll_to_end();
    fades(cx);
    assert_eq!(fades(cx), [[FADE, 0.]]);
}
