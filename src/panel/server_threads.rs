// "All Active Threads", from the server's menu: every active thread of the server, under the
// channel it belongs to, the busiest channel first.
use gpui_kit::{AnyElement, Context, Window, list, prelude::*};

use super::browser::{ThreadsBrowser, last_active};
use crate::{RightPanel, Waffle, discord::Channel, illustration::Illustration, ui};

impl Waffle {
    pub(crate) fn open_server_threads(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.guild_id.as_ref() != Some(&guild_id) {
            self.open_guild(Some(guild_id.clone()), window, cx);
        }
        self.show_panel(RightPanel::Threads(Box::new(ThreadsBrowser::of_server(guild_id))), cx);
    }

    // Those in channels we may see, the newest message first.
    fn server_threads(&self) -> Vec<Channel> {
        let Some(guild) = self.guild() else { return Vec::new() };
        let active = guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|m| !m.archived));
        let mut threads: Vec<Channel> = guild.viewable(self.my_id(), active).cloned().collect();
        threads.sort_by_key(|t| std::cmp::Reverse(last_active(t)));
        threads
    }

    pub(super) fn server_threads_body(&self, browser: &ThreadsBrowser, cx: &mut Context<Self>) -> AnyElement {
        let threads = self.server_threads();
        if threads.is_empty() {
            return ui::Empty::new("server-threads-empty", Illustration::ForumEmpty, "There are no threads.", "Threads people are talking in show up here.", cx).into_any_element();
        }
        let people = self.people_known(cx);
        let rows = by_channel(threads);
        if browser.list.item_count() != rows.len() {
            browser.list.reset(rows.len());
        }
        let row = cx.processor(move |this: &mut Waffle, at: usize, _, cx| match rows.get(at) {
            Some(Row::Channel(id)) => {
                let name = this.guild().and_then(|g| g.channels.iter().find(|c| c.id == *id)).map(|c| c.name.clone()).unwrap_or_default();
                crate::panel::group_label(format!("#{name}"), cx).into_any_element()
            }
            Some(Row::Thread(thread)) => this.thread_row(thread, None, None, &people, crate::thread_state::now_ms(), cx),
            None => gpui_kit::Empty.into_any_element(),
        });
        list(browser.list.clone(), row).scroll_fade(crate::ui::SCROLL_FADE).size_full().pt_2().pb_2().into_any_element()
    }
}

enum Row {
    Channel(String),
    Thread(Box<Channel>),
}

// Threads under the channel they belong to, the channel with the newest message first. `threads` come newest first.
fn by_channel(threads: Vec<Channel>) -> Vec<Row> {
    let mut groups: Vec<(String, Vec<Channel>)> = Vec::new();
    for thread in threads {
        let home = thread.parent_id.clone().unwrap_or_default();
        match groups.iter_mut().find(|(id, _)| *id == home) {
            Some((_, under)) => under.push(thread),
            None => groups.push((home, vec![thread])),
        }
    }
    groups.into_iter().flat_map(|(id, under)| std::iter::once(Row::Channel(id)).chain(under.into_iter().map(|t| Row::Thread(Box::new(t))))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn threads_sit_under_their_channel_busiest_first() {
        let thread = |id: &str, parent: &str| crate::discord::parse_channel(&json!({ "id": id, "type": 11, "name": id, "parent_id": parent }), "g").expect("a thread");
        let rows = by_channel(vec![thread("9", "b"), thread("8", "a"), thread("7", "b")]);
        let read: Vec<&str> = rows.iter().map(|r| match r { Row::Channel(id) => id.as_str(), Row::Thread(t) => t.id.as_str() }).collect();
        assert_eq!(read, ["b", "9", "7", "a", "8"]);
    }
}
