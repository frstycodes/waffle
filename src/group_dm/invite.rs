// A group DM's invite link, under the picker that adds members: made when the picker opens, copied with one
// button, valid for a day unless the link says otherwise, and replaceable.
use std::time::Duration;

use gpui_kit::{Context, Div, ParentElement, StatefulInteractiveElement as _, Styled, component::ActiveTheme, div};
use serde_json::json;

use super::{Flavour, GroupDialog, LIMIT};
use crate::{Waffle, discord::Method, palette, ui};

// Discord's default lifetime for a group invite.
const MAX_AGE_SECONDS: u64 = 86_400;
const COPIED_FOR: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) enum Link {
    #[default]
    Unmade,
    Making,
    Ready { code: String, max_age: u64, copied: bool },
    Failed,
}

// "24 hours", "3 days": the lifetime in the unit Discord's line reads best in.
fn lifetime(seconds: u64) -> String {
    let (days, hours) = (seconds / 86_400, seconds / 3_600);
    match (seconds.is_multiple_of(86_400) && days > 0, days, hours) {
        (true, 1, _) => "1 day".to_owned(),
        (true, days, _) => format!("{days} days"),
        (false, _, 1) => "1 hour".to_owned(),
        (false, _, hours) => format!("{hours} hours"),
    }
}

impl Waffle {
    // Asks for a fresh link for the group the picker was opened from, replacing the one it shows.
    pub(super) fn make_group_invite(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(picker) = self.picker_mut().filter(|p| p.flavour == Flavour::Invite) else { return };
        let Some(channel_id) = picker.channel.as_ref().map(|c| c.id.clone()) else { return };
        let old = match std::mem::replace(&mut picker.invite, Link::Making) {
            Link::Ready { code, .. } => Some(code),
            _ => None,
        };
        cx.spawn(async move |this, cx| {
            if let Some(code) = old {
                // The old link stops working when this goes through; if it doesn't, it just runs out.
                client.call(Method::DELETE, format!("/invites/{code}"), None).await.ok();
            }
            let made = client.call(Method::POST, format!("/channels/{channel_id}/invites"), Some(json!({ "max_age": MAX_AGE_SECONDS }))).await;
            this.update(cx, |this, cx| {
                let Some(picker) = this.picker_mut().filter(|p| p.channel.as_ref().is_some_and(|c| c.id == channel_id)) else { return };
                picker.invite = match made.ok().and_then(|invite| Some((invite["code"].as_str()?.to_owned(), invite["max_age"].as_u64().unwrap_or(MAX_AGE_SECONDS)))) {
                    Some((code, max_age)) => Link::Ready { code, max_age, copied: false },
                    None => Link::Failed,
                };
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    fn copy_group_invite(&mut self, cx: &mut Context<Self>) {
        let Some(Link::Ready { code, copied, .. }) = self.picker_mut().map(|p| &mut p.invite) else { return };
        *copied = true;
        let url = format!("https://discord.gg/{code}");
        self.copy_text(url, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                if let Some(Link::Ready { copied, .. }) = this.picker_mut().map(|p| &mut p.invite) {
                    *copied = false;
                    this.redraw_overlays(cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its timer resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    // The footer, or nothing once the group is full.
    pub(super) fn invite_footer(&self, members: usize, cx: &mut Context<Self>) -> Option<Div> {
        let Some(GroupDialog::Picker(picker)) = &self.group_dialog else { return None };
        if picker.flavour != Flavour::Invite || members >= LIMIT {
            return None;
        }
        let link = ui::Input::frame(cx).min_w_0().flex_1().font_family(cx.theme().mono_font_family.clone()).text_size(ui::TEXT_DETAIL);
        let (field, action, hint) = match &picker.invite {
            Link::Ready { code, max_age, copied } => {
                let copy = ui::Button::new("group-invite-copy").child(if *copied { "Copied" } else { "Copy" }).on_click(cx.listener(|this, _, _, cx| this.copy_group_invite(cx)));
                (link.child(ui::line(if crate::streamer_mode::hides(crate::streamer_mode::Hide::Invites) { crate::streamer_mode::INVITES_HIDDEN.to_owned() } else { format!("discord.gg/{code}") })), copy, Some(format!("Your invite link expires in {}.", lifetime(*max_age))))
            }
            Link::Making | Link::Unmade => (link.child(ui::line("Creating your invite link")), ui::Button::new("group-invite-copy").disabled(true).loading(Some("Creating")).child("Copy"), None),
            Link::Failed => (link.child(ui::line("Couldn't create an invite link")), ui::Button::new("group-invite-copy").child("Create").on_click(cx.listener(|this, _, _, cx| this.make_group_invite(cx))), None),
        };
        let renew = hint.is_some().then(|| ui::Button::new("group-invite-renew").variant(ui::ButtonVariant::Link).text_size(ui::TEXT_XS).child("Create new link").on_click(cx.listener(|this, _, _, cx| this.make_group_invite(cx))));
        let hint = hint.map(|h| ui::row().flex_wrap().gap_1().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(h).children(renew));
        Some(
            ui::col()
                .gap_2()
                .child(div().text_size(ui::TEXT_XS).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child("Or, send an invite link"))
                .child(ui::row().items_stretch().gap_2().child(field).child(action))
                .children(hint),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::lifetime;

    #[test]
    fn reads_the_lifetime_in_hours_or_days() {
        assert_eq!(lifetime(86_400), "1 day");
        assert_eq!(lifetime(604_800), "7 days");
        assert_eq!(lifetime(43_200), "12 hours");
        assert_eq!(lifetime(3_600), "1 hour");
    }
}
