//! Discord won't let the account on until it verifies an email or phone. That happens in Discord: this says so and
//! leaves when Discord says it's done.
use gpui_kit::{AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, WindowControlArea, div, px};

use crate::{Waffle, palette, ui};

const DISCORD: &str = "https://discord.com/channels/@me";
const TEXT_WIDTH: f32 = 360.;

fn title(action: &str) -> &'static str {
    match action {
        a if a.contains("EMAIL_OR") || a.contains("PHONE_OR") => "Verify your email or phone number",
        a if a.contains("EMAIL") => "Verify your email",
        a if a.contains("PHONE") => "Verify your phone number",
        _ => "Discord needs something from you",
    }
}

impl Waffle {
    pub(crate) fn render_required_action(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let action = self.notices.required.as_deref()?;
        let text = ui::col()
            .w(px(TEXT_WIDTH))
            .max_w_full()
            .items_center()
            .gap_1()
            .text_center()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title(action)))
            .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Before you continue, we need to verify it’s really you. Finish it in Discord and Waffle carries on by itself."));
        let open = ui::Button::new("required-open").child("Open Discord").on_click(|_, _, cx| cx.open_url(DISCORD));
        let out = ui::Button::new("required-log-out").variant(ui::ButtonVariant::Secondary).child("Log Out").on_click(cx.listener(|this, _, window, cx| this.sign_out(window, cx)));
        let screen = ui::col()
            .id("required-action")
            .occlude()
            .absolute()
            .inset_0()
            .p_6()
            .items_center()
            .justify_center()
            .gap_6()
            .bg(palette::surface(palette::Level::Page, cx))
            // The window still drags by its top edge.
            // lint-allow(titlebar-clearance): ends at window_controls::WIDTH from the right; the traffic lights are native and draw over it
            .child(div().absolute().top_0().left_0().right(px(crate::window_controls::WIDTH)).h(px(crate::layout::HEADER_HEIGHT)).window_control_area(WindowControlArea::Drag))
            .child(crate::mascot::mascot_at("required-mascot", crate::mascot::Mood::Waiting, 1.5, cx))
            .child(text)
            .child(ui::row().gap_2().child(open).child(out));
        Some(screen.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn each_action_names_what_to_verify() {
        assert_eq!(title("REQUIRE_VERIFIED_EMAIL"), "Verify your email");
        assert_eq!(title("REQUIRE_REVERIFIED_PHONE"), "Verify your phone number");
        assert_eq!(title("REQUIRE_VERIFIED_EMAIL_OR_VERIFIED_PHONE"), "Verify your email or phone number");
        assert_eq!(title("AGREEMENTS"), "Discord needs something from you");
    }
}
