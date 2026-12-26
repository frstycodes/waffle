use super::*;

const AT: &str = "2026-11-21T12";

fn notice(minute: u32, kind: u8, author: &User, content: &str) -> Message {
    Message {
        id: format!("7{minute:03}"),
        channel_id: "general".into(),
        guild_id: Some("1".into()),
        author: author.clone(),
        content: content.into(),
        timestamp: format!("{AT}:{minute:02}:00Z"),
        kind,
        ..Default::default()
    }
}

// `system-messages-more`: the rarer lines (apps added, removed and upgraded, one deleted, a linked channel, a
// message from a game, applications, a voice hangout under way and over, a friend accepted), a type nobody knows,
// a thread not loaded, and a join with reactions, held as if the pointer were on it so its toolbar shows.
pub(super) fn rare_lines() -> Vec<Message> {
    let (ana, wren) = (user("20971520", "Ana"), user("8388608", "Wren"));
    let app = |message: Message, name: &str| Message { application_name: Some(name.into()), ..message };
    let hangout = |minute: u32, participants: &[&str], ended: Option<String>| Message {
        hangout: Some(crate::discord::CallRecord { participants: participants.iter().map(|id| id.to_string()).collect(), ended }),
        ..notice(minute, 65, &wren, "")
    };
    let welcomed = Message {
        reactions: vec![Reaction { emoji: Emoji::unicode("👋"), count: 4, me: true, burst_count: 0 }, Reaction { emoji: Emoji::unicode("🧇"), count: 2, me: false, burst_count: 0 }],
        ..notice(50, 7, &ana, "")
    };
    vec![
        app(notice(1, 33, &ana, ""), "Statsy"),
        app(notice(2, 34, &ana, ""), "Statsy"),
        notice(3, 33, &ana, ""),
        app(notice(4, 32, &wren, ""), "Raidbot"),
        notice(5, 32, &wren, ""),
        app(notice(6, 49, &wren, ""), "Ashen Peaks"),
        app(notice(7, 51, &ana, ""), "Ashen Peaks"),
        notice(8, 52, &ana, ""),
        notice(9, 53, &ana, ""),
        notice(10, 54, &ana, ""),
        hangout(11, &[], None),
        hangout(12, &["4194304", "12582912", "20971520"], Some(format!("{AT}:52:00Z"))),
        notice(13, 67, &ana, "we met at the waffle stand"),
        notice(14, 200, &ana, ""),
        Message { reference_channel: Some("not-loaded".into()), ..notice(15, 18, &wren, "a thread nobody opened yet") },
        welcomed,
    ]
}

// `system-messages-alerts`: AutoMod's safety cards, an app's blocked message and form, a quarantine, a voice status,
// and a flagged message moderators already dealt with (no Delete, three marks).
pub(super) fn alert_lines() -> Vec<Message> {
    let mod_of = |minute: u32, author: &User, alert: bool, text: Option<&str>, fields: &[(&str, &str)]| Message {
        embeds: vec![Embed { safety_alert: alert, description: text.map(str::to_owned), fields: fields.iter().map(|(name, value)| (name.to_string(), value.to_string(), false)).collect(), ..Default::default() }],
        ..notice(minute, 24, author, "")
    };
    let (ana, wren) = (user("20971520", "Ana"), user("8388608", "Wren"));
    let raid = ("raid_datetime", "2026-11-21T11:48:00Z");
    let done = r#"{"v":0,"actions":{"1":{"actor":"8388608","ts":"2026-11-21T12:20:00Z"},"3":{"actor":"8388608","ts":"2026-11-21T12:19:00Z"},"4":{"actor":"4194304","ts":"2026-11-21T12:21:00Z"}}}"#;
    vec![
        mod_of(1, &wren, true, None, &[("notification_type", "activity_alerts_enabled"), ("action_by_user_id", "8388608")]),
        mod_of(2, &wren, true, None, &[("notification_type", "raid"), ("raid_type", "JOIN_RAID"), ("join_attempts", "140"), raid]),
        mod_of(3, &wren, true, None, &[("raid_type", "DM_RAID"), ("dms_sent", "2300"), ("resolved_reason", "DM_SPAM"), raid]),
        mod_of(4, &wren, true, None, &[("notification_type", "mention_raid"), ("decision_id", "1"), raid]),
        mod_of(5, &wren, true, None, &[("notification_type", "interaction_blocked")]),
        mod_of(6, &ana, false, Some("free nitro"), &[("channel_id", "general"), ("application_name", "Statsy"), ("decision_outcome", "blocked"), ("rule_name", "Block scam links")]),
        mod_of(7, &ana, false, Some("free nitro"), &[("channel_id", "general"), ("application_name", "Statsy"), ("interaction_callback_type", "MODAL"), ("interaction_user_id", "8388608"), ("rule_name", "Block scam links")]),
        mod_of(8, &ana, false, Some("nitro giveaway"), &[("quarantine_user", "nickname"), ("quarantine_user_action", "quarantine_user"), ("quarantine_event", "guild_join"), ("rule_name", "Block names")]),
        mod_of(9, &ana, false, Some("free nitro in here"), &[("channel_id", "general"), ("voice_channel_status_outcome", "blocked"), ("rule_name", "Block scam links")]),
        mod_of(10, &ana, false, Some("free nitro at discord-gift.ru"), &[("channel_id", "general"), ("flagged_message_id", "1"), ("decision_outcome", "flagged"), ("rule_name", "Block scam links"), ("alert_actions_execution", done)]),
    ]
}
