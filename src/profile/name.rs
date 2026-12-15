// A person's name in their display-name style (font, effect colours) on one line that ends in an ellipsis.
use gpui_kit::{Hsla, IntoElement, StyledText, Div};

use crate::{discord::NameStyle, ui};

// `name` in `style` over `ground`, which the colours are kept readable against. A name with no style is plain
// text; the caller colours and sizes the line.
pub(crate) fn styled_name(name: &str, style: Option<&NameStyle>, ground: Hsla) -> Div {
    let Some(style) = style else { return ui::line(name.to_owned()) };
    let runs = crate::chat::name_runs(name, style, ground);
    crate::name_fonts::styled(ui::rich_line(StyledText::new(name.to_owned()).with_highlights(runs).into_element()), Some(style))
}
