// Age-restricted commands: where Discord lists them, and where it leaves them out.
use super::*;

// In a server the channel has to be age-restricted; in a DM it's the account's setting. Never without the age for it.
fn allowed(of_age: bool, channel_nsfw: Option<bool>, setting: bool) -> bool {
    of_age && channel_nsfw.unwrap_or(setting)
}

pub(super) fn is_adult(command: &AppCommand) -> bool {
    command.raw["nsfw"] == true
}

impl Waffle {
    pub(super) fn takes_adult_commands(&self) -> bool {
        let here = self.compose_channel();
        let nsfw = self.guild().map(|guild| {
            // A thread is as restricted as the channel it's in.
            here.is_some_and(|c| c.props.nsfw || c.thread.is_some() && c.parent_id.as_deref().and_then(|id| guild.channel(id)).is_some_and(|p| p.props.nsfw))
        });
        allowed(self.my_account.nsfw_allowed == Some(true), nsfw, self.account_settings.pick(crate::settings::proto::picks::Pick::AdultAppCommands) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_speaks_only_for_dms() {
        assert!(allowed(true, None, true));
        assert!(!allowed(true, None, false));
        assert!(allowed(true, Some(true), false));
        assert!(!allowed(true, Some(false), true));
        assert!(!allowed(false, Some(true), true));
    }

    #[test]
    fn a_subcommand_is_as_restricted_as_its_root() {
        let index = app_commands::parse_index(&json!({ "applications": [{ "id": "9", "name": "Bot" }], "application_commands": [
            { "id": "1", "application_id": "9", "type": 1, "name": "after", "nsfw": true, "options": [{ "type": 1, "name": "dark", "description": "" }] },
            { "id": "2", "application_id": "9", "type": 1, "name": "play", "description": "" },
        ] }));
        assert_eq!(index.commands.iter().map(is_adult).collect::<Vec<_>>(), [true, false]);
    }
}
