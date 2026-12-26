// REST calls whose refusal the caller words itself, by Discord's error code.
use serde_json::Value;

use crate::{
    Waffle,
    discord::{Client, Method},
};

const TRIES: usize = 3;
// The longest a rate limit is waited out before the refusal shows.
const MAX_WAIT_SECS: f64 = 10.;

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Refused {
    // Discord's JSON error code; None when it never answered.
    pub code: Option<u64>,
    pub text: String,
}

pub(crate) async fn coded(client: &Client, method: Method, path: String, body: Option<Value>, timer: &gpui_kit::BackgroundExecutor) -> Result<Value, Refused> {
    for attempt in 1.. {
        let (status, answer) = client.call_raw(method.clone(), path.clone(), body.clone()).await.map_err(|text| Refused { code: None, text })?;
        if (200..300).contains(&status) {
            return Ok(answer);
        }
        let wait = answer["retry_after"].as_f64().filter(|wait| status == 429 && *wait <= MAX_WAIT_SECS);
        let Some(wait) = wait.filter(|_| attempt < TRIES) else { return Err(refusal(status, &answer)) };
        timer.timer(std::time::Duration::from_secs_f64(wait.max(0.))).await;
    }
    Err(Refused::default())
}

fn refusal(status: u16, body: &Value) -> Refused {
    let text = body["message"].as_str().filter(|m| !m.is_empty()).map_or_else(|| format!("Discord answered {status}"), str::to_owned);
    Refused { code: body["code"].as_u64(), text }
}

impl Waffle {
    // The request that brings an archived thread back, which Discord's client sends before changing anything in
    // it. None: the channel is no thread, isn't archived, or is locked to you.
    pub(crate) fn unarchive_request(&self, channel_id: &str) -> Option<(String, Value)> {
        let (_, channel) = self.place_of(None, channel_id)?;
        let thread = channel.thread.as_ref().filter(|t| t.archived)?;
        let open = !thread.locked || self.can_in(channel_id, crate::discord::perm::MANAGE_THREADS);
        open.then(|| (format!("/channels/{channel_id}"), serde_json::json!({ "archived": false })))
    }
}

impl Waffle {
    // A change to something in `channel_id`: an archived thread is brought back first. A refusal shows as a toast.
    pub(crate) fn rest_in_thread(&mut self, channel_id: &str, method: Method, path: String, body: Option<Value>, cx: &mut gpui_kit::Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let unarchive = self.unarchive_request(channel_id);
        cx.spawn(async move |this, cx| {
            let timer = cx.background_executor().clone();
            if let Err(refused) = unarchived(&client, unarchive, method, path, body, &timer).await {
                this.update(cx, |this, cx| this.show_failure(refused.text, cx)).ok();
            }
        })
        // lint-allow(detached-task): ends when the request and its thread's return, and holds only a WeakEntity
        .detach();
    }
}

// Brings the thread back if it has to be, then sends the call.
pub(crate) async fn unarchived(client: &Client, unarchive: Option<(String, Value)>, method: Method, path: String, body: Option<Value>, timer: &gpui_kit::BackgroundExecutor) -> Result<Value, Refused> {
    if let Some((path, body)) = unarchive {
        coded(client, Method::PATCH, path, Some(body), timer).await?;
    }
    coded(client, method, path, body, timer).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_keeps_the_code_and_words() {
        let refused = refusal(400, &serde_json::json!({ "code": 30003, "message": "Maximum number of pins reached (50)" }));
        assert_eq!(refused, Refused { code: Some(30003), text: "Maximum number of pins reached (50)".into() });
        assert_eq!(refusal(502, &Value::Null), Refused { code: None, text: "Discord answered 502".into() });
    }
}
