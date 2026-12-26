//! What a thread's or forum post's state means: whether it still belongs in the channel list, whether it must be
//! reopened before a change, what a new one is called, and how Discord words a refusal.
use gpui_kit::{Context, SharedString, Task};
use serde_json::{Value, json};

use crate::{
    RightPanel, Waffle,
    discord::{ApiError, Channel, ChannelKind, GuildSettings, Message, Method, ThreadMeta, perm},
    part::Column,
    system_message::{snowflake_at, snowflake_ms},
};

pub(crate) const ANNOUNCEMENT_THREAD: u8 = 10;
pub(crate) const PUBLIC_THREAD: u8 = 11;
pub(crate) const PRIVATE_THREAD: u8 = 12;
const TEXT_CHANNEL: u8 = 0;
// auto_archive_duration when Discord sent none, minutes.
pub(crate) const DEFAULT_ARCHIVE: u32 = 4320;
// Discord's `maxLength` for a thread name.
pub(crate) const NAME_MAX: usize = 100;
// A name taken from a message stops at the word that crosses this, from a poll's question here.
const NAME_WORDS: usize = 40;
const NAME_QUESTION: usize = 80;
// How long a thread you read stays listed under a channel that is out of your list (Discord's READY decay).
const RECENT: i64 = 3 * 24 * 60 * 60 * 1000;
// Thread names in the channel flags: a post pinned to the top of its forum.
const PINNED: u64 = 1 << 1;

mod unread_flag {
    // Of a channel's or category's override, then of the server's settings.
    pub const CHANNEL_MENTIONS: u64 = 1 << 9;
    pub const CHANNEL_ALL: u64 = 1 << 10;
    pub const SERVER_ALL: u64 = 1 << 11;
    pub const SERVER_MENTIONS: u64 = 1 << 12;
}

#[derive(Default)]
pub(crate) struct ThreadState {
    // Redraws the channel list when the next thread in it goes quiet, and when that is.
    expiry: Option<(i64, Task<()>)>,
    // Where each server's channel list was scrolled to, and whose list the shared handle shows now.
    // lint-allow(unbounded-growth): one offset per server you're in
    list_offsets: std::collections::HashMap<Option<String>, gpui_kit::Point<gpui_kit::Pixels>>,
    list_of: Option<Option<String>>,
}

pub(crate) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// When a thread goes quiet: its last message or its last reopening, plus its own inactivity limit. Unix ms.
fn relevant_until(thread: &Channel, last_message: Option<u64>) -> i64 {
    let Some(meta) = &thread.thread else { return i64::MAX };
    if meta.archive_after == 0 {
        return i64::MAX;
    }
    let sent = snowflake_ms(thread.last_message_id.as_deref().unwrap_or(&thread.id)) as i64;
    let heard = last_message.map_or(0, |id| crate::requests::snowflake_ms(id) as i64);
    sent.max(heard).max(meta.archived_at.unwrap_or(0)) + i64::from(meta.archive_after) * 60_000
}

// Whether a joined thread is listed under its channel at `now`.
fn listed(meta: &ThreadMeta, until: i64, now: i64, unread: bool, mentions: u32) -> bool {
    meta.joined && !meta.archived && (now < until || meta.pinned || (unread && !meta.is_muted()) || mentions > 0)
}

/// Whether a channel marks itself for every message, or only for mentions: its own choice, its category's, the
/// server's, then what its notification level implies.
pub(crate) fn marks_all_unreads(settings: &GuildSettings, channel: &Channel) -> bool {
    use unread_flag::*;
    let of = |flags: u64| match (flags & CHANNEL_ALL != 0, flags & CHANNEL_MENTIONS != 0) {
        (true, _) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    };
    let category = channel.parent_id.as_deref();
    let server = || match (settings.flags & SERVER_ALL != 0, settings.flags & SERVER_MENTIONS != 0) {
        (true, _) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    };
    of(settings.channel_flags(&channel.id))
        .or_else(|| of(settings.channel_flags(category?)))
        .or_else(server)
        .unwrap_or_else(|| crate::channel_menu::resolved_level(settings, channel) == 0)
}

/// The threads you can make in a channel: (public, private).
pub(crate) fn thread_kinds(channel: &Channel, permissions: u64) -> (bool, bool) {
    let has = |bit: u64| permissions & bit != 0;
    let public = channel.kind == ChannelKind::Text && has(perm::CREATE_PUBLIC_THREADS) && has(perm::READ_MESSAGE_HISTORY);
    let private = channel.kind == ChannelKind::Text && channel.raw_type == TEXT_CHANNEL && has(perm::CREATE_PRIVATE_THREADS);
    (public, private)
}

// What a new thread is made with. From a message Discord works the type out itself.
pub(crate) fn new_thread_body(name: &str, parent: &Channel, private: bool, from_message: bool) -> Value {
    let archive = if parent.props.archive_after == 0 { DEFAULT_ARCHIVE } else { parent.props.archive_after };
    let mut body = json!({ "name": name, "auto_archive_duration": archive });
    if !from_message {
        body["type"] = json!(match (private, parent.raw_type) {
            (true, _) => PRIVATE_THREAD,
            (false, 5) => ANNOUNCEMENT_THREAD,
            (false, _) => PUBLIC_THREAD,
        });
    }
    body
}

/// What a thread started from a message is called until you name it: its embed's title, its poll's question, or
/// its first line without the markdown, cut at a word.
pub(crate) fn name_from_message(message: &Message) -> String {
    let cut = |text: &str, at: usize| text.chars().take(at).collect::<String>().trim().to_owned();
    if let Some(title) = message.embeds.iter().find_map(|e| e.title.as_deref()).filter(|t| !t.trim().is_empty()) {
        return cut(title, NAME_WORDS);
    }
    if let Some(poll) = message.poll.as_ref().filter(|p| !p.question.trim().is_empty()) {
        return cut(&poll.question, NAME_QUESTION);
    }
    let line = plain_line(message.content.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default());
    let mut name = String::new();
    for word in line.split_inclusive(|c: char| c.is_whitespace() || c.is_ascii_punctuation()) {
        name.push_str(word);
        if name.chars().count() > NAME_WORDS {
            break;
        }
    }
    let name = cut(&name, NAME_WORDS);
    if name.is_empty() { "New Thread".to_owned() } else { name }
}

// A line of markdown as it reads: no emphasis, code ticks, spoiler bars, heading or list marks, a link's text alone,
// and an emoji's name.
fn plain_line(line: &str) -> String {
    let line = line.trim_start_matches(['#', '-', '>', ' ']);
    let mut out = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        match c {
            '\\' => {
                let kept = after.chars().next();
                out.extend(kept);
                rest = &after[kept.map_or(0, char::len_utf8)..];
                continue;
            }
            '*' | '`' | '~' | '|' => {}
            // An underscore inside a word is the word's own.
            '_' if out.chars().last().is_none_or(|p| !p.is_alphanumeric()) || after.chars().next().is_none_or(|n| !n.is_alphanumeric()) => {}
            '<' => {
                if let Some(end) = after.find('>') {
                    let inner = &after[..end];
                    let mark = inner.trim_start_matches('a');
                    if let Some(name) = mark.strip_prefix(':').and_then(|m| m.split(':').next()) {
                        out.push_str(&format!(":{name}:"));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
                out.push(c);
            }
            '[' => {
                let link = after.find("](").and_then(|mid| Some((mid, mid + after[mid..].find(')')?)));
                if let Some((mid, end)) = link {
                    out.push_str(&after[..mid]);
                    rest = &after[end + 1..];
                    continue;
                }
                out.push(c);
            }
            _ => out.push(c),
        }
        rest = after;
    }
    out.trim().to_owned()
}

/// What we asked of a thread when Discord refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Reopen,
    Join,
    // Anything else: its name, lock, pin or settings.
    Change,
}

/// Discord's dialog for a refused change: its title and what it says.
pub(crate) fn refusal(asked: Asked, post: bool, error: &ApiError) -> (&'static str, &'static str) {
    let thread_full = "This server has reached the maximum number of active threads. Free up space by archiving a thread.";
    let post_full = "This server has reached the maximum number of active posts. Free up space by archiving a post.";
    let failed = if post { "Cannot reopen post" } else { "Cannot reopen thread" };
    match (asked, error.code, error.status) {
        (Asked::Join, Some(30033), _) if post => ("Cannot join post", "This post has reached the maximum possible number of members."),
        (Asked::Join, Some(30033), _) => ("Cannot join thread", "This thread has reached the maximum possible number of members."),
        (_, Some(160006), _) => (failed, if post { post_full } else { thread_full }),
        (_, Some(160007), _) => (failed, "This server has reached the maximum number of active announcement threads. Free up space by archiving a thread."),
        (Asked::Reopen, _, 429) => (failed, "You are being rate limited."),
        (Asked::Join, _, 429) => (if post { "Cannot join post" } else { "Cannot join thread" }, "You are being rate limited."),
        (Asked::Change, _, 429) => ("Error", "Too fast! Wait a bit and try again."),
        (Asked::Reopen, _, 403) => (failed, if post { "This post is archived." } else { "This thread is archived." }),
        _ => ("Error", "An error occurred, please try again."),
    }
}

/// What a message that couldn't be sent into a thread says, when the thread is why. `parent` is the channel type
/// the thread belongs to.
pub(crate) fn send_refusal(code: Option<u64>, post: bool) -> Option<&'static str> {
    match (code?, post) {
        (160006, true) => Some("Your message could not be sent because this server has reached the maximum number of posts. Free up space by archiving a post."),
        (160006, false) => Some("Your message could not be sent because this server has reached the maximum number of threads. Free up space by archiving a thread."),
        (160007, _) => Some("Your message could not be sent because this server has reached the maximum number of announcement threads. Free up space by archiving a thread."),
        _ => None,
    }
}

/// The bar over a locked thread's composer: what it says, and the button a moderator gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ThreadNotice {
    pub text: &'static str,
    pub action: Option<NoticeAction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoticeAction {
    Open,
    Unlock,
}

impl NoticeAction {
    pub(crate) fn label(self) -> &'static str {
        match self {
            NoticeAction::Open => "Open",
            NoticeAction::Unlock => "Unlock",
        }
    }
}

// None for a thread that is only closed: sending in it reopens it.
fn notice(meta: &ThreadMeta, post: bool, moderator: bool) -> Option<ThreadNotice> {
    let (text, action) = match (meta.locked, meta.archived, post) {
        (false, ..) => return None,
        (true, true, false) => ("This thread has been closed and locked. Only moderators can reopen it.", NoticeAction::Open),
        (true, true, true) => ("This post has been closed and locked. Only moderators can reopen it.", NoticeAction::Open),
        (true, false, false) => ("This thread has been locked. Only moderators can send messages.", NoticeAction::Unlock),
        (true, false, true) => ("This post has been locked. Only moderators can send messages.", NoticeAction::Unlock),
    };
    Some(ThreadNotice { text, action: moderator.then_some(action) })
}

// The PATCHes for a change to a thread, in order. A closed thread takes changes only while it's open, so one that
// should stay closed is opened for the change and closed with it.
fn steps(meta: &ThreadMeta, mut change: Value) -> Vec<Value> {
    if !meta.archived || change["archived"].is_boolean() {
        return vec![change];
    }
    if change["locked"].is_boolean() {
        change["archived"] = json!(true);
    }
    vec![json!({ "archived": false }), change]
}

impl Waffle {
    /// Whether `thread` is a forum's or media channel's post, which Discord words apart.
    pub(crate) fn is_post(&self, thread: &Channel) -> bool {
        thread.kind == ChannelKind::Thread && self.thread_home(thread).is_some_and(|parent| parent.kind == ChannelKind::Forum)
    }

    /// The channel a thread hangs off.
    pub(crate) fn thread_home(&self, thread: &Channel) -> Option<&Channel> {
        let parent = thread.parent_id.as_deref()?;
        self.guilds.iter().find_map(|g| g.channels.iter().find(|c| c.id == parent))
    }

    /// The thread as it stands now, wherever we hold it: threads close and lock while a view of them is open.
    pub(crate) fn thread_now(&self, thread_id: &str) -> Option<Channel> {
        let open = self.channel.iter().chain(self.compose_thread.iter()).chain(self.thread_pane().map(|p| &p.thread));
        self.forum_post(thread_id).or_else(|| open.filter(|c| c.kind == ChannelKind::Thread).find(|c| c.id == thread_id).cloned())
    }

    /// Changes every copy we hold of a thread: the server's, a forum's lists, and the ones on screen.
    pub(crate) fn update_thread(&mut self, thread_id: &str, change: impl Fn(&mut Channel)) {
        self.update_post(thread_id, &change);
        let pane = match &mut self.right_panel {
            RightPanel::Thread(pane) => Some(&mut pane.thread),
            _ => None,
        };
        pane.into_iter().chain(self.compose_thread.as_mut()).filter(|t| t.id == thread_id).for_each(change);
    }

    /// Manage Threads where the thread lives.
    pub(crate) fn moderates(&self, thread: &Channel) -> bool {
        let guild = thread.parent_id.as_deref().and_then(|p| self.guilds.iter().find(|g| g.channels.iter().any(|c| c.id == p)));
        guild.is_some_and(|g| g.channel_permissions(self.my_id(), thread) & perm::MANAGE_THREADS != 0)
    }

    /// What the bar over the composer says in a locked thread.
    pub(crate) fn thread_notice(&self, thread: &Channel) -> Option<ThreadNotice> {
        let thread = self.thread_now(&thread.id).unwrap_or_else(|| thread.clone());
        notice(thread.thread.as_ref()?, self.is_post(&thread), self.moderates(&thread))
    }

    pub(crate) fn act_on_notice(&mut self, thread_id: &str, action: NoticeAction, cx: &mut Context<Self>) {
        match action {
            NoticeAction::Open => self.set_thread_archived(thread_id, false, cx),
            NoticeAction::Unlock => self.set_thread_locked(thread_id, false, cx),
        }
    }

    pub(crate) fn set_thread_archived(&mut self, thread_id: &str, archived: bool, cx: &mut Context<Self>) {
        self.patch_thread(thread_id, json!({ "archived": archived }), move |t| with_meta(t, |m| m.archived = archived), cx);
    }

    pub(crate) fn set_thread_locked(&mut self, thread_id: &str, locked: bool, cx: &mut Context<Self>) {
        self.patch_thread(thread_id, json!({ "locked": locked }), move |t| with_meta(t, |m| m.locked = locked), cx);
    }

    /// Pins a post to the top of its forum, or takes it down. One at a time: another pinned post asks first.
    pub(crate) fn toggle_post_pin(&mut self, post: &Channel, cx: &mut Context<Self>) {
        let pinned = post.thread.as_ref().is_some_and(|m| m.pinned);
        let other = self.guilds.iter().flat_map(|g| g.threads.iter()).find(|t| t.id != post.id && t.parent_id == post.parent_id && t.thread.as_ref().is_some_and(|m| m.pinned)).cloned();
        match other.filter(|_| !pinned) {
            None => self.set_post_pinned(&post.id, !pinned, cx),
            Some(other) => {
                let id = post.id.clone();
                self.confirm("Pin this post?", "There's a post that's pinned already. Pinning this post will remove the existing pinned post.", "Pin", move |this, _, cx| {
                    this.set_post_pinned(&other.id, false, cx);
                    this.set_post_pinned(&id, true, cx);
                }, cx);
                if let Some(dialog) = &mut self.dialog {
                    dialog.danger = false;
                }
            }
        }
    }

    fn set_post_pinned(&mut self, post_id: &str, pinned: bool, cx: &mut Context<Self>) {
        let Some(meta) = self.thread_now(post_id).and_then(|t| t.thread) else { return };
        let flags = if pinned { meta.channel_flags | PINNED } else { meta.channel_flags & !PINNED };
        let mut body = json!({ "flags": flags });
        // A pinned post is open; taking a closed one down leaves it closed.
        if meta.archived && pinned {
            body["archived"] = json!(false);
        }
        self.patch_thread(post_id, body, move |t| {
            with_meta(t, |m| {
                (m.pinned, m.channel_flags) = (pinned, flags);
                m.archived &= !pinned;
            })
        }, cx);
    }

    /// A change to a thread shown at once, reopening it first where Discord needs that. A refusal puts back what the
    /// thread was, or what the steps that did go through left it, and says why.
    pub(crate) fn patch_thread(&mut self, thread_id: &str, body: Value, change: impl Fn(&mut Channel) + 'static, cx: &mut Context<Self>) {
        let Some(before) = self.thread_now(thread_id) else { return };
        let meta = before.thread.clone().unwrap_or_default();
        let post = self.is_post(&before);
        let steps = match body.get("flags") {
            Some(_) if body.as_object().is_some_and(|b| b.len() == 1) => vec![body],
            _ => steps(&meta, body),
        };
        // Editing anything but the lock leaves the thread open, as Discord's client does.
        let reopened = steps.len() > 1 && !steps[1]["archived"].is_boolean();
        self.update_thread(thread_id, |t| {
            change(t);
            if reopened {
                with_meta(t, |m| m.archived = false);
            }
        });
        cx.notify(); // lint-allow(global-notify): a thread's state shows in the channel list, its own view and the threads panel
        let Some(client) = self.client.clone() else { return };
        let (id, guild_id) = (thread_id.to_owned(), self.guild_id.clone().unwrap_or_default());
        cx.spawn(async move |this, cx| {
            let mut stands: Option<Channel> = None;
            for step in steps {
                let asked = if step["archived"] == json!(false) { Asked::Reopen } else { Asked::Change };
                match client.thread_call(Method::PATCH, format!("/channels/{id}"), Some(step)).await {
                    Ok(body) => stands = crate::discord::parse_thread(&body, &guild_id),
                    Err(error) => {
                        this.update(cx, |this, cx| {
                            let back = stands.as_ref().unwrap_or(&before);
                            this.update_thread(&id, |t| put_back(t, back));
                            this.thread_refused(asked, post, &error, cx);
                            cx.notify(); // lint-allow(global-notify): as above, now that the change is undone
                        })
                        .ok();
                        return;
                    }
                }
            }
        })
        // lint-allow(detached-task): ends when Discord answers the last of at most two requests, and holds only a WeakEntity.
        .detach();
    }

    pub(crate) fn thread_refused(&mut self, asked: Asked, post: bool, error: &ApiError, cx: &mut Context<Self>) {
        // No answer at all, or a reason Discord spelt out for a plain change, says more than its stock line.
        let stock = refusal(asked, post, error);
        if stock.0 == "Error" && (error.status == 0 || error.status == 429 || error.code.is_some_and(|c| c != 0)) {
            let text = if error.status == 429 { stock.1.to_owned() } else { error.text.clone() };
            return self.show_failure(text, cx);
        }
        self.alert(stock.0, stock.1, cx);
    }

    /// Whether `channel_id` is a closed thread we may reopen: Discord does that before any change inside it (editing,
    /// deleting, reacting, pinning), and leaves a locked one to moderators.
    pub(crate) fn needs_reopen(&self, channel_id: &str) -> bool {
        let Some(thread) = self.thread_now(channel_id) else { return false };
        thread.thread.as_ref().is_some_and(|m| m.archived && !m.locked) || (thread.thread.as_ref().is_some_and(|m| m.archived) && self.moderates(&thread))
    }

    /// Runs `then` once `channel_id` is open: at once, or after reopening the closed thread it names. A refusal
    /// says why and drops `then`.
    pub(crate) fn reopen_then(&mut self, channel_id: &str, then: impl FnOnce(&mut Waffle, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        if !self.needs_reopen(channel_id) {
            return then(self, cx);
        }
        let post = self.thread_now(channel_id).is_some_and(|t| self.is_post(&t));
        let id = channel_id.to_owned();
        let Some(client) = self.client.clone() else {
            self.update_thread(&id, |t| with_meta(t, |m| m.archived = false));
            return then(self, cx);
        };
        cx.spawn(async move |this, cx| {
            let answer = client.thread_call(Method::PATCH, format!("/channels/{id}"), Some(json!({ "archived": false }))).await;
            this.update(cx, |this, cx| match answer {
                Ok(_) => {
                    this.update_thread(&id, |t| with_meta(t, |m| (m.archived, m.archived_at) = (false, Some(now_ms()))));
                    then(this, cx);
                    cx.notify(); // lint-allow(global-notify): a reopened thread comes back to the channel list and changes its own view
                }
                Err(error) => this.thread_refused(Asked::Reopen, post, &error, cx),
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the one request, and holds only a WeakEntity.
        .detach();
    }

    /// Joins or leaves a thread, shown at once.
    pub(crate) fn set_thread_joined(&mut self, thread_id: &str, joined: bool, cx: &mut Context<Self>) {
        self.thread_joined_then(thread_id, joined, |_, _| {}, cx);
    }

    /// As `set_thread_joined`, with `then` once Discord has agreed: a thread takes our settings only after we're in it.
    pub(crate) fn thread_joined_then(&mut self, thread_id: &str, joined: bool, then: impl FnOnce(&mut Waffle, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let Some(before) = self.thread_now(thread_id) else { return };
        let post = self.is_post(&before);
        let was = before.thread.as_ref().and_then(|m| m.joined_at);
        let set = move |joined: bool, at: Option<i64>| move |t: &mut Channel| with_meta(t, |m| (m.joined, m.joined_at) = (joined, at));
        self.update_thread(thread_id, set(joined, joined.then(now_ms)));
        cx.notify(); // lint-allow(global-notify): a joined thread shows in the channel list, its menu and the threads panel
        let Some(client) = self.client.clone() else { return then(self, cx) };
        let id = thread_id.to_owned();
        cx.spawn(async move |this, cx| {
            let method = if joined { Method::POST } else { Method::DELETE };
            let answer = client.thread_call(method, format!("/channels/{id}/thread-members/@me?location=Context%20Menu"), None).await;
            this.update(cx, |this, cx| match answer {
                Ok(_) => then(this, cx),
                Err(error) => {
                    this.update_thread(&id, set(!joined, was));
                    this.thread_refused(Asked::Join, post, &error, cx);
                    cx.notify(); // lint-allow(global-notify): as above, now that the change is undone
                }
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the one request, and holds only a WeakEntity.
        .detach();
    }

    // IN THE CHANNEL LIST

    /// Whether a thread shows under its channel: joined, and active lately or waiting to be read.
    pub(crate) fn thread_listed(&self, thread: &Channel) -> bool {
        let Some(meta) = &thread.thread else { return false };
        let until = relevant_until(thread, self.last_message.get(&thread.id).copied());
        listed(meta, until, now_ms(), self.unread(&thread.id), self.mention_count(&thread.id))
    }

    /// Read within the last three days, which keeps a thread listed under a channel that isn't.
    pub(crate) fn read_lately(&self, channel_id: &str) -> bool {
        self.last_message.contains_key(channel_id) && self.read_states.get(channel_id).is_some_and(|r| r.last_read > snowflake_at(now_ms() - RECENT))
    }

    /// Redraws the channel list when the next thread in it runs out of time.
    pub(crate) fn watch_thread_expiry(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        let joined = self.guild().into_iter().flat_map(|g| g.threads.iter()).filter(|t| t.thread.as_ref().is_some_and(|m| m.joined && !m.archived));
        let next = joined.map(|t| relevant_until(t, self.last_message.get(&t.id).copied())).filter(|until| *until > now && *until != i64::MAX).min();
        if self.threads.expiry.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        self.threads.expiry = next.map(|at| {
            let wait = std::time::Duration::from_millis((at - now) as u64 + 1);
            let timer = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| {
                    this.threads.expiry = None;
                    this.redraw(Column::Nav, cx);
                })
                .ok();
            });
            (at, timer)
        });
    }

    /// Each server's channel list opens where you left it: they share one scroll handle.
    pub(crate) fn keep_list_scroll(&mut self) {
        let scroll = &self.channels_scroll;
        let state = &mut self.threads;
        if state.list_of.as_ref() == Some(&self.guild_id) {
            return;
        }
        if let Some(left) = state.list_of.replace(self.guild_id.clone()) {
            state.list_offsets.insert(left, scroll.offset());
        }
        scroll.set_offset(state.list_offsets.get(&self.guild_id).copied().unwrap_or_default());
    }

    /// A forum's active posts made since we last read it (or joined the server) that we never opened, and how many of
    /// its active posts are unread, those included.
    pub(crate) fn forum_counts(&self, forum: &Channel, guild: &crate::discord::Guild) -> (usize, usize) {
        let joined = guild.me.joined_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| snowflake_at(t.timestamp_millis()));
        let seen = self.read_states.get(&forum.id).map(|r| r.last_read).or(joined);
        let active = guild.threads.iter().filter(|t| t.parent_id.as_ref() == Some(&forum.id) && t.thread.as_ref().is_some_and(|m| !m.archived));
        active.fold((0, 0), |(new, all), post| {
            let known = post.thread.as_ref().is_some_and(|m| m.joined || m.owner_id.as_deref() == Some(self.my_id())) || self.read_states.contains_key(&post.id);
            let fresh = !known && seen.is_some_and(|seen| post.id.parse::<u64>().is_ok_and(|id| id > seen));
            (new + usize::from(fresh), all + 1)
        })
    }
}

/// "3 New", as a forum's row says it.
pub(crate) fn forum_new_label(count: usize) -> SharedString {
    if count >= FORUM_NEW_CAP { format!("{FORUM_NEW_CAP}+ New") } else { format!("{count} New") }.into()
}

const FORUM_NEW_CAP: usize = 25;

fn with_meta(thread: &mut Channel, change: impl Fn(&mut ThreadMeta)) {
    if let Some(meta) = thread.thread.as_mut() {
        change(meta);
    }
}

// What a refused edit had touched; our membership and the messages since then stay.
fn put_back(thread: &mut Channel, before: &Channel) {
    thread.name.clone_from(&before.name);
    thread.props.slowmode = before.props.slowmode;
    let Some(was) = before.thread.as_ref() else { return };
    with_meta(thread, |m| {
        (m.archived, m.locked, m.pinned, m.channel_flags) = (was.archived, was.locked, was.pinned, was.channel_flags);
        (m.archive_after, m.invitable) = (was.archive_after, was.invitable);
        m.applied_tags.clone_from(&was.applied_tags);
    });
}

#[cfg(test)]
mod tests;
