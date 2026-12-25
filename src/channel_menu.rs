// Discord's channel, category, server, folder and server-dropdown menus, item for item from its menu code
// (docs/discord-menus-channel-server.md). Favorites-mode menus live in favorites.rs.
use gpui_kit::{Context, Pixels, Point, SharedString, Window};
use crate::discord::Method;
use serde_json::{Value, json};

mod folder_settings;
mod list;
mod move_to;
mod notify;
mod server;
mod settings;
mod thread;
mod thread_form;
mod voice;

pub(crate) use notify::{MUTE_FOR, notifies_new_posts, until};
pub(crate) use settings::{effective, mute_body, resolved_level};
use crate::{
    Waffle,
    part::Column,
    discord::{Channel, ChannelKind, perm},
    icons::Glyph,
    menu::{Entry, HeadLead, header, item, submenu},
};

// Discord's channel types for creating channels.
const TEXT: u64 = 0;
const VOICE: u64 = 2;
const CATEGORY: u64 = 4;

impl Waffle {
    // A permission in one server channel or thread, overwrites applied. Found by channel id because
    // messages from REST history carry no guild_id; the open channel covers threads not in `threads`.
    pub(crate) fn can_in(&self, channel_id: &str, bit: u64) -> bool {
        let Some(me) = self.me.as_ref() else { return false };
        let open = self.channel.as_ref().filter(|c| c.id == channel_id).zip(self.guild());
        let found = self.guilds.iter().find_map(|g| Some((g.channel(channel_id)?, g))).or(open);
        found.is_some_and(|(channel, guild)| guild.channel_permissions(&me.id, channel) & bit != 0)
    }

    /// Whether we may post in `channel`; a DM always takes messages.
    pub(crate) fn can_write_in(&self, channel: &Channel) -> bool {
        let guild = self.guilds.iter().find(|g| g.channel(&channel.id).is_some()).or_else(|| self.guild().filter(|_| self.channel.as_ref().is_some_and(|c| c.id == channel.id)));
        guild.map_or_else(|| self.dms.iter().any(|d| d.id == channel.id), |g| g.can_send(self.my_id(), channel))
    }

    // A channel or thread edit (name, category, archived, locked, …) shown at once; the old copy
    // comes back if Discord refuses.
    pub(crate) fn channel_optimistic(&mut self, channel_id: &str, method: Method, body: Value, change: impl Fn(&mut Channel) + 'static, cx: &mut Context<Self>) {
        let before = self.guilds.iter().flat_map(|g| g.channels.iter().chain(g.threads.iter())).find(|c| c.id == channel_id).cloned();
        let (a, b) = (channel_id.to_owned(), channel_id.to_owned());
        self.rest_optimistic(
            method,
            format!("/channels/{channel_id}"),
            Some(body),
            move |this, _| {
                if let Some(channel) = this.guilds.iter_mut().flat_map(|g| g.channels.iter_mut().chain(g.threads.iter_mut())).find(|c| c.id == a) {
                    change(channel);
                }
                for guild in this.guilds.iter_mut() {
                    guild.channels.sort_by_key(|c| c.position);
                }
            },
            move |this, _| {
                if let (Some(before), Some(channel)) = (before, this.guilds.iter_mut().flat_map(|g| g.channels.iter_mut().chain(g.threads.iter_mut())).find(|c| c.id == b)) {
                    *channel = before;
                }
            },
            cx,
        );
    }

    pub(crate) fn delete_channel_optimistic(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let found = self.guilds.iter().find_map(|g| {
            let channel = g.channel(channel_id)?.clone();
            let list = if channel.kind == ChannelKind::Thread { &g.threads } else { &g.channels };
            Some((g.id.clone(), list.iter().position(|c| c.id == channel_id)?, channel))
        });
        let Some((guild_id, index, channel)) = found else { return self.delete_held_post(channel_id, cx) };
        let id = channel_id.to_owned();
        self.rest_optimistic(
            Method::DELETE,
            format!("/channels/{channel_id}"),
            None,
            move |this, _| {
                this.forget_post(&id);
                for guild in this.guilds.iter_mut() {
                    guild.channels.retain(|c| c.id != id);
                    guild.threads.retain(|c| c.id != id);
                }
            },
            move |this, cx| {
                // Servers may have come, gone or moved while Discord answered, and the channel may be back already.
                if let Some(guild) = this.guilds.iter_mut().find(|g| g.id == guild_id && g.channel(&channel.id).is_none()) {
                    let list = if channel.kind == ChannelKind::Thread { &mut guild.threads } else { &mut guild.channels };
                    list.insert(index.min(list.len()), channel);
                }
                cx.notify(); // lint-allow(global-notify): a channel that couldn't be deleted comes back to the list, the switcher and its chat
            },
            cx,
        );
    }

    fn leave_guild_optimistic(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.guilds.iter().position(|g| g.id == guild_id) else { return };
        let guild = self.guilds[index].clone();
        let id = guild_id.to_owned();
        self.rest_optimistic(
            Method::DELETE,
            format!("/users/@me/guilds/{guild_id}"),
            Some(json!({ "lurking": false })),
            move |this, _| {
                this.guilds.retain(|g| g.id != id);
                if this.guild_id.as_deref() == Some(id.as_str()) {
                    this.guild_id = None;
                    this.channel = None;
                }
            },
            move |this, _| {
                let at = index.min(this.guilds.len());
                this.guilds.insert(at, guild);
            },
            cx,
        );
    }

    pub(crate) fn open_channel_menu(&mut self, channel: Channel, guild_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| match channel.kind {
            ChannelKind::Category => this.category_menu(&channel, &guild_id),
            _ => this.channel_menu(&channel, &guild_id),
        }, cx);
    }

    pub(crate) fn channel_menu(&self, channel: &Channel, guild_id: &str) -> Vec<Entry> {
        let voice = channel.kind == ChannelKind::Voice;
        let mut out = vec![self.channel_menu_header(channel, guild_id)];
        out.extend(self.end_live_entry(channel, guild_id).filter(|_| voice));
        out.push(Entry::Separator);

        let id = channel.id.clone();
        let read = item("Mark As Read", move |this, _, cx| this.mark_channel_read(&id, cx)).icon(Glyph::Checks);
        out.push(if self.unread(&channel.id) || self.mention_count(&channel.id) > 0 { read } else { read.disabled() }.entry());
        out.push(Entry::Separator);
        out.extend(self.favorite_add_entry(channel));
        out.push(Entry::Separator);

        let (gid, cid) = (guild_id.to_owned(), channel.id.clone());
        let invites = self.guilds.iter().find(|g| g.id == guild_id).is_some_and(|g| server::takes_invites(g, self.my_id(), channel));
        out.extend(invites.then(|| item(if voice { "Invite to Voice" } else { "Invite to Channel" }, move |this, window, cx| this.show_invite(gid.clone(), cid.clone(), window, cx)).brand().icon(Glyph::GroupPlus).entry()));
        out.push(self.pin_channel_entry(channel, guild_id));
        out.extend(self.rehide_entry(channel));
        out.extend(self.channel_list_entry(channel, guild_id));
        out.push(self.copy_link_entry(channel, guild_id));
        out.push(Entry::Separator);

        if voice {
            out.extend(self.voice_entries(channel, guild_id));
            out.push(Entry::Separator);
        }

        out.extend(self.channel_notify_entries(channel, guild_id));
        out.push(Entry::Separator);

        let manage = self.can_in(&channel.id, perm::MANAGE_CHANNELS);
        out.extend(self.move_channel_entry(channel, guild_id).filter(|_| manage));
        out.push(Entry::Separator);
        if !self.channel_setting_pages(guild_id, channel).is_empty() {
            let (gid, ch) = (guild_id.to_owned(), channel.clone());
            out.push(item("Edit Channel", move |this, window, cx| this.open_channel_settings(ch.clone(), gid.clone(), window, cx)).icon(Glyph::Pen).entry());
        }
        if manage {
            let (gid, copied) = (guild_id.to_owned(), channel.clone());
            out.push(item("Duplicate Channel", move |this, window, cx| this.open_duplicate_channel(gid.clone(), copied.clone(), window, cx)).icon(Glyph::CopySimple).entry());
            let (gid, parent) = (guild_id.to_owned(), channel.parent_id.clone());
            let (label, kind) = if voice { ("Create Voice Channel", VOICE) } else { ("Create Text Channel", TEXT) };
            out.push(item(label, move |this, window, cx| this.create_channel(gid.clone(), kind, parent.clone(), window, cx)).icon(Glyph::Plus).entry());
            out.push(self.delete_channel_entry(channel, guild_id, "Delete Channel"));
        }
        out.push(Entry::Separator);
        out.extend(self.favorite_remove_entry(channel));
        out.push(Entry::Separator);
        out.extend(self.copy_id_entry("Copy Channel ID", &channel.id));
        out
    }

    fn category_menu(&self, category: &Channel, guild_id: &str) -> Vec<Entry> {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return Vec::new() };
        let mut out = vec![self.channel_menu_header(category, guild_id)];

        // Its channels, and the threads of theirs you're in and haven't muted.
        let channels: Vec<&Channel> = guild.channels.iter().filter(|c| c.parent_id.as_ref() == Some(&category.id)).collect();
        let threads = guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.is_muted()) && channels.iter().any(|c| t.parent_id.as_ref() == Some(&c.id)));
        let unread: Vec<String> = channels.iter().copied().chain(threads).filter(|c| self.unread(&c.id) || self.mention_count(&c.id) > 0).map(|c| c.id.clone()).collect();
        let none = unread.is_empty();
        let read = item("Mark As Read", move |this, _, cx| this.mark_channels_read(&unread, cx)).icon(Glyph::Checks);
        out.push(if none { read.disabled() } else { read }.entry());
        out.push(Entry::Separator);

        out.extend(self.channel_list_entry(category, guild_id));
        let id = category.id.clone();
        out.push(item("Collapse Category", move |this, _, cx| {
            if !this.folded.remove(&id) {
                this.folded.insert(id.clone());
            }
            this.folds_changed(cx);
            this.redraw(Column::Nav, cx);
        })
        .checked(self.folded.contains(&category.id))
        .icon(Glyph::Collapse)
        .entry());
        let categories = list::category_ids(guild);
        let collapsed = categories.iter().all(|c| self.folded.contains(c));
        let all = item("Collapse All Categories", move |this, _, cx| {
            this.folded.extend(categories.iter().cloned());
            this.folds_changed(cx);
            this.redraw(Column::Nav, cx);
        })
        .icon(Glyph::CollapseAll);
        out.push(if collapsed { all.disabled() } else { all }.entry());
        out.push(Entry::Separator);

        out.extend(self.channel_notify_entries(category, guild_id));
        out.push(Entry::Separator);

        let manage = self.can_in(&category.id, perm::MANAGE_CHANNELS);
        out.extend(self.move_channel_entry(category, guild_id).filter(|_| manage));
        out.push(Entry::Separator);
        if manage {
            let (gid, parent) = (guild_id.to_owned(), category.id.clone());
            out.push(item("Create Channel", move |this, window, cx| this.create_channel(gid.clone(), crate::create_channel::TEXT, Some(parent.clone()), window, cx)).icon(Glyph::Plus).entry());
        }
        if !self.channel_setting_pages(guild_id, category).is_empty() {
            let (gid, ch) = (guild_id.to_owned(), category.clone());
            out.push(item("Edit Category", move |this, window, cx| this.open_channel_settings(ch.clone(), gid.clone(), window, cx)).icon(Glyph::Pen).entry());
        }
        if manage {
            out.push(self.delete_channel_entry(category, guild_id, "Delete Category"));
        }
        out.push(Entry::Separator);
        out.extend(self.copy_id_entry("Copy Category ID", &category.id));
        out
    }

    fn copy_link_entry(&self, channel: &Channel, guild_id: &str) -> Entry {
        let link = format!("https://discord.com/channels/{guild_id}/{}", channel.id);
        item("Copy Link", move |this, _, cx| this.copy_link(link.clone(), cx)).icon(Glyph::Link).entry()
    }

    pub(crate) fn copy_id_entry(&self, label: &'static str, id: &str) -> Option<Entry> {
        let id = id.to_owned();
        self.developer_mode.then(|| item(label, move |this, _, cx| this.copy_text(id.clone(), cx)).icon(Glyph::Id).entry())
    }

    // The channel the menu is about: its kind's glyph, its name, and where it sits.
    fn channel_menu_header(&self, channel: &Channel, guild_id: &str) -> Entry {
        let guild = self.guilds.iter().find(|g| g.id == guild_id);
        let category = guild.and_then(|g| g.channels.iter().find(|c| Some(&c.id) == channel.parent_id.as_ref()));
        let place = guild.map(|g| match category {
            Some(category) => format!("{} · {}", g.name, category.name),
            None => g.name.clone(),
        });
        let glyph = match channel.kind {
            ChannelKind::Voice => Glyph::VolumeHigh,
            ChannelKind::Category => Glyph::Folder,
            ChannelKind::Thread => Glyph::Thread,
            _ if channel.private => Glyph::HashtagLock,
            _ => Glyph::Hashtag,
        };
        header(HeadLead::Tile(glyph), channel.name.clone(), place.map(SharedString::from))
    }

    fn delete_channel_entry(&self, channel: &Channel, guild_id: &str, label: &'static str) -> Entry {
        let (channel, guild_id) = (channel.clone(), guild_id.to_owned());
        item(label, move |this, _, cx| this.ask_delete(channel.clone(), guild_id.clone(), cx))
        .danger()
        .icon(Glyph::Trash)
        .entry()
    }

    // A Community server's rules and updates channels stay while it is one.
    pub(crate) fn community_needs(&self, guild_id: &str, channel_id: &str) -> bool {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return false };
        guild.has_feature(crate::joining::features::COMMUNITY) && [&guild.rules_channel_id, &guild.public_updates_channel_id].into_iter().flatten().any(|c| c == channel_id)
    }

    fn create_channel(&mut self, guild_id: String, kind: u64, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create_channel(guild_id, kind, parent, window, cx);
    }

    pub(crate) fn show_invite(&mut self, guild_id: String, channel_id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_invite_dialog(guild_id, channel_id, window, cx);
    }
}

pub(crate) fn rail_key(entry: &crate::RailEntry, guilds: &[crate::discord::Guild]) -> String {
    match entry {
        crate::RailEntry::Guild(i) => guilds[*i].id.clone(),
        crate::RailEntry::Folder(f, _) => format!("folder-{}", f.id),
    }
}
