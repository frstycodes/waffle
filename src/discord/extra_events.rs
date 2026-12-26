// Gateway events about your account, your servers' health and who is in them, and the batched forms of others.
use super::*;

pub(super) fn extra_event(kind: &str, d: &Value) -> Option<Event> {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    match kind {
        // `unavailable`: an outage on Discord's side; the server comes back with a GUILD_CREATE.
        "GUILD_DELETE" if d["unavailable"] == true => Some(Event::GuildOutage(d["id"].as_str()?.to_owned())),
        "GUILD_DELETE" => Some(Event::GuildDelete(d["id"].as_str()?.to_owned())),
        "CALL_CREATE" | "CALL_UPDATE" => Some(call(d)),
        "VOICE_STATE_UPDATE_BATCH" => Some(Event::Batch(list(&d["voice_states"]).iter().map(voice_state).collect())),
        "MESSAGE_POLL_VOTE_ADD_MANY" => {
            let of = |v: &Value| {
                let answer_id = v["answer_id"].as_u64().or(v["answer_id"].as_str().and_then(|id| id.parse().ok())).unwrap_or(0) as u32;
                strings(&v["users"]).into_iter().map(move |user_id| Event::PollVote { channel_id: s(&d["channel_id"]), message_id: s(&d["message_id"]), user_id, answer_id, added: true }).collect::<Vec<_>>()
            };
            Some(Event::Batch(list(&d["votes"]).iter().flat_map(of).collect()))
        }
        "GUILD_MEMBER_ADD" => Some(Event::MemberJoined { guild_id: d["guild_id"].as_str()?.to_owned(), user: parse_member_user(d, &d["user"], d["guild_id"].as_str()), roles: strings(&d["roles"]) }),
        "GUILD_MEMBER_REMOVE" => Some(Event::MemberLeft { guild_id: d["guild_id"].as_str()?.to_owned(), user_id: d["user"]["id"].as_str()?.to_owned() }),
        "GUILD_BAN_ADD" | "GUILD_BAN_REMOVE" => Some(Event::Ban { guild_id: d["guild_id"].as_str()?.to_owned(), user: parse_user(&d["user"]), added: kind == "GUILD_BAN_ADD" }),
        "WEBHOOKS_UPDATE" | "GUILD_INTEGRATIONS_UPDATE" | "INTEGRATION_CREATE" | "INTEGRATION_UPDATE" | "INTEGRATION_DELETE" | "INVITE_CREATE" | "INVITE_DELETE" | "AUTO_MODERATION_RULE_CREATE" | "AUTO_MODERATION_RULE_UPDATE" | "AUTO_MODERATION_RULE_DELETE" | "GUILD_PRUNE_UPDATE" | "GUILD_BULK_BAN_UPDATE" => {
            Some(Event::GuildAdmin { guild_id: d["guild_id"].as_str()?.to_owned(), kind: kind.to_owned(), data: d.clone() })
        }
        "GUILD_APPLICATION_COMMAND_INDEX_UPDATE" | "APPLICATION_COMMAND_PERMISSIONS_UPDATE" | "USER_APPLICATION_UPDATE" | "USER_APPLICATION_REMOVE" => Some(Event::CommandsChanged),
        "AUTO_MODERATION_MENTION_RAID_DETECTION" => {
            let raid = d["decision_id"].as_str().map(|id| MentionRaid { decision_id: id.to_owned(), until: iso_ms(&d["suspicious_mention_activity_until"]) });
            Some(Event::MentionRaid { guild_id: d["guild_id"].as_str()?.to_owned(), raid })
        }
        "USER_REQUIRED_ACTION_UPDATE" => Some(Event::RequiredAction(d["required_action"].as_str().map(str::to_owned))),
        "GUILD_JOIN_REQUEST_CREATE" | "GUILD_JOIN_REQUEST_UPDATE" => {
            let request = crate::joining::requests::JoinRequest::parse(&d["request"])?;
            Some(Event::JoinRequest { guild_id: request.guild_id.clone(), user_id: request.user_id.clone(), request: Some(request) })
        }
        "GUILD_JOIN_REQUEST_DELETE" => Some(Event::JoinRequest { guild_id: d["guild_id"].as_str()?.to_owned(), user_id: d["user_id"].as_str().map(str::to_owned), request: None }),
        "ACTIVITY_START" => {
            let (user_id, game) = (s(&d["user_id"]), s(&d["activity"]["name"]));
            // 0: playing.
            (d["activity"]["type"].as_u64() == Some(0) && !game.is_empty()).then_some(Event::ActivityStart { user_id, game })
        }
        "SAVED_MESSAGE_CREATE" | "SAVED_MESSAGE_DELETE" => Some(Event::SavedMessage { data: d.clone(), gone: kind == "SAVED_MESSAGE_DELETE" }),
        "GAME_RELATIONSHIP_ADD" | "GAME_RELATIONSHIP_REMOVE" => {
            let friend = if kind == "GAME_RELATIONSHIP_ADD" { Some(crate::user_menu::game_friends::GameFriend::parse(d)?) } else { None };
            Some(Event::GameFriend { friend, user_id: d["id"].as_str()?.to_owned(), app_id: d["application_id"].as_str()?.to_owned() })
        }
        "GUILD_FEATURE_ACK" if d["ack_type"].as_u64() == Some(GUILD_QUESTION_READS) => Some(Event::GuildQuestionsAck { guild_id: d["resource_id"].as_str()?.to_owned(), question_id: snowflake(&d["entity_id"]) }),
        "FRIEND_SUGGESTION_CREATE" => Some(Event::FriendSuggestion { added: Some(d.clone()), removed: None }),
        "FRIEND_SUGGESTION_DELETE" => Some(Event::FriendSuggestion { added: None, removed: Some(d["suggested_user_id"].as_str()?.to_owned()) }),
        _ => None,
    }
}

fn voice_state(v: &Value) -> Event {
    Event::VoiceState(parse_voice_state(v), v["session_id"].as_str().map(str::to_owned))
}

// Who is already in a DM call arrives with the call, before any of them moves.
fn call(d: &Value) -> Event {
    let channel_id = d["channel_id"].as_str().unwrap_or_default().to_owned();
    // `ongoing_rings` is keyed by person; `ringing` is the older list of the same.
    let ringing = match d["ongoing_rings"].as_object() {
        Some(rings) => rings.keys().cloned().collect(),
        None => strings(&d["ringing"]),
    };
    let states = d["voice_states"].as_array().into_iter().flatten().map(|v| {
        let state = parse_voice_state(v);
        Event::VoiceState(VoiceState { guild_id: None, channel_id: state.channel_id.or_else(|| Some(channel_id.clone())), ..state }, None)
    });
    let mut events: Vec<Event> = states.collect();
    let ring = Event::Call { channel_id, ringing, region: d["region"].as_str().filter(|r| !r.is_empty()).map(str::to_owned) };
    if events.is_empty() {
        return ring;
    }
    events.push(ring);
    Event::Batch(events)
}

/// A mention raid Discord is holding back in a server you moderate.
#[derive(Clone, Debug, PartialEq)]
pub struct MentionRaid {
    pub decision_id: String,
    // Unix milliseconds.
    pub until: Option<i64>,
}

/// READY's servers in an outage: listed with an id and nothing else.
pub(super) fn unavailable_guilds(guilds: &Value) -> Vec<String> {
    guilds.as_array().into_iter().flatten().filter(|g| g["unavailable"] == true).filter_map(|g| g["id"].as_str().map(str::to_owned)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_brings_who_is_already_in_it() {
        let d = json!({ "channel_id": "7", "ringing": ["1"], "voice_states": [{ "user_id": "2", "session_id": "s" }, { "user_id": "3", "channel_id": "7" }] });
        let Some(Event::Batch(events)) = extra_event("CALL_CREATE", &d) else { panic!("no batch") };
        let seated: Vec<_> = events.iter().filter_map(|e| if let Event::VoiceState(v, _) = e { Some((v.user_id.as_str(), v.channel_id.as_deref())) } else { None }).collect();
        assert_eq!(seated, [("2", Some("7")), ("3", Some("7"))]);
        assert!(matches!(events.last(), Some(Event::Call { ringing, .. }) if ringing == &["1"]));
        assert!(matches!(extra_event("CALL_UPDATE", &json!({ "channel_id": "7", "ongoing_rings": { "4": {} } })), Some(Event::Call { ringing, .. }) if ringing == ["4"]));
    }

    #[test]
    fn a_game_starting_and_onboarding_acks_are_read() {
        let started = |kind: u8| extra_event("ACTIVITY_START", &json!({ "user_id": "1", "activity": { "type": kind, "name": "Hades" } }));
        assert!(matches!(started(0), Some(Event::ActivityStart { game, .. }) if game == "Hades"));
        assert!(started(2).is_none(), "listening isn't playing");
        let ack = |kind: u8| extra_event("GUILD_FEATURE_ACK", &json!({ "ack_type": kind, "resource_id": "1", "entity_id": "9" }));
        assert!(matches!(ack(4), Some(Event::GuildQuestionsAck { question_id: 9, .. })));
        assert!(ack(3).is_none());
        let entries = vec![json!({ "id": "1", "read_state_type": 4, "last_acked_id": "7" }), json!({ "id": "1", "read_state_type": 5, "last_acked_id": "8" }), json!({ "id": "1", "last_message_id": "9" })];
        assert_eq!(question_reads(Some(&entries)), [("1".to_owned(), 7)]);
    }

    #[test]
    fn an_outage_isnt_leaving() {
        assert!(matches!(extra_event("GUILD_DELETE", &json!({ "id": "1", "unavailable": true })), Some(Event::GuildOutage(id)) if id == "1"));
        assert!(matches!(extra_event("GUILD_DELETE", &json!({ "id": "1" })), Some(Event::GuildDelete(_))));
        assert_eq!(unavailable_guilds(&json!([{ "id": "1", "unavailable": true }, { "id": "2", "name": "Night Owls" }])), ["1"]);
    }

    #[test]
    fn batched_votes_and_voice_states_unpack() {
        let votes = json!({ "channel_id": "1", "message_id": "2", "votes": [{ "answer_id": 1, "users": ["a", "b"] }, { "answer_id": 2, "users": ["c"] }] });
        assert!(matches!(extra_event("MESSAGE_POLL_VOTE_ADD_MANY", &votes), Some(Event::Batch(e)) if e.len() == 3));
        assert!(matches!(extra_event("VOICE_STATE_UPDATE_BATCH", &json!({ "voice_states": [{ "user_id": "a" }] })), Some(Event::Batch(e)) if e.len() == 1));
    }

    #[test]
    fn a_mention_raid_starts_and_ends() {
        let raid = |id: Value| extra_event("AUTO_MODERATION_MENTION_RAID_DETECTION", &json!({ "guild_id": "1", "decision_id": id, "suspicious_mention_activity_until": "2026-01-01T00:00:00Z" }));
        assert!(matches!(raid(json!("9")), Some(Event::MentionRaid { raid: Some(r), .. }) if r.until == Some(1_767_225_600_000)));
        assert!(matches!(raid(Value::Null), Some(Event::MentionRaid { raid: None, .. })));
    }
}
