//! A send Discord refused: what it said, whole, so the app can say it in the right words.
use super::*;

/// `code` is Discord's own number for the reason, `retry_after` how long it asks to wait, in seconds; `text` is
/// its message, or a plain account of a connection that failed (`status` 0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendError {
    pub status: u16,
    pub code: Option<u64>,
    pub retry_after: Option<f64>,
    pub text: String,
}

impl SendError {
    pub(super) fn of(status: u16, body: &Value) -> Self {
        Self { status, code: body["code"].as_u64(), retry_after: body["retry_after"].as_f64(), text: error_text(status, body) }
    }
}

impl From<String> for SendError {
    fn from(text: String) -> Self {
        Self { text, ..Default::default() }
    }
}

impl From<SendError> for String {
    fn from(error: SendError) -> Self {
        error.text
    }
}

impl Client {
    pub(super) async fn run_send(&self, req: transport::Request) -> Result<Value, SendError> {
        runtime().spawn(send_or_refusal(req)).await.map_err(|e| SendError::from(e.to_string()))?
    }

    async fn post_message(&self, channel_id: &str, body: &Value) -> Result<Message, SendError> {
        let _turn = self.turns.take(channel_id).await;
        let req = self.request(Method::POST, &format!("/channels/{channel_id}/messages")).json(body);
        let sent = self.run_send(req).await?;
        parse_message(&sent).ok_or_else(|| SendError::from("Unexpected response".to_owned()))
    }

    /// A message of text, stickers and files; `reply` is the message it answers and whether that pings.
    #[allow(clippy::too_many_arguments)]
    pub async fn post(&self, channel_id: &str, content: &str, stickers: &[String], files: &[Upload], nonce: &str, reply: Option<(&str, bool)>, options: SendOptions) -> Result<Message, SendError> {
        let uploaded = match files.is_empty() {
            true => Vec::new(),
            false => self.put_uploads(channel_id, files).await?,
        };
        let mut body = message_body(content, nonce, reply.map(|(id, _)| id), reply.is_some_and(|(_, ping)| ping), &uploaded);
        if !stickers.is_empty() {
            body["sticker_ids"] = serde_json::json!(stickers);
        }
        options.apply(&mut body);
        self.post_message(channel_id, &body).await
    }

    /// A voice message: `path` an Ogg Opus file, `waveform` its loudness from start to end.
    pub async fn post_voice(&self, channel_id: &str, path: &std::path::Path, secs: f64, waveform: &[u8], nonce: &str, reply: Option<(&str, bool)>) -> Result<Message, SendError> {
        use base64::Engine;
        let size = std::fs::metadata(path).map_err(|e| SendError::from(e.to_string()))?.len();
        let file = Upload { path: path.to_owned(), name: "voice-message.ogg".into(), size, description: None, spoiler: false, sent: Default::default() };
        let uploaded = self.put_uploads(channel_id, &[file]).await?;
        let mut body = message_body("", nonce, reply.map(|(id, _)| id), reply.is_some_and(|(_, ping)| ping), &uploaded);
        body["flags"] = json!(message_flag::IS_VOICE_MESSAGE);
        body["attachments"][0]["duration_secs"] = json!(secs);
        body["attachments"][0]["waveform"] = json!(base64::engine::general_purpose::STANDARD.encode(waveform));
        self.post_message(channel_id, &body).await
    }
}
