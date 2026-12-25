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
    discord::{Channel, ChannelKind, Guild, Message, SoundboardSound, VIEW_CHANNEL},
    hidden::Hidden,
    icons::Glyph,
    palette,
};

use super::author::{AuthorMarks};
use super::wire::{ChannelMark, named_channels};

// More slices than the feed, search results, pins, the Inbox and a preview drawn between two data changes: start over.
const MAX_BUILT: usize = 8;

#[derive(Clone)]
pub(crate) struct FeedTables {
    pub(crate) names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of the messages' authors and the server's members, rebuilt on each data change
    pub(crate) colors: Rc<HashMap<String, Hsla>>,
    pub(crate) mentions_me: Rc<HashSet<String>>,
    pub(crate) hidden_replies: Rc<HashMap<String, Hidden>>,
    pub(crate) channel_names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of this server's channels, rebuilt on each data change
    // The channels the messages name, here or in another server: their glyph, and whether we may open them.
    pub(crate) channel_marks: Arc<HashMap<String, ChannelMark>>,
    // The sounds the messages carry, by id.
    pub(crate) sounds: Arc<HashMap<String, SoundboardSound>>, // lint-allow(unbounded-growth): the sounds the slice's messages carry, rebuilt on each data change
    // Texts read against these tables.
    pub(crate) prose: Rc<super::markdown::ProseCache>,
    pub(crate) role_names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of this server's roles, rebuilt on each data change
    pub(crate) role_inks: Arc<HashMap<String, Hsla>>,
    pub(crate) author_marks: Rc<HashMap<String, AuthorMarks>>,
    pub(crate) joined: Rc<HashSet<String>>,
    pub(crate) followed_events: Rc<HashSet<String>>,
    // Who's in each thread started in the slice: its owner, then whoever wrote in it, newest first.
    pub(crate) thread_faces: Rc<HashMap<String, Vec<crate::ui::Entry>>>,
    pub(super) thread_lines: Rc<HashMap<String, Option<super::thread_line::Said>>>,
    pub(crate) games: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): the apps the slice's messages came from, rebuilt on each data change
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
        let named = self.named_channels(messages);
        let lasts = self.thread_lasts(messages);
        // In DMs and groups your nickname for a friend wins; a server shows its own names.
        let friends = self.relationships.iter().filter(|_| self.guild_id.is_none());
        let mut tables = FeedTables {
            // Later entries win: the server's member cache last, so nicknames beat the account names
            // that history loaded over REST carries (it has no member objects).
            names: Rc::new(
                self.members.read(cx).strangers.iter().filter_map(|(id, name)| Some((id.clone(), name.clone()?)))
                    .chain(messages
                    .iter()
                    .chain(lasts.iter().filter_map(|(_, m)| m.as_ref()))
                    .flat_map(|m| std::iter::once(&m.author).chain(&m.mentions))
                    .chain(self.me.iter())
                    .chain(self.guild_id.as_ref().and_then(|g| self.members.read(cx).by_guild.get(g)).into_iter().flat_map(|m| m.values()))
                    .map(|u| (u.id.clone(), crate::streamer_mode::display_name(&u.name, &u.username).into_owned())))
                    .chain(friends.filter_map(|r| Some((r.user.id.clone(), self.friend_nickname(&r.user.id)?.to_owned()))))
                    .collect(),
            ),
            colors: Rc::new(messages.iter().filter_map(|m| Some((m.author.id.clone(), self.role_color(m.guild_id.as_ref().or(self.guild_id.as_ref()), &m.author.id, m.roles.as_ref(), dark, cx)?))).collect()),
            mentions_me: Rc::new(messages.iter().filter(|m| self.mentions_me(m, cx)).map(|m| m.id.clone()).collect()),
            hidden_replies: Rc::new(messages.iter().filter_map(|m| m.reply.as_deref()).filter_map(|r| Some((r.id.clone(), self.hidden_author(&r.author.id)?))).collect()),
            channel_names: Rc::new(guild.into_iter().flat_map(|g| g.channels.iter().chain(&g.threads)).map(|c| (c.id.clone(), c.name.clone())).chain(self.forward_sources(messages)).chain(named.iter().map(|(guild, c, _)| (c.id.clone(), self.place_name(*guild, c)))).collect()),
            channel_marks: Arc::new(named.iter().map(|(_, c, mark)| (c.id.clone(), *mark)).collect()),
            sounds: Arc::new(messages.iter().flat_map(|m| &m.sounds).map(|s| (s.id.clone(), s.clone())).collect()),
            prose: Rc::default(),
            role_names: Rc::new(guild.map(|g| g.roles.iter().map(|r| (r.id.clone(), r.name.clone())).collect()).unwrap_or_default()),
            role_inks: Arc::new(guild.map(|g| g.roles.iter().filter(|r| r.color != 0).map(|r| (r.id.clone(), palette::role_ink(r.color, dark))).collect()).unwrap_or_default()),
            author_marks: Rc::new(self.author_marks(messages, cx)),
            joined: Rc::new(self.guilds.iter().filter(|g| !g.previewing).map(|g| g.id.clone()).collect()),
            followed_events: Rc::new(self.guilds.iter().flat_map(|g| &g.events).filter(|e| e.me_interested).map(|e| e.id.clone()).collect()),
            thread_faces: Rc::new(messages.iter().filter_map(|m| m.thread.as_ref()).map(|t| (t.id.clone(), self.thread_faces(t, cx))).collect()),
            thread_lines: Rc::default(),
            games: Rc::new(messages.iter().filter(|m| m.sent_by_game()).filter_map(|m| Some((m.application_id.clone()?, self.known_app(m.application_id.as_deref()?)?))).collect()),
        };
        if !lasts.is_empty() {
            let look = super::wire::Lookup { names: &tables.names, roles: &tables.role_names, channels: &tables.channel_names, marks: &tables.channel_marks, emoji: super::wire::Faces::Names };
            let said = lasts.iter().map(|(id, last)| (id.clone(), self.thread_line(id, last.as_ref(), &look))).collect();
            tables.thread_lines = Rc::new(said);
        }
        tables
    }

    // What a mention calls a channel: a post after its forum, and another server's channel after the server.
    fn place_name(&self, guild: Option<&Guild>, channel: &Channel) -> String {
        let forum = self.is_post(channel).then(|| self.thread_home(channel)).flatten().map(|forum| forum.name.as_str());
        let server = guild.filter(|g| Some(&g.id) != self.guild_id.as_ref()).map(|g| g.name.as_str());
        server.into_iter().chain(forum).chain([channel.name.as_str()]).collect::<Vec<_>>().join(" › ")
    }

    // The channels and threads `messages` name by id, wherever they are, with their server.
    fn named_channels<'a>(&'a self, messages: &[Message]) -> Vec<(Option<&'a Guild>, &'a Channel, ChannelMark)> {
        let mut ids = HashSet::new();
        for text in messages.iter().flat_map(texts) {
            named_channels(text, |id| {
                ids.insert(id.to_owned());
            });
        }
        if ids.is_empty() {
            return Vec::new();
        }
        let me = self.my_id();
        let in_servers = self.guilds.iter().flat_map(|g| g.channels.iter().chain(&g.threads).map(move |c| (Some(g), c)));
        let named = in_servers.chain(self.dms.iter().map(|c| (None, c))).filter(|(_, c)| ids.contains(&c.id));
        named
            .map(|(guild, c)| {
                let glyph = match c.kind {
                    ChannelKind::Thread if self.is_post(c) => Glyph::ChatRound,
                    ChannelKind::Thread => Glyph::Thread,
                    ChannelKind::Dm => Glyph::At,
                    _ => crate::sidebar::channel_mark(c),
                };
                let open = c.kind == ChannelKind::Thread || guild.is_none_or(|g| g.channel_permissions(me, c) & VIEW_CHANNEL != 0);
                (guild, c, ChannelMark { glyph, open })
            })
            .collect()
    }

    // The marks beside each author's name in the open server.
    fn author_marks(&self, messages: &[Message], cx: &gpui_kit::App) -> HashMap<String, AuthorMarks> {
        let Some(guild) = self.guild() else { return HashMap::new() };
        let store = self.members.read(cx);
        let (roles, newcomers, timeouts) = (store.roles.get(&guild.id), store.newcomers.get(&guild.id), store.timeouts.get(&guild.id));
        let moderates = self.channel.as_ref().is_some_and(|c| self.can_in(&c.id, crate::discord::perm::MODERATE_MEMBERS));
        let now = chrono::Utc::now();
        // A server in its own first week marks nobody: everyone is new.
        let settled = now - founded(&guild.id) > crate::members::NEWCOMER_FOR;
        let dark = cx.theme().is_dark();
        let home = self.channel.as_ref().and_then(|c| self.thread_parent(c).or_else(|| Some(c.clone())));
        let linked = home.as_ref().map(|c| super::linked_role::linked_here(&guild.roles, c)).unwrap_or_default();
        let mut marks = HashMap::new();
        for message in messages {
            let id = &message.author.id;
            if marks.contains_key(id) {
                continue;
            }
            let theirs = message.roles.as_ref().or_else(|| roles?.get(id));
            marks.insert(
                id.clone(),
                AuthorMarks {
                    role_icon: theirs.and_then(|t| super::roles::role_mark(guild, t)),
                    gradient: self.role_gradient(Some(&guild.id), id, theirs, dark, cx).into(),
                    linked: linked.iter().find(|r| theirs.is_some_and(|t| t.contains(&r.id))).map(|r| (*r).clone()),
                    newcomer: settled && newcomers.and_then(|n| n.get(id)).is_some_and(|at| now - at <= crate::members::NEWCOMER_FOR),
                    timed_out: moderates && timeouts.and_then(|t| t.get(id)).is_some_and(|until| *until > now),
                },
            );
        }
        marks
    }

    // Whoever opened a forum post, whose messages in it wear "OP".
    pub(super) fn original_poster(&self, channel: &Channel) -> Option<String> {
        let parent = self.thread_parent(channel)?;
        (parent.kind == ChannelKind::Forum).then(|| channel.thread.as_ref()?.owner_id.clone()).flatten()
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

// When a server was made: its id holds the time.
fn founded(guild_id: &str) -> chrono::DateTime<chrono::Utc> {
    // 2015-01-01, in ms.
    const DISCORD_EPOCH: i64 = 1_420_070_400_000;
    let made = guild_id.parse::<i64>().unwrap_or(0) >> 22;
    chrono::DateTime::from_timestamp_millis(made + DISCORD_EPOCH).unwrap_or_default()
}

// Every text of a message that can name a channel.
fn texts(message: &Message) -> impl Iterator<Item = &str> {
    let quoted = message.reply.as_deref().into_iter().chain(message.forward.as_deref());
    std::iter::once(message).chain(quoted).flat_map(|m| {
        let embeds = m.embeds.iter().flat_map(|e| e.title.as_deref().into_iter().chain(e.description.as_deref()).chain(e.fields.iter().flat_map(|(name, value, _)| [name.as_str(), value.as_str()])));
        std::iter::once(m.content.as_str()).chain(embeds)
    })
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
            channel_marks: Arc::default(),
            sounds: Arc::default(),
            prose: Rc::default(),
            role_names: Rc::default(),
            role_inks: Arc::default(),
            author_marks: Rc::default(),
            joined: Rc::default(),
            followed_events: Rc::default(),
            thread_faces: Rc::default(),
            thread_lines: Rc::default(),
            games: Rc::default(),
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
