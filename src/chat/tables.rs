// The lookups every message row reads (names, colours, mentions, channel and role names), built once per change to
// the app's data and shared until the next. A hover or a scroll redraws the feed without walking every member of the
// server again.
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{Context, Hsla, component::ActiveTheme};

use crate::{
    Waffle,
    discord::{Channel, Message},
    hidden::Hidden,
    palette,
};

// More slices than the feed, search results, pins, the Inbox and a preview drawn between two data changes: start over.
const MAX_BUILT: usize = 8;

#[derive(Clone)]
pub(crate) struct FeedTables {
    pub(crate) names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of the messages' authors and the server's members, rebuilt on each data change
    pub(crate) colors: Rc<HashMap<String, Hsla>>,
    pub(crate) mentions_me: Rc<HashSet<String>>,
    pub(crate) hidden_replies: Rc<HashMap<String, Hidden>>,
    pub(crate) channel_names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of this server's channels, rebuilt on each data change
    pub(crate) role_names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of this server's roles, rebuilt on each data change
    pub(crate) role_inks: Arc<HashMap<String, Hsla>>,
    pub(crate) joined: Rc<HashSet<String>>,
    // Who's in each thread started in the slice: its owner, then whoever wrote in it, newest first.
    pub(crate) thread_faces: Rc<HashMap<String, Vec<crate::ui::Entry>>>,
}

#[derive(Default)]
pub(crate) struct TableCache {
    generation: Cell<u64>,
    built: RefCell<Vec<(TableKey, FeedTables)>>,
}

#[derive(PartialEq)]
struct TableKey {
    generation: u64,
    dark: bool,
    // The slice's address and length: within one generation nothing mutates, so the same slice is the same messages.
    messages: (usize, usize),
}

impl TableCache {
    // The app's data changed: every table may be stale. Called on each app-wide notify and each column redraw.
    pub(crate) fn invalidate(&self) {
        self.generation.set(self.generation.get() + 1);
        self.built.borrow_mut().clear();
    }

    // The tables for `messages`, built only when this generation hasn't built them for the same slice and theme.
    fn get_or_build(&self, messages: &[Message], dark: bool, build: impl FnOnce() -> FeedTables) -> FeedTables {
        let key = TableKey { generation: self.generation.get(), dark, messages: (messages.as_ptr() as usize, messages.len()) };
        if let Some((_, tables)) = self.built.borrow().iter().find(|(k, _)| *k == key) {
            return tables.clone();
        }
        let tables = build();
        let mut built = self.built.borrow_mut();
        if built.len() >= MAX_BUILT {
            built.clear();
        }
        built.push((key, tables.clone()));
        tables
    }
}

impl Waffle {
    pub(crate) fn feed_tables(&self, messages: &[Message], cx: &mut Context<Self>) -> FeedTables {
        let dark = cx.theme().is_dark();
        // Read on every call, not only on a miss: a cache hit must still record that the feed depends on the
        // members store, or a member update would not redraw the view that drew it.
        self.members.read(cx);
        self.table_cache.get_or_build(messages, dark, || self.build_tables(messages, dark, cx))
    }

    fn build_tables(&self, messages: &[Message], dark: bool, cx: &gpui_kit::App) -> FeedTables {
        crate::perf::probe("feed tables built");
        let guild = self.guild();
        FeedTables {
            // Later entries win: the server's member cache last, so nicknames beat the account names
            // that history loaded over REST carries (it has no member objects).
            names: Rc::new(
                messages
                    .iter()
                    .flat_map(|m| std::iter::once(&m.author).chain(&m.mentions))
                    .chain(self.me.iter())
                    .chain(self.guild_id.as_ref().and_then(|g| self.members.read(cx).by_guild.get(g)).into_iter().flat_map(|m| m.values()))
                    .map(|u| (u.id.clone(), u.name.clone()))
                    .collect(),
            ),
            colors: Rc::new(messages.iter().filter_map(|m| Some((m.author.id.clone(), self.role_color(m.guild_id.as_ref().or(self.guild_id.as_ref()), &m.author.id, m.roles.as_ref(), dark, cx)?))).collect()),
            mentions_me: Rc::new(messages.iter().filter(|m| self.mentions_me(m, cx)).map(|m| m.id.clone()).collect()),
            hidden_replies: Rc::new(messages.iter().filter_map(|m| m.reply.as_deref()).filter_map(|r| Some((r.id.clone(), self.hidden_author(&r.author.id)?))).collect()),
            channel_names: Rc::new(guild.into_iter().flat_map(|g| g.channels.iter().chain(&g.threads)).map(|c| (c.id.clone(), c.name.clone())).chain(self.forward_sources(messages)).collect()),
            role_names: Rc::new(guild.map(|g| g.roles.iter().map(|r| (r.id.clone(), r.name.clone())).collect()).unwrap_or_default()),
            role_inks: Arc::new(guild.map(|g| g.roles.iter().filter(|r| r.color != 0).map(|r| (r.id.clone(), palette::role_ink(r.color, dark))).collect()).unwrap_or_default()),
            joined: Rc::new(self.guilds.iter().map(|g| g.id.clone()).collect()),
            thread_faces: Rc::new(messages.iter().filter_map(|m| m.thread.as_ref()).map(|t| (t.id.clone(), self.thread_faces(t, cx))).collect()),
        }
    }

    // GAP: a thread whose messages haven't loaded shows its owner alone; the rest arrive once it's opened.
    fn thread_faces(&self, thread: &Channel, cx: &gpui_kit::App) -> Vec<crate::ui::Entry> {
        let members = self.guild_id.as_ref().and_then(|g| self.members.read(cx).by_guild.get(g));
        let owner = thread.thread.as_ref().and_then(|t| t.owner_id.as_deref()).and_then(|id| members?.get(id));
        let authors = self.feeds.get(&thread.id).into_iter().flat_map(|f| f.messages.iter().rev().map(|m| &m.author));
        let mut seen = HashSet::new();
        owner.into_iter().chain(authors).filter(|u| seen.insert(u.id.as_str())).map(|u| crate::ui::Entry::person(u.avatar.clone(), u.name.clone())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> FeedTables {
        FeedTables {
            names: Rc::default(),
            colors: Rc::default(),
            mentions_me: Rc::default(),
            hidden_replies: Rc::default(),
            channel_names: Rc::default(),
            role_names: Rc::default(),
            role_inks: Arc::default(),
            joined: Rc::default(),
            thread_faces: Rc::default(),
        }
    }

    #[test]
    fn tables_rebuild_only_after_a_data_change_or_a_theme_switch() {
        let cache = TableCache::default();
        let messages = vec![Message::default(), Message::default()];
        let builds = Cell::new(0);
        let get = |dark| cache.get_or_build(&messages, dark, || {
            builds.set(builds.get() + 1);
            empty()
        });
        get(false);
        get(false);
        assert_eq!(builds.get(), 1, "a hover redraw reuses the tables");
        get(true);
        assert_eq!(builds.get(), 2, "the other theme builds its own colours");
        cache.invalidate();
        get(false);
        assert_eq!(builds.get(), 3, "a data change builds them again");
        get(false);
        assert_eq!(builds.get(), 3);
    }

    #[test]
    fn a_different_slice_gets_its_own_tables() {
        let cache = TableCache::default();
        let feed = vec![Message::default()];
        let search = vec![Message::default()];
        let builds = Cell::new(0);
        for messages in [&feed, &search, &feed] {
            cache.get_or_build(messages, false, || {
                builds.set(builds.get() + 1);
                empty()
            });
        }
        assert_eq!(builds.get(), 2);
    }
}
