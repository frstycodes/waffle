//! Reading state: names, mentions, unread counts and the server rail.

use crate::*;

impl Waffle {
    pub(crate) fn known_users(&self, cx: &gpui_kit::App) -> Vec<User> {
        let mut users: Vec<User> = Vec::new();
        if let Some(list) = self.guild_id.as_ref().and_then(|g| self.members.read(cx).lists.get(g)) {
            users.extend(list.iter().filter_map(|i| match i {
                ListItem::Member(m) => Some(m.user.clone()),
                ListItem::Group { .. } => None,
            }));
        }
        if let Some(feed) = self.channel.as_ref().and_then(|c| self.feeds.get(&c.id)) {
            users.extend(feed.messages.iter().rev().map(|m| m.author.clone()));
        }
        users.extend(self.dms.iter().flat_map(|d| d.recipients.iter().cloned().chain(d.recipient.clone())));
        users
    }
    // Asked once per server per connection, when it's opened, as Discord does.
    pub(crate) fn request_channel_info(&mut self) {
        let (Some(guild_id), Some(client)) = (self.guild_id.clone(), self.client.as_ref()) else { return };
        if self.channel_info_requested.insert(guild_id.clone()) {
            client.request_channel_info(&guild_id);
        }
    }
    // How long a voice channel's current session has run, from Discord's start time.
    pub(crate) fn voice_elapsed(&self, channel_id: &str) -> Option<u64> {
        let start = *self.voice_start.get(channel_id)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        Some(now.saturating_sub(start))
    }
    pub(crate) fn user_avatar(&self, user_id: &str, cx: &gpui_kit::App) -> String {
        self.known_users(cx).into_iter().find(|u| u.id == user_id).map(|u| u.avatar).unwrap_or_else(|| discord::avatar_url(user_id, None))
    }
    pub(crate) fn user_name(&self, user_id: &str, cx: &gpui_kit::App) -> String {
        // Outside a server a friend goes by the nickname you gave them.
        let nickname = self.friend_nickname(user_id).filter(|_| self.guild_id.is_none()).map(str::to_owned);
        nickname.or_else(|| self.known_users(cx).into_iter().find(|u| u.id == user_id).map(|u| crate::streamer_mode::display_name(&u.name, &u.username).into_owned())).unwrap_or_else(|| "Someone".into())
    }
    // A message changed in place (edit, reaction, embed, pin). gpui's list keeps each row's
    // measured height until told otherwise, so the open channel's row is re-measured.
    pub(crate) fn message_mut(&mut self, channel_id: &str, id: &str) -> Option<&mut Message> {
        let open = self.channel.as_ref().is_some_and(|c| c.id == channel_id);
        let feed = self.feeds.get_mut(channel_id)?;
        let ix = feed.messages.iter().position(|m| m.id == id)?;
        if open {
            self.list.remeasure_items(ix..ix + 1);
        }
        Arc::make_mut(&mut feed.messages).get_mut(ix)
    }
    // A message on screen fades and closes its row first (chat/row_motion.rs), then `finish_leaving` drops it;
    // one out of view, or a pending copy its sent one replaces, goes at once.
    pub(crate) fn remove_message(&mut self, channel_id: &str, id: &str) {
        if self.arrivals.borrow().leaving.contains_key(id) {
            return;
        }
        let list = self.list_showing(channel_id);
        let Some(ix) = self.feeds.get(channel_id).and_then(|f| f.messages.iter().position(|m| m.id == id)) else { return };
        let shown = list.as_ref().and_then(|l| l.bounds_for_item(ix)).filter(|_| !id.starts_with("pending-"));
        if let Some(bounds) = shown {
            self.arrivals.borrow_mut().leaving.insert(id.to_owned(), (Instant::now(), f32::from(bounds.size.height)));
            return;
        }
        self.drop_message(channel_id, ix, list);
    }
    pub(crate) fn finish_leaving(&mut self, channel_id: &str, id: &str, cx: &mut Context<Self>) {
        if self.arrivals.borrow_mut().leaving.remove(id).is_none() {
            return;
        }
        let Some(ix) = self.feeds.get(channel_id).and_then(|f| f.messages.iter().position(|m| m.id == id)) else { return };
        let list = self.list_showing(channel_id);
        self.drop_message(channel_id, ix, list);
        self.redraw_main(cx);
    }
    fn drop_message(&mut self, channel_id: &str, ix: usize, list: Option<gpui_kit::ListState>) {
        let Some(feed) = self.feeds.get_mut(channel_id) else { return };
        Arc::make_mut(&mut feed.messages).remove(ix);
        if let Some(list) = list {
            list.splice(ix..ix + 1, 0);
        }
    }
    // The list drawing `channel_id`'s feed: the channel's, or the thread pane's.
    pub(crate) fn list_showing(&self, channel_id: &str) -> Option<gpui_kit::ListState> {
        match self.channel.as_ref().is_some_and(|c| c.id == channel_id) {
            true => Some(self.list.clone()),
            false => self.thread_pane().filter(|p| p.thread.id == channel_id).map(|p| p.list.clone()),
        }
    }
    // Whether any view draws `channel_id`'s loaded messages as a list: the feed, the thread pane, the call's chat
    // (on the stage and in the game overlay) or the media viewer paging through its history.
    pub(crate) fn feed_on_screen(&self, channel_id: &str) -> bool {
        self.list_showing(channel_id).is_some()
            || self.call.as_ref().is_some_and(|c| c.channel.id == channel_id)
            || self.viewer.as_ref().is_some_and(|v| v.channel_id == channel_id)
    }
    pub(crate) fn guild(&self) -> Option<&Guild> {
        let id = self.guild_id.as_ref()?;
        self.guilds.iter().find(|g| &g.id == id)
    }
    /// The most a file may weigh here: your Nitro's limit or the open server's boost limit, whichever is higher.
    pub(crate) fn upload_limit(&self) -> u64 {
        discord::upload_limit(self.my_account.premium_type, self.guild().map_or(0, |g| g.premium_tier))
    }
    pub(crate) fn mentions_me(&self, message: &Message, cx: &gpui_kit::App) -> bool {
        let Some(me) = &self.me else { return false };
        message.mention_everyone || message.mentions.iter().any(|u| u.id == me.id) || self.mentions_role(message, cx)
    }
    // A thread's parent channel, for the header breadcrumb and the sidebar.
    pub(crate) fn thread_parent(&self, channel: &Channel) -> Option<Channel> {
        if channel.kind != ChannelKind::Thread {
            return None;
        }
        let parent = channel.parent_id.as_ref()?;
        self.guilds.iter().flat_map(|g| g.channels.iter()).find(|c| &c.id == parent).cloned()
    }
    // Whether the message pings one of our roles in its server.
    pub(crate) fn mentions_role(&self, message: &Message, cx: &gpui_kit::App) -> bool {
        // Most messages mention no role; finding the server of one without a guild id (a DM's) searches every channel,
        // and this runs for every message on every frame of the feed.
        if message.mention_roles.is_empty() {
            return false;
        }
        let Some(me) = &self.me else { return false };
        let mine = self.guild_id_of(message).and_then(|g| self.members.read(cx).roles.get(&g)).and_then(|r| r.get(&me.id));
        mine.is_some_and(|roles| message.mention_roles.iter().any(|r| roles.contains(r)))
    }
    /// The colour of the user's highest coloured role, clamped so the name stays readable in this theme.
    // The name the open server shows for someone: their nickname once the member is known.
    pub(crate) fn member_name(&self, user: &discord::User, cx: &gpui_kit::App) -> String {
        let member = self.guild_id.as_ref().and_then(|g| self.members.read(cx).by_guild.get(g)).and_then(|m| m.get(&user.id));
        let name = member.map_or_else(|| if self.guild_id.is_some() { &user.name } else { self.friend_name(user) }, |m| &m.name);
        crate::streamer_mode::display_name(name, &user.username).into_owned()
    }
    pub(crate) fn role_color(&self, guild_id: Option<&String>, user_id: &str, hint: Option<&Vec<String>>, dark: bool, cx: &gpui_kit::App) -> Option<Hsla> {
        let guild = self.guilds.iter().find(|g| Some(&g.id) == guild_id)?;
        let roles = hint.or_else(|| self.members.read(cx).roles.get(&guild.id)?.get(user_id))?;
        guild.roles.iter().filter(|r| r.color != 0 && roles.contains(&r.id)).max_by_key(|r| r.position).map(|r| palette::role_ink(r.color, dark))
    }
    /// The colours a name runs through when the role that colours it is a gradient; empty for a flat one.
    pub(crate) fn role_gradient(&self, guild_id: Option<&String>, user_id: &str, hint: Option<&Vec<String>>, dark: bool, cx: &gpui_kit::App) -> Vec<Hsla> {
        let Some(guild) = self.guilds.iter().find(|g| Some(&g.id) == guild_id) else { return Vec::new() };
        let Some(roles) = hint.or_else(|| self.members.read(cx).roles.get(&guild.id)?.get(user_id)) else { return Vec::new() };
        let top = guild.roles.iter().filter(|r| r.color != 0 && roles.contains(&r.id)).max_by_key(|r| r.position).filter(|r| r.second_color.is_some());
        top.map(|r| std::iter::once(r.color).chain(r.second_color).chain(r.third_color).map(|c| palette::role_ink(c, dark)).collect()).unwrap_or_default()
    }
    pub(crate) fn unread(&self, channel_id: &str) -> bool {
        let (Some(last), Some(read)) = (self.last_message.get(channel_id), self.read_states.get(channel_id)) else { return false };
        *last > read.last_read
    }
    /// Our user id, or "" before READY.
    pub(crate) fn my_id(&self) -> &str {
        self.me.as_ref().map_or("", |m| m.id.as_str())
    }
    pub(crate) fn mention_count(&self, channel_id: &str) -> u32 {
        self.read_states.get(channel_id).map_or(0, |r| r.mentions)
    }
    // A muted server, or muted channel, keeps its mention count but drops its unread pill, as in Discord.
    pub(crate) fn guild_tally(&self, guild: &Guild) -> (bool, crate::quiet_mentions::Tally) {
        let settings = self.guild_settings.get(&guild.id);
        let server_muted = settings.is_some_and(|s| s.is_muted());
        let me = self.my_id();
        // Threads you're in count as channels do. A voice channel's chat adds its mentions alone.
        let threads = guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.archived));
        let shown = guild.viewable(me, guild.channels.iter().filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice | ChannelKind::Forum)).chain(threads));
        shown.fold((false, Default::default()), |(unread, mentions), c| {
            let either = |test: &dyn Fn(&String) -> bool| test(&c.id) || c.parent_id.as_ref().is_some_and(test);
            let hidden = settings.is_some_and(|s| s.opt_in() && c.thread.is_none() && !either(&|id| s.opted_in(id)));
            let muted = server_muted || hidden || c.kind == ChannelKind::Voice || c.thread.as_ref().is_some_and(|t| t.is_muted()) || (c.kind == ChannelKind::Forum && !settings.is_some_and(|s| crate::thread_state::marks_all_unreads(s, c))) || settings.is_some_and(|s| either(&|id| s.channel_muted(id)));
            (unread || (self.unread(&c.id) && !muted), mentions + self.mentions(&c.id))
        })
    }
    // Who's typing where the composer in use sends: the thread's typers while its pane's composer is live.
    pub(crate) fn typers(&self) -> Vec<Typer> {
        self.compose_channel().map(|c| self.typers_in(&c.id)).unwrap_or_default()
    }
    /// Blocked and ignored people's typing never shows.
    pub(crate) fn typers_in(&self, channel_id: &str) -> Vec<Typer> {
        let now = Instant::now();
        self.typing.get(channel_id).map(|t| t.iter().filter(|t| t.until > now && self.hidden_author(&t.user_id).is_none()).cloned().collect()).unwrap_or_default()
    }
    /// The rail in Discord's order: folders and loose servers as the user arranged them, then any others.
    pub(crate) fn rail_entries(&self) -> Vec<RailEntry> {
        let mut placed: HashSet<&str> = HashSet::new();
        let mut entries = Vec::new();
        for folder in &self.folders {
            let guilds: Vec<usize> = folder.guild_ids.iter().filter_map(|id| self.guilds.iter().position(|g| &g.id == id)).collect();
            placed.extend(folder.guild_ids.iter().map(String::as_str));
            match (folder.id.is_empty() || folder.id == "0", guilds.len()) {
                (_, 0) => {}
                (true, _) => entries.extend(guilds.into_iter().map(RailEntry::Guild)),
                (false, _) => entries.push(RailEntry::Folder(folder.clone(), guilds)),
            }
        }
        entries.extend(self.guilds.iter().enumerate().filter(|(_, g)| !g.previewing && !placed.contains(g.id.as_str())).map(|(i, _)| RailEntry::Guild(i)));
        entries
    }
    pub(crate) fn set_hovered(&mut self, key: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.hovered = Some(key.to_owned());
        } else if self.hovered.as_deref() == Some(key) {
            self.hovered = None;
        }
        self.redraw(if key == crate::home::MASCOT { part::Column::Main } else { part::Column::Nav }, cx);
    }
}
