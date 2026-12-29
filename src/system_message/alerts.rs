// AutoMod's safety alerts: raids, mention raids, alerts switched on, and an app's blocked answer, as cards under its name.
use chrono::{DateTime, Utc};

use super::*;
use crate::{
    discord::Method,
    menu::item,
    security_actions::{RESOLUTIONS, resolve_alert},
    server_settings::access::Page,
    ui::{Notice, OnPress as _},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alert {
    Joins,
    Dms,
    Mentions,
    Enabled,
    AppBlocked,
    Unsupported,
}

// `kind` is the alert's `notification_type`; an alert without one is a raid.
fn alert(kind: Option<&str>, raid: Option<&str>) -> Alert {
    match (kind, raid) {
        (None | Some("raid"), Some("DM_RAID")) => Alert::Dms,
        (None | Some("raid"), _) => Alert::Joins,
        (Some("mention_raid"), _) => Alert::Mentions,
        (Some("activity_alerts_enabled"), _) => Alert::Enabled,
        (Some("interaction_blocked"), _) => Alert::AppBlocked,
        (Some(_), _) => Alert::Unsupported,
    }
}

impl Alert {
    fn look(self) -> (Notice, Glyph, &'static str) {
        match self {
            Alert::Joins => (Notice::Danger, Glyph::WarningCircle, "Unusual Join Activity Detected"),
            Alert::Dms => (Notice::Danger, Glyph::WarningCircle, "Unusual DM Activity Detected"),
            Alert::Mentions => (Notice::Danger, Glyph::WarningCircle, "Unusual Mention Activity Detected"),
            Alert::Enabled => (Notice::Success, Glyph::Info, "Activity Alerts Enabled"),
            Alert::AppBlocked => (Notice::Info, Glyph::WarningCircle, "App Action Blocked"),
            Alert::Unsupported => (Notice::Info, Glyph::WarningCircle, "Unsupported Message"),
        }
    }
}

fn resolution(reason: Option<&str>) -> &'static str {
    let Some(reason) = reason else { return "Mark as resolved" };
    RESOLUTIONS.iter().find(|(value, ..)| *value == reason).map_or("Resolved: Other", |(_, _, label)| label)
}

pub(super) fn card(message: &Message, ctx: &Rc<RowContext>, cx: &mut App) -> Vec<AnyElement> {
    let field = |name: &str| automod_field(message, name);
    let alert = alert(field("notification_type"), field("raid_type"));
    let (kind, glyph, title) = alert.look();
    let began = field("raid_datetime").and_then(|at| DateTime::parse_from_rfc3339(at).ok());
    let ago = |at: DateTime<chrono::FixedOffset>| chat::relative(Utc::now() - at.with_timezone(&Utc));
    let facts: Vec<String> = match alert {
        Alert::Joins | Alert::Dms | Alert::Mentions => [
            field("join_attempts").map(|n| format!("~{n} Joins Actioned")),
            field("dms_sent").map(|n| format!("~{n} DMs Detected")),
            began.map(ago),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Alert::Enabled => {
            let by = field("action_by_user_id").and_then(|id| ctx.name_for_id(id)).map(|name| format!("Enabled by @{name}"));
            by.into_iter().chain(DateTime::parse_from_rfc3339(&message.timestamp).ok().map(ago)).collect()
        }
        Alert::AppBlocked | Alert::Unsupported => Vec::new(),
    };
    let body = match alert {
        Alert::Joins | Alert::Dms => began.and_then(|at| chat::full_stamp(&at.to_rfc3339())).map(|at| format!("Activity began on {at}. Discord is serving CAPTCHA to all joiners and blocks suspicious joins and DMs. Enable security actions and review members, if needed.")).unwrap_or_default(),
        Alert::Mentions => "We're restricting some messages due to a potential mention raid.".to_owned(),
        Alert::Enabled => "New and improved Activity Alerts are monitoring your server safety. AutoMod will send a message here if there is any DM or join activity that exceed what is normal for your server.".to_owned(),
        Alert::AppBlocked => "The application's response contained content blocked by this server.".to_owned(),
        Alert::Unsupported => "Your Discord client doesn\u{2019}t support this message type. Please update it to see this message.".to_owned(),
    };
    let text = [facts.join(" · "), body].into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    let card = match alert {
        Alert::Joins | Alert::Dms if ctx.notices.guards => ui::Alert::with_actions(kind, glyph, title, text, raid_buttons(message, ctx), cx),
        Alert::Mentions if ctx.notices.manages => ui::Alert::with_actions(kind, glyph, title, text, mention_buttons(message, ctx), cx),
        _ => ui::Alert::new(kind, glyph, title, text, cx),
    };
    // Discord says so in words only beside a raid.
    let lead = matches!(alert, Alert::Joins | Alert::Dms).then(|| sentence_line(Sentence::new(&message.id, cx).text("safety alert!"), None, cx).into_any_element());
    lead.into_iter().chain([div().pt_1p5().child(card).into_any_element()]).collect()
}

fn button(what: &str, message: &Message) -> ui::Button {
    ui::Button::new(SharedString::from(format!("alert-{what}-{}", message.id))).variant(ui::ButtonVariant::Secondary)
}

fn buttons(each: impl IntoIterator<Item = ui::Button>) -> Div {
    ui::row().pt_2().flex_wrap().gap_2().children(each)
}

fn raid_buttons(message: &Message, ctx: &Rc<RowContext>) -> Div {
    let (this, author) = (ctx.this(), message.author.clone());
    let actions = button("actions", message).child(Icon::new(Glyph::Shield).size(ui::ICON_MD)).child("Actions").on_press(move |event, _, cx| {
        cx.stop_propagation();
        let at = event.position();
        this.update(cx, |this, cx| this.open_author_menu(author.clone(), at, cx)).ok();
    });
    let (this, alert) = (ctx.this(), message.clone());
    let resolve = button("resolve", message).child(resolution(automod_field(message, "resolved_reason"))).on_press(move |event, _, cx| {
        cx.stop_propagation();
        let at = event.position();
        let entries = RESOLUTIONS
            .iter()
            .map(|(reason, label, _)| {
                let alert = alert.clone();
                item(*label, move |this, _, cx| this.resolve_raid(&alert, reason, cx)).entry()
            })
            .collect();
        this.update(cx, |this, cx| this.open_menu(at, entries, cx)).ok();
    });
    let (this, alert) = (ctx.this(), message.clone());
    let security = button("security", message).child("Security Actions").on_click(move |_, _, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| {
            let Some(guild_id) = alert.guild_id.clone().or_else(|| this.guild_id.clone()) else { return };
            this.open_security_actions(guild_id, cx);
        })
        .ok();
    });
    buttons([actions, security, resolve])
}

fn mention_buttons(message: &Message, ctx: &Rc<RowContext>) -> Div {
    let (this, alert) = (ctx.this(), message.clone());
    let lift = button("lift", message).child("Remove Restrictions").on_click(move |_, _, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| this.lift_mention_raid(&alert, cx)).ok();
    });
    let (this, alert) = (ctx.this(), message.clone());
    let settings = button("settings", message).child("Configure Settings").on_click(move |_, window, cx| {
        cx.stop_propagation();
        this.update(cx, |this, cx| {
            let Some(guild_id) = alert.guild_id.clone().or_else(|| this.guild_id.clone()) else { return };
            this.open_server_settings(guild_id, window, cx);
            this.open_server_page(Page::AutoMod, cx);
        })
        .ok();
    });
    buttons([lift, settings])
}

impl Waffle {
    // Tells Discord how the raid was settled; the alert comes back changed through the gateway.
    fn resolve_raid(&mut self, alert: &Message, reason: &str, cx: &mut Context<Self>) {
        let Some(guild_id) = alert.guild_id.clone().or_else(|| self.guild_id.clone()) else { return };
        let call = resolve_alert(&guild_id, Some(&alert.id), reason);
        self.rest(call.method, call.path, call.body, |_, _| {}, cx);
    }

    fn lift_mention_raid(&mut self, alert: &Message, cx: &mut Context<Self>) {
        let Some(guild_id) = alert.guild_id.clone().or_else(|| self.guild_id.clone()) else { return };
        let body = "Are you sure you want to remove all message restrictions that were placed on this server due to a suspected mention raid?";
        self.confirm(
            "Remove Mention Raid Restrictions",
            body,
            "Confirm",
            move |this, _, cx| {
                let ended = guild_id.clone();
                this.rest(Method::POST, format!("/guilds/{guild_id}/auto-moderation/clear-mention-raid"), None, move |this, cx| {
                    this.notices.raids.remove(&ended);
                    this.redraw(Column::Main, cx);
                }, cx);
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_are_told_apart() {
        assert_eq!(alert(None, None), Alert::Joins);
        assert_eq!(alert(None, Some("DM_RAID")), Alert::Dms);
        assert_eq!(alert(Some("raid"), Some("JOIN_RAID")), Alert::Joins);
        assert_eq!(alert(Some("mention_raid"), None), Alert::Mentions);
        assert_eq!(alert(Some("something new"), None), Alert::Unsupported);
    }

    #[test]
    fn a_settled_raid_says_how() {
        assert_eq!(resolution(None), "Mark as resolved");
        assert_eq!(resolution(Some("DM_SPAM")), "Resolved: DM spam");
        assert_eq!(resolution(Some("anything else")), "Resolved: Other");
    }
}
