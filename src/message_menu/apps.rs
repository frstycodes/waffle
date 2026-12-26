// "Apps" in a message's menu: what installed apps can do with the message, each app's commands under its name.
use crate::{
    Waffle,
    command_picker::context::MenuTarget,
    discord::Message,
    menu::Entry,
};

impl Waffle {
    pub(super) fn apps_entry(&self, message: &Message) -> Option<Entry> {
        // The commands known are the open place's; a message shown from elsewhere (search, the inbox) has others.
        let here = match &self.guild_id {
            Some(open) => self.guilds.iter().any(|g| g.id == *open && g.channel(&message.channel_id).is_some()),
            None => self.channel.as_ref().is_some_and(|c| c.id == message.channel_id),
        };
        here.then(|| self.apps_submenu(MenuTarget::Message(&message.id), &message.channel_id))
    }
}
