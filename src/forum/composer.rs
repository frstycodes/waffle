// A post being written: opening the form over the forum's posts, what goes in it, and sending it. Its message is the
// channel's own composer, so pictures, emoji, stickers, mentions, drafts and pasting work as in a chat.
use super::*;

impl Waffle {
    /// Whether the open forum shows its new post form rather than its posts.
    pub(crate) fn writing_post(&self) -> bool {
        self.open_composer().is_some()
    }

    // Whether what the composer in use sends would start a post.
    pub(crate) fn composing_post(&self) -> bool {
        self.compose_channel().is_some_and(|c| c.kind == ChannelKind::Forum)
    }

    pub(super) fn open_composer(&self) -> Option<(&Channel, &Composer)> {
        let forum = self.channel.as_ref().filter(|c| c.kind == ChannelKind::Forum)?;
        Some((forum, self.forums.get(&forum.id)?.composer.as_ref()?))
    }

    pub(super) fn composer_mut(&mut self) -> Option<&mut Composer> {
        let forum = self.channel.as_ref().filter(|c| c.kind == ChannelKind::Forum)?;
        self.forums.get_mut(&forum.id)?.composer.as_mut()
    }

    pub(super) fn change_composer(&mut self, change: impl FnOnce(&mut Composer), cx: &mut Context<Self>) {
        if let Some(composer) = self.composer_mut() {
            change(composer);
            self.redraw(Column::Main, cx);
        }
    }

    // The form, with the draft left in this forum or else its template. The guidelines open by themselves the first
    // time in each forum.
    pub(super) fn open_new_post(&mut self, forum_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_in(&forum_id, perm::SEND_MESSAGES) || self.writing_post() {
            return;
        }
        let Some(forum) = self.forum_channel(&forum_id).cloned() else { return };
        let title = self.ensure_forum_search(&forum_id, window, cx);
        let tag_search = cx.new(|cx| InputState::new(window, cx).placeholder("Enter a tag..."));
        cx.subscribe_in(&tag_search, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.pick_first_tag(window, cx),
            InputEvent::Change => this.redraw(Column::Main, cx),
            _ => {}
        })
        .detach(); // lint-allow(detached-task): the subscription ends when the input, held in ForumState, drops
        let state = self.forums.entry(forum_id).or_default();
        state.forms += 1;
        state.titled = true;
        let token = state.forms;
        if !state.guidelines_seen && guidelines_text(&forum).is_some() {
            state.guidelines_open = true;
        }
        state.guidelines_seen = true;
        // What the list was filtered by is what the post is about.
        let tags: Vec<String> = state.filter.iter().filter(|id| forum.props.tags.iter().any(|t| &t.id == *id && !t.moderated)).take(MAX_TAGS).cloned().collect();
        let began = (title.read(cx).value().trim().to_owned(), tags.clone());
        state.composer = Some(Composer { token, tags, tag_search, began, picking_tags: false, sticker: None, thumbnail: None, previewing: false, error: None, sending: false });
        self.use_compose(false, cx);
        let template = forum.props.template.trim().to_owned();
        if self.composer.read(cx).value().trim().is_empty() && !template.is_empty() {
            self.composer.update(cx, |state, cx| state.set_value(template, window, cx));
            self.has_draft = true;
        }
        title.update(cx, |state, cx| {
            state.set_placeholder("Title", window, cx);
            state.focus(window, cx);
        });
        self.redraw(Column::Main, cx);
    }

    pub(super) fn open_guidelines(&mut self, forum_id: String, _: &mut Window, cx: &mut Context<Self>) {
        let state = self.forums.entry(forum_id).or_default();
        (state.guidelines_open, state.guidelines_seen) = (!state.guidelines_open, true);
        self.redraw(Column::Main, cx);
    }

    /// Closes the form and brings the posts back, asking first when something was written. False when none was open.
    pub(crate) fn close_new_post(&mut self, cx: &mut Context<Self>) -> bool {
        if self.composer_mut().is_some_and(|c| std::mem::take(&mut c.picking_tags)) {
            self.redraw(Column::Main, cx);
            return true;
        }
        let Some((forum, composer)) = self.open_composer() else { return false };
        let id = forum.id.clone();
        let text = if self.compose_thread.is_some() { String::new() } else { self.composer.read(cx).value().trim().to_owned() };
        let written = composer.began != (self.forum_query(&id, cx), composer.tags.clone())
            || composer.sticker.is_some()
            || !self.pending_files.is_empty()
            || (!text.is_empty() && text != forum.props.template.trim());
        if written && !composer.sending {
            let token = composer.token;
            self.confirm_discard(move |this, window, cx| this.discard_new_post(&id, token, window, cx), cx);
            return true;
        }
        if let Some(state) = self.forums.get_mut(&id) {
            state.composer = None;
        }
        self.autocomplete = None;
        self.send_error = None;
        // Its title is the search again, looked up as it stands.
        self.queue_forum_search(&id, cx);
        true
    }

    // "Exit" on a form with something in it: what was written goes, and its title is the search it was before.
    fn discard_new_post(&mut self, forum_id: &str, token: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(began) = self.forums.get(forum_id).and_then(|s| s.composer.as_ref()).filter(|c| c.token == token).map(|c| c.began.0.clone()) else { return };
        let here = self.channel.as_ref().is_some_and(|c| c.id == forum_id);
        self.clear_post_draft(forum_id, here, window, cx);
        if let Some(title) = self.forums.get(forum_id).and_then(|s| s.search.clone()) {
            title.update(cx, |state, cx| state.set_value(began, window, cx));
        }
        self.queue_forum_search(forum_id, cx);
    }

    pub(super) fn toggle_post_draft_tag(&mut self, tag_id: &str, cx: &mut Context<Self>) {
        let Some(composer) = self.composer_mut() else { return };
        match composer.tags.iter().position(|t| t == tag_id) {
            Some(at) => drop(composer.tags.remove(at)),
            None if composer.tags.len() < MAX_TAGS => composer.tags.push(tag_id.to_owned()),
            None => {}
        }
        composer.error = None;
        self.redraw(Column::Main, cx);
    }

    // Enter in the tag list's search: the first match that can still be added.
    fn pick_first_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((forum, composer)) = self.open_composer() else { return };
        let typed = composer.tag_search.read(cx).value().to_string();
        let first = tag_matches(&forum.props.tags, &typed, self.can_in(&forum.id, perm::MANAGE_THREADS)).into_iter().find(|t| !composer.tags.contains(&t.id)).map(|t| t.id.clone());
        let search = composer.tag_search.clone();
        if let Some(tag) = first {
            self.toggle_post_draft_tag(&tag, cx);
            search.update(cx, |state, cx| state.set_value("", window, cx));
        }
    }

    // A sticker picked for a post goes in with its message, in place of the one before.
    pub(crate) fn sticker_for_post(&mut self, sticker: &Sticker, cx: &mut Context<Self>) -> bool {
        if !self.composing_post() {
            return false;
        }
        self.gif_picker = None;
        self.change_composer(|c| (c.sticker, c.error) = (Some(sticker.clone()), None), cx);
        self.redraw_overlays(cx);
        true
    }

    // A GIF picked for a post is its link, written where the cursor is.
    pub(crate) fn gif_for_post(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.composing_post() {
            return false;
        }
        self.composer.update(cx, |state, cx| {
            state.insert(url.to_owned(), window, cx);
            state.focus(window, cx);
        });
        self.redraw_overlays(cx);
        true
    }

    pub(super) fn pick_thumbnail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(token) = self.open_composer().map(|(_, c)| c.token) else { return };
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            this.update_in(cx, |this, window, cx| {
                let Some(path) = paths.into_iter().next().filter(|_| this.open_composer().is_some_and(|(_, c)| c.token == token)) else { return };
                if crate::attachments::FileKind::of(&path) == crate::attachments::FileKind::Other {
                    return this.change_composer(|c| c.error = Some("A thumbnail has to be a picture or a video.".into()), cx);
                }
                this.use_compose(false, cx);
                let before = this.composer_mut().and_then(|c| c.thumbnail.replace(path.clone())).filter(|b| *b != path);
                this.pending_files.retain(|f| Some(&f.source) != before.as_ref());
                this.add_files(vec![path], window, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once the file prompt resolves, and holds only a weak handle
    }

    /// Sending from a forum's composer starts the post. False anywhere else.
    pub(crate) fn submit_new_post(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.composing_post() {
            return false;
        }
        let Some((forum, composer)) = self.open_composer() else { return true };
        if composer.sending || self.composer_guard().is_some() || self.counting_down() {
            return true;
        }
        let (forum, token, tags) = (forum.clone(), composer.token, composer.tags.clone());
        let (sticker, thumbnail) = (composer.sticker.clone(), composer.thumbnail.clone());
        let name = self.forum_query(&forum.id, cx);
        let typed = crate::completion::wire_text(&self.composer.read(cx).content());
        let typed = if self.account_settings.pick(crate::settings::proto::picks::Pick::ConvertEmoticons) != 0 { crate::emoticons::convert(&typed) } else { typed };
        let mut content = self.to_wire(typed.trim());
        let mut files = self.pending_files.clone();
        thumbnail_first(&mut files, thumbnail.as_deref());
        let has_message = !content.is_empty() || !files.is_empty() || sticker.is_some();
        let missing_tag = forum.props.require_tag && tags.is_empty();
        let problem = post_error(&name, has_message, missing_tag).map(SharedString::from).or_else(|| files_error(&files, self.upload_limit()).map(Into::into));
        if problem.is_some() {
            self.change_composer(|c| c.error = problem, cx);
            return true;
        }
        if !confirmed {
            self.hold_up = self.hold_up_for(&content, cx);
            if self.hold_up.is_some() {
                self.redraw(Column::Main, cx);
                return true;
            }
        }
        self.hold_up = None;
        // Over Discord's limit, the text goes as a message.txt, as in a chat.
        if content.chars().count() > crate::discord::message_limit(self.my_account.premium_type) {
            let text = (files.len() < crate::discord::MAX_FILES).then(|| crate::attachments::save_message_text(&content).ok().and_then(PendingFile::new)).flatten();
            let Some(text) = text else {
                self.change_composer(|c| c.error = Some("Your message is too long. Remove a file, or shorten the message.".into()), cx);
                return true;
            };
            files.push(text);
            content.clear();
        }
        let Some(client) = self.client.clone() else { return true };
        self.change_composer(|c| (c.sending, c.error) = (true, None), cx);
        let guild_id = self.guild_id.clone().unwrap_or_default();
        let files: Vec<crate::discord::Upload> = files.iter().map(PendingFile::upload).collect();
        let archive_after = if forum.props.archive_after > 0 { forum.props.archive_after } else { ARCHIVE_AFTER };
        let body = post_body(&name, &content, &tags, &files, sticker.as_ref().map(|s| s.id.as_str()), archive_after);
        cx.spawn_in(window, async move |this, cx| {
            let path = format!("/channels/{}/threads?use_nested_fields=true", forum.id);
            let created = match files.is_empty() {
                true => client.call(Method::POST, path, Some(body)).await,
                false => client.call_files(path, body, files).await,
            };
            this.update_in(cx, |this, window, cx| this.post_answered(&forum.id, token, created.map(|t| parse_thread(&t, &guild_id)), guild_id, window, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        true
    }

    // The form the post was sent from may be closed by now, or another opened since: only its own form and draft go.
    fn post_answered(&mut self, forum_id: &str, token: u64, created: Result<Option<Channel>, String>, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let form = self.forums.get_mut(forum_id).and_then(|s| s.composer.as_mut());
        let (ours, replaced) = (form.as_ref().is_some_and(|c| c.token == token), form.as_ref().is_some_and(|c| c.token != token));
        let post = match created {
            Ok(post) => post,
            Err(error) => {
                if let Some(form) = form.filter(|_| ours) {
                    (form.sending, form.error) = (false, Some(error.into()));
                    return self.redraw(Column::Main, cx);
                }
                return self.show_toast(error, cx);
            }
        };
        let here = self.channel.as_ref().is_some_and(|c| c.id == forum_id);
        if !replaced {
            self.clear_post_draft(forum_id, here, window, cx);
        }
        self.slowmode_sent(forum_id, cx);
        let Some(post) = post else { return self.show_toast("Your post is up, but Waffle couldn't open it.", cx) };
        self.on_event(crate::discord::Event::ChannelUpsert { guild_id, channel: post.clone() }, cx);
        if here && ours {
            self.open_channel(post, window, cx);
        }
    }

    fn clear_post_draft(&mut self, forum_id: &str, here: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.forums.get_mut(forum_id) {
            state.composer = None;
            if let Some(title) = state.search.clone() {
                title.update(cx, |state, cx| state.set_value("", window, cx));
            }
        }
        if here {
            self.use_compose(false, cx);
            self.composer.update(cx, |state, cx| state.set_value("", window, cx));
            self.pending_files.clear();
            (self.has_draft, self.send_error, self.autocomplete) = (false, None, None);
        } else {
            self.drafts.take_files(forum_id);
        }
        self.drafts.clear(forum_id);
        self.save_drafts_soon(cx);
        self.redraw(Column::Main, cx);
    }
}
