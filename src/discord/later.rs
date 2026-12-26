//! Messages Discord sends for you at a time you pick.
use chrono::{DateTime, Utc};

use super::*;

/// One waiting to go out, or that couldn't.
#[derive(Clone, Debug, PartialEq)]
pub struct LaterMessage {
    pub id: String,
    pub channel_id: String,
    pub content: String,
    pub flags: u64,
    pub at: DateTime<Utc>,
    pub files: Vec<String>,
    // The question, when it's a poll.
    pub poll: Option<String>,
    pub state: LaterState,
}

/// How a scheduled message stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaterState {
    #[default]
    Waiting,
    // Your account may not schedule messages any more.
    Denied,
    Failed,
}

impl LaterState {
    fn parse(state: &Value) -> Self {
        match state.as_u64() {
            None | Some(0) => Self::Waiting,
            Some(3) => Self::Denied,
            Some(_) => Self::Failed,
        }
    }

    pub fn failed(self) -> Option<&'static str> {
        match self {
            Self::Waiting => None,
            Self::Denied => Some("Message could not be sent, permission was denied"),
            Self::Failed => Some("Message could not be sent"),
        }
    }
}

impl LaterMessage {
    pub(super) fn parse(v: &Value) -> Option<Self> {
        let args = &v["create_args"];
        Some(Self {
            id: v["scheduled_message_id"].as_str()?.to_owned(),
            channel_id: args["channel_id"].as_str()?.to_owned(),
            content: args["content"].as_str().unwrap_or_default().to_owned(),
            flags: args["flags"].as_u64().unwrap_or(0),
            at: DateTime::parse_from_rfc3339(v["send_at_timestamp"].as_str()?).ok()?.with_timezone(&Utc),
            files: v["attachment_uploads"].as_array().into_iter().flatten().filter_map(|f| f["filename"].as_str()).map(str::to_owned).collect(),
            poll: args["poll"]["question"]["text"].as_str().map(str::to_owned),
            state: LaterState::parse(&v["state"]),
        })
    }
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

const LATER: &str = "/users/@me/scheduled-messages";
/// Discord's refusal once as many wait as you may have.
pub const TOO_MANY_LATER: u64 = 640003;

/// How many can wait at once.
pub fn later_limit(premium_type: u8) -> usize {
    if premium_type == 2 { 25 } else { 1 }
}

impl Client {
    /// `reply`: the message answered and whether that pings.
    pub async fn send_later(&self, channel_id: &str, content: &str, files: &[Upload], reply: Option<(&str, bool)>, options: SendOptions, at: DateTime<Utc>) -> Result<Option<LaterMessage>, SendError> {
        let uploaded = match files.is_empty() {
            true => Vec::new(),
            false => self.put_uploads(channel_id, files).await?,
        };
        let mut body = message_body(content, "", reply.map(|(id, _)| id), reply.is_some_and(|(_, ping)| ping), &uploaded);
        options.apply(&mut body);
        if let Some(fields) = body.as_object_mut() {
            fields.remove("nonce");
            fields.entry("attachments").or_insert_with(|| json!([]));
        }
        self.post_later(channel_id, body, at).await
    }

    pub async fn send_poll_later(&self, channel_id: &str, poll: &PollDraft, at: DateTime<Utc>) -> Result<Option<LaterMessage>, SendError> {
        self.post_later(channel_id, json!({ "content": "", "attachments": [], "poll": poll.body() }), at).await
    }

    async fn post_later(&self, channel_id: &str, mut body: Value, at: DateTime<Utc>) -> Result<Option<LaterMessage>, SendError> {
        body["channel_id"] = json!(channel_id);
        body["scheduled_timestamp"] = json!(stamp(at));
        let made = self.run_send(self.request(Method::POST, LATER).json(&body)).await?;
        Ok(LaterMessage::parse(&made))
    }

    pub async fn later_messages(&self) -> Result<Vec<LaterMessage>, String> {
        let list = self.run(self.request(Method::GET, LATER)).await?;
        Ok(list.as_array().into_iter().flatten().filter_map(LaterMessage::parse).collect())
    }

    pub async fn change_later(&self, message: &LaterMessage) -> Result<(), String> {
        let body = json!({ "scheduled_timestamp": stamp(message.at), "content": message.content, "flags": message.flags });
        self.run(self.request(Method::PATCH, &format!("{LATER}/{}", message.id)).json(&body)).await.map(drop)
    }

    pub async fn cancel_later(&self, id: &str) -> Result<(), String> {
        self.run(self.request(Method::DELETE, &format!("{LATER}/{id}"))).await.map(drop)
    }

    pub async fn send_later_now(&self, id: &str) -> Result<(), String> {
        self.run(self.request(Method::POST, &format!("{LATER}/{id}/send"))).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_message_reads_from_its_create_args() {
        let v = json!({ "scheduled_message_id": "7", "user_id": "1", "send_at_timestamp": "2026-12-26T09:00:00+00:00", "state": 3,
            "create_args": { "channel_id": "3", "content": "morning", "flags": 4096 }, "attachment_uploads": [{ "filename": "a.png", "uploaded_filename": "x/a.png" }] });
        let message = LaterMessage::parse(&v).unwrap();
        assert_eq!((message.id.as_str(), message.channel_id.as_str(), message.content.as_str(), message.flags), ("7", "3", "morning", 4096));
        assert_eq!(message.files, ["a.png"]);
        assert_eq!(message.state, LaterState::Denied);
        assert_eq!([0, 5].map(|state| LaterState::parse(&json!(state))), [LaterState::Waiting, LaterState::Failed]);
        assert_eq!(stamp(message.at), "2026-12-26T09:00:00.000Z");
        assert_eq!((LaterMessage::parse(&json!({})), message.poll), (None, None));
    }

    #[test]
    fn a_waiting_poll_shows_its_question() {
        let poll = PollDraft { question: "Lunch?".into(), answers: vec![("Yes".into(), None), ("No".into(), Some(Emoji::unicode("👎")))], hours: 24, multiselect: false };
        let v = json!({ "scheduled_message_id": "8", "send_at_timestamp": "2026-12-26T09:00:00+00:00", "create_args": { "channel_id": "3", "poll": poll.body() } });
        assert_eq!(LaterMessage::parse(&v).and_then(|m| m.poll).as_deref(), Some("Lunch?"));
        assert_eq!((later_limit(0), later_limit(2)), (1, 25));
    }
}
