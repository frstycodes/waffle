//! Sending messages and files, edits and reactions.

use crate::*;

pub(crate) mod attaching;
pub(crate) mod fitting;
pub(crate) mod outbox;
pub(crate) mod reacting;
pub(crate) mod refusals;
mod trackers;

// Discord's flag on a message whose role mentions didn't all reach the thread.
const ROLES_LEFT_OUT: u64 = 1 << 8;

impl UploadJob {
    /// The files Discord takes, then the ones going to your cloud storage.
    pub(crate) fn all_files(&self) -> impl Iterator<Item = &discord::Upload> {
        self.files.iter().chain(self.cloud.iter().map(|file| &file.upload))
    }
}

impl Waffle {
    /// Enter in the composer sends (optimistically). A mass ping
    /// first opens Hold Up!, unless it's `confirmed` there.
    pub(crate) fn submit(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.held_unread = None;
        let (Some(_), Some(channel), Some(me)) = (self.client.as_ref(), self.compose_channel().cloned(), self.me.clone()) else { return };
        if self.submit_new_post(confirmed, window, cx) || self.submit_new_thread(confirmed, window, cx) {
            return;
        }
        let typed = wire_text(&self.composer.read(cx).content());
        let typed = match self.account_settings.pick(crate::settings::proto::picks::Pick::ConvertEmoticons) != 0 {
            true => emoticons::convert(&typed),
            false => typed,
        };
        let typed = typed.trim();
        if typed.is_empty() && self.pending_files.is_empty() && self.staged_sticker().is_none() {
            return;
        }
        if self.pending_files.iter().any(|f| f.fit.compressing()) {
            self.send_error = Some("Your files are being prepared. Please wait.".into());
            return self.redraw_main(cx);
        }
        if let Some(file) = self.pending_files.iter().find(|f| f.fit == attachments::Fit::TooLong) {
            self.send_error = Some(format!("{} is too long to fit your {} upload limit. Clip it to send.", file.name, chat::format_size(self.upload_limit())).into());
            return self.redraw_main(cx);
        }
        if self.composer_guard().is_some() || self.hold_for_slowmode(&channel.id, cx) {
            return;
        }
        #[cfg(feature = "p2p")]
        if self.scheduled_at().is_some() && self.pending_files.iter().any(|f| f.fit == attachments::Fit::P2p) {
            self.send_error = Some("Files sent with Waffle P2P can't be scheduled.".into());
            return self.redraw_main(cx);
        }
        if self.scheduled_at().is_some() && self.pending_files.iter().any(|f| f.fit == attachments::Fit::Cloud) {
            self.send_error = Some("Files going to your cloud storage can't be scheduled.".into());
            return self.redraw_main(cx);
        }
        if self.scheduled_at().is_some() && self.staged_sticker().is_some() {
            self.send_error = Some("Stickers can't be scheduled. Remove it to schedule this message.".into());
            return self.redraw_main(cx);
        }
        // Waffle P2P files leave the tray here and post their own message once ready.
        #[cfg(feature = "p2p")]
        if self.pending_files.iter().any(|f| f.fit == attachments::Fit::P2p) {
            if self.p2p_explain_first(channel.id.clone(), confirmed, cx) {
                return;
            }
            let (p2p, rest) = std::mem::take(&mut self.pending_files).into_iter().partition(|f| f.fit == attachments::Fit::P2p);
            self.pending_files = rest;
            self.p2p_share(p2p, cx);
            if typed.is_empty() && self.pending_files.is_empty() && self.staged_sticker().is_none() {
                return self.redraw_main(cx);
            }
        }
        let (content, options) = send_options::parse(typed, self.tts_allowed());
        let content = builtin_commands::typed(&content).unwrap_or(content);
        let content = self.to_wire(&content);
        if !confirmed {
            self.hold_up = self.hold_up_for(&content, cx);
            if self.hold_up.is_some() {
                return self.redraw_main(cx);
            }
        }
        if let Some(at) = self.scheduled_at() {
            return self.send_draft_later(content, options, at, window, cx);
        }
        let limit = discord::message_limit(self.my_account.premium_type);
        let too_long = content.chars().count() > limit;
        // The text itself would be the eleventh file.
        if too_long && self.pending_files.len() >= discord::MAX_FILES {
            self.send_error = Some(format!("Your message is too long to send with {} files. Remove one, or shorten the message.", discord::MAX_FILES).into());
            return self.redraw_main(cx);
        }
        self.hold_up = None;
        self.record_sent_emoji(&content, cx);
        self.composer.update(cx, |state, cx| state.set_value("", window, cx));
        self.has_draft = false;
        self.send_error = None;
        self.last_typing_sent = None;
        self.drafts.clear(&channel.id);
        self.save_drafts_soon(cx);
        self.sent_from_request_pane(&channel.id, window, cx);
        // Over Discord's limit, the text goes as a message.txt instead of being refused.
        if too_long {
            match attachments::save_message_text(&content).ok().and_then(attachments::PendingFile::new) {
                Some(file) => {
                    self.pending_files.push(file);
                    return self.send_files(String::new(), options, cx);
                }
                None => {
                    self.send_error = Some("Couldn't turn the long message into a file".into());
                    return self.redraw_main(cx);
                }
            }
        }
        if !self.pending_files.is_empty() {
            return self.send_files(content, options, cx);
        }
        let reply = self.replying.take();
        let ping = self.reply_ping;
        self.send_text(channel, me, content, reply, ping, options, cx);
    }

    // Posts `content` as a new message: shown at once as sending, settled when Discord answers.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn send_text(&mut self, channel: Channel, me: User, content: String, reply: Option<Message>, ping: bool, options: discord::SendOptions, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let nonce = nonce();
        let stickers = self.take_sticker(&channel.id);
        let sticker_ids: Vec<String> = stickers.iter().map(|s| s.id.clone()).collect();
        let pending = Message {
            id: format!("pending-{nonce}"),
            channel_id: channel.id.clone(),
            guild_id: self.guild_id.clone(),
            author: me,
            content: content.clone(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            reply_to: reply.as_ref().map(|r| r.id.clone()),
            reply: reply.clone().map(Box::new),
            quiet_reply: !ping,
            stickers,
            nonce: Some(nonce.clone()),
            state: SendState::Sending,
            flags: options.flags(),
            tts: options.tts,
            ..Default::default()
        };
        self.push_local(pending, cx);
        let (live, turn) = (self.when_live(), self.desk.outbox.join(&channel.id, &nonce));
        cx.spawn(async move |this, cx| {
            live.await;
            if !turn.await {
                return;
            }
            let result = client.post(&channel.id, &content, &sticker_ids, &[], &nonce, reply.as_ref().map(|r| (r.id.as_str(), ping)), options).await;
            this.update(cx, |this, cx| this.settle(&channel.id, &nonce, result, cx)).ok();
        })
        // lint-allow(detached-task): one send request, then it ends
        .detach();
    }
    pub(crate) fn push_local(&mut self, message: Message, cx: &mut Context<Self>) {
        // A command's own stand-in leaves it to be brought back.
        if message.interaction.is_none() {
            self.extras.last_command = None;
        }
        let is_open = self.channel.as_ref().is_some_and(|c| c.id == message.channel_id);
        if is_open {
            self.return_to_present(cx);
        } else if self.thread_pane().is_some_and(|p| p.thread.id == message.channel_id) {
            self.return_pane_to_present(cx);
        }
        let feed = self.feeds.entry(message.channel_id.clone()).or_default();
        let at = feed.messages.len();
        self.arrivals.borrow_mut().fresh.insert(crate::chat::row_motion::arrival_key(&message).to_owned());
        Arc::make_mut(&mut feed.messages).push(message);
        if is_open {
            self.list.splice(at..at, 1);
            self.list.scroll_to_end();
        }
        // lint-allow(global-notify): a new local message shows in the feed and can reorder the sidebar's DM list
        cx.notify();
    }
    // The REST reply and the gateway echo race; whichever lands first replaces the pending copy.
    pub(crate) fn settle(&mut self, channel_id: &str, nonce: &str, result: Result<Message, impl Into<discord::SendError>>, cx: &mut Context<Self>) {
        // Detached, not dropped: settle runs inside that task.
        if let Some(task) = self.upload_tasks.remove(nonce) {
            // lint-allow(detached-task): settle runs inside that task, so it ends itself
            task.detach();
        }
        // Before the pending lookup: when the gateway echo landed first there is no pending copy left,
        // and the job (with its upload cards) would stay forever.
        if result.is_ok() {
            self.forget_upload(nonce);
            self.slowmode_sent(channel_id, cx);
        }
        self.next_in_line(channel_id, nonce, result.is_ok(), cx);
        // Said here, as the gateway's echo can take the pending copy's place first.
        if result.as_ref().is_ok_and(|sent| sent.flags & ROLES_LEFT_OUT != 0) {
            self.show_toast("Some roles were not mentioned or added to the thread.", cx);
        }
        let pending = self.feeds.get_mut(channel_id).and_then(|f| Arc::make_mut(&mut f.messages).iter_mut().find(|m| m.nonce.as_deref() == Some(nonce) && m.state != SendState::Sent));
        let Some(pending) = pending else {
            // Deleted while it was sending: no copy is left to resend from.
            return self.forget_upload(nonce);
        };
        match result {
            Ok(sent) => *pending = sent,
            Err(error) => {
                pending.state = SendState::Failed;
                self.refuse(channel_id, nonce, error.into(), cx);
            }
        }
        self.redraw_main(cx);
    }
    pub(crate) fn retry(&mut self, message: Message, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(nonce) = message.nonce.clone() else { return };
        if let Some(m) = self.message_mut(&message.channel_id, &message.id) {
            m.state = SendState::Sending;
        }
        self.send_error = None;
        self.desk.refusals.remove(&nonce);
        if self.uploads.contains_key(&nonce) {
            return self.start_upload(nonce, cx);
        }
        let turn = self.desk.outbox.join(&message.channel_id, &nonce);
        cx.spawn(async move |this, cx| {
            if !turn.await {
                return;
            }
            let stickers: Vec<String> = message.stickers.iter().map(|s| s.id.clone()).collect();
            let reply = message.reply_to.as_deref().map(|id| (id, !message.quiet_reply));
            let result = match poll::draft_of(&message) {
                Some(draft) => client.send_poll(&message.channel_id, &draft, &nonce).await.map_err(discord::SendError::from),
                None => client.post(&message.channel_id, &message.content, &stickers, &[], &nonce, reply, message.send_options()).await,
            };
            this.update(cx, |this, cx| this.settle(&message.channel_id, &nonce, result, cx)).ok();
        })
        // lint-allow(detached-task): one resend request, then it ends
        .detach();
        self.redraw_main(cx);
    }
    pub(crate) fn edit(&mut self, original: Message, content: String, cx: &mut Context<Self>) {
        if self.needs_reopen(&original.channel_id) {
            return self.reopen_then(&original.channel_id.clone(), move |this, cx| this.edit(original, content, cx), cx);
        }
        let Some(client) = self.client.clone() else { return };
        if let Some(m) = self.message_mut(&original.channel_id, &original.id) {
            m.content = content.clone();
            m.edited = true;
        }
        cx.spawn(async move |this, cx| {
            let result = client.edit_message(&original.channel_id, &original.id, &content).await;
            this.update(cx, |this, cx| match result {
                Ok(_) => this.desk.saving_edit = None,
                Err(_) => this.edit_failed(&original, "Couldn't save your edit", cx),
            })
            .ok();
        })
        // lint-allow(detached-task): one edit request, then it ends
        .detach();
        self.redraw_main(cx);
    }
    pub(crate) fn delete(&mut self, message: Message, cx: &mut Context<Self>) {
        if message.state == SendState::Sent && self.needs_reopen(&message.channel_id) {
            return self.reopen_then(&message.channel_id.clone(), move |this, cx| this.delete(message, cx), cx);
        }
        let Some(client) = self.client.clone() else { return };
        self.remove_message(&message.channel_id, &message.id);
        self.redraw_main(cx);
        if message.state != SendState::Sent {
            // Unsent: also how an upload is cancelled mid-flight.
            if let Some(nonce) = message.nonce.as_deref() {
                self.desk.outbox.leave(&message.channel_id, nonce);
                self.upload_tasks.remove(nonce);
                self.take_back_cloud(nonce, cx);
                self.forget_upload(nonce);
            }
            return;
        }
        cx.spawn(async move |this, cx| {
            if client.delete_message(&message.channel_id, &message.id).await.is_ok() {
                return;
            }
            this.update(cx, |this, cx| {
                this.send_error = Some("Couldn't delete that message".into());
                this.fetch_latest(&message.channel_id, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one delete request, then it ends
        .detach();
    }
    /// The + button: pick files to attach; they wait in the composer until sent, as in Discord.
    pub(crate) fn upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_attach_here() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            this.update_in(cx, |this, window, cx| this.add_files(paths, window, cx)).ok();
        })
        // lint-allow(detached-task): one file prompt, then it ends
        .detach();
    }
    /// Picked, dropped or pasted files join the composer within Discord's caps, which say what they left out.
    pub(crate) fn add_files(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() || !self.can_attach_here() {
            return;
        }
        let asked = paths.len();
        let files: Vec<_> = paths.into_iter().filter_map(attachments::PendingFile::new).collect();
        if files.len() < asked {
            self.notice("Invalid file type", "That file type is not supported.", "Okay", cx);
        }
        let limit = self.upload_limit();
        let before = self.pending_files.len();
        let cloud = self.cloud().is_some() && !self.composing_post();
        let too_big = files.iter().filter(|f| f.size > limit && !attachments::compressible(f)).map(|f| f.source.clone()).collect();
        let refused = attachments::admit(&mut self.pending_files, files, limit, cloud);
        self.send_error = None;
        match refused {
            Some(attachments::Refused::TooBig { name, limit }) if crate::cloud::rclone::supported() && !cloud && !self.composing_post() => self.offer_cloud(&name, limit, too_big, cx),
            refused => self.tell_refused(refused, cx),
        }
        self.fit_pending(before, limit, cx);
        self.has_draft |= !self.pending_files.is_empty();
        self.load_previews(cx);
        self.composer.update(cx, |state, cx| state.focus(window, cx));
        self.redraw_main(cx);
    }
    // Tile pictures, drawn by the OS off the UI thread: images and videos as thumbnails where it can,
    // everything else (and any it can't) as the icon its file manager shows.
    pub(crate) fn load_previews(&mut self, cx: &mut Context<Self>) {
        const SIDE: u32 = 96;
        for file in &self.pending_files {
            if self.file_previews.contains_key(&file.path) {
                continue;
            }
            self.file_previews.insert(file.path.clone(), None);
            let (path, kind) = (file.path.clone(), file.kind());
            let picture = cx.background_spawn(async move {
                let thumb = match kind {
                    attachments::FileKind::Video => fitting::video_preview(&path, SIDE).or_else(|| os_image::thumbnail(&path, SIDE)),
                    attachments::FileKind::Image => os_image::thumbnail(&path, SIDE),
                    attachments::FileKind::Other => None,
                };
                thumb.or_else(|| os_image::file_icon(&path, SIDE))
            });
            let path = file.path.clone();
            cx.spawn(async move |this, cx| {
                let picture = picture.await;
                this.update(cx, |this, cx| {
                    this.file_previews.insert(path, picture);
                    this.redraw_main(cx);
                })
                .ok();
            })
            // lint-allow(detached-task): one thumbnail job, then it ends
            .detach();
        }
    }
    /// Cmd/Ctrl+V: files copied in Finder or Explorer, a picture (a screenshot) or text over 4000
    /// characters (as message.txt) attach; other text is left to the composer's own paste. True when it
    /// attached something.
    pub(crate) fn paste_files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        if self.paste_link(window, cx) {
            return true;
        }
        // Where files can't go, only the clipboard's words are left to paste.
        if !self.can_attach_here() {
            return self.paste_clean(window, cx);
        }
        let paths = match attachments::classify(&item) {
            attachments::Pasted::Text => return self.paste_clean(window, cx),
            attachments::Pasted::Files(paths) => paths,
            attachments::Pasted::LongText(text) => match attachments::save_message_text(&text) {
                Ok(path) => vec![path],
                Err(error) => {
                    self.send_error = Some(format!("Couldn't attach that text: {error}").into());
                    self.redraw_main(cx);
                    return true;
                }
            },
            attachments::Pasted::Image(image) => match attachments::save_pasted_image(&image) {
                Ok(path) => vec![path],
                Err(error) => {
                    self.send_error = Some(format!("Couldn't paste that image: {error}").into());
                    self.redraw_main(cx);
                    return true;
                }
            },
        };
        self.add_files(paths, window, cx);
        true
    }
    pub(crate) fn send_files(&mut self, content: String, options: discord::SendOptions, cx: &mut Context<Self>) {
        let (Some(channel), Some(me)) = (self.compose_channel().cloned(), self.me.clone()) else { return };
        // Previews stay until the upload settles: the feed's upload cards show them too.
        let pending_files = std::mem::take(&mut self.pending_files);
        for file in pending_files.iter().filter(|f| f.source != f.path) {
            attachments::discard(&file.source);
        }
        let (cloud, files): (Vec<_>, Vec<_>) = pending_files.iter().partition(|f| f.fit == attachments::Fit::Cloud);
        let cloud = cloud.into_iter().map(|f| crate::cloud::share::CloudFile::new(f.upload(), f.cloud.clone())).collect();
        let files: Vec<discord::Upload> = files.into_iter().map(attachments::PendingFile::upload).collect();
        let nonce = nonce();
        let reply = self.replying.take();
        let pending = Message {
            id: format!("pending-{nonce}"),
            channel_id: channel.id.clone(),
            guild_id: self.guild_id.clone(),
            author: me,
            content: content.clone(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            reply_to: reply.as_ref().map(|r| r.id.clone()),
            reply: reply.clone().map(Box::new),
            stickers: self.take_sticker(&channel.id),
            nonce: Some(nonce.clone()),
            state: SendState::Sending,
            flags: options.flags(),
            tts: options.tts,
            ..Default::default()
        };
        let job = UploadJob { channel_id: channel.id.clone(), files, cloud, content, reply_to: reply.map(|r| r.id), ping: self.reply_ping, options, error: None };
        self.uploads.insert(nonce.clone(), job);
        self.push_local(pending, cx);
        self.start_upload(nonce, cx);
    }
    // Runs (or re-runs, for Resend) the upload under `nonce`, repainting its progress as bytes go out.
    pub(crate) fn start_upload(&mut self, nonce: String, cx: &mut Context<Self>) {
        let (Some(client), Some(job)) = (self.client.clone(), self.uploads.get_mut(&nonce)) else { return };
        job.error = None;
        let job = job.clone();
        let pending = self.feeds.get(&job.channel_id).and_then(|f| f.messages.iter().find(|m| m.nonce.as_deref() == Some(nonce.as_str())));
        let stickers: Vec<String> = pending.into_iter().flat_map(|m| &m.stickers).map(|s| s.id.clone()).collect();
        let ticking = nonce.clone();
        cx.spawn(async move |this, cx| {
            // The upload cards in the feed draw the bytes sent so far: a tick that moved none draws nothing.
            let mut shown = None;
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let sending = this.update(cx, |this, cx| {
                    let Some(job) = this.uploads.get(&ticking).filter(|job| job.error.is_none()) else { return false };
                    let sent: u64 = job.all_files().map(|file| file.sent.load(std::sync::atomic::Ordering::Relaxed)).sum();
                    if shown.replace(sent) != Some(sent) {
                        this.redraw_main(cx);
                    }
                    true
                });
                if !sending.unwrap_or(false) {
                    break;
                }
            }
        })
        // lint-allow(detached-task): the progress loop stops itself once the upload settles or fails
        .detach();
        let task = cx.spawn({
            let nonce = nonce.clone();
            async move |this, cx| {
                let mut parts = match crate::cloud::share::contents(&this, &nonce, &job.channel_id, &job.content, job.cloud, cx).await {
                    Ok(parts) => parts.into_iter(),
                    Err(stuck) => {
                        this.update(cx, |this, cx| this.cloud_stuck(&job.channel_id, &nonce, stuck, cx)).ok();
                        return;
                    }
                };
                let first = parts.next().unwrap_or_default();
                let result = client.post(&job.channel_id, &first.text, &stickers, &job.files, &nonce, job.reply_to.as_deref().map(|id| (id, job.ping)), job.options).await;
                let sent = result.is_ok();
                this.update(cx, |this, cx| {
                    if let Ok(message) = &result {
                        this.cloud_posted(&first.paths, &message.id, cx);
                    }
                    this.settle(&job.channel_id, &nonce, result, cx)
                })
                .ok();
                // Links too long for one message.
                for more in parts.filter(|_| sent) {
                    let result = client.post(&job.channel_id, &more.text, &[], &[], &crate::nonce(), None, Default::default()).await;
                    this.update(cx, |this, cx| match result {
                        Ok(message) => this.cloud_posted(&more.paths, &message.id, cx),
                        Err(why) => this.show_failure(String::from(why), cx),
                    })
                    .ok();
                }
            }
        });
        self.upload_tasks.insert(nonce, task);
        self.redraw_main(cx);
    }
    pub(crate) fn forget_upload(&mut self, nonce: &str) {
        for file in self.uploads.remove(nonce).iter().flat_map(UploadJob::all_files) {
            self.file_previews.remove(&file.path);
            attachments::discard(&file.path);
        }
    }
    pub(crate) fn remove_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.pending_files.len() {
            let file = self.pending_files.remove(index);
            self.file_previews.remove(&file.path);
            attachments::discard(&file.path);
            attachments::discard(&file.source);
        }
        self.send_error = None;
        self.has_draft = !self.pending_files.is_empty() || !self.composer.read(cx).value().trim().is_empty();
        self.redraw_main(cx);
    }
    pub(crate) fn toggle_spoiler(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.pending_files.get_mut(index) {
            file.spoiler = !file.spoiler;
        }
        self.redraw_main(cx);
    }
}
