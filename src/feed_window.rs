//! The stretch of a channel's history a feed holds: its older and newer pages, a jump into the past, and the
//! way back to the present.

use crate::*;

// One channel's messages, kept after you leave it so coming back is instant.
#[derive(Default)]
pub(crate) struct Feed {
    // Shared, copied on write: each render hands the list a cheap clone of the pointer, and a
    // change copies the messages only if the last frame still holds them.
    pub(crate) messages: Arc<Vec<Message>>,
    pub(crate) loaded: bool,
    pub(crate) fetching: bool,
    pub(crate) has_more: bool,
    pub(crate) loading_older: bool,
    // The last page of older messages didn't load; scrolling no longer asks until Try Again.
    pub(crate) older_failed: bool,
    // A jump landed in the past: `messages` ends before the channel's newest, and what's sent now isn't added.
    pub(crate) has_newer: bool,
    pub(crate) loading_newer: bool,
    // The last page of newer messages didn't load, as `older_failed`.
    pub(crate) newer_failed: bool,
    // Something was sent while a newer page was on its way, so that page may not reach the end.
    pub(crate) missed_live: bool,
    // The message a jump is loading the history around.
    pub(crate) jumping: Option<String>,
    // Our unsent messages from the present the jump left, put back on return.
    pub(crate) unsent: Vec<Message>,
    pub(crate) error: Option<SharedString>,
    // The newest message before a drop nothing was replayed after: whatever followed isn't in `messages`.
    pub(crate) gap_after: Option<u64>,
}

const PAGE: usize = 50;
// Rows from the end at which the next newer page loads.
const NEWER_PREFETCH: usize = 15;
// Rows a message jumped to in the thread pane keeps above it, so it doesn't sit against the top.
const ROWS_ABOVE: usize = 2;
const JUMP_GONE: &str = "This message has been deleted.";

impl Feed {
    // The page around `target` as the whole feed. The message to land on: the target, or the one next to where it was
    // when it's gone; None (and unchanged) when the page is empty.
    fn show_around(&mut self, page: Vec<Message>, target: &str, newest: Option<u64>) -> Option<String> {
        let landing = page.iter().find(|m| order(&m.id) >= order(target)).or(page.last())?.id.clone();
        if !self.has_newer {
            self.unsent = self.messages.iter().filter(|m| m.state != SendState::Sent).cloned().collect();
        }
        let last = page.last().map_or(0, |m| order(&m.id));
        self.has_newer = newest.map_or(page.len() >= PAGE, |newest| last < newest);
        self.messages = Arc::new(page);
        self.loaded = true;
        self.has_more = true;
        (self.older_failed, self.newer_failed) = (false, false);
        self.error = None;
        self.gap_after = None;
        if !self.has_newer {
            self.restore_unsent();
        }
        Some(landing)
    }

    // A page after the last one held; how many messages it added.
    fn add_newer(&mut self, page: Vec<Message>) -> usize {
        let full = page.len() >= PAGE;
        let last = self.messages.last().map_or(0, |m| order(&m.id));
        let fresh: Vec<Message> = page.into_iter().filter(|m| order(&m.id) > last).collect();
        let added = fresh.len();
        Arc::make_mut(&mut self.messages).extend(fresh);
        self.has_newer = full || std::mem::take(&mut self.missed_live);
        added + if self.has_newer { 0 } else { self.restore_unsent() }
    }

    fn restore_unsent(&mut self) -> usize {
        let unsent = std::mem::take(&mut self.unsent);
        let count = unsent.len();
        if count > 0 {
            Arc::make_mut(&mut self.messages).extend(unsent);
        }
        count
    }

    // Back to the newest page as last cached. `gap_after` has the next fetch fill in what came since.
    fn show_present(&mut self, cached: Option<Vec<Message>>) {
        let cached = cached.unwrap_or_default();
        self.has_newer = false;
        self.loading_newer = false;
        self.jumping = None;
        (self.older_failed, self.newer_failed) = (false, false);
        self.loaded = !cached.is_empty();
        self.has_more = true;
        self.gap_after = cached.last().map(|m| order(&m.id));
        self.messages = Arc::new(cached);
        self.restore_unsent();
    }

    // A live message in a feed that shows the past: noted, not shown. True when that's all there is to do.
    pub(crate) fn held_back(&mut self, message: &Message) -> bool {
        if !self.has_newer {
            return false;
        }
        self.missed_live = true;
        self.unsent.retain(|m| m.nonce.is_none() || m.nonce != message.nonce);
        true
    }
}

impl Waffle {
    // The open feed shows a stretch of the past, with newer messages not loaded.
    pub(crate) fn in_old_window(&self) -> bool {
        self.channel.as_ref().and_then(|c| self.feeds.get(&c.id)).is_some_and(|f| f.has_newer)
    }

    // Leaving a channel that shows the past: it reopens at the present. True when it did.
    pub(crate) fn close_window(&mut self, channel_id: &str) -> bool {
        if let Some(feed) = self.feeds.get_mut(channel_id) {
            feed.jumping = None;
        }
        if !self.feeds.get(channel_id).is_some_and(|f| f.has_newer) {
            return false;
        }
        let cached = cache::load(&mut self.launch.messages, channel_id);
        if let Some(feed) = self.feeds.get_mut(channel_id) {
            feed.show_present(cached);
        }
        true
    }

    // The open feed back at its newest messages, when a jump left it in the past. True when it moved.
    pub(crate) fn return_to_present(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.channel.as_ref().map(|c| c.id.clone()) else { return false };
        if !self.close_window(&id) {
            return false;
        }
        self.glide_task = None;
        self.list.reset(self.feeds.get(&id).map_or(0, |f| f.messages.len()));
        self.list.scroll_to_end();
        self.scrolled_up = false;
        self.fetch_latest(&id, cx);
        self.redraw_main(cx);
        true
    }

    /// The thread pane back at its newest messages, when a jump left it in the past.
    pub(crate) fn return_pane_to_present(&mut self, cx: &mut Context<Self>) {
        let Some((id, list)) = self.thread_pane().map(|p| (p.thread.id.clone(), p.list.clone())) else { return };
        if self.close_window(&id) {
            list.reset(self.feeds.get(&id).map_or(0, |f| f.messages.len()));
            self.fetch_latest(&id, cx);
        }
        list.scroll_to_end();
        self.redraw(part::Column::Panel, cx);
    }

    // Runs the jump that waited for `channel_id`'s newest page.
    pub(crate) fn resume_jump(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if self.pending_jump.as_ref().is_some_and(|(channel, _)| channel == channel_id)
            && let Some((_, message_id)) = self.pending_jump.take()
        {
            self.jump_in(channel_id, message_id, cx);
        }
    }

    /// Scrolls to the replied-to message and flashes it; loads the history around it first if needed.
    pub(crate) fn jump_to(&mut self, message_id: String, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel.as_ref().map(|c| c.id.clone()) else { return };
        self.jump_in(&channel_id, message_id, cx);
    }

    /// A link in a message of `channel_id` to another message there; where its channel isn't on screen (a search hit, the
    /// inbox) it opens first.
    pub(crate) fn jump_from(&mut self, channel_id: &str, message_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.list_showing(channel_id).is_some() {
            return self.jump_in(channel_id, message_id, cx);
        }
        let guild = self.guilds.iter().find(|g| g.channels.iter().chain(&g.threads).any(|c| c.id == channel_id)).map(|g| g.id.clone());
        self.open_message(guild, channel_id, message_id, window, cx);
    }

    /// The same in the channel the message is in: the open one, or the thread beside it.
    pub(crate) fn jump_in(&mut self, channel_id: &str, message_id: String, cx: &mut Context<Self>) {
        if self.list_showing(channel_id).is_none() {
            return;
        }
        // A channel just opened is still fetching its newest page, which lands after this and resets the
        // list to the bottom: wait for it (`merge_latest` runs the jump).
        if self.feeds.get(channel_id).is_some_and(|f| f.fetching) {
            self.pending_jump = Some((channel_id.to_owned(), message_id));
            return;
        }
        if self.flash_loaded(channel_id, &message_id, cx) {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        let channel_id = channel_id.to_owned();
        self.feeds.entry(channel_id.clone()).or_default().jumping = Some(message_id.clone());
        cx.spawn(async move |this, cx| {
            let around = client.messages(&channel_id, discord::Page::Around(&message_id)).await;
            this.update(cx, |this, cx| {
                let newest = this.last_message.get(&channel_id).copied();
                let Some(feed) = this.feeds.get_mut(&channel_id) else { return };
                // Another jump, or leaving the channel, took over.
                if feed.jumping.as_ref() != Some(&message_id) {
                    return;
                }
                feed.jumping = None;
                let landing = match around {
                    Ok(page) => feed.show_around(page, &message_id, newest),
                    Err(error) => return this.jump_failed(channel_id, message_id, error, cx),
                };
                let Some(landing) = landing else { return this.show_failure(JUMP_GONE, cx) };
                let (count, authors) = (feed.messages.len(), feed.messages.iter().map(|m| m.author.id.clone()).collect());
                if let Some(list) = this.list_showing(&channel_id) {
                    list.reset(count);
                }
                this.request_missing_roles(authors, cx);
                this.flash_loaded(&channel_id, &landing, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one request for the messages around the target, then it ends
        .detach();
    }

    // What was on screen stays, so the way to try again rides on the toast.
    pub(crate) fn jump_failed(&mut self, channel_id: String, message_id: String, error: String, cx: &mut Context<Self>) {
        let run: crate::toast::ToastRun = std::rc::Rc::new(move |this, cx| this.jump_in(&channel_id, message_id.clone(), cx));
        let action = crate::toast::ToastAction { glyph: crate::icons::Glyph::WarningCircle, detail: Some(error.into()), label: "Try Again".into(), run };
        self.show_toast_action("Messages Failed To Load", action, cx);
    }

    // Brings a loaded message to the middle of its view and flashes it; false when it isn't loaded.
    fn flash_loaded(&mut self, channel_id: &str, message_id: &str, cx: &mut Context<Self>) -> bool {
        let Some(feed) = self.feeds.get(channel_id) else { return false };
        let Some(ix) = feed.messages.iter().position(|m| m.id == message_id) else { return false };
        self.flash = Some(message_id.to_owned());
        let column = self.column_showing(channel_id);
        match column {
            // Glides there and settles it in the middle of the view (glide.rs).
            part::Column::Main => self.glide(crate::glide::Glide::Item(ix), cx),
            _ => {
                if let Some(list) = self.list_showing(channel_id) {
                    list.scroll_to(ListOffset { item_ix: ix.saturating_sub(ROWS_ABOVE), offset_in_item: gpui_kit::Pixels::ZERO });
                }
            }
        }
        self.redraw(column, cx);
        let message_id = message_id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(chat::JUMP_FLASH).await;
            this.update(cx, |this, cx| {
                if this.flash.as_ref() == Some(&message_id) {
                    this.flash = None;
                }
                this.redraw(column, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one JUMP_FLASH timer, then it ends
        .detach();
        true
    }

    // The open feed scrolled to within a few rows of its end: in an old window, the next newer page.
    pub(crate) fn load_newer_near(&mut self, end: usize, count: usize, cx: &mut Context<Self>) {
        if end + NEWER_PREFETCH >= count && self.in_old_window() {
            self.load_newer(cx);
        }
    }

    fn load_newer(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.channel.as_ref().map(|c| c.id.clone()) {
            self.load_newer_in(id, cx);
        }
    }

    // The column that draws `channel_id`'s messages.
    fn column_showing(&self, channel_id: &str) -> part::Column {
        match self.channel.as_ref().is_some_and(|c| c.id == channel_id) {
            true => part::Column::Main,
            false => part::Column::Panel,
        }
    }

    pub(crate) fn load_newer_in(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(feed) = self.feeds.get_mut(&channel_id) else { return };
        if !feed.has_newer || feed.loading_newer || feed.newer_failed {
            return;
        }
        let Some(last) = feed.messages.last().map(|m| m.id.clone()) else { return };
        feed.loading_newer = true;
        feed.missed_live = false;
        cx.spawn(async move |this, cx| {
            let result = client.messages(&channel_id, discord::Page::After(&last)).await;
            this.update(cx, |this, cx| {
                let Some(feed) = this.feeds.get_mut(&channel_id) else { return };
                feed.loading_newer = false;
                // Back at the present, or another jump, meanwhile.
                if !feed.has_newer || feed.messages.last().is_none_or(|m| m.id != last) {
                    return;
                }
                let page = match result {
                    Ok(page) => page,
                    Err(_) => {
                        feed.newer_failed = true;
                        return this.redraw_foot(&channel_id, cx);
                    }
                };
                let authors: Vec<String> = page.iter().map(|m| m.author.id.clone()).collect();
                let at = feed.messages.len();
                let added = feed.add_newer(page);
                let column = this.column_showing(&channel_id);
                if column == part::Column::Main {
                    // At the very end the list would follow the new rows down instead of staying put.
                    this.unpin_from_end();
                    this.list.splice(at..at, added);
                    this.ack_once_shown(cx);
                }
                this.request_missing_roles(authors, cx);
                this.redraw(column, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one request for newer messages, then it ends
        .detach();
    }

    // Asks again for the newer page that failed.
    pub(crate) fn retry_newer(&mut self, channel_id: String, cx: &mut Context<Self>) {
        if let Some(feed) = self.feeds.get_mut(&channel_id) {
            feed.newer_failed = false;
        }
        self.redraw_foot(&channel_id, cx);
        self.load_newer_in(channel_id, cx);
    }

    // The last row again: the bar under it came or went.
    fn redraw_foot(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if let Some(list) = self.list_showing(channel_id) {
            let count = list.item_count();
            list.remeasure_items(count.saturating_sub(1)..count);
        }
        self.redraw(self.column_showing(channel_id), cx);
    }

    // Asks again for the older page that failed.
    pub(crate) fn retry_older(&mut self, channel_id: String, cx: &mut Context<Self>) {
        if let Some(feed) = self.feeds.get_mut(&channel_id) {
            feed.older_failed = false;
        }
        self.load_older_in(channel_id, cx);
        self.redraw_main(cx);
        self.redraw(part::Column::Panel, cx);
    }

    pub(crate) fn load_older(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.channel.as_ref().map(|c| c.id.clone()) else { return };
        self.load_older_in(id, cx);
    }

    // The next page of `channel_id`'s history, kept in place in whichever list draws it: the feed's or the thread pane's.
    pub(crate) fn load_older_in(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(feed) = self.feeds.get_mut(&channel_id) else { return };
        if !feed.has_more || feed.loading_older || feed.older_failed || !feed.loaded {
            return;
        }
        let Some(oldest) = feed.messages.first().map(|m| m.id.clone()) else { return };
        feed.loading_older = true;
        cx.spawn(async move |this, cx| {
            let result = client.messages(&channel_id, discord::Page::Before(&oldest)).await;
            this.update(cx, |this, cx| {
                let list = this.list_showing(&channel_id);
                let Some(feed) = this.feeds.get_mut(&channel_id) else { return };
                feed.loading_older = false;
                // The feed was replaced or trimmed meanwhile: this page no longer joins it.
                if feed.messages.first().is_none_or(|m| m.id != oldest) {
                    return;
                }
                let Ok(older) = result else {
                    feed.older_failed = true;
                    if let Some(list) = list {
                        list.remeasure_items(0..1);
                    }
                    this.redraw_main(cx);
                    return this.redraw(part::Column::Panel, cx);
                };
                feed.has_more = older.len() == PAGE;
                let added = older.len();
                let authors: Vec<String> = older.iter().map(|m| m.author.id.clone()).collect();
                Arc::make_mut(&mut feed.messages).splice(0..0, older);
                // The old first message loses the placeholders drawn above it, so it's measured again; the
                // reader stays on the same message, or carries on into the new history from the placeholders.
                if let Some(list) = list {
                    let top = list.logical_scroll_top();
                    list.splice(0..0, added);
                    list.remeasure_items(added..(added + 1).min(feed.messages.len()));
                    if added > 0 || top.item_ix == 0 {
                        list.scroll_to(crate::chat::anchor_after_older(top, added));
                    }
                }
                if added > 0 {
                    this.refresh_viewer(cx);
                }
                this.request_missing_roles(authors, cx);
                this.read_back(cx);
                this.redraw_main(cx);
                this.redraw(part::Column::Panel, cx);
                this.refresh_game_overlay(cx);
            })
            .ok();
        })
        // lint-allow(detached-task): one request for older messages, then it ends
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: usize) -> Message {
        Message { id: id.to_string(), ..Default::default() }
    }

    fn page(ids: std::ops::Range<usize>) -> Vec<Message> {
        ids.map(message).collect()
    }

    fn unsent(nonce: &str) -> Message {
        Message { id: format!("pending-{nonce}"), nonce: Some(nonce.into()), state: SendState::Failed, ..Default::default() }
    }

    #[test]
    fn a_jump_to_a_deleted_message_lands_beside_it() {
        let gone: Vec<Message> = (1..51).filter(|id| *id != 25).map(message).collect();
        assert_eq!(Feed::default().show_around(gone.clone(), "25", Some(149)).as_deref(), Some("26"));
        assert_eq!(Feed::default().show_around(gone, "60", Some(149)).as_deref(), Some("50"), "the last one, when nothing follows");
        let mut feed = Feed { messages: Arc::new(page(100..150)), loaded: true, ..Default::default() };
        assert!(feed.show_around(Vec::new(), "60", Some(149)).is_none());
        assert!(feed.messages.len() == 50 && feed.messages[0].id == "100" && !feed.has_newer);
    }

    #[test]
    fn an_old_window_pages_forward_until_it_reaches_the_present() {
        let mut feed = Feed { messages: Arc::new(vec![message(200), unsent("a")]), loaded: true, ..Default::default() };
        assert_eq!(feed.show_around(page(1..51), "25", Some(200)).as_deref(), Some("25"));
        assert!(feed.has_newer && feed.messages.len() == 50);
        assert!(feed.held_back(&message(201)), "a live message isn't shown after a gap");
        feed.missed_live = false;
        assert_eq!(feed.add_newer(page(51..101)), 50);
        assert!(feed.has_newer, "a full page may have more after it");
        feed.held_back(&message(202));
        assert_eq!(feed.add_newer(page(101..111)), 10);
        assert!(feed.has_newer, "something was sent while the page was on its way");
        assert_eq!(feed.add_newer(page(111..113)), 3, "the last page, and the message that never sent");
        assert!(!feed.has_newer && feed.messages.last().is_some_and(|m| m.state == SendState::Failed));
        assert!(!feed.held_back(&message(203)));
    }

    #[test]
    fn returning_shows_the_cached_page_and_asks_for_what_followed() {
        let mut feed = Feed { messages: Arc::new(vec![unsent("a"), unsent("b")]), loaded: true, ..Default::default() };
        feed.show_around(page(1..51), "25", Some(200));
        feed.held_back(&Message { nonce: Some("b".into()), ..message(201) });
        feed.show_present(Some(page(150..200)));
        assert_eq!((feed.has_newer, feed.loaded, feed.gap_after, feed.messages.len()), (false, true, Some(199), 51));
        feed.show_around(page(1..51), "25", Some(200));
        feed.show_present(None);
        assert!(!feed.loaded && feed.gap_after.is_none(), "nothing cached loads as a new channel does");
    }

    #[test]
    fn a_window_that_reaches_the_newest_message_is_the_present() {
        let mut feed = Feed::default();
        feed.show_around(page(1..41), "25", Some(40));
        assert!(!feed.has_newer);
        feed.show_around(page(1..41), "25", None);
        assert!(!feed.has_newer, "a short page has nothing after it");
    }
}
