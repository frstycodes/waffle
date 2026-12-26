//! Moving between servers and channels, loading and paging messages.

use crate::*;

mod pins_refresh;
mod step;

// Where the open channel's pins list stands: the `before` of its next page (None on the last) and whether that page is on its way.
#[derive(Default)]
pub(crate) struct PinsPage {
    channel_id: String,
    next: Option<String>,
    loading: bool,
    // Someone pinned or unpinned while the list was open.
    refresh: Option<Task<()>>,
}

impl Waffle {
    // Redraws what draws the feed, the composer and the call view: the main column, or the whole window
    // while a fullscreen call draws them in its own layout outside the columns.
    pub(crate) fn redraw_main(&mut self, cx: &mut Context<Self>) {
        if self.call_fullscreen && self.call_view {
            cx.notify(); // lint-allow(global-notify): the fullscreen call lays out its chat and tiles outside the columns
        } else {
            self.redraw(part::Column::Main, cx);
        }
        // The thread pane's composer, while it's the one in use, is drawn in the panel.
        if self.compose_thread.is_some() {
            self.redraw(part::Column::Panel, cx);
        }
    }
    pub(crate) fn open_guild(&mut self, guild_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let left = self.here();
        self.guild_id = guild_id.clone();
        self.favorites_open = None;
        self.guild_page = None;
        self.refresh_stream_previews(cx);
        self.request_channel_info();
        self.request_feed_authors(cx);
        let remembered = self.last_channel.get(&guild_id).cloned();
        // In sidebar order, and only channels we can open (Discord also lists hidden ones).
        let channels: Vec<Channel> = match &guild_id {
            Some(_) => self.guild().map(|g| self.sidebar_sections(g).into_iter().flat_map(|(_, c)| c).collect()).unwrap_or_default(),
            None => self.dm_order(),
        };
        let target = remembered
            .and_then(|id| channels.iter().find(|c| c.id == id).cloned())
            .or_else(|| channels.into_iter().find(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Dm)));
        match target {
            Some(channel) => self.open_channel_from(left, channel, window, cx),
            None => {
                self.channel = None;
                self.stop_preview_elsewhere(cx);
                // lint-allow(global-notify): an empty server changes the channel list, the feed and the panel together
                cx.notify();
            }
        }
    }
    pub(crate) fn open_channel(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        self.open_channel_from(self.here(), channel, window, cx);
    }
    // `left`: the place Back returns to.
    fn open_channel_from(&mut self, left: home::Stop, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        self.inbox_page = false;
        self.requests_page = None;
        self.held_unread = None;
        self.guild_page = None;
        self.note_channel_viewed(&channel, cx);
        // Results belong to the server or DM they searched: another place closes them.
        let scope = match &self.guild_id {
            Some(guild) => format!("guilds/{guild}"),
            None => format!("channels/{}", channel.id),
        };
        if matches!(&self.right_panel, RightPanel::Search(results) if !results.searched(&scope)) {
            self.right_panel = RightPanel::Members;
        }
        if matches!(&self.right_panel, RightPanel::ModView(view) if Some(view.guild_id()) != self.guild_id.as_deref()) {
            self.right_panel = RightPanel::Members;
        }
        if self.channel.as_ref().is_none_or(|c| c.id != channel.id) {
            self.history.visit(left);
        }
        self.show_channel(channel, window, cx);
        self.follow_side_list(cx);
        self.restore_side_thread(window, cx);
    }
    /// Back/forward, like a browser's history of channels and Friends.
    pub(crate) fn navigate(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stop) = self.history.step(forward, self.here()) else { return };
        match stop.channel {
            Some(channel) => {
                self.guild_id = stop.guild_id;
                self.show_channel(channel, window, cx);
                self.follow_side_list(cx);
                self.restore_side_thread(window, cx);
            }
            None => self.show_no_channel(stop.guild_id, cx),
        }
    }
    pub(crate) fn show_channel(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_preview_elsewhere(cx);
        self.call_view = false;
        self.leave_compose(cx);
        self.announcement_channel_opened(&channel, cx);
        let placeholder = match channel.kind {
            ChannelKind::Forum => "Enter a message...".to_owned(),
            ChannelKind::Thread => self.thread_placeholder(&channel),
            _ => format!("Message {}", channel_mention(&channel)),
        };
        self.composer.update(cx, |state, cx| state.set_placeholder(placeholder, window, cx));
        self.last_channel.insert(self.guild_id.clone(), channel.id.clone());
        self.places.visit(&channel.id, self.guild_id.as_deref());
        home::save_last_channel(self.my_id(), self.guild_id.as_deref(), &channel.id);
        let id = channel.id.clone();
        self.follow_members(&channel);
        self.show_member_list(&channel, cx);
        let mut left_past = false;
        if let Some(previous) = self.channel.as_ref().map(|c| c.id.clone()).filter(|p| *p != id) {
            left_past = self.close_window(&previous);
        }
        // The channel we're leaving keeps what arrived while it was open.
        if let Some(previous) = self.channel.as_ref().filter(|c| c.id != id).and_then(|c| self.feeds.get(&c.id).map(|f| (c.id.clone(), f)))
            && previous.1.loaded
        {
            cache::save(&mut self.launch.messages, &previous.0, &previous.1.messages);
        }
        self.warm_feed(&id);
        self.load_dm_profile(&channel, cx);
        self.command_picker.reset();
        self.clear_failed_interactions();
        let mut left = None;
        if let Some(previous) = self.channel.as_ref().map(|c| c.id.clone()).filter(|p| *p != id) {
            match self.scroll_anchor().filter(|_| !left_past) {
                Some(anchor) => self.scroll_anchors.insert(previous.clone(), anchor),
                None => self.scroll_anchors.remove(&previous),
            };
            left = Some(previous);
        }
        let is_forum = channel.kind == ChannelKind::Forum;
        self.channel = Some(channel);
        self.pending_files = self.drafts.take_files(&id);
        self.drafts.tray_of = Some(id.clone());
        if let Some(left) = left.filter(|id| !self.feed_on_screen(id))
            && let Some(feed) = self.feeds.get_mut(&left)
        {
            crate::gateway::trim_left(feed, self.scroll_anchors.get(&left).map(|(message, _)| message.as_str()));
        }
        self.editing = None;
        self.restore_draft(window, cx);
        // Opening a channel or DM puts the cursor in its composer, as Discord's.
        if !is_forum {
            self.composer.update(cx, |state, cx| state.focus(window, cx));
        }
        self.send_error = None;
        self.autocomplete = None;
        self.scrolled_up = false;
        // Cached channels show at once; every open also refreshes in the background.
        // Messages after this sit under Discord's red NEW line until the channel is left.
        self.unread_marker = self.unread(&id).then(|| self.read_states.get(&id).map(|r| r.last_read)).flatten();
        self.reset_catch_up();
        if self.channel.as_ref().is_some_and(|c| c.kind == ChannelKind::Forum) {
            self.open_forum(id, cx);
            self.unread_scroll_pending = false;
            self.ack_open(cx);
            // lint-allow(global-notify): opening a forum changes the channel list, the feed and the panel together
            return cx.notify();
        }
        let count = self.feeds.get(&id).map_or(0, |f| f.messages.len());
        self.list.reset(count);
        // With news, the channel opens on its first unread, under the NEW line, and stays unread until you
        // scroll down to the newest message (Discord's auto-read needs the bottom); otherwise it's read now.
        // Without, it opens where it was left.
        self.unread_scroll_pending = self.unread_marker.is_some();
        self.scroll_to_first_unread();
        if self.unread_marker.is_none()
            && let Some(anchor) = self.scroll_anchors.get(&id).cloned()
        {
            self.scroll_to_anchor(anchor);
        }
        self.fetch_latest(&id, cx);
        if self.unread_marker.is_none() {
            self.ack_open(cx);
        }
        self.ack_once_shown(cx);
        // lint-allow(global-notify): opening a channel changes the channel list, the feed, the composer and the panel together
        cx.notify();
    }
    // The message at the top of the open feed and how far into it, while scrolled up from the newest.
    pub(crate) fn scroll_anchor(&self) -> Option<(String, gpui_kit::Pixels)> {
        if !self.scrolled_up {
            return None;
        }
        // An old window (a jump) isn't kept, so neither is the place in it.
        if self.in_old_window() {
            return None;
        }
        let top = self.list.logical_scroll_top();
        let feed = self.feeds.get(&self.channel.as_ref()?.id)?;
        Some((feed.messages.get(top.item_ix)?.id.clone(), top.offset_in_item))
    }
    // Back to an anchor, if its message is still in the feed.
    pub(crate) fn scroll_to_anchor(&mut self, (message_id, offset): (String, gpui_kit::Pixels)) {
        let Some(feed) = self.channel.as_ref().and_then(|c| self.feeds.get(&c.id)) else { return };
        let Some(item_ix) = feed.messages.iter().position(|m| m.id == message_id) else { return };
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: offset });
        self.scrolled_up = true;
    }
    // Puts the first unread message near the top, once it's loaded.
    pub(crate) fn scroll_to_first_unread(&mut self) {
        let (Some(read), Some(channel)) = (self.unread_marker, self.channel.as_ref()) else { return };
        if !self.unread_scroll_pending {
            return;
        }
        let Some(feed) = self.feeds.get(&channel.id) else { return };
        let Some(first) = feed.messages.iter().position(|m| order(&m.id) > read) else { return };
        // Its row opens with the NEW line, at the feed's top, just under the unread bar.
        self.list.scroll_to(ListOffset { item_ix: first, offset_in_item: gpui_kit::Pixels::ZERO });
        self.unread_scroll_pending = false;
    }
    /// Hovering a channel warms its cache so the click shows messages instantly.
    pub(crate) fn prefetch(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if self.feeds.get(channel_id).is_some_and(|f| f.loaded || f.fetching) {
            return;
        }
        self.fetch_latest(channel_id, cx);
    }
    pub(crate) fn fetch_latest(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if crate::discord::is_unmade(channel_id) {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        let feed = self.feeds.entry(channel_id.to_owned()).or_default();
        if feed.fetching || feed.has_newer {
            return;
        }
        feed.fetching = true;
        let id = channel_id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = client.messages(&id, discord::Page::Latest).await;
            this.update(cx, |this, cx| this.merge_latest(&id, result, cx)).ok();
        })
        // lint-allow(detached-task): one request for the latest messages, then it ends
        .detach();
    }
    // Asks for a channel's messages again after a failed load.
    pub(crate) fn retry_feed(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(feed) = self.feeds.get_mut(id) {
            feed.error = None;
        }
        self.fetch_latest(id, cx);
        self.redraw_main(cx);
    }
    pub(crate) fn merge_latest(&mut self, channel_id: &str, result: Result<Vec<Message>, String>, cx: &mut Context<Self>) {
        let is_open = self.channel.as_ref().is_some_and(|c| c.id == channel_id);
        // Read before the feed changes: the reset below would otherwise drop a reader scrolled up back to the bottom.
        let anchor = is_open.then(|| self.scroll_anchor()).flatten();
        let feed = self.feeds.entry(channel_id.to_owned()).or_default();
        feed.fetching = false;
        let fetched = match result {
            Ok(fetched) => fetched,
            Err(error) => {
                feed.error = Some(error.into());
                self.resume_jump(channel_id, cx);
                return self.redraw_main(cx);
            }
        };
        let newest = fetched.last().map(|m| order(&m.id)).unwrap_or(0);
        let kept: Vec<Message> = feed.messages.iter().filter(|m| m.state != SendState::Sent || order(&m.id) > newest).cloned().collect();
        let same_newest = feed.messages.last().map(|m| &m.id) == fetched.last().map(|m| &m.id);
        // After a drop, the pages scrolled back to stay when the new page reaches them.
        let oldest = fetched.first().map(|m| order(&m.id)).unwrap_or(0);
        let older: Vec<Message> = match feed.gap_after.take().is_some_and(|last| last >= oldest && oldest > 0) {
            true => feed.messages.iter().filter(|m| m.state == SendState::Sent && order(&m.id) < oldest).cloned().collect(),
            false => Vec::new(),
        };
        let unchanged = kept.is_empty() && feed.loaded && feed.messages.len() == older.len() + fetched.len() && same_newest;
        let has_more = if older.is_empty() { fetched.len() == 50 } else { feed.has_more };
        let reached_start = feed.has_more && !has_more;
        feed.has_more = has_more;
        feed.messages = Arc::new(older.into_iter().chain(fetched).chain(kept).collect());
        feed.loaded = true;
        feed.error = None;
        cache::save(&mut self.launch.messages, channel_id, &feed.messages);
        let count = feed.messages.len();
        let authors: Vec<String> = feed.messages.iter().map(|m| m.author.id.clone()).collect();
        if is_open && !unchanged {
            self.list.reset(count);
            if let Some(anchor) = anchor {
                self.scroll_to_anchor(anchor);
            }
            self.scroll_to_first_unread();
        } else if is_open && reached_start {
            // The first row now carries the DM's start header.
            self.list.remeasure_items(0..1.min(count));
        }
        if is_open {
            // Tried once the messages are in: a first unread that never loads mustn't hold off reading.
            self.unread_scroll_pending = false;
            self.ack_once_shown(cx);
            self.read_back(cx);
        }
        self.request_missing_roles(authors, cx);
        self.resume_jump(channel_id, cx);
        self.redraw_main(cx);
    }
    // History from REST carries no member roles; ask the gateway for the authors we can't colour yet.
    // History from REST names authors by their account; once their member entries arrive, show
    // them as the server does (nickname and server avatar).
    pub(crate) fn apply_members(&mut self, guild_id: &str, cx: &gpui_kit::App) {
        let Some(known) = self.members.read(cx).by_guild.get(guild_id) else { return };
        let stale = |m: &Message| m.guild_id.as_deref() == Some(guild_id) && known.get(&m.author.id).is_some_and(|k| k.name != m.author.name || k.avatar != m.author.avatar);
        // Member lists update often: only a feed that actually changes is copied for writing.
        for feed in self.feeds.values_mut().filter(|f| f.messages.iter().any(stale)) {
            for message in Arc::make_mut(&mut feed.messages).iter_mut().filter(|m| stale(m)) {
                let member = &known[&message.author.id];
                message.author.name.clone_from(&member.name);
                message.author.avatar.clone_from(&member.avatar);
            }
        }
    }
    pub(crate) fn request_missing_roles(&mut self, authors: Vec<String>, cx: &mut Context<Self>) {
        self.look_up_mentions(cx);
        if let Some(guild_id) = self.guild_id.clone() {
            self.apply_members(&guild_id, cx);
        }
        let (Some(client), Some(guild_id)) = (&self.client, &self.guild_id) else { return };
        let known = self.members.read(cx).roles.get(guild_id);
        let mut missing: Vec<String> = Vec::new();
        for id in authors {
            if known.is_some_and(|k| k.contains_key(&id)) || !self.requested_members.insert((guild_id.clone(), id.clone())) {
                continue;
            }
            missing.push(id);
        }
        for chunk in missing.chunks(100) {
            client.request_members(guild_id, chunk.to_vec());
        }
    }
    // Reads the open channel up to its newest message, only while that message is in view and the window
    // has focus (Discord's auto-read).
    pub(crate) fn ack_open(&mut self, cx: &mut Context<Self>) {
        if self.scrolled_up || !self.window_active || self.unread_scroll_pending || self.in_old_window() {
            return;
        }
        let (Some(client), Some(channel)) = (self.client.clone(), self.channel.as_ref()) else { return };
        if self.held_unread.as_ref() == Some(&channel.id) {
            return;
        }
        // Messages missed in a drop aren't on screen yet, so they aren't read.
        if self.feeds.get(&channel.id).is_some_and(|f| f.gap_after.is_some()) {
            let id = channel.id.clone();
            return self.fetch_latest(&id, cx);
        }
        let Some(&last) = self.last_message.get(&channel.id) else { return };
        let read = self.read_states.entry(channel.id.clone()).or_default();
        if read.last_read >= last && read.mentions == 0 {
            return;
        }
        let mentioned = read.mentions > 0;
        read.last_read = last;
        read.mentions = 0;
        client.ack_soon(&channel.id, &last.to_string(), mentioned);
        // The channel list's unread pill and the feed's unread bar both go.
        self.redraw(part::Column::Nav, cx);
        self.redraw_main(cx);
    }
    // Reads the open channel once its feed is laid out with the newest message in view. The list's scroll handler
    // runs only on a wheel or drag, so a feed that opens at the bottom, or fits without scrolling, needs this.
    pub(crate) fn ack_once_shown(&mut self, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        // Two hops: next-frame callbacks run before that frame draws, so only the second sees the new rows laid out.
        let _ = self.main_window.update(cx, |_, window, _| {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |_, cx| {
                    this.update(cx, |this, cx| this.ack_if_newest_shown(cx)).ok();
                });
            });
        });
    }
    fn ack_if_newest_shown(&mut self, cx: &mut Context<Self>) {
        let Some(newest) = self.list.item_count().checked_sub(1) else { return };
        let Some(below) = self.list.item_is_below_viewport(newest) else { return };
        let below = below || self.in_old_window();
        // A jump to the first unread moves the list without a scroll event, so this is also where it learns it's away.
        if self.scrolled_up != below {
            self.scrolled_up = below;
            self.redraw_main(cx);
        }
        self.ack_open(cx);
    }
    pub(crate) fn open_pins(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(channel)) = (self.client.clone(), self.channel.clone()) else { return };
        self.see_pins(&channel.id, cx);
        self.pins = Some(None);
        self.pins_page = PinsPage { channel_id: channel.id.clone(), ..Default::default() };
        self.pins_list.reset(0);
        // lint-allow(global-notify): the panel's width and the header's pressed Pins button change with it
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = client.pins(&channel.id, None).await;
            this.update(cx, |this, cx| {
                // Another channel's pins may have been opened meanwhile.
                if this.pins.is_some() && this.pins_page.channel_id == channel.id {
                    this.pins_page.next = result.as_ref().ok().and_then(|(_, next)| next.clone());
                    this.pins = Some(Some(result.map(|(pins, _)| pins).map_err(Into::into)));
                }
                // lint-allow(global-notify): the pins panel is drawn in its cached column, which redraws only with the app
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): one request for the pins, then it ends
        .detach();
    }
    // The next page of pins, as the list scrolls near its end; Discord's `before` is the last `pinned_at`.
    pub(crate) fn load_more_pins(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(next)) = (self.client.clone(), self.pins_page.next.clone()) else { return };
        if self.pins_page.loading || !matches!(self.pins, Some(Some(Ok(_)))) {
            return;
        }
        self.pins_page.loading = true;
        let channel_id = self.pins_page.channel_id.clone();
        cx.spawn(async move |this, cx| {
            let result = client.pins(&channel_id, Some(&next)).await;
            this.update(cx, |this, cx| {
                if this.pins_page.channel_id != channel_id {
                    return;
                }
                this.pins_page.loading = false;
                let (Ok((more, next)), Some(Some(Ok(pins)))) = (result, &mut this.pins) else { return };
                this.pins_page.next = next;
                let old = pins.len();
                pins.extend(more);
                this.pins_list.splice(old..old, pins.len() - old);
                // lint-allow(global-notify): the pins popover is drawn by the overlays, which render with the app
                cx.notify();
            })
            .ok();
        })
        // lint-allow(detached-task): one request for a page of pins, then it ends
        .detach();
    }
}
