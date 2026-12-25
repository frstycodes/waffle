// The interaction an app's message answers: who ran it, which command, and who installed the app.
use serde_json::Value;

use crate::discord::{User, parse_user};

/// Who ran the command a message answers.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct InteractionMeta {
    // Discord's interaction id: `Event::InteractionCreate` pairs it with the nonce we sent.
    pub id: String,
    pub user: User,
    // Only for slash commands: a component or modal reply has none.
    pub command: Option<String>,
    // `interaction_metadata.ephemerality_reason`: why an ephemeral reply is only yours (Discord's enum).
    #[serde(default)]
    pub ephemerality_reason: Option<u64>,
    // The server and the person that installed the app, by id: whichever let the command run.
    #[serde(default)]
    pub server_install: Option<String>,
    #[serde(default)]
    pub user_install: Option<String>,
}

// Discord keys installers by integration type (0 a server, 1 a person); "0" as a server's id is a DM with the app.
fn installed_by(meta: &Value, kind: &str) -> Option<String> {
    meta["authorizing_integration_owners"][kind].as_str().filter(|id| *id != "0").map(str::to_owned)
}

pub fn parse_interaction(m: &Value) -> Option<InteractionMeta> {
    let meta = if m["interaction_metadata"].is_object() { &m["interaction_metadata"] } else { &m["interaction"] };
    if !meta["user"].is_object() {
        return None;
    }
    // Discord's "used" header reads the legacy `interaction.name`; `interaction_metadata.name` is the fallback.
    let command = m["interaction"]["name"].as_str().or(meta["name"].as_str()).filter(|_| meta["type"].as_u64().unwrap_or(2) == 2).map(str::to_owned);
    Some(InteractionMeta {
        id: meta["id"].as_str().unwrap_or_default().to_owned(),
        user: parse_user(&meta["user"]),
        command,
        ephemerality_reason: m["interaction_metadata"]["ephemerality_reason"].as_u64(),
        server_install: installed_by(meta, "0"),
        user_install: installed_by(meta, "1"),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_answer_says_who_installed_the_app() {
        let answer = |owners: Value| parse_interaction(&json!({ "interaction_metadata": { "id": "7", "type": 2, "user": { "id": "1", "username": "wren" }, "authorizing_integration_owners": owners } })).expect("an interaction");
        let both = answer(json!({ "0": "90", "1": "1" }));
        assert_eq!((both.server_install.as_deref(), both.user_install.as_deref()), (Some("90"), Some("1")));
        let in_dm = answer(json!({ "0": "0" }));
        assert_eq!((in_dm.server_install, in_dm.user_install), (None, None));
    }
}
