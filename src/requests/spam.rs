// What you tell Discord about a DM's opening message: that it's spam, which reports it and closes the DM, or that it
// isn't, which can forward it to train the filter.
use gpui_kit::{Context, Entity, Render, Window, prelude::*};
use serde_json::{Value, json};

use crate::{
    Waffle,
    discord::{Client, Message, Method, Page},
    report::ReportTarget,
    ui::{self, Check},
};

const NOT_SPAM: &str = "_first_dm_ham_v1";

// The message that opened a DM: the reports are about it.
async fn opening_message(client: &Client, channel_id: &str) -> Result<Message, String> {
    let page = client.messages(channel_id, Page::After("0")).await?;
    page.into_iter().next().ok_or_else(|| "There's no message to report.".into())
}

// The report the filter's "not spam" answer is: no questions, only the menu's first node.
fn not_spam_report(menu: &Value, message: &Message) -> Value {
    let mut body = json!({
        "name": "first_dm",
        "channel_id": message.channel_id,
        "message_id": message.id,
        "breadcrumbs": [menu["root_node_id"]],
        "elements": {},
        "language": menu["language"].as_str().unwrap_or("en"),
    });
    for key in ["version", "variant"] {
        if !menu[key].is_null() {
            body[key] = menu[key].clone();
        }
    }
    body
}

impl Waffle {
    // Report Spam: Discord's report about the opening message; once it's in, the DM closes.
    pub(crate) fn report_spam(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let opening = opening_message(&client, &channel_id).await;
            this.update(cx, |this, cx| match opening {
                Ok(message) => this.open_report(ReportTarget::FirstDm(Box::new(message)), cx),
                Err(error) => this.show_failure(error, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends when the message arrives, and holds only a WeakEntity.
        .detach();
    }

    pub(crate) fn close_reported_dm(&mut self, channel_id: &str, name: String, cx: &mut Context<Self>) {
        match self.drop_request(channel_id, cx) {
            Some(before) => self.request_call(Method::DELETE, format!("/channels/{channel_id}"), None, before, cx),
            None => self.close_dm(channel_id, cx),
        }
        self.show_toast(format!("{name} reported"), cx);
    }

    // Discord asks before it takes a request out of spam, until told not to.
    pub(crate) fn mark_not_spam(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(forward) = self.prefs.not_spam_forwards {
            return self.take_out_of_spam(id, forward, cx);
        }
        let id = id.to_owned();
        let choices = cx.new(|_| NotSpam { forward: true, quiet: false });
        let picked: Entity<NotSpam> = choices.clone();
        self.confirm("Confirm this isn't spam", "Are you sure this message isn't spam?", "Confirm", move |this, _, cx| {
            let (forward, quiet) = (picked.read(cx).forward, picked.read(cx).quiet);
            if quiet {
                this.update_prefs(cx, |p| p.not_spam_forwards = Some(forward));
            }
            this.take_out_of_spam(&id, forward, cx);
        }, cx);
        self.set_dialog_view(choices.into());
        self.set_dialog_plain();
    }

    fn take_out_of_spam(&mut self, id: &str, forward: bool, cx: &mut Context<Self>) {
        self.accept_request(id, cx);
        let Some(client) = self.client.clone().filter(|_| forward) else { return };
        let id = id.to_owned();
        // Discord's client says nothing when this fails: the request is accepted either way.
        cx.background_spawn(async move {
            let message = opening_message(&client, &id).await?;
            let menu = client.call(Method::GET, format!("/reporting/menu/first_dm?variant={NOT_SPAM}"), None).await?;
            client.call(Method::POST, "/reporting/first_dm".into(), Some(not_spam_report(&menu, &message))).await
        })
        .detach(); // lint-allow(detached-task): three requests in turn, ended by the last or the first refusal, holding no entity
    }

    // Whether a DM's Report Spam has something to report: it's off until a message has loaded.
    pub(crate) fn has_message(&self, channel_id: &str) -> bool {
        self.feeds.get(channel_id).is_some_and(|f| !f.messages.is_empty())
    }
}

struct NotSpam {
    forward: bool,
    quiet: bool,
}

impl Render for NotSpam {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("NotSpam");
        let mark = |on: bool| if on { Check::On } else { Check::Off };
        let forward = ui::Checkbox::new("not-spam-forward-check").checked(mark(self.forward));
        let quiet = ui::Checkbox::new("not-spam-quiet-check").checked(mark(self.quiet));
        ui::col()
            .gap_2()
            .child(ui::pick_row("not-spam-forward", forward, "Help improve our spam filter by forwarding this message to Discord", None, cx).on_click(cx.listener(|this, _, _, cx| {
                this.forward = !this.forward;
                cx.notify();
            })))
            .child(ui::pick_row("not-spam-quiet", quiet, "Don't show this again", None, cx).on_click(cx.listener(|this, _, _, cx| {
                this.quiet = !this.quiet;
                cx.notify();
            })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_spam_reports_the_opening_message_from_the_first_node() {
        let message = Message { id: "m".into(), channel_id: "c".into(), ..Default::default() };
        let menu = json!({ "root_node_id": 7, "version": "1.0", "variant": "v", "language": "en" });
        let body = not_spam_report(&menu, &message);
        assert_eq!(body, json!({ "name": "first_dm", "channel_id": "c", "message_id": "m", "breadcrumbs": [7], "elements": {}, "language": "en", "version": "1.0", "variant": "v" }));
        assert!(not_spam_report(&json!({ "root_node_id": 7 }), &message).get("variant").is_none());
    }
}
