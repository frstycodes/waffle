// The Inbox's Unreads tab: your DMs, channels and joined threads with messages you haven't read, each with what's
// new since the read line, and the servers with new events.
use gpui_kit::{AnyElement, ClickEvent, Context, Div, KeyDownEvent, SharedString, div, prelude::*};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{Channel, ChannelKind, Guild, Message, Page, ReadState},
    icons::Glyph,
    illustration::Illustration,
    palette,
    ui::{self, OnPress as _},
};

// Messages shown under one channel; past them, its "View all unreads" opens it.
const SHOWN: usize = 25;
// Channels opened out, their messages fetched, without being asked; the rest wait for Expand.
const OPEN_FIRST: usize = 5;
// Channels listed at a time.
const LISTED: usize = 30;
const DAY_MS: u64 = 86_400_000;
const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;
// Discord's notification level for "Nothing".
const LEVEL_NOTHING: u8 = 2;
const LEVEL_ALL: u8 = 0;

#[cfg(target_os = "macos")]
const TIP: &str = "Protip: Open the Inbox by pressing Cmd+I, and mark your top message as read with Cmd+Shift+E.";
#[cfg(not(target_os = "macos"))]
const TIP: &str = "Protip: Open the Inbox by pressing Ctrl+I, and mark your top message as read with Ctrl+Shift+E.";

// Discord's order, newest first within each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Favorite,
    Private,
    Mentioned,
    AllMessages,
    Other,
    OverTwoDays,
    Silent,
    OverTenDays,
}

struct Standing {
    favorite: bool,
    private: bool,
    mentions: u32,
    level: u8,
    age_ms: u64,
}

fn rank(s: Standing) -> Rank {
    if s.favorite {
        Rank::Favorite
    } else if s.private {
        Rank::Private
    } else if s.mentions > 0 {
        Rank::Mentioned
    } else if s.age_ms > 10 * DAY_MS {
        Rank::OverTenDays
    } else if s.level == LEVEL_NOTHING {
        Rank::Silent
    } else if s.age_ms > 2 * DAY_MS {
        Rank::OverTwoDays
    } else if s.level == LEVEL_ALL {
        Rank::AllMessages
    } else {
        Rank::Other
    }
}

impl Rank {
    // The two groups Discord sets apart with a divider.
    fn divider(self) -> Option<&'static str> {
        match self {
            Rank::Silent => Some("Notifications disabled"),
            Rank::OverTenDays => Some("Messages older than 10 days"),
            Rank::Favorite | Rank::Private | Rank::Mentioned | Rank::AllMessages | Rank::Other | Rank::OverTwoDays => None,
        }
    }
}

// One channel on the tab; a DM has no server.
pub(super) struct Unread {
    guild_icon: Option<String>,
    guild_name: String,
    guild_id: Option<String>,
    category: Option<String>,
    pub(super) channel: Channel,
    mentions: crate::quiet_mentions::Tally,
    rank: Rank,
}

enum Loaded {
    Busy,
    Failed,
    // The first messages past the read line, oldest first.
    Ready(Vec<Message>),
}

// What the tab has fetched and which channels are folded, for this run.
#[derive(Default)]
pub(crate) struct UnreadState {
    // Keyed by channel, with the read line it was fetched from.
    // lint-allow(unbounded-growth): one entry per unread channel opened out; cleared each time the Inbox opens
    loaded: std::collections::HashMap<String, (u64, Loaded)>,
    // lint-allow(unbounded-growth): only channels you folded by hand this run
    folded: std::collections::HashSet<String>,
    // lint-allow(unbounded-growth): only channels you opened out by hand; cleared each time the Inbox opens
    opened: std::collections::HashSet<String>,
    more: usize,
    // The last marked read from here, for ⌘Z / Ctrl+Z.
    undo: Option<Vec<(String, ReadState)>>,
    focus: Option<gpui_kit::FocusHandle>,
}

impl UnreadState {
    fn open(&self, index: usize, channel_id: &str) -> bool {
        !self.folded.contains(channel_id) && (index < OPEN_FIRST || self.opened.contains(channel_id))
    }
}

impl Waffle {
    // What you can see, haven't muted, and haven't read to the end.
    pub(super) fn unreads(&self) -> Vec<Unread> {
        let me = self.my_id();
        let now = chrono::Utc::now().timestamp_millis().max(0) as u64;
        let mut list: Vec<(u64, Unread)> = Vec::new();
        let mut add = |guild: Option<&Guild>, channel: &Channel, level: u8| {
            let last = self.last_message.get(&channel.id).copied().unwrap_or(0);
            let mentions = self.mentions(&channel.id);
            let rank = rank(Standing { favorite: self.is_favorite_channel(&channel.id), private: guild.is_none(), mentions: mentions.total(), level, age_ms: now.saturating_sub((last >> 22) + DISCORD_EPOCH_MS) });
            let category = guild.and_then(|g| parent_name(g, channel));
            let guild_name = guild.map_or_else(|| "Direct Messages".to_owned(), |g| g.name.clone());
            list.push((last, Unread { guild_icon: guild.and_then(|g| g.icon.clone()), guild_name, guild_id: guild.map(|g| g.id.clone()), category, channel: channel.clone(), mentions, rank }));
        };
        let dms = self.guild_settings.get("@me");
        for dm in self.dms.iter().filter(|d| self.unread(&d.id) && !dms.is_some_and(|s| s.channel_muted(&d.id))) {
            add(None, dm, LEVEL_ALL);
        }
        for guild in &self.guilds {
            if self.guild_settings.get(&guild.id).is_some_and(|s| s.is_muted()) {
                continue;
            }
            let settings = self.settings_for(&guild.id);
            let muted = |c: &Channel| settings.channel_muted(&c.id) || c.parent_id.as_ref().is_some_and(|p| settings.channel_muted(p));
            let channels = guild.channels.iter().filter(|c| matches!(c.kind, ChannelKind::Text | ChannelKind::Voice));
            let threads = guild.threads.iter().filter(|t| t.thread.as_ref().is_some_and(|meta| meta.joined && !meta.archived));
            // lint-allow(per-item-permission): asked only of unread, unmuted channels, a handful out of a server's hundreds
            for channel in channels.chain(threads).filter(|c| self.unread(&c.id) && !muted(c) && guild.can_view(me, c)) {
                add(Some(guild), channel, crate::channel_menu::resolved_level(&settings, channel));
            }
        }
        list.sort_by_key(|(last, u)| (u.rank, std::cmp::Reverse(*last)));
        list.into_iter().map(|(_, u)| u).collect()
    }

    fn servers_with_new_events(&self) -> Vec<&Guild> {
        self.guilds.iter().filter(|g| !self.guild_settings.get(&g.id).is_some_and(|s| s.is_muted()) && self.events_unread(g).0).collect()
    }

    /// Channels and servers' events on the tab, for its count.
    pub(super) fn unread_total(&self) -> usize {
        self.unreads().len() + self.servers_with_new_events().len()
    }

    /// The tab opened afresh: what was fetched before is stale, and the first channels are fetched again.
    pub(crate) fn refresh_unreads(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.inbox_unreads;
        state.loaded.clear();
        state.opened.clear();
        state.more = 0;
        self.load_unreads(cx);
    }

    fn load_unreads(&mut self, cx: &mut Context<Self>) {
        let open: Vec<(Channel, Option<String>)> = self.unreads().into_iter().enumerate().filter(|(ix, u)| self.inbox_unreads.open(*ix, &u.channel.id)).map(|(_, u)| (u.channel, u.guild_id)).collect();
        for (channel, guild_id) in open {
            self.load_unread(channel, guild_id, cx);
        }
    }

    fn load_unread(&mut self, channel: Channel, guild_id: Option<String>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        // Behind the age gate: nothing is shown until it's been agreed to.
        if self.unread_gated(&channel, guild_id.as_deref()) {
            return;
        }
        let after = self.read_states.get(&channel.id).map_or(0, |r| r.last_read);
        if self.inbox_unreads.loaded.get(&channel.id).is_some_and(|(at, l)| *at == after && !matches!(l, Loaded::Failed)) {
            return;
        }
        let id = channel.id;
        self.inbox_unreads.loaded.insert(id.clone(), (after, Loaded::Busy));
        cx.spawn(async move |this, cx| {
            let from = after.to_string();
            let page = if after == 0 { Page::Latest } else { Page::After(&from) };
            let result = client.messages(&id, page).await;
            this.update(cx, |this, cx| {
                if let Some(slot) = this.inbox_unreads.loaded.get_mut(&id).filter(|(at, _)| *at == after) {
                    slot.1 = result.map_or(Loaded::Failed, Loaded::Ready);
                }
                this.redraw_inbox(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    fn unread_gated(&self, channel: &Channel, guild_id: Option<&str>) -> bool {
        self.gated_in(channel, guild_id)
    }

    // The Inbox draws in the rail's popover and on its page.
    fn redraw_inbox(&mut self, cx: &mut Context<Self>) {
        if self.inbox_page {
            self.redraw(crate::part::Column::Main, cx);
        }
        if self.inbox_open {
            self.redraw_overlays(cx);
        }
    }

    // The messages past the read line: what was fetched, then what has come since.
    fn unread_messages(&self, channel_id: &str) -> Vec<Message> {
        let last_read = self.read_states.get(channel_id).map_or(0, |r| r.last_read);
        let fetched = match self.inbox_unreads.loaded.get(channel_id) {
            Some((at, Loaded::Ready(list))) if *at == last_read => list.as_slice(),
            _ => &[],
        };
        let live = self.feeds.get(channel_id).map(|f| f.messages.as_slice()).unwrap_or_default();
        merge_unread(fetched, live, last_read)
    }

    pub(super) fn unread_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let unreads = self.unreads();
        let events = self.servers_with_new_events();
        if unreads.is_empty() && events.is_empty() {
            return ui::Empty::new("unreads-empty", Illustration::InboxEmpty, "You're all caught up!", TIP, cx).into_any_element();
        }
        let total = unreads.len();
        let listed = LISTED + self.inbox_unreads.more;
        let shown: Vec<(Unread, Option<Vec<Message>>)> = unreads.into_iter().take(listed).enumerate().map(|(ix, u)| {
            let messages = self.inbox_unreads.open(ix, &u.channel.id).then(|| self.unread_messages(&u.channel.id));
            (u, messages)
        }).collect();
        let everything: Vec<Message> = shown.iter().filter_map(|(_, m)| m.as_ref()).flat_map(|m| m.iter().take(SHOWN).cloned()).collect();
        let ctx = self.row_context_everywhere(&everything, 380., cx);
        let mut groups: Vec<AnyElement> = Vec::with_capacity(shown.len() + events.len());
        let mut events = Some(events.into_iter().map(|g| (g.id.clone(), g.name.clone(), g.icon.clone(), self.events_unread(g).1)).collect::<Vec<_>>());
        let mut last = None;
        for (unread, messages) in shown {
            let divider = unread.rank.divider().filter(|_| last != Some(unread.rank));
            last = Some(unread.rank);
            if unread.rank.divider().is_some() {
                groups.extend(events.take().into_iter().flatten().map(|e| event_row(e, cx)));
            }
            groups.extend(divider.map(|label| ui::Separator::new().label(label).into_any_element()));
            groups.push(self.unread_group(unread, messages, &ctx, cx).into_any_element());
        }
        groups.extend(events.take().into_iter().flatten().map(|e| event_row(e, cx)));
        let more = (total > listed).then(|| {
            ui::row().justify_center().child(ui::Button::new("unreads-more").variant(ui::ButtonVariant::Secondary).child("Load more").on_click(cx.listener(|this, _, _, cx| {
                this.inbox_unreads.more += LISTED;
                this.redraw_inbox(cx);
            })))
        });
        let list = ui::col().key_context("Inbox").on_action(cx.listener(|this, _: &crate::app_keys::UndoMarkRead, _, cx| this.undo_inbox_read(cx)));
        let list = match &self.inbox_unreads.focus {
            Some(focus) => list.track_focus(focus),
            None => list,
        };
        list.gap_3().children(groups).children(more).into_any_element()
    }

    // The channel's row (server and category, name, mentions, its buttons), then what's new in it.
    fn unread_group(&self, unread: Unread, messages: Option<Vec<Message>>, ctx: &std::rc::Rc<crate::chat::RowContext>, cx: &mut Context<Self>) -> Div {
        let id = unread.channel.id.clone();
        let open = messages.is_some();
        let (open_guild, open_channel) = (unread.guild_id.clone(), unread.channel.clone());
        let go = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.inbox_open = false;
            this.guild_id = open_guild.clone();
            this.open_channel(open_channel.clone(), window, cx);
        });
        let name = match unread.guild_id {
            Some(_) => format!("#{}", unread.channel.name),
            None => unread.channel.name.clone(),
        };
        let place = match &unread.category {
            Some(category) => format!("{} › {category}", unread.guild_name),
            None => unread.guild_name.clone(),
        };
        let head = ui::Item::new(SharedString::from(format!("unread-{id}")), name, cx)
            .lead(match unread.guild_id {
                Some(_) => ui::server_tile(unread.guild_icon.as_deref(), &unread.guild_name, ui::AVATAR_MD, cx).into_any_element(),
                None => ui::dm_face(&unread.channel.face(), ui::AVATAR_MD, palette::surface(palette::Level::Raised, cx)),
            })
            .subtitle(place)
            .when_some(unread.mentions.badge(), |r, badge| r.trailing(badge))
            .trailing(self.unread_buttons(&unread, open, cx))
            .on_click(go);
        let gated = open && self.unread_gated(&unread.channel, unread.guild_id.as_deref());
        let body = messages.map(|messages| self.unread_body(&unread, messages, gated, ctx, cx));
        let (fold, guild_id) = (id.clone(), unread.guild_id.clone());
        let channel = unread.channel.clone();
        ui::col()
            .gap_1()
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, _, cx| match e.keystroke.key.as_str() {
                "left" => this.fold_unread(&fold, cx),
                "right" => this.unfold_unread(channel.clone(), guild_id.clone(), cx),
                _ => {}
            }))
            .child(head)
            .children(body)
    }

    fn unread_buttons(&self, unread: &Unread, open: bool, cx: &mut Context<Self>) -> Div {
        let id = unread.channel.id.clone();
        let button = |name: &str, glyph: Glyph, tip: &'static str| ui::Button::new(SharedString::from(format!("unread-{name}-{id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tip);
        let bell = unread.guild_id.clone().filter(|_| unread.channel.thread.is_none()).map(|guild_id| {
            let channel = unread.channel.clone();
            button("bell", Glyph::Bell, "Notification Settings").on_press(cx.listener(move |this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_notify_menu(channel.clone(), guild_id.clone(), e.position(), cx);
            }))
        });
        let (channel_id, guild_id) = (id.clone(), unread.guild_id.clone());
        let read = button("read", Glyph::Checkmark, "Mark As Read").on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let focus = this.inbox_unreads.focus.get_or_insert_with(|| cx.focus_handle()).clone();
            window.focus(&focus, cx);
            match guild_id.as_deref().filter(|_| e.modifiers().shift) {
                Some(guild_id) => this.read_server_from_inbox(guild_id, cx),
                None => this.read_from_inbox(&channel_id, cx),
            }
        }));
        let (channel, guild_id) = (unread.channel.clone(), unread.guild_id.clone());
        let (glyph, tip) = if open { (Glyph::ChevronUp, "Collapse") } else { (Glyph::ChevronDown, "Expand") };
        let fold = button("fold", glyph, tip).on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            match open {
                true => this.fold_unread(&channel.id, cx),
                false => this.unfold_unread(channel.clone(), guild_id.clone(), cx),
            }
        }));
        ui::row().flex_none().gap_0p5().children(bell).child(read).child(fold)
    }

    fn unread_body(&self, unread: &Unread, messages: Vec<Message>, gated: bool, ctx: &std::rc::Rc<crate::chat::RowContext>, cx: &mut Context<Self>) -> Div {
        let id = &unread.channel.id;
        let quiet = |text: &'static str, cx: &Context<Self>| div().px_2().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(text);
        let list = ui::col().pl_8().gap_1();
        if gated {
            return list.child(quiet("Age-Restricted Channel", cx));
        }
        if messages.is_empty() {
            return match self.inbox_unreads.loaded.get(id) {
                Some((_, Loaded::Busy)) => list.child(ui::Skeleton::new(SharedString::from(format!("unread-busy-{id}"))).w_full().h_8()),
                Some((_, Loaded::Failed)) => {
                    let (channel, guild_id) = (unread.channel.clone(), unread.guild_id.clone());
                    list.child(ui::row().gap_2().child(quiet("Couldn't load these messages", cx)).child(ui::Button::retry(SharedString::from(format!("unread-retry-{id}"))).on_click(cx.listener(move |this, _, _, cx| {
                        this.load_unread(channel.clone(), guild_id.clone(), cx);
                        this.redraw_inbox(cx);
                    }))))
                }
                Some((_, Loaded::Ready(_))) | None => list.child(quiet("New messages", cx)),
            };
        }
        let more = messages.len() > SHOWN;
        let mut rows: Vec<AnyElement> = Vec::with_capacity(messages.len().min(SHOWN) + 2);
        let mut day = None;
        for m in messages.into_iter().take(SHOWN) {
            let on = crate::chat::day(&m.timestamp);
            if on != day {
                rows.extend(on.map(|d| ui::Separator::new().label(d.format("%B %-d, %Y").to_string()).into_any_element()));
                day = on;
            }
            rows.push(self.unread_message(m, unread.guild_id.clone(), ctx, cx));
        }
        let all = more.then(|| {
            let (guild_id, channel) = (unread.guild_id.clone(), unread.channel.clone());
            ui::Button::new(SharedString::from(format!("unread-all-{id}"))).variant(ui::ButtonVariant::Ghost).self_start().child("View all unreads").child(Icon::new(Glyph::ChevronRight).size(ui::ICON_SM)).on_click(cx.listener(move |this, _, window, cx| {
                this.inbox_open = false;
                this.guild_id = guild_id.clone();
                this.open_channel(channel.clone(), window, cx);
            }))
        });
        list.children(rows).children(all)
    }

    fn unread_message(&self, m: Message, guild_id: Option<String>, ctx: &std::rc::Rc<crate::chat::RowContext>, cx: &mut Context<Self>) -> AnyElement {
        let (channel_id, message_id) = (m.channel_id.clone(), m.id.clone());
        let text = crate::chat::content(&m, ctx, cx).unwrap_or_else(|| div().text_color(palette::muted(cx)).child("Attachment").into_any_element());
        let group = SharedString::from(format!("unread-row-{}", m.id));
        let jump = {
            let (guild_id, channel_id, message_id) = (guild_id.clone(), channel_id.clone(), message_id.clone());
            ui::Button::new(SharedString::from(format!("unread-jump-{}", m.id))).variant(ui::ButtonVariant::Secondary).child("Jump").on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_message(guild_id.clone(), &channel_id, message_id.clone(), window, cx);
            }))
        };
        ui::Item::new(SharedString::from(format!("unread-msg-{}", m.id)), m.author.name.clone(), cx)
            .group(group.clone())
            .height(ui::RowHeight::Fit)
            .top()
            .px_2()
            .py_1()
            .gap_2()
            .lead(ui::Avatar::new(m.author.avatar.clone(), ui::AVATAR_MD))
            .stamp(crate::chat::format_stamp(&m.timestamp))
            .body(ui::clamped(text, 2).text_size(ui::TEXT_SM).text_color(palette::text(cx)))
            .trailing(div().opacity(0.).group_hover(group, |s| s.opacity(1.)).child(jump))
            .on_click(cx.listener(move |this, _, window, cx| this.open_message(guild_id.clone(), &channel_id, message_id.clone(), window, cx)))
            .into_any_element()
    }

    fn fold_unread(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        self.inbox_unreads.opened.remove(channel_id);
        if self.inbox_unreads.folded.insert(channel_id.to_owned()) {
            self.redraw_inbox(cx);
        }
    }

    fn unfold_unread(&mut self, channel: Channel, guild_id: Option<String>, cx: &mut Context<Self>) {
        let folded = self.inbox_unreads.folded.remove(&channel.id);
        if self.inbox_unreads.opened.insert(channel.id.clone()) || folded {
            self.load_unread(channel, guild_id, cx);
            self.redraw_inbox(cx);
        }
    }

    pub(super) fn read_from_inbox(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        self.remember_read(&[channel_id.to_owned()]);
        self.mark_channel_read(channel_id, cx);
        self.load_unreads(cx);
    }

    fn read_server_from_inbox(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let channels: Vec<String> = self.unreads().into_iter().filter(|u| u.guild_id.as_deref() == Some(guild_id)).map(|u| u.channel.id).collect();
        self.remember_read(&channels);
        self.mark_guild_read(guild_id, cx);
        self.load_unreads(cx);
    }

    fn remember_read(&mut self, channels: &[String]) {
        self.inbox_unreads.undo = Some(channels.iter().filter_map(|c| Some((c.clone(), *self.read_states.get(c)?))).collect());
    }

    /// ⌘Z / Ctrl+Z in the Inbox: what was last marked read from it is unread again.
    fn undo_inbox_read(&mut self, cx: &mut Context<Self>) {
        for (channel, was) in self.inbox_unreads.undo.take().into_iter().flatten() {
            self.restore_read(channel, was, cx);
        }
        self.load_unreads(cx);
    }
}

// A server with events you haven't seen: its Events, opened on click.
fn event_row((guild_id, name, icon, new): (String, String, Option<String>, u32), cx: &mut Context<Waffle>) -> AnyElement {
    let read = guild_id.clone();
    let mark = ui::Button::new(SharedString::from(format!("unread-events-read-{guild_id}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Checkmark).tooltip_text("Mark As Read").on_click(cx.listener(move |this, _, _, cx| {
        cx.stop_propagation();
        this.ack_events(&read, cx);
        this.redraw_inbox(cx);
    }));
    ui::Item::new(SharedString::from(format!("unread-events-{guild_id}")), "Events", cx)
        .lead(ui::server_tile(icon.as_deref(), &name, ui::AVATAR_MD, cx))
        .subtitle(name)
        .when(new > 0, |r| r.trailing(ui::Badge::count(new)))
        .trailing(mark)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.inbox_open = false;
            this.open_events(guild_id.clone(), cx);
        }))
        .into_any_element()
}

// A channel's category, or the channel a thread is in.
fn parent_name(guild: &Guild, channel: &Channel) -> Option<String> {
    let parent = channel.parent_id.as_ref()?;
    guild.channels.iter().find(|c| &c.id == parent).map(|c| c.name.clone())
}

// Oldest first, past the read line, each once; one more than is shown says there are more.
fn merge_unread(fetched: &[Message], live: &[Message], last_read: u64) -> Vec<Message> {
    let mut all: std::collections::BTreeMap<u64, &Message> = std::collections::BTreeMap::new();
    for m in fetched.iter().chain(live) {
        if let Some(id) = m.id.parse::<u64>().ok().filter(|id| *id > last_read) {
            all.insert(id, m);
        }
    }
    all.into_values().take(SHOWN + 1).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing() -> Standing {
        Standing { favorite: false, private: false, mentions: 0, level: 1, age_ms: 0 }
    }

    #[test]
    fn orders_as_discord_does() {
        let order = [
            rank(Standing { favorite: true, ..standing() }),
            rank(Standing { private: true, ..standing() }),
            rank(Standing { mentions: 1, level: LEVEL_NOTHING, age_ms: 20 * DAY_MS, ..standing() }),
            rank(Standing { level: LEVEL_ALL, ..standing() }),
            rank(standing()),
            rank(Standing { level: LEVEL_ALL, age_ms: 3 * DAY_MS, ..standing() }),
            rank(Standing { level: LEVEL_NOTHING, ..standing() }),
            rank(Standing { age_ms: 11 * DAY_MS, ..standing() }),
        ];
        assert!(order.is_sorted());
        assert_eq!(order[2], Rank::Mentioned);
        assert_eq!(order.iter().filter_map(|r| r.divider()).count(), 2);
    }

    #[test]
    fn merges_fetched_and_live_past_the_read_line() {
        let m = |id: &str| Message { id: id.into(), ..Default::default() };
        let ids: Vec<String> = merge_unread(&[m("5"), m("6")], &[m("3"), m("6"), m("9")], 4).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["5", "6", "9"]);
        let many: Vec<Message> = (1..=60).map(|i| m(&i.to_string())).collect();
        assert_eq!(merge_unread(&many, &[], 0).len(), SHOWN + 1);
    }

    #[test]
    fn the_first_channels_open_unless_folded() {
        let mut state = UnreadState::default();
        assert!(state.open(0, "a") && !state.open(OPEN_FIRST, "b"));
        state.folded.insert("a".into());
        state.opened.insert("b".into());
        assert!(!state.open(0, "a") && state.open(OPEN_FIRST, "b"));
    }
}
