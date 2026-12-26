//! What's wrong with your voice, on the voice panel's second line: pressed it goes to the fix, and its × closes it for
//! this call.
use super::dock::why_line;
use super::*;

impl Waffle {
    pub(super) fn warning_line(&self, warning: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let text = why_line(warning, palette::warning_ink(cx)).id("voice-warning").flex_1().cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.press_voice_warning(warning, window, cx);
        }));
        let close = ui::Button::new("voice-warning-close").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconXs).icon(Glyph::X).tooltip_text("Dismiss").on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.close_voice_warning(warning);
            this.redraw(crate::part::Column::Nav, cx);
            this.redraw(crate::part::Column::Main, cx);
        }));
        ui::row().h(ui::LINE_DETAIL).gap_1().child(text).child(close).into_any_element()
    }
}
