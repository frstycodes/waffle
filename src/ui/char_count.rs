// The characters left in a field with a limit.
use gpui_kit::{App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder};

use super::{LINE_XS, TEXT_XS, Tooltip};
use crate::palette;

/// The characters left in a field, shown once a tenth of its limit or less is left, red once over it; its tooltip says so
/// in words.
// Keywords: character count, counter, limit, remaining characters, max length, message too long, char count
#[derive(IntoElement)]
pub struct CharCount {
    id: ElementId,
    left: i64,
    limit: usize,
}

impl CharCount {
    pub fn new(id: impl Into<ElementId>, used: usize, limit: usize) -> Self {
        Self { id: id.into(), left: limit as i64 - used as i64, limit }
    }

    fn shown(&self) -> bool {
        self.left <= (self.limit / 10) as i64
    }

    fn says(&self) -> SharedString {
        match self.left {
            1 => "1 character remaining".into(),
            2.. => format!("{} characters remaining", self.left).into(),
            0 => "Message is at max length".into(),
            _ => "Message is too long".into(),
        }
    }
}

impl RenderOnce for CharCount {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (shown, says) = (self.shown(), self.says());
        let ink = if self.left < 0 { palette::danger_ink(cx) } else { palette::muted(cx) };
        div().id(self.id).flex_none().when(shown, |d| d.text_size(TEXT_XS).line_height(LINE_XS).text_color(ink).child(self.left.to_string()).tooltip(move |window, cx| Tooltip::new(says.clone()).build(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::CharCount;

    #[test]
    fn it_shows_for_the_last_tenth_and_says_what_is_wrong() {
        let count = |used| CharCount::new("count", used, 2000);
        assert!(!count(1799).shown() && count(1800).shown());
        assert_eq!(count(1800).says(), "200 characters remaining");
        assert_eq!(count(2000).says(), "Message is at max length");
        assert_eq!(count(2001).says(), "Message is too long");
    }
}
