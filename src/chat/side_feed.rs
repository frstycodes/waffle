// A thread's messages beside its channel, as Slack shows a thread: the feed's own rows in a list of their own, so the
// channel's feed keeps its place.
use super::*;

impl Waffle {
    pub(crate) fn side_feed(&self, thread: &Channel, state: &gpui_kit::ListState, column: f32, composer: f32, cx: &mut Context<Self>) -> AnyElement {
        let feed = match self.feeds.get(&thread.id) {
            Some(feed) if feed.loaded => feed,
            Some(Feed { error: Some(error), .. }) => return self.feed_failed(&thread.id, error.clone(), cx),
            _ => return div().size_full().pb(px(composer)).child(skeleton(cx)).into_any_element(),
        };
        let messages = feed.messages.clone();
        // Nothing said yet: the intro rests at the foot, where the first reply will land.
        if messages.is_empty() {
            let start = self.row_context(&messages, Some(thread), false, column, cx).history_header(cx);
            return ui::col().size_full().justify_end().pb(px(composer) + feed_edge::FEED_FOOT).children(start).into_any_element();
        }
        // Messages arrive from the fetch, the gateway and our own sends; the list follows here, where they're drawn.
        // A splice keeps the reader's place; only a first load starts at the foot.
        match (state.item_count(), messages.len()) {
            (0, now) => state.reset(now),
            (had, now) if had < now => state.splice(had..had, now - had),
            (had, now) if had > now => state.splice(now..had, 0),
            _ => {}
        }
        let ctx = self.row_context(&messages, Some(thread), feed.has_more, column, cx);
        let (thread_id, arrivals, older_failed, has_newer) = (thread.id.clone(), self.arrivals.clone(), feed.older_failed, feed.has_newer);
        let newer_failed = feed.newer_failed && has_newer;
        let rows = list(state.clone(), move |ix, window, cx| {
            // Near the oldest loaded message the next page loads, one at a time, as in the channel's feed.
            if ix < PREFETCH_ROWS && ctx.has_more {
                let (this, id) = (ctx.this.clone(), thread_id.clone());
                cx.defer(move |cx| {
                    this.update(cx, |this, cx| this.load_older_in(id, cx)).ok();
                });
            }
            if has_newer && ix + PREFETCH_ROWS >= messages.len() {
                let (this, id) = (ctx.this.clone(), thread_id.clone());
                cx.defer(move |cx| {
                    this.update(cx, |this, cx| this.load_newer_in(id, cx)).ok();
                });
            }
            let Some(message) = messages.get(ix) else { return div().into_any_element() };
            let previous = ix.checked_sub(1).map(|i| &messages[i]);
            let new_day = day(&message.timestamp) != previous.and_then(|p| day(&p.timestamp));
            let starts_group = new_day || message.reply.is_some() || previous.is_none_or(|p| crate::system_message::is_notice(p) || !continues(p, message));
            let row = row::feed_row(&messages, ix, starts_group, &ctx, cx);
            let start = ctx.history_start.as_ref().filter(|_| ix == 0).map(|s| crate::dm_start::channel_start::history_start_header(s, &ctx, cx));
            let loading = (ix == 0 && ctx.has_more).then(|| history_top(older_failed, &thread_id, &ctx, cx));
            let foot = history_foot(newer_failed && ix + 1 == messages.len(), &thread_id, &ctx, cx);
            let row = match new_day || start.is_some() || loading.is_some() || foot.is_some() {
                true => ui::col().w_full().children(loading).children(start).when(new_day, |c| c.child(day_divider(&message.timestamp, cx))).child(row).children(foot).into_any_element(),
                false => row,
            };
            row_motion::animate(row, message, &arrivals, &ctx.this, window, cx)
        })
        .size_full()
        // Clear of the typing line and the fade, as the channel's feed.
        .pb(feed_edge::feed_foot(composer));
        // The composer floats over the pane's foot, as the channel's does.
        let body = div().relative().size_full().child(rows.scroll_fade(ui::SCROLL_FADE)).child(feed_edge::scrollbar(state, composer));
        feed_edge::feed_under(body, composer).size_full().into_any_element()
    }
}
