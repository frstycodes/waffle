// AutoMod's notices: its row, what it flagged and the actions offered under it.
use crate::ui::{Icon, OnPress as _};
use super::*;

// AutoMod's notices look like messages (types 24 and 36 to 39): its shield, its name in the brand ink and
// Discord's SYSTEM tag, then what happened.
pub(super) fn automod_row(message: &Message, ctx: &Rc<RowContext>, cx: &mut App) -> AnyElement {
    let muted = palette::muted(cx);
    let s = Sentence::new(&message.id, cx);
    let body: Vec<AnyElement> = match message.kind {
        24 if message.embeds.first().is_some_and(|e| e.safety_alert) => alerts::card(message, ctx, cx),
        24 => automod_action(message, ctx, cx),
        36 => vec![sentence_line(s.name(&message.author, ctx).text(&format!(" enabled security actions until {}.", security_until(&message.content))), None, cx).into_any_element()],
        37 => vec![sentence_line(s.name(&message.author, ctx).text(" disabled security actions."), None, cx).into_any_element()],
        38 => {
            let guild = ctx.notices.guild_name.clone().unwrap_or_default();
            vec![sentence_line(s.name(&message.author, ctx).text(&format!(" reported a raid in {guild}.")), None, cx).into_any_element()]
        }
        _ => vec![sentence_line(s.name(&message.author, ctx).text(" resolved an Activity Alert."), None, cx).into_any_element()],
    };
    let head = ui::row()
        .gap_2()
        .line_height(ui::LINE_LEAD)
        .child(div().text_size(ui::TEXT_MD).font_weight(FontWeight::MEDIUM).text_color(palette::accent_ink(cx)).child("AutoMod"))
        .child(ui::Badge::new("SYSTEM").variant(ui::BadgeVariant::Accent).icon(Glyph::Checkmark))
        .child(chat::dated(div().id(SharedString::from(format!("stamp-{}", message.id))), &message.timestamp).relative().top_px().whitespace_nowrap().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(chat::format_stamp(&message.timestamp)));
    let avatar = ui::row()
        .size(px(AVATAR))
        .flex_none()
        // lint-allow(raw-margin): optical, lines the shield's top with the name's cap height
        .mt_0p5()
        .rounded_full()
        .bg(palette::oklch(0.5, 0.13, 245.))
        .justify_center()
        .text_color(gpui_kit::white())
        .child(Icon::new(Glyph::Shield).size(ui::ICON_XL));
    ui::row().items_stretch()
        .id(SharedString::from(format!("msg-{}", message.id)))
        .w_full()
        .px(px(chat::GUTTER))
        .py(px(chat::ROW_PAD))
        .gap(px(chat::GUTTER))
        .text_size(ui::TEXT_SM)
        .text_color(muted)
        .child(avatar)
        .child(ui::col().min_h_0().flex_1().child(head).children(body))
        .into_any_element()
}

// Not verified: the format of `content`. Discord passes it to `new Date()`, read here as RFC 3339, and
// prints it as 2-digit month and day, numeric year, hour and minute ("11/24/2026, 11:00 PM" in en-US).
pub(super) fn security_until(content: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(content).map(|t| t.with_timezone(&chrono::Local).format(&format!("%m/%d/%Y, {}", crate::chat::time_format(false))).to_string()).unwrap_or_else(|_| content.to_owned())
}

pub(super) fn automod_field<'a>(message: &'a Message, name: &str) -> Option<&'a str> {
    message.embeds.first()?.fields.iter().find(|(n, _, _)| n == name).map(|(_, v, _)| v.as_str()).filter(|v| !v.is_empty())
}

// A blocked or flagged message: where, what was said with the keyword marked, which rule, and what a
// moderator can do about it.
pub(super) fn automod_action(message: &Message, ctx: &Rc<RowContext>, cx: &mut App) -> Vec<AnyElement> {
    let field = |name: &str| automod_field(message, name);
    let channel_id = field("channel_id").map(str::to_owned);
    let header = sentence_line(header(message, ctx, cx), None, cx);
    let flagged = message.embeds.first().and_then(|e| e.description.clone()).unwrap_or_default();
    let meta: Vec<String> = [("Keyword", field("keyword").map(str::to_owned)), ("Rule", field("rule_name").map(str::to_owned)), ("Timeout", field("timeout_duration").and_then(timeout_label)), ("Reason", field("quarantine_user").map(|part| profile_part(part).to_owned())), ("Reason", field("decision_reason").map(str::to_owned))]
        .into_iter()
        .filter_map(|(label, value)| Some(format!("{label}: {}", value?)))
        .collect();
    let mut out = vec![header.into_any_element(), flagged_card(message, &flagged, field("keyword_matched_content"), ctx, cx)];
    if !meta.is_empty() {
        out.push(div().pt_1p5().text_size(ui::TEXT_XS).child(meta.join(" · ")).into_any_element());
    }
    let done = field("alert_actions_execution").map(done_actions).unwrap_or_default();
    out.push(automod_actions(message, channel_id, field("flagged_message_id").map(str::to_owned), &done, ctx, cx));
    out
}

// What happened, after AutoMod's name. An app's message or form, a voice channel's status, a nickname and a
// quarantine each read differently from a member's message.
fn header(message: &Message, ctx: &Rc<RowContext>, cx: &App) -> Sentence {
    let field = |name: &str| automod_field(message, name);
    let s = Sentence::new(&message.id, cx);
    if let Some(copy) = field("quarantine_user").and_then(|_| profile_copy(field("quarantine_user_action"), field("block_profile_update_type"), field("quarantine_event"))) {
        return s.text(copy);
    }
    let channel = format!("#{}", field("channel_id").and_then(|id| ctx.channel_names.get(id)).map_or("unknown-channel", String::as_str));
    let did = |outcome: Option<&str>| if outcome == Some("blocked") { "has blocked" } else { "has flagged" };
    for (name, what) in [("voice_channel_status_outcome", "a voice channel status"), ("guild_room_note_outcome", "a Living Room note")] {
        if let Some(outcome) = field(name) {
            return s.text(&format!("{} {what} for ", did(Some(outcome)))).strong(&channel);
        }
    }
    let did = did(field("decision_outcome"));
    let Some(app) = field("application_name") else { return s.text(&format!("{did} a message in ")).strong(&channel) };
    let s = s.text(&format!("{did} ")).strong(app);
    match field("interaction_user_id").filter(|_| field("interaction_callback_type") == Some("MODAL")) {
        Some(user) => {
            let shown = if did == "has blocked" { "'s modal from being shown to " } else { "'s modal, shown to " };
            let user = ctx.name_for_id(user).unwrap_or_else(|| "Unknown user".to_owned());
            s.text(shown).strong(&user).text(". The interaction with ").strong(app).text(" was started by ").name(&message.author, ctx).text(".")
        }
        None => s.text("'s message in ").strong(&channel).text(", sent by ").name(&message.author, ctx),
    }
}

// Discord's lines for what AutoMod does about a profile rather than a message.
fn profile_copy(action: Option<&str>, update: Option<&str>, event: Option<&str>) -> Option<&'static str> {
    match (action?, update, event) {
        ("block_profile_update", Some("nickname_update"), _) => Some("blocked a nickname update"),
        ("block_profile_update", Some("nickname_reset"), _) => Some("blocked a nickname reset"),
        ("quarantine_user", _, Some("message_send")) => Some("quarantined a member at message send"),
        ("quarantine_user", _, Some("guild_join")) => Some("quarantined a member at server join"),
        ("quarantine_user", _, Some("username_update")) => Some("quarantined a member at username update"),
        ("quarantine_user", _, Some("clan_tag_update")) => Some("quarantined a member at tag adoption"),
        ("block_guest_join", ..) => Some("blocked a guest at server join"),
        _ => None,
    }
}

// The part of a profile a quarantine is about, as its Reason reads.
fn profile_part(part: &str) -> &'static str {
    match part {
        "nickname" => "Nickname",
        "display_name" => "Display Name",
        "clan_tag" => "Tag",
        _ => "Username",
    }
}

// What moderators already did about an alert.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Done {
    action: AlertAction,
    actor: String,
    at: String,
}

// The alert's `alert_actions_execution`, JSON inside its field: `actions` maps an action's number to who did it and when.
fn done_actions(field: &str) -> Vec<Done> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(field) else { return Vec::new() };
    let taken = |action: AlertAction| {
        let entry = &value["actions"][(action as u8).to_string()];
        Some(Done { action, actor: entry["actor"].as_str()?.to_owned(), at: entry["ts"].as_str().unwrap_or_default().to_owned() })
    };
    [AlertAction::SubmitFeedback, AlertAction::DeleteUserMessage, AlertAction::SetCompleted].into_iter().filter_map(taken).collect()
}

fn done_mark(done: &Done, key: &str, ctx: &Rc<RowContext>, cx: &App) -> AnyElement {
    let (glyph, did) = match done.action {
        AlertAction::DeleteUserMessage => (Glyph::Trash, "deleted message"),
        AlertAction::SetCompleted => (Glyph::Checkmark, "marked complete"),
        AlertAction::UnsetCompleted => (Glyph::Retry, "marked not complete"),
        AlertAction::SubmitFeedback => (Glyph::Flag, "reported issues"),
    };
    let when = chrono::DateTime::parse_from_rfc3339(&done.at).map(|at| chat::relative(chrono::Utc::now() - at.with_timezone(&chrono::Utc))).unwrap_or_default();
    let who = ctx.name_for_id(&done.actor).unwrap_or_else(|| "Unknown user".to_owned());
    div()
        .id(SharedString::from(format!("automod-done-{key}-{}", done.action as u8)))
        .text_color(palette::muted(cx))
        .child(Icon::new(glyph).size(ui::ICON_MD))
        .tooltip(ui::Tooltip::text(format!("{who} {did} {when}").trim_end().to_owned()))
        .into_any_element()
}

pub(super) fn flagged_card(message: &Message, text: &str, matched: Option<&str>, ctx: &Rc<RowContext>, cx: &App) -> AnyElement {
    let strong = palette::strong(cx);
    let mark = HighlightStyle { background_color: Some(palette::warning_ink(cx).opacity(0.26)), color: Some(strong), ..Default::default() };
    let highlights = matched.and_then(|m| keyword_range(text, m)).map(|r| vec![(r, mark)]).unwrap_or_default();
    let card = ui::row().items_stretch()
        .py_2p5()
        .px_3()
        .squircle(RADIUS_MD)
        .bg(strong.opacity(0.05))
        .gap_2p5()
        .child(ui::Avatar::new(message.author.avatar.clone(), 24.).flex_none())
        .child(
            ui::col().min_h_0()
                .flex_1()
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(strong).child(ctx.name_of(&message.author)))
                .child(div().text_color(palette::text(cx)).child(StyledText::new(text.to_owned()).with_highlights(highlights))),
        );
    div().pt_1p5().child(card).into_any_element()
}

// Where the matched words sit in the flagged text, ignoring case.
pub(super) fn keyword_range(text: &str, matched: &str) -> Option<std::ops::Range<usize>> {
    let at = text.to_ascii_lowercase().find(&matched.to_ascii_lowercase())?;
    Some(at..at + matched.len())
}

// Not verified: the unit. Discord's `timeout_duration` field is read as seconds.
pub(super) fn timeout_label(seconds: &str) -> Option<String> {
    let seconds: u64 = seconds.parse().ok()?;
    let (n, unit) = match seconds {
        0..60 => (seconds, "sec"),
        60..3600 => (seconds / 60, "min"),
        3600..86400 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    Some(format!("{n} {unit}{}", if n == 1 { "" } else { "s" }))
}

// Marking an alert completed, or taking that back once someone has.
fn completion(done: &[Done]) -> (&'static str, AlertAction) {
    match done.iter().any(|d| d.action == AlertAction::SetCompleted) {
        true => ("Mark Alert Not Completed", AlertAction::UnsetCompleted),
        false => ("Mark Alert Completed", AlertAction::SetCompleted),
    }
}

pub(super) fn automod_actions(message: &Message, channel_id: Option<String>, flagged_id: Option<String>, done: &[Done], ctx: &Rc<RowContext>, cx: &App) -> AnyElement {
    let key = &message.id;
    let (this, author) = (ctx.this(), message.author.clone());
    let actions = ui::Button::new(SharedString::from(format!("automod-actions-{key}"))).variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::Shield).size(ui::ICON_MD)).child("Actions").on_press(move |event, _, cx| {
        cx.stop_propagation();
        let at = event.position();
        this.update(cx, |this, cx| this.open_author_menu(author.clone(), at, cx)).ok();
    });
    let target = channel_id.zip(flagged_id);
    let jump = target.clone().map(|(channel_id, id)| {
        let (this, guild_id) = (ctx.this(), message.guild_id.clone());
        ui::Button::new(SharedString::from(format!("automod-jump-{key}"))).variant(ui::ButtonVariant::Secondary).child("Jump to Surrounding").on_click(move |_, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.open_message(guild_id.clone(), &channel_id, id.clone(), window, cx)).ok();
        })
    });
    let did = |action: AlertAction| done.iter().any(|d| d.action == action);
    let report = (!did(AlertAction::SubmitFeedback)).then(|| {
        let (this, alert) = (ctx.this(), message.clone());
        ui::Button::new(SharedString::from(format!("automod-report-{key}"))).variant(ui::ButtonVariant::Secondary).child("Report Issues").on_click(move |_, _, cx| {
            cx.stop_propagation();
            let alert = alert.clone();
            this.update(cx, |this, cx| this.report_automod(alert, cx)).ok();
        })
    });
    let target = target.filter(|(channel_id, _)| ctx.notices.moderated.contains(channel_id));
    let complete = target.as_ref().map(|_| {
        let (this, alert) = (ctx.this(), message.clone());
        let (label, action) = completion(done);
        ui::Button::new(SharedString::from(format!("automod-complete-{key}"))).variant(ui::ButtonVariant::Secondary).child(label).on_click(move |_, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.automod_alert_action(&alert, action, cx)).ok();
        })
    });
    let delete = target.filter(|_| !did(AlertAction::DeleteUserMessage)).map(|_| {
        let (this, alert) = (ctx.this(), message.clone());
        ui::Button::new(SharedString::from(format!("automod-delete-{key}"))).variant(ui::ButtonVariant::Secondary).child("Delete User's Message").on_click(move |_, _, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.automod_alert_action(&alert, AlertAction::DeleteUserMessage, cx)).ok();
        })
    });
    let marks = done.iter().map(|d| done_mark(d, key, ctx, cx));
    ui::row().pt_2().flex_wrap().gap_2().child(actions).children(jump).children(report).children(delete).children(complete).children(marks).into_any_element()
}

// Discord's alert actions on an AutoMod notice (POST /guilds/{id}/auto-moderation/alert-action), values from its client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AlertAction {
    SetCompleted = 1,
    UnsetCompleted = 2,
    DeleteUserMessage = 3,
    SubmitFeedback = 4,
}

impl Waffle {
    pub(crate) fn automod_alert_action(&mut self, alert: &Message, action: AlertAction, cx: &mut Context<Self>) {
        let Some(guild_id) = alert.guild_id.clone().or_else(|| self.guild_id.clone()) else { return };
        let body = serde_json::json!({ "message_id": alert.id, "channel_id": alert.channel_id, "alert_action_type": action as u8 });
        self.rest(crate::discord::Method::POST, format!("/guilds/{guild_id}/auto-moderation/alert-action"), Some(body), |_, _| {}, cx);
    }

    // Report Issues: Discord's "Did we get it wrong?" confirm, then the feedback alert action.
    fn report_automod(&mut self, alert: Message, cx: &mut Context<Self>) {
        let body = "Let us know if this message shouldn\u{2019}t have been caught so we can improve AutoMod for the future. By doing this, you are also sending the flagged message to Discord.";
        self.confirm("Did we get it wrong?", body, "Yes", move |this, _, cx| this.automod_alert_action(&alert, AlertAction::SubmitFeedback, cx), cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_actions_come_newest_kind_first_and_bad_json_is_none() {
        let field = r#"{"v":0,"actions":{"1":{"actor":"7","ts":"2026-11-21T12:00:00Z"},"3":{"actor":"8","ts":"2026-11-21T12:01:00Z"}}}"#;
        assert_eq!(done_actions(field).iter().map(|d| (d.action, d.actor.as_str())).collect::<Vec<_>>(), [(AlertAction::DeleteUserMessage, "8"), (AlertAction::SetCompleted, "7")]);
        assert_eq!(completion(&done_actions(field)), ("Mark Alert Not Completed", AlertAction::UnsetCompleted));
        assert_eq!(completion(&[]), ("Mark Alert Completed", AlertAction::SetCompleted));
        assert_eq!(done_actions("not json"), []);
        assert_eq!(done_actions(r#"{"actions":null}"#), []);
    }

    #[test]
    fn profile_actions_have_their_own_lines() {
        assert_eq!(profile_copy(Some("quarantine_user"), None, Some("guild_join")), Some("quarantined a member at server join"));
        assert_eq!(profile_copy(Some("block_profile_update"), Some("nickname_reset"), None), Some("blocked a nickname reset"));
        assert_eq!(profile_copy(Some("something new"), None, None), None);
        assert_eq!(profile_copy(None, None, None), None);
    }
}
