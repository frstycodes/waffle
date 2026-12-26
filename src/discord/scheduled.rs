// Answers to scheduled events and how far a server's events are read, as the gateway sends them.
use serde_json::Value;

use super::ReadState;

// Someone marking Interested or taking it back, on the whole series or on one date of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventAnswer {
    pub guild_id: String,
    pub event_id: String,
    pub user_id: String,
    // The date it's about; none for the event itself.
    pub exception_id: Option<String>,
    pub interested: bool,
    pub added: bool,
}

pub fn parse_event_answer(d: &Value, added: bool) -> EventAnswer {
    let text = |key: &str| d[key].as_str().unwrap_or_default().to_owned();
    EventAnswer {
        guild_id: text("guild_id"),
        event_id: text("guild_scheduled_event_id"),
        user_id: text("user_id"),
        exception_id: d["guild_scheduled_event_exception_id"].as_str().map(str::to_owned),
        interested: d["response"].as_u64().unwrap_or(1) == 1,
        added,
    }
}

// Read states Discord keeps per server for its events (read_state_type 1), keyed by server.
pub fn event_reads(entries: Option<&Vec<Value>>) -> Vec<(String, ReadState)> {
    let id = |v: &Value| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_u64()).unwrap_or(0);
    entries
        .into_iter()
        .flatten()
        .filter(|r| r["read_state_type"].as_u64() == Some(GUILD_EVENT_READS))
        .filter_map(|r| Some((r["id"].as_str()?.to_owned(), ReadState { last_read: id(&r["last_acked_id"]), mentions: r["badge_count"].as_u64().unwrap_or(0) as u32 })))
        .collect()
}

// The same for its onboarding questions (read_state_type 4). The other kinds (the notification centre, the old
// server home, message requests) mark nothing on a desktop.
pub fn question_reads(entries: Option<&Vec<Value>>) -> Vec<(String, u64)> {
    entries
        .into_iter()
        .flatten()
        .filter(|r| r["read_state_type"].as_u64() == Some(GUILD_QUESTION_READS))
        .filter_map(|r| Some((r["id"].as_str()?.to_owned(), super::snowflake(&r["last_acked_id"]))))
        .collect()
}

pub const GUILD_EVENT_READS: u64 = 1;
pub const GUILD_QUESTION_READS: u64 = 4;
