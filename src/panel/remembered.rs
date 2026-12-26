//! What the side panel comes back to: the member list and a direct message's profile each stay as you left them, and
//! a thread left open beside its channel is there again when you return, also after a restart.
use gpui_kit::{Context, Window};

use super::{RightPanel, lists::has_threads};
use crate::Waffle;

// Channels with a thread open beside them, the one opened last at the end.
const KEPT: usize = 50;

pub(crate) type OpenThreads = Vec<(String, String)>;

fn remember(open: &mut OpenThreads, channel_id: &str, thread_id: &str) {
    open.retain(|(channel, _)| channel != channel_id);
    open.push((channel_id.to_owned(), thread_id.to_owned()));
    let over = open.len().saturating_sub(KEPT);
    open.drain(..over);
}

impl Waffle {
    // Whether the panel stands open here when it has nothing of its own to show: the profile in a direct message, the
    // members elsewhere.
    pub(super) fn left_open(&self) -> bool {
        let columns = &self.prefs.columns;
        if self.dm_recipient().is_some() { columns.profile_open } else { columns.panel_open }
    }

    // The thread the panel shows, for its channel to open with again.
    pub(crate) fn remember_side_thread(&mut self) {
        let Some(pane) = self.thread_pane().filter(|p| p.draft.is_none() && !p.thread.is_request()) else { return };
        let Some(channel_id) = pane.thread.parent_id.clone() else { return };
        let thread_id = pane.thread.id.clone();
        if self.prefs.open_threads.last().is_some_and(|(channel, thread)| *channel == channel_id && *thread == thread_id) {
            return;
        }
        remember(&mut self.prefs.open_threads, &channel_id, &thread_id);
        self.save_open_threads();
    }

    // The thread was put away: its channel opens without it.
    pub(super) fn forget_side_thread(&mut self) {
        let Some(channel_id) = self.thread_pane().and_then(|p| p.thread.parent_id.clone()) else { return };
        let before = self.prefs.open_threads.len();
        self.prefs.open_threads.retain(|(channel, _)| *channel != channel_id);
        if self.prefs.open_threads.len() != before {
            self.save_open_threads();
        }
    }

    fn save_open_threads(&self) {
        if crate::window_place::remembered() {
            self.prefs.save();
        }
    }

    // The channel just opened gets back the thread it was left with. You came for the channel, so typing goes there.
    pub(crate) fn restore_side_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.right_panel, RightPanel::Members) || !self.threads_beside() {
            return;
        }
        let Some(channel) = self.channel.as_ref().filter(|c| has_threads(c)) else { return };
        let Some((_, thread_id)) = self.prefs.open_threads.iter().find(|(id, _)| *id == channel.id) else { return };
        // One since archived or deleted isn't among the server's: the channel opens on its members.
        let Some(thread) = self.guild().and_then(|g| g.threads.iter().find(|t| t.id == *thread_id)).cloned() else { return };
        self.open_thread_beside(thread, window, cx);
        self.use_compose(false, cx);
        self.composer.update(cx, |state, cx| state.focus(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_keeps_only_its_last_thread() {
        let mut open = OpenThreads::new();
        remember(&mut open, "general", "a");
        remember(&mut open, "bots", "b");
        remember(&mut open, "general", "c");
        assert_eq!(open, [("bots".to_owned(), "b".to_owned()), ("general".to_owned(), "c".to_owned())]);
    }

    #[test]
    fn the_channels_left_longest_ago_are_let_go() {
        let mut open = OpenThreads::new();
        for i in 0..KEPT + 3 {
            remember(&mut open, &i.to_string(), "t");
        }
        assert_eq!(open.len(), KEPT);
        assert_eq!(open[0].0, "3");
    }
}
