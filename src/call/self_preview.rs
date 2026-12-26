// Our camera floating over the stage while someone else is focused and the strip is folded (design/voice-tiles.html):
// carried to any corner of the stage, or folded down to our face until we open it again.
use super::{overlay::bare_button, *};
use crate::ui;

const SELF_PREVIEW: f32 = 160.;
// Clear of the stage's header at the top and of the control bar at the foot.
const PREVIEW_TOP: f32 = FOCUS_HEAD + STAGE_PAD;
const PREVIEW_BOTTOM: f32 = 50.;
const PREVIEW_GROUP: &str = "self-preview";

// Which corner of the stage the preview sits in.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PreviewCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SelfPreview {
    pub(crate) corner: PreviewCorner,
    pub(crate) folded: bool,
}

// What a drag of the preview carries; drawn under the pointer as a faint outline of the preview.
#[derive(Clone)]
pub(crate) struct PreviewDrag;

impl gpui_kit::Render for PreviewDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("PreviewDrag");
        // lint-allow(custom-divider): ui::Separator draws a line, not a box's outline; a drag ghost, so it must not occlude
        div().w(px(SELF_PREVIEW)).h(px(SELF_PREVIEW * 9. / 16.)).squircle(RADIUS_LG).border(ui::HAIRLINE).border_color(stage::wash(0.42)).bg(stage::wash(0.08))
    }
}

impl Waffle {
    // The preview in its corner: our tile with Minimize on hover, or our face to open it again.
    pub(super) fn self_preview(&self, tile: &Tile, shown: f32, cx: &mut Context<Self>) -> AnyElement {
        let SelfPreview { corner, folded } = self.stage_ui.self_preview;
        let body: AnyElement = match folded {
            true => {
                let avatar = self.me.as_ref().map(|m| m.avatar.clone()).unwrap_or_default();
                ui::Button::new("self-preview-open").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Square(ui::AVATAR_XL)).child(ui::Avatar::new(avatar, ui::AVATAR_XL)).tooltip_text("Show Your Camera").on_click(cx.listener(|this, _, _, cx| this.fold_self_preview(false, cx))).into_any_element()
            }
            false => {
                let fold = bare_button("self-preview-fold".into(), Glyph::Minus, "Minimize").on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.fold_self_preview(true, cx);
                }));
                div()
                    .id(PREVIEW_GROUP)
                    .group(PREVIEW_GROUP)
                    .relative()
                    .child(self.tile(tile, TileSize::Card(SELF_PREVIEW), shown, cx))
                    .child(div().absolute().top_1().right_1().opacity(0.).group_hover(PREVIEW_GROUP, |s| s.opacity(1.)).child(fold))
                    .on_drag(PreviewDrag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                    .into_any_element()
            }
        };
        let placed = div().absolute().shadow(ui::shadow_pop_on(stage::wash(0.08), cx)).child(body);
        let placed = if folded { placed.rounded_full() } else { placed.squircle(RADIUS_LG) };
        match corner {
            PreviewCorner::TopLeft => placed.left(px(STAGE_PAD)).top(px(PREVIEW_TOP)),
            PreviewCorner::TopRight => placed.right(px(STAGE_PAD)).top(px(PREVIEW_TOP)),
            PreviewCorner::BottomLeft => placed.left(px(STAGE_PAD)).bottom(px(PREVIEW_BOTTOM)),
            PreviewCorner::BottomRight => placed.right(px(STAGE_PAD)).bottom(px(PREVIEW_BOTTOM)),
        }
        .into_any_element()
    }

    // The stage's four quarters, each taking the preview dropped on it. They don't occlude, so the stage
    // under them keeps its hover and clicks.
    pub(super) fn preview_corners(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut zone = |corner: PreviewCorner| {
            let zone = div().absolute().w_1_2().h_1_2().on_drop(cx.listener(move |this, _: &PreviewDrag, _, cx| {
                this.stage_ui.self_preview.corner = corner;
                this.redraw(Column::Main, cx);
            }));
            match corner {
                PreviewCorner::TopLeft => zone.top_0().left_0(),
                PreviewCorner::TopRight => zone.top_0().right_0(),
                PreviewCorner::BottomLeft => zone.bottom_0().left_0(),
                PreviewCorner::BottomRight => zone.bottom_0().right_0(),
            }
        };
        let zones = [PreviewCorner::TopLeft, PreviewCorner::TopRight, PreviewCorner::BottomLeft, PreviewCorner::BottomRight].map(&mut zone);
        div().absolute().inset_0().children(zones).into_any_element()
    }

    fn fold_self_preview(&mut self, folded: bool, cx: &mut Context<Self>) {
        self.stage_ui.self_preview.folded = folded;
        self.redraw(Column::Main, cx);
    }
}
