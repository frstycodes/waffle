//! Commands apps add to a person's or a message's menu.
use serde_json::{Value, json};

use super::{AppCommand, Origin, envelope};

/// Where an app's command is offered, besides the slash list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    User,
    Message,
}

impl CommandKind {
    pub(super) fn from_wire(kind: u64) -> Option<Self> {
        match kind {
            2 => Some(Self::User),
            3 => Some(Self::Message),
            _ => None,
        }
    }

    fn wire(self) -> u64 {
        match self {
            Self::User => 2,
            Self::Message => 3,
        }
    }
}

/// A command picked from the menu of the person or message `target_id`.
/// Not verified: whether Discord's client sends an `analytics_location` for these.
pub fn menu_body(command: &AppCommand, kind: CommandKind, target_id: &str, origin: &Origin) -> Value {
    let mut data = json!({
        "version": command.version,
        "id": command.id,
        "name": command.path[0],
        "type": kind.wire(),
        "target_id": target_id,
        "options": [],
        "application_command": command.raw,
        "attachments": [],
    });
    if let Some(guild_id) = &command.guild_id {
        data["guild_id"] = json!(guild_id);
    }
    envelope(2, &command.application_id, origin, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_commands::parse_index;

    #[test]
    fn a_menu_command_goes_out_with_what_it_was_run_on() {
        let index = parse_index(&json!({ "application_commands": [{ "id": "3", "application_id": "9", "version": "v3", "type": 3, "name": "Report", "description": "" }] }));
        let (kind, report) = &index.menus[0];
        assert_eq!((*kind, report.name()), (CommandKind::Message, "Report".to_owned()));
        let body = menu_body(report, *kind, "m1", &Origin { channel_id: "c", guild_id: Some("g"), session_id: "s", nonce: "n" });
        assert_eq!((&body["type"], &body["data"]["type"], &body["data"]["target_id"]), (&json!(2), &json!(3), &json!("m1")));
        assert_eq!(body["data"]["options"], json!([]));
    }
}
