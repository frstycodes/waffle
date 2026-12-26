// The keyboard's mark on something that is all picture, or that shows its own fill already.
use gpui_kit::{Div, Styled, div};

use super::{Squircle, theme};

/// The accent edge laid over the picture or row the arrow keys are on, its corners `radius` round; its parent is relative.
// Keywords: picked, selected edge, keyboard selection, highlight outline, picture grid, held row, focus outline
pub fn picked_edge(radius: f32) -> Div {
    div().absolute().inset_0().squircle(radius).border_2().border_color(theme::ring())
}
