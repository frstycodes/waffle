// Who joined while the Members page was open, and what its list leaves out.
use chrono::Utc;
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div};

use super::{api::MemberSearch, members::Members};
use crate::{Waffle, channel_settings::Load, icons::Glyph, palette, ui};

impl Members {
    pub(crate) fn joined(&mut self) {
        self.total += 1;
        self.newcomers += 1;
    }
}

fn since(count: u32, at: &str) -> String {
    let who = if count == 1 { "new member" } else { "new members" };
    format!("{count} {who} since {at}")
}

// In the reader's own time, as the audit log writes it.
pub(super) fn full_date(at: chrono::DateTime<Utc>) -> String {
    at.with_timezone(&chrono::Local).format(&format!("%-d %b %Y at {}", crate::chat::time_format(false))).to_string()
}

impl Waffle {
    // Shift with Ctrl (Cmd on a Mac) spells the table's dates out for as long as they're held.
    pub(crate) fn members_dates_held(&mut self, held: bool, cx: &mut Context<Self>) {
        let Some(m) = self.server_settings.as_mut().filter(|v| v.page == super::access::Page::Members).map(|v| &mut v.lists.members) else { return };
        if m.full_dates != held {
            m.full_dates = held;
            cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        }
    }

    pub(super) fn banning_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.server_settings.as_ref()?.lists.members.banning.then(|| ui::Alert::new(ui::Notice::Info, Glyph::Clock, "Updating member list", "This can take up to 2 minutes.", cx).into_any_element())
    }

    pub(super) fn newcomers_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = &self.server_settings.as_ref()?.lists.members;
        let at = m.asked.filter(|_| m.newcomers > 0 && matches!(m.rows, Load::Ready(_)))?.with_timezone(&chrono::Local);
        let view = ui::Button::new("ss-members-newcomers").variant(ui::ButtonVariant::Link).child("View New Members").on_click(cx.listener(|this, _, _, cx| this.load_members(cx)));
        Some(ui::row().gap_3().px_1().child(ui::line(since(m.newcomers, &at.format(crate::chat::time_format(false)).to_string())).flex_1().text_color(palette::text(cx))).child(view).into_any_element())
    }

    // What Security Actions hold back right now, with the way to change it.
    pub(super) fn paused_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let guild_id = self.server_settings.as_ref()?.guild_id.clone();
        let (now, incidents) = (Utc::now(), self.incidents(&guild_id));
        let (title, until) = (incidents.paused_title(now)?, incidents.ends(now)?);
        let edit = ui::Button::new("ss-members-security").variant(ui::ButtonVariant::Secondary).child("Edit Security Actions").on_click(cx.listener(move |this, _, _, cx| this.open_security_actions(guild_id.clone(), cx)));
        Some(ui::Alert::with_actions(ui::Notice::Warning, Glyph::Pause, title, format!("Until {until}."), ui::row().justify_end().child(edit), cx).into_any_element())
    }

    pub(super) fn members_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = &self.server_settings.as_ref()?.lists.members;
        let shown = m.filter == MemberSearch::default() && matches!(m.rows, Load::Ready(_));
        shown.then(|| div().px_1().child(ui::settings_caption("This only shows the most recent members - older members may not be shown (but will be soon).", cx)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_newcomers() {
        assert_eq!(super::since(1, "9:05 AM"), "1 new member since 9:05 AM");
        assert_eq!(super::since(12, "9:05 AM"), "12 new members since 9:05 AM");
    }
}
