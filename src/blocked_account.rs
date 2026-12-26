//! What the sign-in window shows when Discord turned an account away: its own screen for one that is disabled,
//! suspended or scheduled for deletion, and the line over the sign-in for one signed out from elsewhere.
use gpui_kit::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, WindowControlArea, div, prelude::*, px};

use crate::{Login, Status, Waffle, discord::Blocked, icons::Glyph, palette, ui};

pub(crate) struct Screen {
    why: Blocked,
    // The signed-in account it's about; None when a fresh sign-in was refused.
    account: Option<String>,
    // Discord's page is open in the browser.
    restoring: bool,
}

impl Screen {
    pub(crate) fn new(why: Blocked, account: Option<String>) -> Self {
        Self { why, account, restoring: false }
    }
}

// Undoing a deletion takes the account's password, which only Discord's own page asks for.
const DISCORD_LOGIN: &str = "https://discord.com/login";
const TEXT_WIDTH: f32 = 360.;

fn words(blocked: Blocked) -> (&'static str, &'static str) {
    match blocked {
        Blocked::Disabled => ("Account Disabled", "You cannot use it while it's disabled."),
        Blocked::Deletion => ("Account Scheduled for Deletion", "Your account is scheduled to self-destruct soon."),
        Blocked::Suspended => ("Your account is suspended", "Due to serious policy violations, your account is permanently suspended. You can no longer use Discord."),
    }
}

// What the button that leaves for Discord says. Discord offers the same way back for a disabled account.
fn way_back(blocked: Blocked) -> &'static str {
    match blocked {
        Blocked::Disabled | Blocked::Deletion => "Restore Account",
        Blocked::Suspended => "See account standing",
    }
}

impl Waffle {
    // Leaves the session for the screen. The token stays filed: the account works again once it's restored.
    // Nothing asks Discord for a sign-in code until "Return to Login".
    pub(crate) fn show_blocked(&mut self, why: Blocked, account: Option<String>, cx: &mut Context<Self>) {
        self.clear_session(cx);
        self._session = None;
        self.notices.blocked = Some(Screen::new(why, account));
        self.status = Status::SignedOut(Login::Preparing);
        cx.notify(); // lint-allow(global-notify): this screen takes the place of every column
    }

    pub(crate) fn render_blocked(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let &Screen { why: blocked, restoring, .. } = self.notices.blocked.as_ref()?;
        let (title, detail) = words(blocked);
        let detail = if restoring { "Finish it in your browser, then try again here." } else { detail };
        let text = ui::col()
            .w(px(TEXT_WIDTH))
            .max_w_full()
            .items_center()
            .gap_1()
            .text_center()
            .child(div().text_size(ui::TEXT_LG).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(title))
            .child(div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(detail));
        let open = ui::Button::new("blocked-restore").when(restoring, |b| b.variant(ui::ButtonVariant::Secondary)).child(way_back(blocked)).on_click(cx.listener(|this, _, _, cx| {
            cx.open_url(DISCORD_LOGIN);
            if let Some(screen) = &mut this.notices.blocked {
                screen.restoring = true;
            }
            cx.notify(); // lint-allow(global-notify): this screen takes the place of every column
        }));
        let again = restoring.then(|| {
            ui::Button::new("blocked-again").child("Try Again").on_click(cx.listener(|this, _, window, cx| match this.notices.blocked.as_ref().and_then(|s| s.account.clone()) {
                Some(id) => this.switch_account(id, window, cx),
                None => this.sign_in(cx),
            }))
        });
        let back = ui::Button::new("blocked-return").variant(ui::ButtonVariant::Secondary).child("Return to Login").on_click(cx.listener(|this, _, _, cx| this.sign_in(cx)));
        let screen = ui::col()
            .id("blocked-account")
            .size_full()
            .p_6()
            .items_center()
            .justify_center()
            .gap_6()
            // lint-allow(titlebar-clearance): the whole screen drags; its content is centred, clear of both window corners
            .window_control_area(WindowControlArea::Drag)
            .child(crate::mascot::mascot_at("blocked-mascot", crate::mascot::Mood::Idle, 1.5, cx))
            .child(text)
            .child(ui::row().gap_2().children(again).child(open).child(back));
        Some(screen.into_any_element())
    }

    // Sits over the sign-in until someone signs in; a toast would be gone before anyone came back to the computer.
    pub(crate) fn render_signed_out(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let name = self.notices.signed_out.as_ref()?;
        let line = ui::Alert::new(ui::Notice::Warning, Glyph::WarningCircle, "You were signed out", format!("Please log in again to use {name}."), cx);
        Some(ui::row().flex_none().w_full().justify_center().px_6().pt(px(crate::layout::HEADER_HEIGHT)).child(div().w(px(TEXT_WIDTH)).max_w_full().child(line)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_account_that_can_come_back_offers_to_restore() {
        assert_eq!(way_back(Blocked::Deletion), "Restore Account");
        assert_eq!(way_back(Blocked::Disabled), "Restore Account");
        assert_ne!(way_back(Blocked::Suspended), "Restore Account");
        assert_eq!(words(Blocked::Deletion).0, "Account Scheduled for Deletion");
    }
}
