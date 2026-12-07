// A thread's messages beside its channel, as Slack shows a thread: the feed's own rows in a list of their own, so the
// channel's feed keeps its place.
use super::*;

impl Waffle {
    pub(crate) fn side_feed(&self, thread: &Channel, state: &gpui_kit::ListState, column: f32, composer: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(feed) = self.feeds.get(&thread.id).filter(|f| f.loaded) else { return skeleton(cx) };
        let messages = feed.messages.clone();
        // Nothing said yet: the intro rests at the foot, where the first reply will land.
        if messages.is_empty() {
            let start = self.history_start(thread, false, cx).map(|s| crate::dm_start::channel_start::history_start_header(&s, cx.weak_entity(), cx));
            return ui::col().size_full().justify_end().pb(px(composer + feed_edge::FEED_FOOT)).children(start).into_any_element();
        }
        // Messages arrive from the fetch, the gateway and our own sends; the list follows here, where they're drawn.
        if state.item_count() != messages.len() {
            state.reset(messages.len());
        }
        let ctx = self.row_context(&messages, Some(thread), feed.has_more, column, cx);
        let (thread_id, arrivals) = (thread.id.clone(), self.arrivals.clone());
        let rows = list(state.clone(), move |ix, window, cx| {
            // Near the oldest loaded message the next page loads, one at a time, as in the channel's feed.
            if ix < PREFETCH_ROWS && ctx.has_more {
                let (this, id) = (ctx.this.clone(), thread_id.clone());
                cx.defer(move |cx| {
                    this.update(cx, |this, cx| this.load_older_in(id, cx)).ok();
                });
            }
            let message = &messages[ix];
            let previous = ix.checked_sub(1).map(|i| &messages[i]);
            let new_day = day(&message.timestamp) != previous.and_then(|p| day(&p.timestamp));
            let starts_group = new_day || message.reply.is_some() || previous.is_none_or(|p| crate::system_message::is_notice(p) || !continues(p, message));
            let row = row::feed_row(&messages, ix, starts_group, &ctx, cx);
            let start = ctx.history_start.as_ref().filter(|_| ix == 0).map(|s| crate::dm_start::channel_start::history_start_header(s, ctx.this.clone(), cx));
            let loading = (ix == 0 && ctx.has_more).then(|| history_skeleton(cx));
            let row = match new_day || start.is_some() || loading.is_some() {
                true => ui::col().w_full().children(loading).children(start).when(new_day, |c| c.child(day_divider(&message.timestamp, cx))).child(row).into_any_element(),
                false => row,
            };
            row_motion::animate(row, message, &arrivals, &ctx.this, window, cx)
        })
        .size_full()
        // Clear of the typing line and the fade, as the channel's feed.
        .pb(px(feed_edge::FEED_FOOT));
        // The composer floats over the pane's foot, as the channel's does; the list stops above it and fades into it.
        let ground = palette::surface(palette::Level::Sidebar, cx);
        feed_edge::feed_above(ui::ScrollArea::list(rows, state).size_full(), composer, ground).size_full().into_any_element()
    }
}
