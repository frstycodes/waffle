// The message search endpoints: one server or DM by query string, every DM at once by body, and what they answer.
use std::time::Duration;

use serde_json::{Value, json};

use super::PAGE_SIZE;
use crate::discord::{Channel, Client, Message, Method, parse_message, parse_thread};

// The scope of a search through every DM.
pub const ALL_DMS: &str = "users/@me";
// The body `code` of an answer still building its index.
const INDEXING: u64 = 110_000;
const INDEX_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default)]
pub struct SearchPage {
    pub messages: Vec<Message>,
    pub total: u32,
    // The threads the hits are in, archived ones included.
    pub threads: Vec<Channel>,
    // Older messages are still being indexed: how many are so far.
    pub indexed: Option<u64>,
    // Where the next page starts, in a search through every DM.
    pub cursor: Option<Value>,
}

#[derive(Clone, Debug)]
pub enum Answer {
    Page(SearchPage),
    // Nothing is searchable yet: ask again after this long.
    Indexing(Duration),
}

impl Client {
    /// `scope` is `guilds/{id}`, `channels/{id}` for a DM, or `ALL_DMS`. `params` are Discord's search filters,
    /// the page and the sort (docs.discord.food, Search Guild Messages): 25 hits a page, `offset` in hits.
    pub async fn search(&self, scope: &str, content: &str, params: &[(String, String)], cursor: Option<Value>) -> Result<Answer, String> {
        if scope == ALL_DMS {
            let body = self.call(Method::POST, format!("/{ALL_DMS}/messages/search/tabs"), Some(tabs_body(content, params, cursor))).await?;
            return Ok(answer(&body, &body["tabs"]["messages"]));
        }
        let mut query = percent_encoding::utf8_percent_encode(content, percent_encoding::NON_ALPHANUMERIC).to_string();
        if !query.is_empty() {
            query.insert_str(0, "content=");
        }
        for (name, value) in params {
            let and = if query.is_empty() { "" } else { "&" };
            query.push_str(&format!("{and}{name}={}", percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC)));
        }
        let body = self.call(Method::GET, format!("/{scope}/messages/search?{query}"), None).await?;
        Ok(answer(&body, &body))
    }
}

// Discord's body for a search through every DM: one tab, its filters as lists.
fn tabs_body(content: &str, params: &[(String, String)], cursor: Option<Value>) -> Value {
    let mut tab = json!({ "limit": PAGE_SIZE, "cursor": cursor });
    let mut nsfw = false;
    if !content.is_empty() {
        tab["content"] = json!(content);
    }
    for (name, value) in params {
        match name.as_str() {
            "include_nsfw" => nsfw = value == "true",
            "offset" => {}
            "max_id" | "min_id" | "sort_by" | "sort_order" => tab[name] = json!(value),
            "pinned" => tab[name] = json!(value == "true"),
            _ => match tab[name].as_array_mut() {
                Some(list) => list.push(json!(value)),
                None => tab[name] = json!([value]),
            },
        }
    }
    json!({ "tabs": { "messages": tab }, "track_exact_total_hits": true, "include_nsfw": nsfw })
}

// `outer` says how the index stands, `found` holds the hits.
fn answer(outer: &Value, found: &Value) -> Answer {
    if outer["code"].as_u64() == Some(INDEXING) {
        let wait = outer["retry_after"].as_f64().filter(|s| s.is_finite() && *s > 0.).map_or(INDEX_WAIT, |s| Duration::from_secs_f64(s.min(60.)));
        return Answer::Indexing(wait);
    }
    // Each hit is a small array of messages around the match; the match is the one marked `hit`.
    let hit = |around: &Value| around.as_array().and_then(|a| a.iter().find(|m| m["hit"] == true).or_else(|| a.first())).and_then(parse_message);
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    Answer::Page(SearchPage {
        messages: list(&found["messages"]).iter().filter_map(hit).collect(),
        total: found["total_results"].as_u64().unwrap_or(0) as u32,
        threads: list(&found["threads"]).iter().filter_map(|t| parse_thread(t, t["guild_id"].as_str().unwrap_or_default())).collect(),
        indexed: (outer["doing_deep_historical_index"] == true).then(|| outer["documents_indexed"].as_u64().unwrap_or(0)),
        cursor: Some(&found["cursor"]).filter(|c| c.as_object().is_some_and(|c| !c.is_empty())).cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_being_built_is_not_an_empty_answer() {
        let body = json!({ "code": 110000, "message": "Index not yet available", "retry_after": 2.5, "documents_indexed": 0 });
        assert!(matches!(answer(&body, &body), Answer::Indexing(wait) if wait == Duration::from_millis(2500)));
    }

    #[test]
    fn a_page_keeps_its_threads_and_cursor() {
        let body = json!({ "doing_deep_historical_index": true, "documents_indexed": 1200 });
        let found = json!({ "messages": [], "total_results": 40, "cursor": { "type": "timestamp", "timestamp": "1" }, "threads": [{ "id": "7", "type": 11, "name": "Waffle irons", "guild_id": "1", "parent_id": "2" }] });
        let Answer::Page(page) = answer(&body, &found) else { panic!("a page") };
        assert_eq!((page.total, page.indexed, page.cursor.is_some()), (40, Some(1200), true));
        assert_eq!(page.threads.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Waffle irons"]);
    }

    #[test]
    fn a_search_through_every_dm_sends_lists() {
        let params = [("author_id", "8"), ("author_id", "9"), ("sort_by", "timestamp"), ("include_nsfw", "true")].map(|(n, v)| (n.to_owned(), v.to_owned()));
        let body = tabs_body("dodge", &params, None);
        assert_eq!(body["tabs"]["messages"], json!({ "limit": 25, "cursor": null, "content": "dodge", "author_id": ["8", "9"], "sort_by": "timestamp" }));
        assert_eq!(body["include_nsfw"], true);
    }
}
