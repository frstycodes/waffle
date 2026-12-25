//! A thread's or forum post's menu: from its row, its card, and the "More" of the side panel.
use super::*;

// Each word a post says differently.
struct Words {
    join: &'static str,
    leave: &'static str,
    open: &'static str,
    close: &'static str,
    lock: &'static str,
    unlock: &'static str,
    edit: &'static str,
    delete: &'static str,
}

const THREAD: Words = Words { join: "Join Thread", leave: "Leave Thread", open: "Open Thread", close: "Close Thread", lock: "Lock Thread", unlock: "Unlock Thread", edit: "Edit Thread", delete: "Delete Thread" };
const POST: Words = Words { join: "Follow Post", leave: "Unfollow Post", open: "Open Post", close: "Close Post", lock: "Lock Post", unlock: "Unlock post", edit: "Edit Post", delete: "Delete Post" };

// What deleting a post from its menu does, and what it asks first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Removal {
    // The whole post, replies and all.
    Post { replies: bool },
    // Only the message that started it: others have replied, and only a moderator may take theirs down.
    Opening,
}

fn removal(manage: bool, owner: bool, replies: u32) -> Option<Removal> {
    match (manage, owner, replies) {
        (true, _, replies) => Some(Removal::Post { replies: replies > 0 }),
        (false, true, 0) => Some(Removal::Post { replies: false }),
        (false, true, _) => Some(Removal::Opening),
        (false, false, _) => None,
    }
}

// The menu's rows, for each place to order.
struct Rows {
    join: Option<Entry>,
    leave: Option<Entry>,
    close: Option<Entry>,
    lock: Option<Entry>,
    edit: Option<Entry>,
    tags: Option<Entry>,
    invite: Option<Entry>,
    pin: Option<Entry>,
    delete: Option<Entry>,
}

impl Waffle {
    pub(crate) fn open_thread_menu(&mut self, thread: Channel, guild_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        // The thread as it is now (joined, archived, locked change while the menu is open).
        self.open_live_menu(at, move |this, _| {
            let current = this.thread_now(&thread.id).unwrap_or_else(|| thread.clone());
            this.thread_menu(&current, &guild_id)
        }, cx);
    }

    // The side panel's "More": the same rows, with the way to the full view and what only that has.
    pub(crate) fn open_thread_pane_menu(&mut self, thread: Channel, guild_id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_live_menu(at, move |this, _| {
            let current = this.thread_now(&thread.id).unwrap_or_else(|| thread.clone());
            this.thread_pane_menu(&current, &guild_id)
        }, cx);
    }

    fn thread_rows_of(&self, thread: &Channel, post: bool) -> Rows {
        let words = if post { &POST } else { &THREAD };
        let meta = thread.thread.clone().unwrap_or_default();
        let manage = self.moderates(thread);
        let owner = meta.owner_id.as_deref() == Some(self.my_id());
        let edits = manage || (owner && !meta.locked);
        let id = || thread.id.clone();
        let join = |label: &'static str, glyph: Glyph, joined: bool| {
            let id = id();
            item(label, move |this, _, cx| this.set_thread_joined(&id, joined, cx)).icon(glyph).entry()
        };
        Rows {
            join: (!meta.joined).then(|| join(words.join, Glyph::SignIn, true)),
            leave: meta.joined.then(|| join(words.leave, Glyph::DoorExit, false)),
            close: edits.then(|| {
                let (id, archived) = (id(), meta.archived);
                item(if archived { words.open } else { words.close }, move |this, _, cx| this.set_thread_archived(&id, !archived, cx)).icon(Glyph::Archive).entry()
            }),
            lock: manage.then(|| {
                let (id, locked) = (id(), meta.locked);
                item(if locked { words.unlock } else { words.lock }, move |this, _, cx| this.set_thread_locked(&id, !locked, cx)).icon(Glyph::HashtagLock).entry()
            }),
            edit: edits.then(|| {
                let edit = thread.clone();
                item(words.edit, move |this, window, cx| this.open_edit_thread(edit.clone(), window, cx)).icon(Glyph::Pen).entry()
            }),
            tags: self.edit_tags_entry(thread, manage, owner),
            invite: (thread.raw_type == crate::thread_state::PRIVATE_THREAD && manage).then(|| {
                let (id, invitable) = (id(), meta.invitable);
                item("Anyone can invite", move |this, _, cx| {
                    this.patch_thread(&id, json!({ "invitable": !invitable }), move |t| {
                        if let Some(meta) = t.thread.as_mut() {
                            meta.invitable = !invitable;
                        }
                    }, cx)
                })
                .checked(invitable)
                .entry()
            }),
            pin: (post && manage).then(|| {
                let toggled = thread.clone();
                item(if meta.pinned { "Unpin Post" } else { "Pin Post" }, move |this, _, cx| this.toggle_post_pin(&toggled, cx)).icon(if meta.pinned { Glyph::PinSlash } else { Glyph::Pin }).entry()
            }),
            delete: self.delete_thread_entry(thread, post, manage, owner),
        }
    }

    fn delete_thread_entry(&self, thread: &Channel, post: bool, manage: bool, owner: bool) -> Option<Entry> {
        let (id, name) = (thread.id.clone(), thread.name.clone());
        if !post {
            return manage.then(|| {
                item(THREAD.delete, move |this, _, cx| {
                    let id = id.clone();
                    this.confirm_delete(THREAD.delete, format!("Are you sure you want to delete {name}? This cannot be undone."), THREAD.delete, move |this, _, cx| this.delete_channel_optimistic(&id, cx), cx);
                })
                .danger()
                .icon(Glyph::Trash)
                .entry()
            });
        }
        let removal = removal(manage, owner, thread.thread.as_ref().map_or(0, |m| m.message_count))?;
        let (label, body) = match removal {
            Removal::Post { replies: true } => (POST.delete, format!("Are you sure you want to delete {name}? All message replies will also be deleted. This cannot be undone.")),
            Removal::Post { replies: false } => (POST.delete, format!("Are you sure you want to delete {name}? This cannot be undone.")),
            Removal::Opening => (
                "Delete Message",
                "Are you sure you want to delete your message? Since other members have replied to your post, only your original message will be deleted. This cannot be undone.".to_owned(),
            ),
        };
        Some(
            item(label, move |this, _, cx| {
                let id = id.clone();
                this.confirm_delete(label, body.clone(), label, move |this, _, cx| match removal {
                    Removal::Post { .. } => this.delete_channel_optimistic(&id, cx),
                    // The gateway tells of the deletion, which clears the message wherever it's shown.
                    Removal::Opening => {
                        let path = format!("/channels/{id}/messages/{id}");
                        this.reopen_then(&id, move |this, cx| this.rest(Method::DELETE, path, None, |_, _| {}, cx), cx)
                    }
                }, cx);
            })
            .danger()
            .icon(Glyph::Trash)
            .entry(),
        )
    }

    /// "Remove {user} from Thread" for someone in the thread that's open: a moderator's, or a private thread's owner's.
    pub(crate) fn remove_from_thread_entry(&self, user: &crate::discord::User) -> Option<Entry> {
        let thread = self.channel.as_ref().filter(|c| c.kind == ChannelKind::Thread)?;
        let owner = thread.thread.as_ref().and_then(|m| m.owner_id.as_deref()) == Some(self.my_id());
        let allowed = self.moderates(thread) || (owner && thread.raw_type == crate::thread_state::PRIVATE_THREAD);
        if !allowed || user.id == self.my_id() {
            return None;
        }
        let place = if self.is_post(thread) { "Post" } else { "Thread" };
        let path = format!("/channels/{}/thread-members/{}?location=Context%20Menu", thread.id, user.id);
        // The gateway takes them out of the member list.
        Some(item(format!("Remove {} from {place}", user.name), move |this, _, cx| this.rest(Method::DELETE, path.clone(), None, |_, _| {}, cx)).danger().icon(Glyph::DoorExit).entry())
    }

    pub(super) fn thread_menu(&self, thread: &Channel, guild_id: &str) -> Vec<Entry> {
        let post = self.is_post(thread);
        let rows = self.thread_rows_of(thread, post);
        let id = thread.id.clone();
        let read = item("Mark As Read", move |this, _, cx| this.mark_channel_read(&id, cx)).icon(Glyph::Checks);
        let unread = self.unread(&thread.id) || self.mention_count(&thread.id) > 0;

        let mut out = vec![self.channel_menu_header(thread, guild_id), if unread { read } else { read.disabled() }.entry(), Entry::Separator];
        out.extend(self.favorite_add_entry(thread));
        if self.channel.as_ref().is_some_and(|c| c.id == thread.id) && self.thread_home(thread).is_some() {
            let (split, top) = (thread.clone(), thread.id.clone());
            out.push(item("Jump To Top", move |this, _, cx| this.jump_to(top.clone(), cx)).icon(Glyph::ArrowUp).entry());
            out.push(item("Open in Split View", move |this, window, cx| this.open_thread_split(split.clone(), window, cx)).icon(Glyph::FullscreenExit).entry());
        }
        out.push(Entry::Separator);
        out.extend([rows.join, rows.close, rows.lock, rows.edit, rows.tags].into_iter().flatten());
        out.push(self.copy_link_entry(thread, guild_id));
        out.push(Entry::Separator);
        out.extend(self.thread_notify_entries(thread, post));
        out.push(Entry::Separator);
        out.extend([rows.invite, rows.pin, rows.delete].into_iter().flatten());
        out.push(Entry::Separator);
        out.extend(rows.leave);
        out.extend(self.favorite_remove_entry(thread));
        out.push(Entry::Separator);
        out.extend(self.copy_id_entry("Copy Thread ID", &thread.id));
        out
    }

    fn thread_pane_menu(&self, thread: &Channel, guild_id: &str) -> Vec<Entry> {
        let post = self.is_post(thread);
        let rows = self.thread_rows_of(thread, post);
        let (full, search, pins) = (thread.clone(), thread.clone(), thread.clone());

        let mut out: Vec<Entry> = rows.join.into_iter().collect();
        out.push(item("Open in Full View", move |this, window, cx| this.open_channel(full.clone(), window, cx)).icon(Glyph::Fullscreen).entry());
        out.push(Entry::Separator);
        out.extend(self.thread_notify_entries(thread, post));
        out.push(Entry::Separator);
        out.extend([rows.edit, rows.tags].into_iter().flatten());
        out.push(self.copy_link_entry(thread, guild_id));
        out.push(Entry::Separator);
        out.push(item("Search", move |this, window, cx| {
            this.open_channel(search.clone(), window, cx);
            this.focus_search(&crate::app_keys::FocusSearch, window, cx);
        })
        .icon(Glyph::Search)
        .entry());
        out.push(item("Pins", move |this, window, cx| {
            this.open_channel(pins.clone(), window, cx);
            this.toggle_pins_panel(cx);
        })
        .icon(Glyph::Pin)
        .entry());
        out.push(Entry::Separator);
        out.extend([rows.invite, rows.close, rows.lock, rows.pin, rows.delete].into_iter().flatten());
        out.push(Entry::Separator);
        out.extend(rows.leave);
        out.push(Entry::Separator);
        out.extend(self.favorite_add_entry(thread));
        out.extend(self.favorite_remove_entry(thread));
        out.extend(self.copy_id_entry("Copy Thread ID", &thread.id));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_posts_author_deletes_it_only_before_the_first_reply() {
        assert_eq!(removal(true, false, 3), Some(Removal::Post { replies: true }));
        assert_eq!(removal(false, true, 0), Some(Removal::Post { replies: false }));
        assert_eq!(removal(false, true, 1), Some(Removal::Opening));
        assert_eq!(removal(false, false, 0), None);
    }
}
