use super::*;

// Role colors: the name's ink and the dot after it, as each style shows someone's role colour.
pub(crate) fn role_marks(style: RoleStyle, color: Option<Hsla>) -> (Option<Hsla>, Option<Hsla>) {
    match style {
        RoleStyle::InNames => (color, None),
        RoleStyle::NextToNames => (None, color),
        RoleStyle::Hidden => (None, None),
    }
}

// Not verified: Discord's dot size; 10px as in design/explore-settings.html.
pub(crate) fn role_dot(color: Hsla) -> Div {
    div().size_2p5().flex_none().rounded_full().bg(color)
}
