// shadcn/ui's Skeleton: a loading placeholder in the shape of what's coming, with a calm shimmer.
use gpui_kit::{App, Div, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled, Window, div, px, relative};

use super::{AVATAR_MD, RADIUS_LG, RADIUS_SM, col, feedback, row};

// The name and second-line widths of skeleton rows, as shares of the row, varied so a stack doesn't read as a grid.
const ROW_WIDTHS: [(f32, f32); 4] = [(0.62, 0.4), (0.48, 0.3), (0.7, 0.5), (0.55, 0.36)];

// A loading placeholder: the selected fill with a shimmer that sweeps across, then rests. Callers size it
// (`.h_3().w(px(96.))`); `.radius` is its squircle corner, `Skeleton::circle(id, size)` a round one for an avatar.
// Keywords: skeleton, loading placeholder, shimmer, loading, avatar placeholder, skeleton rows, loading list, skeleton grid, loading tiles, cover rows, loading songs, loading tracks, shadcn
#[derive(IntoElement)]
pub struct Skeleton {
    base: Div,
    id: ElementId,
    radius: f32,
    circle: Option<f32>,
}

impl Skeleton {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { base: div(), id: id.into(), radius: RADIUS_SM, circle: None }
    }

    pub fn circle(id: impl Into<ElementId>, size: f32) -> Self {
        Self { circle: Some(size), ..Self::new(id) }
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    // A list loading: `count` rows shaped like a list's (`ListRow`), a face first when `lead`, then a name bar
    // and a shorter line under it. In place of a "Loading…" line, which says less and jumps when rows land.
    pub fn rows(id: impl Into<SharedString>, count: usize, lead: bool) -> Div {
        let id: SharedString = id.into();
        col().gap_1().children((0..count).map(move |i| {
            let face = lead.then(|| Skeleton::circle(SharedString::from(format!("{id}-face-{i}")), AVATAR_MD));
            bars_row(&id, i, face).h_11()
        }))
    }

    // A list of songs or playlists loading: `count` rows led by a square cover `size` wide, then the two bars.
    pub fn cover_rows(id: impl Into<SharedString>, count: usize, size: f32) -> Div {
        let id: SharedString = id.into();
        col().gap_0p5().children((0..count).map(move |i| {
            let cover = Skeleton::new(SharedString::from(format!("{id}-cover-{i}"))).radius(0.).size(px(size)).flex_none();
            bars_row(&id, i, Some(cover)).py_1()
        }))
    }

    // A grid of media loading (GIFs, stickers): `count` square tiles `size` wide, wrapping to the width.
    pub fn tiles(id: impl Into<SharedString>, count: usize, size: f32) -> Div {
        let id: SharedString = id.into();
        row().flex_wrap().items_start().gap_2().children((0..count).map(move |i| Skeleton::new(SharedString::from(format!("{id}-tile-{i}"))).radius(RADIUS_LG).size(px(size)).flex_none()))
    }
}

impl RenderOnce for Skeleton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.circle {
            Some(size) => feedback::sweeping(self.base, self.id, size / 2., true, cx).size(px(size)).flex_none(),
            None => feedback::sweeping(self.base, self.id, self.radius, false, cx),
        }
    }
}

impl Styled for Skeleton {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

// One skeleton row: `lead`, then a name bar and a shorter line, their widths varied by `i`.
fn bars_row(id: &SharedString, i: usize, lead: Option<Skeleton>) -> Div {
    let (name, line) = ROW_WIDTHS[i % ROW_WIDTHS.len()];
    let part = |what: &str| SharedString::from(format!("{id}-{what}-{i}"));
    row()
        .px_2()
        .gap_2p5()
        .children(lead)
        .child(col().flex_1().gap_1p5().child(Skeleton::new(part("name")).h_3().w(relative(name))).child(Skeleton::new(part("line")).h_2().w(relative(line))))
}
