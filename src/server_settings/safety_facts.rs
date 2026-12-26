// Safety Setup's protections that Discord keeps on for every server: shown so an admin knows they're there.
use gpui_kit::{AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div};

use crate::{admin_dialog::RESTING, ui};

const JOINING: [(&str, Option<&str>); 2] = [("CAPTCHA suspicious accounts before they are able to join", None), ("CAPTCHA all accounts before they can join during a suspected raid", None)];
const MESSAGES: [(&str, Option<&str>); 4] = [
    ("Hide DMs from suspicious users", Some("Send suspicious DMs to a separate Spam Inbox. Members can send a scam report or move it back to Inbox.")),
    ("Filter DMs from unknown users", Some("Filter DMs from unknown users to Message Requests Inbox. Members must approve the request before they are able to respond.")),
    ("Warn members before they visit outbound links", None),
    ("Hide all messages from and delete suspected spammers", None),
];

fn rows(facts: &[(&'static str, Option<&'static str>)], cx: &App) -> AnyElement {
    let row = |(at, (title, detail)): (usize, &(&'static str, Option<&'static str>))| {
        let id = SharedString::from(format!("ss-always-{title}"));
        let mark = div().id(SharedString::from(format!("{id}-mark"))).flex_none().child(ui::Switch::new(SharedString::from(format!("{id}-switch"))).checked(true).opacity(RESTING)).tooltip(ui::Tooltip::text("This feature is on by default"));
        ui::Item::setting(id, at > 0, cx).child(ui::settings_text(*title, *detail, cx)).child(mark)
    };
    ui::Card::new(cx).children(facts.iter().enumerate().map(row)).into_any_element()
}

pub(super) fn groups(cx: &App) -> [AnyElement; 2] {
    [("Raid Protection and CAPTCHA", rows(&JOINING, cx)), ("DM and Spam Protection", rows(&MESSAGES, cx))].map(|(title, rows)| ui::settings_group(title, cx).child(rows).into_any_element())
}
