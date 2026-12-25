// The server dropdown and its folder menus.
use super::{settings::{opt_in_flags, pin_flags}, *};
use crate::discord::GuildSettings;

impl Waffle {
    pub(crate) fn open_server_menu(&mut self, guild_id: String, at: Point<Pixels>, dropdown: bool, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, cx| this.server_menu(&guild_id, dropdown, cx), cx);
    }

    // The server icon's menu, or (with `dropdown`) the server name dropdown, which orders the same
    // items Discord's way and drops Mark As Read, the mute and the submenus.
    pub(super) fn server_menu(&self, guild_id: &str, dropdown: bool, _: &gpui_kit::App) -> Vec<Entry> {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return Vec::new() };
        if guild.previewing {
            return vec![item("Join Server", |this, _, cx| this.join_previewed(cx)).icon(Glyph::SignIn).entry()];
        }
        let settings = self.settings_for(guild_id);
        let owner = guild.owner_id.as_deref() == Some(self.my_id());
        let subtitle = owner.then(|| SharedString::from("You own this server"));
        let mut out = vec![header(HeadLead::Server { icon: guild.icon.clone(), name: guild.name.clone() }, guild.name.clone(), subtitle)];
        let show_all = guild.has_feature(crate::joining::features::COMMUNITY).then(|| {
            let gid = guild_id.to_owned();
            item("Show All Channels", move |this, _, cx| this.toggle_show_all_channels(&gid, cx)).checked(!settings.opt_in()).icon(Glyph::Eye).entry()
        });
        let privacy = self.privacy_entry(guild_id);
        let profile = self.server_profile_entry(guild);
        let leave = (!owner).then(|| self.leave_server_entry(guild));

        if dropdown {
            out.push(self.server_invite_entry(guild));
            out.extend(self.server_settings_entry(guild_id, false));
            out.extend(self.insights_entry(guild));
            out.extend(self.create_entries(guild));
            out.extend(self.create_event_entry(guild_id));
            out.extend(self.active_threads_entry(guild));
            out.extend(self.app_directory_entry(guild));
            out.extend(self.linked_roles_entry(guild));
            out.push(Entry::Separator);
            out.extend(show_all);
            out.push(self.server_notify_entry(guild_id, &settings, true));
            out.push(privacy);
            out.push(Entry::Separator);
            out.extend(profile);
            out.push(self.hide_muted_entry(guild_id));
        } else {
            let gid = guild_id.to_owned();
            let read = item("Mark As Read", move |this, _, cx| this.mark_guild_read(&gid, cx)).icon(Glyph::Checks);
            let (unread, mentions) = self.guild_badge(guild);
            out.push(if unread || mentions > 0 || self.events_unread(guild).0 { read } else { read.disabled() }.entry());
            out.push(Entry::Separator);
            out.push(self.server_invite_entry(guild));
            out.push(Entry::Separator);
            let gid = guild_id.to_owned();
            out.push(self.mute_entry("Mute Server", "Unmute Server", settings.is_muted(), settings.mute_end.as_deref(), move |this, body, cx| this.patch_guild_settings(gid.clone(), body, cx)));
            out.push(self.server_notify_entry(guild_id, &settings, false));
            out.push(self.hide_muted_entry(guild_id));
            out.extend(show_all);
            out.push(Entry::Separator);
            out.extend(self.server_settings_entry(guild_id, true));
            out.push(privacy);
            out.extend(profile);
            out.push(Entry::Separator);
            out.extend(self.create_entries(guild));
            out.extend(self.create_event_entry(guild_id));
            out.push(Entry::Separator);
            out.extend(self.move_server_entry(guild_id));
        }
        out.push(Entry::Separator);
        out.extend(self.safety_entries(guild, dropdown));
        out.extend(leave);
        out.push(Entry::Separator);
        out.extend(self.copy_info_entry(guild));
        out
    }

    // Developer Mode's copies: the server's ID, and its pictures' links when it has them.
    fn copy_info_entry(&self, guild: &crate::discord::Guild) -> Option<Entry> {
        let link = |label: &'static str, url: &Option<String>| {
            let url = full_size(url.as_deref()?);
            Some(item(label, move |this, _, cx| this.copy_link(url.clone(), cx)).icon(Glyph::Link).entry())
        };
        let id = self.copy_id_entry("Copy Server ID", &guild.id)?;
        let rows = std::iter::once(id).chain(link("Copy Server Icon Image Link", &guild.icon)).chain(link("Copy Server Banner Image Link", &guild.banner));
        Some(submenu("Copy Server Info", rows.collect()).icon(Glyph::Id).entry())
    }

    // Opens the settings; with `pages` its submenu goes straight to one of them.
    fn server_settings_entry(&self, guild_id: &str, pages: bool) -> Option<Entry> {
        if !self.can_open_server_settings(guild_id) {
            return None;
        }
        let gid = guild_id.to_owned();
        let open = move |this: &mut Waffle, window: &mut Window, cx: &mut Context<Waffle>| this.open_server_settings(gid.clone(), window, cx);
        if !pages {
            return Some(item("Server Settings", open).icon(Glyph::Settings).entry());
        }
        let community = self.guilds.iter().any(|g| g.id == guild_id && g.has_feature(crate::joining::features::COMMUNITY));
        let groups = self.with_access(guild_id, |me| me.nav()).unwrap_or_default();
        let mut rows = Vec::new();
        for (_, pages) in groups {
            rows.push(Entry::Separator);
            // Deleting the server isn't a page to jump to from a menu.
            rows.extend(pages.into_iter().filter(|p| *p != crate::server_settings::access::Page::Delete).map(|page| {
                let gid = guild_id.to_owned();
                item(page.label(community), move |this, window, cx| {
                    this.open_server_settings(gid.clone(), window, cx);
                    this.open_server_page(page, cx);
                })
                .entry()
            }));
        }
        Some(submenu("Server Settings", crate::menu::tidy(rows)).run(open).icon(Glyph::Settings).entry())
    }

    // Discord keeps a server's insights on its developer site.
    fn insights_entry(&self, guild: &crate::discord::Guild) -> Option<Entry> {
        let allowed = guild.has_feature(crate::joining::features::COMMUNITY) && guild.can(self.my_id(), crate::server_settings::perms::VIEW_GUILD_INSIGHTS);
        let url = format!("https://discord.com/developers/servers/{}", guild.id);
        allowed.then(|| item("Server Insights", move |_, _, cx| cx.open_url(&url)).icon(Glyph::Poll).entry())
    }

    // Discord keeps its catalogue of apps on the web.
    fn app_directory_entry(&self, guild: &crate::discord::Guild) -> Option<Entry> {
        let url = format!("https://discord.com/application-directory?guild_id={}", guild.id);
        guild.can(self.my_id(), perm::MANAGE_GUILD).then(|| item("App Directory", move |_, _, cx| cx.open_url(&url)).icon(Glyph::Apps).entry())
    }

    // Every active thread of the server, for its moderators.
    fn active_threads_entry(&self, guild: &crate::discord::Guild) -> Option<Entry> {
        let any = guild.threads.iter().any(|t| t.thread.as_ref().is_some_and(|m| !m.archived));
        let gid = guild.id.clone();
        (any && guild.can(self.my_id(), perm::MANAGE_THREADS)).then(|| item("Active Threads", move |this, window, cx| this.open_server_threads(gid.clone(), window, cx)).icon(Glyph::Thread).entry())
    }

    fn server_profile_entry(&self, guild: &crate::discord::Guild) -> Option<Entry> {
        let me = self.my_id();
        let gid = guild.id.clone();
        (guild.can(me, perm::CHANGE_NICKNAME) || guild.can(me, perm::MANAGE_NICKNAMES)).then(|| item("Edit Per-server Profile", move |this, window, cx| this.edit_server_profile(gid.clone(), window, cx)).icon(Glyph::UserGear).entry())
    }

    fn leave_server_entry(&self, guild: &crate::discord::Guild) -> Entry {
        let (gid, name) = (guild.id.clone(), guild.name.clone());
        item("Leave Server", move |this, _, cx| {
            let gid = gid.clone();
            this.confirm(format!("Leave '{name}'"), format!("Are you sure you want to leave {name}? You won't be able to rejoin this server unless you are re-invited."), "Leave Server", move |this, _, cx| {
                this.leave_guild_optimistic(&gid, cx);
            }, cx);
        })
        .danger()
        .icon(Glyph::DoorExit)
        .entry()
    }

    // The server icon's Notification Settings is Discord's submenu: the level, the suppress switches, then
    // mobile push. The name dropdown's opens the dialog.
    fn server_notify_entry(&self, guild_id: &str, settings: &GuildSettings, dropdown: bool) -> Entry {
        if dropdown {
            let gid = guild_id.to_owned();
            return item("Notification Settings", move |this, window, cx| this.open_notification_settings(gid.clone(), window, cx)).hint(notify::server_level_label(settings)).icon(Glyph::Bell).entry();
        }
        let mut rows = self.server_level_radios(guild_id, settings);
        rows.push(Entry::Separator);
        let highlights_off = settings.notify_highlights == crate::notification_settings::HIGHLIGHTS_DISABLED;
        let highlights = if highlights_off { crate::notification_settings::HIGHLIGHTS_ENABLED } else { crate::notification_settings::HIGHLIGHTS_DISABLED };
        let switches = [
            ("Suppress @everyone and @here", settings.suppress_everyone, json!({ "suppress_everyone": !settings.suppress_everyone })),
            ("Suppress All Role @mentions", settings.suppress_roles, json!({ "suppress_roles": !settings.suppress_roles })),
            ("Suppress Highlights", highlights_off, json!({ "notify_highlights": highlights })),
            ("Mute New Events", settings.mute_scheduled_events, json!({ "mute_scheduled_events": !settings.mute_scheduled_events })),
        ];
        for (label, on, body) in switches {
            let gid = guild_id.to_owned();
            rows.push(item(label, move |this, _, cx| this.patch_guild_settings(gid.clone(), body.clone(), cx)).checked(on).entry());
        }
        rows.push(Entry::Separator);
        let (gid, push) = (guild_id.to_owned(), settings.mobile_push);
        rows.push(item("Mobile Push Notifications", move |this, _, cx| this.patch_guild_settings(gid.clone(), json!({ "mobile_push": !push }), cx)).checked(push).entry());
        submenu("Notification Settings", rows).hint(notify::server_level_label(settings)).icon(Glyph::Bell).entry()
    }

    // Discord's Privacy Settings for one server, a dialog there and a submenu here, beside whether it sees your activity.
    fn privacy_entry(&self, guild_id: &str) -> Entry {
        let account = &self.account_settings;
        let dms = !account.restricted_guilds.iter().any(|g| g == guild_id);
        let activity = !account.activity_restricted_guilds.iter().any(|g| g == guild_id);
        let gid = guild_id.to_owned();
        let direct = item("Direct Messages", move |this, _, cx| {
            let before = this.account_settings.clone();
            let list = &mut this.account_settings.restricted_guilds;
            if !list.iter().any(|g| g == &gid) {
                list.push(gid.clone());
            } else {
                list.retain(|g| g != &gid);
            }
            let patch = json!({ "restricted_guilds": this.account_settings.restricted_guilds });
            this.save_account_settings(before, patch, cx);
        })
        .hint("Allow DMs from other members in this server")
        .checked(dms)
        .entry();
        let gid = guild_id.to_owned();
        let filtered = !account.requests_restricted_guilds.iter().any(|g| g == guild_id);
        let requests = item("Message Requests", move |this, _, cx| this.toggle_server_requests(&gid, cx)).hint("Filter messages from server members you may not know.").checked(filtered);
        let requests = if dms { requests } else { requests.disabled() }.entry();
        let gid = guild_id.to_owned();
        let joinable = !account.joining_restricted_guilds.iter().any(|g| g == guild_id);
        let joining = item("Activity Joining", move |this, _, cx| this.toggle_server_joining(&gid, cx)).hint("Allow users to join your activity in this server.").checked(joinable).entry();
        let gid = guild_id.to_owned();
        let status = item("Activity Status", move |this, _, cx| this.toggle_guild_activity(&gid, cx)).checked(activity).entry();
        submenu("Privacy Settings", vec![direct, requests, joining, status]).icon(Glyph::Shield).entry()
    }

    // A Community server's Security Actions, and in the name dropdown Report Raid, for its moderators.
    fn safety_entries(&self, guild: &crate::discord::Guild, dropdown: bool) -> Vec<Entry> {
        if !guild.has_feature(crate::joining::features::COMMUNITY) || !crate::security_actions::can_secure(guild, self.my_id()) {
            return Vec::new();
        }
        let gid = guild.id.clone();
        let label = if guild.incidents.any_paused(chrono::Utc::now()) { "Edit Security Actions" } else { "Security Actions" };
        let mut out = vec![item(label, move |this, _, cx| this.open_security_actions(gid.clone(), cx)).danger().icon(Glyph::Shield).entry()];
        if dropdown && crate::security_actions::can_report_raid(guild, chrono::Utc::now()) {
            let gid = guild.id.clone();
            out.push(item("Report Raid", move |this, _, cx| this.open_report_raid(gid.clone(), cx)).danger().icon(Glyph::Shield).entry());
        }
        out
    }

    // Discord's PinChannel: not for threads or categories (callers never pass those).
    pub(super) fn pin_channel_entry(&self, channel: &Channel, guild_id: &str) -> Entry {
        let settings = self.settings_for(guild_id);
        let pinned = settings.pinned(&channel.id);
        let (gid, cid) = (guild_id.to_owned(), channel.id.clone());
        let flags = pin_flags(&settings, channel, !pinned);
        let row = item(if pinned { "Unpin Channel" } else { "Pin Channel to Top" }, move |this, _, cx| this.set_channel_flags(gid.clone(), &cid, flags, cx));
        row.icon(if pinned { Glyph::PinSlash } else { Glyph::Pin }).entry()
    }

    // Discord's ChannelListOptIn: only while a Community server has opt-in on. Under an opted-in
    // category a channel offers to unfollow the category instead.
    pub(super) fn channel_list_entry(&self, channel: &Channel, guild_id: &str) -> Option<Entry> {
        let community = self.guilds.iter().find(|g| g.id == guild_id).is_some_and(|g| g.has_feature(crate::joining::features::COMMUNITY));
        let settings = self.settings_for(guild_id);
        if !community || !settings.opt_in() {
            return None;
        }
        let parent = channel.parent_id.clone().filter(|p| settings.opted_in(p));
        let (target, label, on) = match parent {
            Some(parent) => (parent, "Unfollow Channel Category", false),
            None if settings.opted_in(&channel.id) => (channel.id.clone(), "Remove from Channel List", false),
            None => (channel.id.clone(), "Add to Channel List", true),
        };
        let flags = opt_in_flags(settings.channel_flags(&target), on);
        let gid = guild_id.to_owned();
        let row = item(label, move |this, _, cx| this.set_channel_flags(gid.clone(), &target, flags, cx));
        Some(row.icon(if on { Glyph::Eye } else { Glyph::EyeSlash }).entry())
    }

    pub(crate) fn open_folder_menu(&mut self, folder_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| this.folder_menu(&folder_id), cx);
    }

    pub(super) fn folder_menu(&self, folder_id: &str) -> Vec<Entry> {
        let folder_id = folder_id.to_owned();
        let Some(folder) = self.folders.iter().find(|f| f.id == folder_id).cloned() else { return Vec::new() };
        let mut entries = Vec::new();
        let unread = self.guilds.iter().filter(|g| folder.guild_ids.contains(&g.id)).any(|g| self.events_unread(g).0 || matches!(self.guild_badge(g), (true, _) | (_, 1..)));
        let ids = folder.guild_ids.clone();
        let read = item("Mark Folder As Read", move |this, _, cx| {
            for id in &ids {
                this.mark_guild_read(id, cx);
            }
        })
        .icon(Glyph::Checks);
        entries.push(if unread { read } else { read.disabled() }.entry());
        entries.push(Entry::Separator);
        entries.extend(self.move_folder_entry(&folder_id));
        entries.push(Entry::Separator);
        let fid = folder_id.clone();
        entries.push(item("Folder Settings", move |this, window, cx| this.open_folder_settings(fid.clone(), window, cx)).icon(Glyph::Settings).entry());
        if !self.open_folders.is_empty() {
            entries.push(item("Close All Folders", |this, _, cx| {
                this.open_folders.clear();
                this.open_folders_changed(cx);
                this.redraw(Column::Nav, cx);
            })
            .icon(Glyph::CollapseAll)
            .entry());
        }
        entries
    }
}

// Whether an invite can point at `channel` and we may make one; a server's own link stands in for the permission.
pub(super) fn takes_invites(guild: &crate::discord::Guild, me: &str, channel: &Channel) -> bool {
    // A student hub's directory of servers.
    const DIRECTORY: u8 = 14;
    let kind = !matches!(channel.kind, ChannelKind::Category | ChannelKind::Thread) && channel.raw_type != DIRECTORY;
    kind && (guild.vanity_url_code.is_some() || guild.channel_permissions(me, channel) & perm::CREATE_INSTANT_INVITE != 0)
}

// A Discord picture's address at the size its copied links ask for.
fn full_size(url: &str) -> String {
    format!("{}?size=1024", url.split('?').next().unwrap_or(url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::{Guild, Role};

    #[test]
    fn invites_need_the_permission_or_the_servers_own_link() {
        let channel: Channel = crate::discord::parse_channel(&json!({ "id": "2", "name": "general", "type": 0 }), "1").expect("a text channel parses");
        let mut guild = Guild { id: "1".into(), roles: vec![Role { id: "1".into(), permissions: crate::discord::VIEW_CHANNEL, ..Default::default() }], ..Default::default() };
        assert!(!takes_invites(&guild, "me", &channel));
        guild.vanity_url_code = Some("waffles".into());
        assert!(takes_invites(&guild, "me", &channel));
        guild.vanity_url_code = None;
        guild.roles[0].permissions |= perm::CREATE_INSTANT_INVITE;
        assert!(takes_invites(&guild, "me", &channel));
        assert!(!takes_invites(&guild, "me", &Channel { kind: ChannelKind::Category, ..channel }));
    }

    #[test]
    fn copied_pictures_ask_for_the_full_size() {
        assert_eq!(full_size("https://cdn.discordapp.com/icons/1/a.png?size=96"), "https://cdn.discordapp.com/icons/1/a.png?size=1024");
    }
}
