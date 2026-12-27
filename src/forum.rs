// Discord's forum and media channels (docs/discord-forums-re.md): a list or gallery of posts (each a
// thread). Active posts arrive over the gateway once the channel is subscribed with threads on; older
// ones come from THREAD_SEARCH (archived, by last message time, 25 at a time); each card's preview is
// the post's first message from FORUM_POSTS, fetched ten at a time as Discord does. Search, tag
// filters and Sort & View live here for the session, per forum, like Discord's.
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use gpui_kit::{
    AnyElement, Context, Div, Entity, Focusable, FontWeight, HighlightStyle, MouseButton, SharedString, Stateful, StyledText, Window,
    component::input::{Input, InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use crate::discord::Method;
use serde_json::{Value, json};

use crate::{
    Waffle,
    attachments::{Fit, PendingFile},
    discord::{Channel, ChannelKind, Emoji, ForumTag, MediaKind, Message, Reaction, Sticker, parse_message, parse_thread, perm},
    icons::Glyph,
    illustration::Illustration,
    menu::{Entry, emoji_face, item, label, submenu},
    part::Column,
    palette::{self, Level},
    ui::{self, Squircle},
};

// Discord's limits: tags on a post, title length, search debounce, posts per unread-count request, the
// "(N New)" cap, the guidelines' height before Expand, and pictures in a card's mosaic.
mod cards;
mod composer;
mod data;
mod feed;
mod helpers;
mod new_post;
pub(crate) mod post_bar;
mod tag_menu;
mod tags;
mod toolbar;

use helpers::*;
use tag_menu::open_tag_menu;

// The widest the forum's toolbar and post list grow, a post's picture thumbnail, the composer preview's
// heading size, and a tag chip's height.
const CONTENT_WIDTH: f32 = 880.;
const THUMB: f32 = 72.;
const PREVIEW_HEADING: f32 = 18.;
const TAG_HEIGHT: f32 = 22.;
const MAX_TAGS: usize = 5;
const MAX_UNREAD_REQUEST: usize = 180;
const UNREAD_CAP: u32 = 25;
const GUIDELINES_HEIGHT: f32 = 220.;
const MOSAIC_MAX: usize = 4;
const MAX_TITLE: usize = 100;
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(350);
// default_auto_archive_duration's fallback: 3 days, in minutes.
const ARCHIVE_AFTER: u32 = 4320;
const MEDIA_CHANNEL: u8 = 16;
const DISCORD_EPOCH: i64 = 1_420_070_400_000;

#[derive(Default)]
pub struct ForumState {
    archived: Vec<Channel>,
    previews: HashMap<String, Message>, // lint-allow(unbounded-growth): bounded by the posts loaded from one forum, 25 per page of scrolling
    requested: HashSet<String>, // lint-allow(unbounded-growth): bounded by the posts loaded from one forum, 25 per page of scrolling
    // Posts whose opening message was deleted.
    gone: HashSet<String>, // lint-allow(unbounded-growth): bounded by the posts loaded from one forum, 25 per page of scrolling
    // Each opening message as its card reads it, beside the text it was made from.
    excerpts: HashMap<String, (String, SharedString)>, // lint-allow(unbounded-growth): bounded by the posts loaded from one forum, 25 per page of scrolling
    has_more: bool,
    // The first page has come, or was refused; older pages start at `offset`, which counts what Discord sent.
    loaded: bool,
    offset: usize,
    loading: bool,
    // The tag filter the archived pages were asked with, and their latest request: an older one's answer adds its
    // posts and moves nothing.
    archive: ArchiveKey,
    fetch: u64,
    error: Option<SharedString>,
    // Sort & View overrides; `None` follows the forum's defaults.
    view: Option<ForumView>,
    filter: Vec<String>,
    search: Option<Entity<InputState>>,
    // Bumped on each change; a debounced search runs only while it's still the latest.
    pending: u64,
    found: Option<Found>,
    composer: Option<Composer>,
    // Forms opened here so far, which numbers each.
    forms: u64,
    // The field still says Title from a form that has closed.
    titled: bool,
    feed: feed::PostFeed,
    // FORUM_UNREADS counts, and the ack each post was last asked about.
    unread_counts: HashMap<String, u32>, // lint-allow(unbounded-growth): bounded by the posts loaded from one forum, 25 per page of scrolling
    unreads_asked: HashMap<String, u64>, // lint-allow(unbounded-growth): bounded by the posts loaded from one forum, 25 per page of scrolling
    // Other people's new posts, kept out of the list until "N New Posts" resorts it.
    held_back: Vec<String>,
    guidelines_seen: bool,
    guidelines_open: bool,
    guidelines_full: bool,
    // Bumped with each post waiting for its opening message, so a burst asks once.
    previews_queued: u64,
    tag_saves: HashMap<String, tags::TagSave>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ForumView {
    by_creation: bool,
    gallery: bool,
    match_all: bool,
}

impl ForumView {
    fn of(forum: &Channel) -> Self {
        Self { by_creation: forum.props.sort_by_creation, gallery: forum.props.gallery, match_all: forum.props.match_all }
    }
}

// Discord's thread search for one query and tag filter.
struct Found {
    key: SearchKey,
    posts: Vec<Channel>,
    loading: bool,
    failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchKey {
    query: String,
    tags: Vec<String>,
    match_all: bool,
}

// Which archived posts Discord sends: those with any (or every) one of these tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ArchiveKey {
    tags: Vec<String>,
    match_all: bool,
}

// A post being written: its title is the forum's search field, its message the channel's own composer.
pub struct Composer {
    // Tells this form from one opened after it, for an answer that comes late.
    token: u64,
    tags: Vec<String>,
    tag_search: Entity<InputState>,
    picking_tags: bool,
    sticker: Option<Sticker>,
    // A media channel's thumbnail, by the file it was added from.
    thumbnail: Option<PathBuf>,
    previewing: bool,
    error: Option<SharedString>,
    sending: bool,
    // The search and tags the form took over, which say nothing of a post being written.
    began: (String, Vec<String>),
}

// What the forum shows: active posts (pinned first) and, unless searching by text, Older Posts.
#[derive(Debug, Default)]
struct Listing {
    active: Vec<Channel>,
    older: Vec<Channel>,
}

// Everything a render needs, derived once.
struct ForumPage {
    view: ForumView,
    media: bool,
    filter: Vec<String>,
    words: Vec<String>,
    query: String,
    listing: Listing,
    can_post: bool,
    can_react: bool,
    // The post open beside the list.
    open: Option<String>,
    writing: bool,
    history: bool,
    settled: bool,
    searching: bool,
    failed: bool,
}

impl Waffle {
    fn forum_page(&self, forum: &Channel, cx: &Context<Self>) -> ForumPage {
        let state = self.forums.get(&forum.id);
        let view = self.forum_view(forum);
        let writing = state.is_some_and(|s| s.composer.is_some());
        let query = if writing { String::new() } else { self.forum_query(&forum.id, cx) };
        let filter = state.map(|s| s.filter.clone()).unwrap_or_default();
        let empty = HashMap::new();
        let previews = state.map_or(&empty, |s| &s.previews);
        let found = state.and_then(|s| s.found.as_ref());
        let held = state.map_or(&[][..], |s| s.held_back.as_slice());
        let posts = self.forum_posts(&forum.id).into_iter().filter(|p| !held.contains(&p.id)).collect();
        let listing = arrange(posts, found.map_or(&[][..], |f| f.posts.as_slice()), view, &filter, &query, previews);
        ForumPage {
            view,
            media: forum.raw_type == MEDIA_CHANNEL,
            words: words(&query),
            filter,
            query,
            listing,
            can_post: self.can_in(&forum.id, perm::SEND_MESSAGES),
            can_react: self.can_in(&forum.id, perm::ADD_REACTIONS),
            open: self.thread_in_pane().map(|t| t.id.clone()),
            writing,
            history: self.can_in(&forum.id, perm::READ_MESSAGE_HISTORY),
            settled: state.is_some_and(|s| !s.loading),
            searching: found.is_some_and(|f| f.loading),
            failed: found.is_some_and(|f| f.failed),
        }
    }

    // Discord's "New" badge: a post started since we last read the forum that we haven't opened.
    // Not verified: Discord's exact rule (ForumPostUnreadStore) wasn't read; this follows its read states.
    fn is_new_post(&self, forum_id: &str, post: &Channel) -> bool {
        // Opening the forum reads it; its posts stay new until you leave.
        let opened_at = self.unread_marker.filter(|_| self.channel.as_ref().is_some_and(|c| c.id == forum_id));
        let Some(forum_read) = opened_at.or_else(|| self.read_states.get(forum_id).map(|r| r.last_read)) else { return false };
        let mine = post.thread.as_ref().and_then(|t| t.owner_id.as_deref()) == Some(self.my_id());
        !mine && !self.read_states.contains_key(&post.id) && snowflake(&post.id) > forum_read
    }

    // "(N New)" for a post with messages past our ack: FORUM_UNREADS' count, or "1+" before it answers.
    fn post_unread(&self, forum_id: &str, post: &Channel) -> Option<String> {
        self.read_behind(post)?;
        let count = self.forums.get(forum_id).and_then(|s| s.unread_counts.get(&post.id)).copied();
        Some(new_count_label(count))
    }

    // Discord mutes a card's title once there's nothing unread in it.
    fn title_ink(&self, forum_id: &str, post: &Channel, cx: &Context<Self>) -> gpui_kit::Hsla {
        match self.is_new_post(forum_id, post) || self.read_behind(post).is_some() {
            true => palette::strong(cx),
            false => palette::muted(cx),
        }
    }

    pub(crate) fn render_forum(&mut self, forum: Channel, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.settle_compose();
        let column = ui::col().min_h_0().flex_1().h_full().bg(crate::material::sidebar_fill(cx)).child(self.channel_header(&forum, window, cx));
        if let Some(gate) = self.age_gate_for(&forum) {
            return column.child(ui::SidebarInset::new(cx).child(self.render_age_gate(gate, &forum, cx))).into_any_element();
        }
        self.read_excerpts(&forum.id, cx);
        let search = self.ensure_forum_search(&forum.id, window, cx);
        let page = self.forum_page(&forum, cx);
        let writing = page.writing;
        let toolbar = self.forum_toolbar(&forum, &page, &search, window, cx);
        let body = match writing {
            true => {
                let form = self.new_post_form(&forum, window, cx);
                self.feed_above_composer(form)
            }
            false => div().relative().flex_1().min_h_0().child(self.forum_feed(&forum, page, cx)),
        };
        let composer = writing.then(|| self.render_composer(window, cx));
        let drop_zone = if writing { self.drop_zone(&forum, cx).map(IntoElement::into_any_element) } else { None };
        let page = ui::SidebarInset::new(cx)
            .child(ui::col().flex_none().w_full().items_center().child(toolbar))
            .child(body.w_full())
            .children(composer)
            .children(drop_zone);
        let panel = self.slid_panel(window, cx);
        column.child(ui::SidebarInset::beside_sliding(page, panel, self.panel_beside(window, cx))).into_any_element()
    }
}

#[cfg(debug_assertions)]
pub(crate) mod demo;

#[cfg(test)]
mod tests;
