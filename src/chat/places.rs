// Where a message's links to somewhere in Discord lead: another server's channel, a server's own page, a command.
use gpui_kit::{Context, Window};

use super::wire::Page;
use crate::{Waffle, joining::GuildPage};

impl Waffle {
    // A channel outside the open server, or a DM.
    pub(super) fn open_channel_elsewhere(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let home = self.guilds.iter().find(|g| g.channels.iter().chain(&g.threads).any(|c| c.id == id)).map_or("@me", |g| g.id.as_str());
        let link = format!("https://discord.com/channels/{home}/{id}");
        self.open_link(&link, window, cx);
    }

    // `<id:guide>` and the like.
    pub(super) fn open_named_page(&mut self, page: Page, cx: &mut Context<Self>) {
        match page {
            Page::Guide => self.open_guild_page(GuildPage::Guide, cx),
            Page::Browse | Page::Customize => self.open_guild_page(GuildPage::ChannelsRoles, cx),
            Page::LinkedRoles => {
                if let Some(guild_id) = self.guild_id.clone() {
                    self.open_linked_roles(&guild_id, cx);
                }
            }
        }
    }
}
