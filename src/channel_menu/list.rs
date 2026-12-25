//! Right-clicking the empty part of a server's channel list.
use super::*;

impl Waffle {
    pub(crate) fn open_list_menu(&mut self, guild_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.list_menu(&guild_id), cx);
    }

    fn list_menu(&self, guild_id: &str) -> Vec<Entry> {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return Vec::new() };
        let mut out = vec![self.hide_muted_entry(guild_id), Entry::Separator];
        out.extend(self.create_entries(guild));
        out.push(self.server_invite_entry(guild));
        out
    }

    pub(super) fn hide_muted_entry(&self, guild_id: &str) -> Entry {
        let (gid, hide) = (guild_id.to_owned(), self.settings_for(guild_id).hide_muted);
        item("Hide Muted Channels", move |this, _, cx| this.patch_guild_settings(gid.clone(), json!({ "hide_muted_channels": !hide }), cx)).checked(hide).icon(Glyph::EyeSlash).entry()
    }

    pub(super) fn create_entries(&self, guild: &crate::discord::Guild) -> Vec<Entry> {
        if !guild.can(self.my_id(), perm::MANAGE_CHANNELS) {
            return Vec::new();
        }
        let row = |label: &'static str, glyph: Glyph, kind: u64| {
            let gid = guild.id.clone();
            item(label, move |this, window, cx| this.create_channel(gid.clone(), kind, None, window, cx)).icon(glyph).entry()
        };
        vec![row("Create Channel", Glyph::Plus, TEXT), row("Create Category", Glyph::FolderPlus, CATEGORY)]
    }

    // Always offered: without the permission the dialog says whom to ask.
    pub(super) fn server_invite_entry(&self, guild: &crate::discord::Guild) -> Entry {
        let gid = guild.id.clone();
        item("Invite to Server", move |this, window, cx| this.invite_to_server(gid.clone(), window, cx)).brand().icon(Glyph::GroupPlus).entry()
    }

    pub(crate) fn invite_to_server(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.invite_channel(self.my_id())).map(|c| c.id.clone());
        self.show_invite(guild_id, channel.unwrap_or_default(), window, cx);
    }

    /// Folds every category of the open server away, or opens them all when none is open.
    // The keyboard shortcut for it is NAV-32's; the category menu folds them all through the same set.
    #[allow(dead_code)]
    pub(crate) fn toggle_all_categories(&mut self, cx: &mut Context<Self>) {
        let categories = self.guild().map(category_ids).unwrap_or_default();
        match categories.iter().any(|c| !self.folded.contains(c)) {
            true => self.folded.extend(categories),
            false => self.folded.retain(|c| !categories.contains(c)),
        }
        self.folds_changed(cx);
        self.redraw(Column::Nav, cx);
    }
}

pub(super) fn category_ids(guild: &crate::discord::Guild) -> Vec<String> {
    guild.channels.iter().filter(|c| c.kind == ChannelKind::Category).map(|c| c.id.clone()).collect()
}
