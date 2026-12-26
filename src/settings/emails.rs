// Which emails Discord sends you, on the Notifications page.
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement};
use serde_json::{Map, Value, json};

use super::{
    Page, Section,
    access::{Fetched, failed, loading},
};
use crate::{Waffle, discord::Method, ui};

pub(super) const GROUP: &str = "Email notifications";
const COMMUNICATION: &str = "communication";
// (Discord's name for it, title, detail). All but the first are marketing, which Unsubscribe turns off at once.
const KINDS: [(&str, &str, &str); 5] = [
    (COMMUNICATION, "Communication Emails", "Receive emails for missed calls, messages, and message digests."),
    ("social", "Social Emails", "Receive emails for friend requests, new friend suggestions, and events in your server."),
    ("updates_and_announcements", "Announcements and Update Emails", "Receive emails for product announcements and what's new."),
    ("tips", "Tip Emails", "Receive emails with helpful advice on how to use Discord and information on lesser known features."),
    ("recommendations_and_events", "Recommendations Emails", "Receive emails with recommended servers and suggested events."),
];

pub(super) fn parse_emails(body: &Value) -> Vec<(String, bool)> {
    let categories = body["categories"].as_object();
    categories.into_iter().flatten().filter_map(|(kind, on)| Some((kind.clone(), on.as_bool()?))).collect()
}

fn set(emails: &mut Vec<(String, bool)>, change: &[(&str, bool)]) {
    for (kind, to) in change {
        match emails.iter_mut().find(|(k, _)| k == kind) {
            Some((_, on)) => *on = *to,
            None => emails.push(((*kind).to_owned(), *to)),
        }
    }
}

impl Waffle {
    pub(super) fn emails_section(&self, cx: &mut Context<Self>) -> Section {
        let emails = match self.settings.as_ref().map(|v| &v.access.emails) {
            Some(Fetched::Ready(emails)) => emails,
            Some(Fetched::Failed(error)) => return Section::keyed(GROUP, ui::settings_group(GROUP, cx).child(failed("emails", "your email settings", error, Page::Notifications, cx))),
            None | Some(Fetched::Loading) => return Section::keyed(GROUP, ui::settings_group(GROUP, cx).child(loading("emails", cx))),
        };
        let on = |kind: &str| emails.iter().any(|(k, on)| k == kind && *on);
        let mut card = ui::Card::new(cx);
        for (i, (kind, title, detail)) in KINDS.into_iter().enumerate() {
            let row = ui::Item::setting(SharedString::from(format!("email-{kind}")), i > 0, cx).child(ui::settings_text(title, Some(detail), cx)).child(ui::Switch::new(SharedString::from(format!("email-{kind}-switch"))).checked(on(kind)));
            let to = !on(kind);
            card = card.child(ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.save_emails(vec![(kind, to)], cx))));
        }
        let marketing: Vec<&'static str> = KINDS.iter().map(|(kind, ..)| *kind).filter(|kind| *kind != COMMUNICATION).collect();
        let any = marketing.iter().any(|kind| on(kind));
        let button = ui::Button::new("email-unsubscribe").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).disabled(!any).child("Unsubscribe").on_click(cx.listener(move |this, _, _, cx| this.save_emails(marketing.iter().map(|kind| (*kind, false)).collect(), cx)));
        card = card.child(ui::Item::setting("email-marketing", true, cx).child(ui::settings_text("Unsubscribe from all marketing emails", None::<&str>, cx)).child(button));
        Section::keyed(GROUP, ui::settings_group(GROUP, cx).child(card.into_any_element()))
    }

    fn save_emails(&mut self, change: Vec<(&'static str, bool)>, cx: &mut Context<Self>) {
        let Some(Fetched::Ready(emails)) = self.settings.as_mut().map(|v| &mut v.access.emails) else { return };
        let before = emails.clone();
        set(emails, &change);
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        let Some(client) = self.client.clone() else { return };
        let categories: Map<String, Value> = change.iter().map(|(kind, on)| ((*kind).to_owned(), json!(on))).collect();
        cx.spawn(async move |this, cx| {
            let body = json!({ "settings": { "categories": categories } });
            if let Err(error) = client.call(Method::PATCH, "/users/@me/email-settings".into(), Some(body)).await {
                this.update(cx, |this, cx| {
                    if let Some(view) = &mut this.settings {
                        view.access.emails = Fetched::Ready(before);
                    }
                    this.show_failure(error, cx);
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                })
                .ok();
            }
        })
        // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsubscribing_leaves_the_messages_you_miss() {
        let mut emails = parse_emails(&json!({ "categories": { "communication": true, "social": true, "tips": true, "new_kind": true }, "initialized": true }));
        set(&mut emails, &[("social", false), ("tips", false)]);
        let on: Vec<&str> = emails.iter().filter(|(_, on)| *on).map(|(kind, _)| kind.as_str()).collect();
        assert_eq!(on, ["communication", "new_kind"]);
    }
}
