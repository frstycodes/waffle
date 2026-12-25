// What a forum loads and holds: its posts, their opening messages, unread counts, its search and its view.
use super::*;

impl Waffle {
    // The forum's posts we know of: active ones from the gateway, then archived ones, unsorted.
    pub(super) fn forum_posts(&self, forum_id: &str) -> Vec<Channel> {
        let mut posts: Vec<Channel> = self.guilds.iter().flat_map(|g| g.threads.iter()).filter(|t| t.parent_id.as_deref() == Some(forum_id)).cloned().collect();
        if let Some(state) = self.forums.get(forum_id) {
            posts.extend(state.archived.iter().filter(|a| !posts.iter().any(|p| p.id == a.id)).cloned().collect::<Vec<_>>());
        }
        posts
    }

    pub(super) fn forum_channel(&self, forum_id: &str) -> Option<&Channel> {
        self.guilds.iter().find_map(|g| g.channel(forum_id)).or(self.channel.as_ref().filter(|c| c.id == forum_id))
    }

    pub(super) fn forum_view(&self, forum: &Channel) -> ForumView {
        self.forums.get(&forum.id).and_then(|s| s.view).unwrap_or_else(|| ForumView::of(forum))
    }

    // A post wherever we hold it: the server's threads, a forum's archived posts or its search results.
    pub(crate) fn forum_post(&self, post_id: &str) -> Option<Channel> {
        let threads = self.guilds.iter().flat_map(|g| g.threads.iter());
        let held = self.forums.values().flat_map(|s| s.archived.iter().chain(s.found.iter().flat_map(|f| f.posts.iter())));
        threads.chain(held).find(|p| p.id == post_id).cloned()
    }

    pub(crate) fn update_post(&mut self, post_id: &str, change: impl Fn(&mut Channel)) {
        let threads = self.guilds.iter_mut().flat_map(|g| g.threads.iter_mut());
        let held = self.forums.values_mut().flat_map(|s| s.archived.iter_mut().chain(s.found.iter_mut().flat_map(|f| f.posts.iter_mut())));
        threads.chain(held).chain(self.channel.as_mut()).filter(|p| p.id == post_id).for_each(&change);
    }

    // Opening a forum: its first page once, again after a failure, and whatever the posts since then lack.
    pub(crate) fn open_forum(&mut self, forum_id: String, cx: &mut Context<Self>) {
        if self.forums.get(&forum_id).is_none_or(|s| !s.loaded || s.error.is_some()) {
            return self.load_forum(forum_id, cx);
        }
        self.load_forum_previews(&forum_id, cx);
        self.request_forum_unreads(&forum_id);
    }

    pub(crate) fn load_forum(&mut self, forum_id: String, cx: &mut Context<Self>) {
        self.request_forum_unreads(&forum_id);
        let history = self.can_in(&forum_id, perm::READ_MESSAGE_HISTORY);
        let match_all = self.forum_channel(&forum_id).is_some_and(|f| self.forum_view(f).match_all);
        let Some(client) = self.client.clone() else { return };
        let state = self.forums.entry(forum_id.clone()).or_default();
        // Without tags there is nothing to match some or all of.
        let key = ArchiveKey { tags: state.filter.clone(), match_all: match_all && !state.filter.is_empty() };
        if key != state.archive {
            (state.archive, state.offset, state.loading, state.has_more) = (key.clone(), 0, false, false);
        }
        if state.loading || !history {
            return;
        }
        (state.loading, state.error) = (true, None);
        state.fetch += 1;
        let (fetch, offset) = (state.fetch, state.offset);
        let guild_id = self.guild_id.clone().unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, archive_path(&forum_id, &key, offset), None).await;
            this.update(cx, |this, cx| {
                let state = this.forums.entry(forum_id.clone()).or_default();
                let latest = state.fetch == fetch;
                if latest {
                    state.loading = false;
                }
                match result {
                    Ok(body) => {
                        let page = body["threads"].as_array().into_iter().flatten().filter_map(|t| parse_thread(t, &guild_id)).collect();
                        add_unheld(&mut state.archived, page);
                        insert_previews(state, &body);
                        if latest {
                            state.loaded = true;
                            state.offset += body["threads"].as_array().map_or(0, Vec::len);
                            state.has_more = body["has_more"].as_bool().unwrap_or(false);
                        }
                    }
                    Err(error) if latest => state.error = Some(error.into()),
                    Err(_) => {}
                }
                this.load_forum_previews(&forum_id, cx);
                this.request_forum_unreads(&forum_id);
                this.redraw(Column::Main, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
        self.redraw(Column::Main, cx);
    }

    // Unread counts for the posts we've read before that have newer messages, each asked once per ack.
    // Not verified: which posts Discord's client includes; this sends the ones with a read state behind.
    pub(super) fn request_forum_unreads(&mut self, forum_id: &str) {
        let Some(client) = self.client.clone() else { return };
        let guild_id = self.guild_id.clone().unwrap_or_default();
        let behind: Vec<(String, u64)> = self.forum_posts(forum_id).iter().filter_map(|p| Some((p.id.clone(), self.read_behind(p)?))).collect();
        let state = self.forums.entry(forum_id.to_owned()).or_default();
        let threads: Vec<(String, u64)> = behind.into_iter().filter(|(id, ack)| state.unreads_asked.get(id) != Some(ack)).take(MAX_UNREAD_REQUEST).collect();
        if threads.is_empty() {
            return;
        }
        state.unreads_asked.extend(threads.iter().cloned());
        client.request_forum_unreads(&guild_id, forum_id, &threads);
    }

    // Our ack in a post whose latest message is past it.
    pub(super) fn read_behind(&self, post: &Channel) -> Option<u64> {
        let ack = self.read_states.get(&post.id)?.last_read;
        (post.last_message_id.as_deref().map_or(0, snowflake) > ack).then_some(ack)
    }

    pub(crate) fn on_forum_unreads(&mut self, forum_id: &str, counts: Vec<(String, u32)>) {
        if let Some(state) = self.forums.get_mut(forum_id) {
            state.unread_counts.extend(counts);
        }
    }

    // Someone else's new post waits behind "N New Posts"; our own go straight in.
    pub(crate) fn on_forum_post_created(&mut self, forum_id: &str, post_id: String, owner_id: &str, cx: &mut Context<Self>) {
        if owner_id == self.my_id() {
            return;
        }
        self.notify_new_post(forum_id, &post_id, owner_id, cx);
        let Some(state) = self.forums.get_mut(forum_id) else { return };
        if !state.held_back.contains(&post_id) {
            state.held_back.push(post_id);
        }
    }

    // A forum whose New Posts Created is on says so on the desktop, under the message rules' quiet states. A text
    // channel's new thread comes this way too, and tells no one.
    fn notify_new_post(&self, forum_id: &str, post_id: &str, owner_id: &str, cx: &Context<Self>) {
        if !self.prefs.desktop_notifications || self.is_quiet() || self.hidden_author(owner_id).is_some() {
            return;
        }
        if self.window_active && self.channel.as_ref().is_some_and(|c| c.id == forum_id) {
            return;
        }
        let Some((guild, forum)) = self.guilds.iter().find_map(|g| Some((g, g.channels.iter().find(|c| c.id == forum_id && c.kind == ChannelKind::Forum)?))) else { return };
        let settings = self.settings_for(&guild.id);
        let category = forum.parent_id.as_deref();
        let muted = settings.is_muted() || settings.channel_muted(forum_id) || category.is_some_and(|c| settings.channel_muted(c));
        let hidden = settings.opt_in() && !settings.opted_in(forum_id) && !category.is_some_and(|c| settings.opted_in(c));
        if muted || hidden || !crate::channel_menu::notifies_new_posts(&settings, forum) {
            return;
        }
        let name = guild.threads.iter().find(|t| t.id == post_id).map_or("New post", |t| t.name.as_str());
        crate::notify::post_note(crate::notify::Note {
            title: format!("{} (#{})", guild.name, forum.name),
            body: format!("{name} - Posted by {}", self.user_name(owner_id, cx)),
            link: format!("https://discord.com/channels/{}/{post_id}", guild.id),
            avatar: self.known_users(cx).into_iter().find(|u| u.id == owner_id).map(|u| u.avatar),
            image: None,
            reply: false,
        });
    }

    pub(super) fn show_held_back(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        if let Some(state) = self.forums.get_mut(forum_id) {
            state.held_back.clear();
        }
        // Shown, they're read; the badge stays until you leave.
        if self.channel.as_ref().is_some_and(|c| c.id == forum_id) {
            self.unread_marker = self.unread_marker.or_else(|| self.read_states.get(forum_id).map(|r| r.last_read));
            self.ack_open(cx);
        }
        self.load_forum_previews(forum_id, cx);
        self.redraw(Column::Main, cx);
    }

    // First messages for posts that don't have one yet, ten per request.
    pub(super) fn load_forum_previews(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let posts = self.forum_posts(forum_id);
        let state = self.forums.entry(forum_id.to_owned()).or_default();
        let found = state.found.iter().flat_map(|f| f.posts.iter());
        let wanted: Vec<String> = posts.iter().chain(found).map(|p| p.id.clone()).filter(|id| !state.previews.contains_key(id) && !state.requested.contains(id)).collect();
        for batch in wanted.chunks(10) {
            state.requested.extend(batch.iter().cloned());
            let (client, forum, ids) = (client.clone(), forum_id.to_owned(), batch.to_vec());
            cx.spawn(async move |this, cx| {
                let result = client.call(Method::POST, format!("/channels/{forum}/post-data"), Some(json!({ "thread_ids": ids }))).await;
                this.update(cx, |this, cx| {
                    let state = this.forums.entry(forum.clone()).or_default();
                    // Asked again the next time the forum opens or gets a post.
                    let Ok(body) = result else { return state.requested.retain(|id| !ids.contains(id)) };
                    for (id, post) in body["threads"].as_object().into_iter().flatten() {
                        match parse_message(&post["first_message"]) {
                            Some(first) => drop(state.previews.insert(id.clone(), first)),
                            None => drop(state.gone.insert(id.clone())),
                        }
                    }
                    this.redraw(Column::Main, cx);
                })
                .ok();
            })
            .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
        }
    }

    // A post Discord just told us about: its opening message follows once the burst it came in is over.
    pub(crate) fn on_forum_post_changed(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        if self.channel.as_ref().is_none_or(|c| c.id != forum_id) {
            return;
        }
        let Some(state) = self.forums.get_mut(forum_id) else { return };
        state.previews_queued += 1;
        let (queued, id) = (state.previews_queued, forum_id.to_owned());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.forums.get(&id).is_some_and(|s| s.previews_queued == queued) {
                    this.load_forum_previews(&id, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
    }

    // A message in a post moves it up its forum and counts as a reply; the opening message fills its card.
    pub(crate) fn on_post_message(&mut self, message: &Message) {
        let Some(post) = self.guilds.iter().flat_map(|g| g.threads.iter()).find(|t| t.id == message.channel_id) else { return };
        let (post_id, forum_id) = (post.id.clone(), post.parent_id.clone().unwrap_or_default());
        self.update_post(&post_id, |p| bump(p, &message.id));
        let Some(state) = self.forums.get_mut(&forum_id) else { return };
        if message.id == post_id {
            state.previews.insert(post_id, message.clone());
        } else if let Some(count) = state.unread_counts.get_mut(&post_id) {
            *count += 1;
        }
    }

    // Whether a card in the open forum draws this message, a post's opening one: its post has the same id.
    pub(crate) fn on_a_card(&self, channel_id: &str, message_id: &str) -> bool {
        channel_id == message_id && self.has_card(channel_id)
    }

    /// Whether the open forum has a card for this post.
    pub(crate) fn has_card(&self, post_id: &str) -> bool {
        self.channel.as_ref().and_then(|c| self.forums.get(&c.id)).is_some_and(|s| s.previews.contains_key(post_id) || s.gone.contains(post_id))
    }

    /// A card's copy of its opening message follows what happens to the message.
    pub(crate) fn change_preview(&mut self, channel_id: &str, message_id: &str, change: impl FnOnce(&mut Message)) {
        if channel_id != message_id {
            return;
        }
        if let Some(first) = self.forums.values_mut().find_map(|s| s.previews.get_mut(message_id)) {
            change(first);
        }
    }

    pub(crate) fn preview_deleted(&mut self, channel_id: &str, message_id: &str) {
        for state in self.forums.values_mut().filter(|_| channel_id == message_id) {
            if state.previews.remove(message_id).is_some() {
                state.gone.insert(message_id.to_owned());
            }
        }
    }

    // The opening messages as their cards read them, for those that came or changed since.
    pub(super) fn read_excerpts(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        let Some(state) = self.forums.get(forum_id) else { return };
        let stale: Vec<Message> = state.previews.values().filter(|m| state.excerpts.get(&m.channel_id).is_none_or(|(from, _)| *from != m.content)).cloned().collect();
        if stale.is_empty() {
            return;
        }
        let texts = self.excerpts(&stale, cx);
        if let Some(state) = self.forums.get_mut(forum_id) {
            state.excerpts.extend(stale.into_iter().zip(texts).map(|(m, text)| (m.channel_id, (m.content, text.into()))));
        }
    }

    // A deleted post leaves every list that still holds it.
    pub(crate) fn forget_post(&mut self, post_id: &str) {
        for state in self.forums.values_mut() {
            state.archived.retain(|p| p.id != post_id);
            state.held_back.retain(|id| id != post_id);
            state.previews.remove(post_id);
            state.requested.remove(post_id);
            state.gone.remove(post_id);
            state.excerpts.remove(post_id);
            state.unread_counts.remove(post_id);
            if let Some(found) = state.found.as_mut() {
                found.posts.retain(|p| p.id != post_id);
            }
        }
    }

    // Deleting a post only the forum holds: an archived one, or one a search found.
    pub(crate) fn delete_held_post(&mut self, post_id: &str, cx: &mut Context<Self>) {
        let Some(post) = self.forum_post(post_id) else { return };
        let (forum_id, id) = (post.parent_id.clone().unwrap_or_default(), post_id.to_owned());
        self.rest_optimistic(
            Method::DELETE,
            format!("/channels/{post_id}"),
            None,
            move |this, _| this.forget_post(&id),
            move |this, cx| {
                if let Some(state) = this.forums.get_mut(&forum_id) {
                    add_unheld(&mut state.archived, vec![post]);
                }
                this.load_forum_previews(&forum_id, cx);
            },
            cx,
        );
    }

    // The field that searches the forum and titles a new post, made the first time the forum draws.
    pub(super) fn ensure_forum_search(&mut self, forum_id: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let hint = self.search_hint(forum_id);
        if let Some(state) = self.forums.get_mut(forum_id)
            && let Some(search) = state.search.clone()
        {
            if state.composer.is_none() && std::mem::take(&mut state.titled) {
                search.update(cx, |search, cx| search.set_placeholder(hint, window, cx));
            }
            return search;
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(hint).validate(|text, _| text.chars().count() <= MAX_TITLE));
        let id = forum_id.to_owned();
        cx.subscribe_in(&search, window, move |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change if this.writing_post() => this.change_composer(|c| c.error = None, cx),
            InputEvent::Change => this.queue_forum_search(&id, cx),
            // From the title, Enter goes on to the message.
            InputEvent::PressEnter { .. } if this.writing_post() => {
                this.use_compose(false, cx);
                this.composer.update(cx, |state, cx| state.focus(window, cx));
            }
            InputEvent::PressEnter { shift: true, .. } => this.open_new_post(id.clone(), window, cx),
            _ => {}
        })
        .detach(); // lint-allow(detached-task): the subscription ends when the search entity, held in ForumState, drops
        self.forums.entry(forum_id.to_owned()).or_default().search = Some(search.clone());
        search
    }

    pub(super) fn search_hint(&self, forum_id: &str) -> &'static str {
        if self.can_in(forum_id, perm::SEND_MESSAGES) { "Search or create a post..." } else { "Search" }
    }

    pub(super) fn forum_query(&self, forum_id: &str, cx: &Context<Self>) -> String {
        self.forums.get(forum_id).and_then(|s| s.search.as_ref()).map(|s| s.read(cx).value().trim().to_owned()).unwrap_or_default()
    }

    // Local matching shows at once; Discord's search follows after the debounce.
    pub(super) fn queue_forum_search(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        let state = self.forums.entry(forum_id.to_owned()).or_default();
        state.pending += 1;
        let (pending, id) = (state.pending, forum_id.to_owned());
        self.redraw(Column::Main, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.forums.get(&id).is_some_and(|s| s.pending == pending) {
                    this.search_forum(&id, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
    }

    pub(super) fn search_forum(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        let Some(forum) = self.forum_channel(forum_id).cloned() else { return };
        let key = SearchKey { query: self.forum_query(forum_id, cx), tags: self.forums.get(forum_id).map(|s| s.filter.clone()).unwrap_or_default(), match_all: self.forum_view(&forum).match_all };
        let history = self.can_in(forum_id, perm::READ_MESSAGE_HISTORY);
        let client = self.client.clone();
        let state = self.forums.entry(forum_id.to_owned()).or_default();
        // Tags alone are the archived pages' to follow.
        if key.query.is_empty() {
            state.found = None;
            let asked = ArchiveKey { match_all: key.match_all && !key.tags.is_empty(), tags: key.tags };
            if state.archive != asked {
                self.load_forum(forum_id.to_owned(), cx);
            }
            return self.redraw(Column::Main, cx);
        }
        if state.found.as_ref().is_some_and(|f| f.key == key && !f.failed) {
            return;
        }
        let Some(client) = client.filter(|_| history) else { return };
        state.found = Some(Found { key: key.clone(), posts: Vec::new(), loading: true, failed: false });
        self.redraw(Column::Main, cx);
        let (guild_id, id) = (self.guild_id.clone().unwrap_or_default(), forum_id.to_owned());
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, search_path(&id, &key), None).await;
            this.update(cx, |this, cx| {
                let Some(state) = this.forums.get_mut(&id) else { return };
                let Some(found) = state.found.as_mut().filter(|f| f.key == key) else { return };
                found.loading = false;
                let Ok(body) = result else {
                    found.failed = true;
                    return this.redraw(Column::Main, cx);
                };
                found.posts = body["threads"].as_array().into_iter().flatten().filter_map(|t| parse_thread(t, &guild_id)).collect();
                insert_previews(state, &body);
                this.load_forum_previews(&id, cx);
                this.redraw(Column::Main, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request or timer resolves, and holds only a weak handle
    }

    pub(super) fn toggle_forum_filter(&mut self, forum_id: &str, tag_id: &str, cx: &mut Context<Self>) {
        let state = self.forums.entry(forum_id.to_owned()).or_default();
        match state.filter.iter().position(|t| t == tag_id) {
            Some(at) => drop(state.filter.remove(at)),
            None => state.filter.push(tag_id.to_owned()),
        }
        self.queue_forum_search(forum_id, cx);
    }

    pub(super) fn clear_forum_filter(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        self.forums.entry(forum_id.to_owned()).or_default().filter.clear();
        self.queue_forum_search(forum_id, cx);
    }

    pub(super) fn change_forum_view(&mut self, forum_id: &str, change: impl Fn(&mut ForumView), cx: &mut Context<Self>) {
        let Some(forum) = self.forum_channel(forum_id) else { return };
        let mut view = self.forum_view(forum);
        change(&mut view);
        self.forums.entry(forum_id.to_owned()).or_default().view = Some(view);
        self.queue_forum_search(forum_id, cx);
    }

    pub(super) fn reset_forum_view(&mut self, forum_id: &str, cx: &mut Context<Self>) {
        self.forums.entry(forum_id.to_owned()).or_default().view = None;
        self.queue_forum_search(forum_id, cx);
    }
}
