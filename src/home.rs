// The Direct Messages home: Discord's Friends page, the Friends row atop the DM list, the Inbox and the
// GIF picker actions, and reopening the last channel on launch.
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::{AnyElement, Context, FontWeight, Window, WindowControlArea, prelude::*, px};
use crate::ui::Icon;

use crate::{
    Waffle,
    part::Column,
    discord::Channel,
    icons::Glyph,
    palette,
    sidebar::{RowState, channel_row},
    ui::{self},
};

// The Inbox page's column.
const INBOX_WIDTH: f32 = 760.;

mod add_friend;
mod friends;
mod suggestions;

pub(crate) use add_friend::MASCOT;
pub(crate) use friends::FriendsUi;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FriendsTab {
    Online,
    All,
    Pending,
    // People Discord thinks you know.
    Suggestions,
    Blocked,
    AddFriend,
}

// A place Back and Forward return to: a channel, or with no channel, Friends (or an empty server).
#[derive(Clone)]
pub(crate) struct Stop {
    pub guild_id: Option<String>,
    pub channel: Option<Channel>,
}

// Browser-style history: opening somewhere new drops the forward entries.
pub(crate) struct History<T> {
    back: Vec<T>,
    forward: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self { back: Vec::new(), forward: Vec::new() }
    }
}

impl<T> History<T> {
    pub(crate) fn visit(&mut self, from: T) {
        self.back.push(from);
        self.forward.clear();
    }

    // The stop one step back or forward; `current` goes on the other stack to return to.
    pub(crate) fn step(&mut self, forward: bool, current: T) -> Option<T> {
        let (from, to) = if forward { (&mut self.forward, &mut self.back) } else { (&mut self.back, &mut self.forward) };
        let next = from.pop()?;
        to.push(current);
        Some(next)
    }
}

impl<T> History<T> {
    pub(crate) fn can_step_back(&self) -> bool {
        !self.back.is_empty()
    }
}

impl History<Stop> {
    /// A server that's gone is nowhere to go back to.
    pub(crate) fn forget(&mut self, guild_id: &str) {
        for stops in [&mut self.back, &mut self.forward] {
            stops.retain(|stop| stop.guild_id.as_deref() != Some(guild_id));
        }
    }

    // The server most recently left behind, for the shortcut that toggles back to it.
    pub(crate) fn last_guild(&self) -> Option<String> {
        self.back.iter().rev().find_map(|stop| stop.guild_id.clone())
    }
}

// One file per account ("last-channel-<id>"); the shared file from before accounts is read as a fallback.
fn last_channel_file(user_id: Option<&str>) -> Option<std::path::PathBuf> {
    let name = match user_id {
        Some(id) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => format!("last-channel-{id}"),
        Some(_) => return None,
        None => "last-channel".into(),
    };
    Some(crate::data_dir()?.join(name))
}

/// "guild_id channel_id" ("@me" for DMs), so a restart lands where you left off, as Discord does.
pub fn load_last_channel(user_id: &str) -> Option<(Option<String>, String)> {
    let text = [Some(user_id), None].into_iter().find_map(|id| std::fs::read_to_string(last_channel_file(id)?).ok())?;
    let (guild, channel) = text.trim().split_once(' ')?;
    Some(((guild != "@me").then(|| guild.to_owned()), channel.to_owned()))
}

// Written on the IO thread, whole or not at all.
pub fn save_last_channel(user_id: &str, guild_id: Option<&str>, channel_id: &str) {
    let Some(path) = last_channel_file(Some(user_id)) else { return };
    let text = format!("{} {channel_id}", guild_id.unwrap_or("@me"));
    crate::store::io(move || drop(crate::store::write_atomic(&path, text.as_bytes())));
}

// Logging out forgets where the account was.
pub fn forget_last_channel(user_id: &str) {
    let Some(path) = last_channel_file(Some(user_id)) else { return };
    crate::store::io(move || drop(std::fs::remove_file(path)));
}

impl Waffle {
    /// Called on render: once the gateway has delivered servers and DMs, reopen the saved channel.
    pub(crate) fn restore_last_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guilds.is_empty() && self.dms.is_empty() {
            return;
        }
        let Some((guild_id, channel_id)) = self.restore.take() else { return };
        let channel = match &guild_id {
            Some(id) => self.guilds.iter().find(|g| &g.id == id).and_then(|g| g.channels.iter().chain(&g.threads).find(|c| c.id == channel_id)).cloned(),
            None => self.dms.iter().find(|d| d.id == channel_id).cloned(),
        };
        if let Some(channel) = channel {
            self.guild_id = guild_id;
            self.open_channel(channel, window, cx);
            // Launch lands here; there's nothing to go back to.
            self.history = History::default();
        } else if guild_id.as_ref().is_some_and(|id| self.guilds.iter().any(|g| &g.id == id)) {
            // The channel is gone or out of sight; its server isn't.
            self.open_guild(guild_id, window, cx);
            self.history = History::default();
        }
    }

    /// Friends, which is a stop in Back/Forward like Discord's /channels/@me route.
    pub(crate) fn open_home(&mut self, cx: &mut Context<Self>) {
        if self.guild_id.is_some() || self.channel.is_some() {
            self.history.visit(self.here());
        }
        self.show_no_channel(None, cx);
    }

    // Friends (no server), or a server with no channel open.
    pub(crate) fn show_no_channel(&mut self, guild_id: Option<String>, cx: &mut Context<Self>) {
        self.inbox_page = false;
        self.requests_page = None;
        self.guild_page = None;
        self.leave_request_pane(cx);
        self.guild_id = guild_id;
        self.channel = None;
        self.call_view = false;
        self.stop_preview_elsewhere(cx);
        cx.notify(); // lint-allow(global-notify): opening Friends or a server home changes the channel list (nav), the content (main) and the member list (panel)
    }

    pub(crate) fn here(&self) -> Stop {
        // Callers set the server before the channel, so an open channel says which server it's in.
        let guild_id = match &self.channel {
            Some(channel) if self.dms.iter().any(|d| d.id == channel.id) => None,
            Some(channel) => self.guilds.iter().find(|g| g.channel(&channel.id).is_some()).map(|g| g.id.clone()).or_else(|| self.guild_id.clone()),
            None => self.guild_id.clone(),
        };
        Stop { guild_id, channel: self.channel.clone() }
    }

    // A DM opened or changed: it lands in the DM list or in Message Requests by its request state, so an
    // accepted request moves over. An update without recipients keeps the ones we know.
    pub(crate) fn upsert_dm(&mut self, mut dm: Channel, cx: &mut Context<Self>) {
        let known = self.dms.iter().chain(&self.dm_requests).find(|d| d.id == dm.id);
        if dm.recipients.is_empty()
            && let Some(known) = known
        {
            dm.recipients = known.recipients.clone();
            dm.recipient = known.recipient.clone();
        }
        let at = self.dms.iter().position(|d| d.id == dm.id);
        self.dms.retain(|d| d.id != dm.id);
        self.dm_requests.retain(|d| d.id != dm.id);
        if let Some(open) = self.channel.as_mut().filter(|c| c.id == dm.id) {
            *open = dm.clone();
        }
        match (dm.is_request(), at) {
            (true, _) => self.dm_requests.insert(0, dm),
            (false, Some(at)) => self.dms.insert(at, dm),
            (false, None) => self.dms.insert(0, dm),
        }
        let people = self.relationships.clone();
        self.name_dms(&people);
        cx.notify(); // lint-allow(global-notify): a DM moving between lists changes the DM list (nav) and the open DM's header (main)
    }

    pub(crate) fn open_inbox(&mut self, cx: &mut Context<Self>) {
        self.inbox_open = true;
        self.fetch_mentions(cx);
        if self.inbox_tab == crate::inbox::InboxTab::Unreads {
            self.refresh_unreads(cx);
        }
    }

    /// The Inbox page: every recent mention, in the content column.
    pub(crate) fn open_inbox_page(&mut self, cx: &mut Context<Self>) {
        self.inbox_open = false;
        self.inbox_page = true;
        self.requests_page = None;
        self.leave_request_pane(cx);
        if self.inbox.is_none() {
            self.fetch_mentions(cx);
        }
        cx.notify(); // lint-allow(global-notify): the inbox page replaces the content (main) and lights the inbox button (nav)
    }

    pub(crate) fn fetch_saved(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.saved = Some(None);
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let result = client.saved_messages(None).await;
            this.update(cx, |this, cx| {
                if let Ok((list, next)) = &result {
                    std::rc::Rc::make_mut(&mut this.saved_ids).extend(list.iter().map(|m| m.id.clone()));
                    this.saved_page = crate::inbox::SavedPage { next: next.clone(), busy: false };
                }
                this.saved = Some(Some(result.map(|(list, _)| list).map_err(Into::into)));
                this.redraw_overlays(cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    pub(crate) fn fetch_saved_ids(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(ids) = client.saved_message_ids().await else { return };
            this.update(cx, |this, cx| {
                this.saved_ids = std::rc::Rc::new(ids.into_iter().collect());
                cx.notify(); // lint-allow(global-notify): saved marks show in message menus (overlays, which only follow the app) and message rows
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    pub(crate) fn fetch_mentions(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        self.inbox = Some(None);
        cx.notify(); // lint-allow(global-notify): the mentions list shows in the inbox popover, an overlay that only follows the app
        let filters = self.prefs.mention_filters;
        let guild = self.guild_id.clone().filter(|_| filters.this_server);
        cx.spawn(async move |this, cx| {
            let result = client.mentions(filters.everyone, filters.roles, guild.as_deref(), None).await;
            this.update(cx, |this, cx| {
                // Changed meanwhile: another fetch is on its way for what's asked now.
                if this.prefs.mention_filters != filters || (filters.this_server && this.guild_id != guild) {
                    return;
                }
                this.mentions_page = crate::inbox::MentionsPage { more: result.as_ref().is_ok_and(|list| list.len() >= crate::inbox::MENTIONS_PAGE), busy: false };
                this.inbox = Some(Some(result.map_err(Into::into)));
                cx.notify(); // lint-allow(global-notify): the mentions list shows in the inbox popover, an overlay that only follows the app
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    /// Sends the GIF the way Discord does: its Tenor link, which Discord embeds.
    pub(crate) fn send_gif(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.gif_picker = None;
        if self.gif_for_post(&url, window, cx) {
            return;
        }
        let sent = url.clone();
        let handle = window.window_handle();
        let first = move |_: &mut Waffle, cx: &mut Context<Waffle>| {
            let app = cx.weak_entity();
            cx.defer(move |cx| drop(handle.update(cx, |_, window, cx| app.update(cx, |this, cx| this.send_gif(sent, window, cx)).ok())));
        };
        if self.make_thread_first(true, first, cx) {
            return self.redraw_overlays(cx);
        }
        let (Some(channel), Some(me)) = (self.compose_channel().cloned(), self.me.clone()) else { return };
        if self.composer_guard().is_some() || self.hold_for_slowmode(&channel.id, cx) {
            return self.redraw_overlays(cx);
        }
        // The draft stays as it is; only the reply it was going to be goes with the GIF, as Discord's does.
        let reply = self.replying.take();
        let ping = std::mem::replace(&mut self.reply_ping, true);
        self.send_text(channel, me, url, reply, ping, Default::default(), cx);
        self.composer.update(cx, |state, cx| state.focus(window, cx));
        self.redraw_overlays(cx);
    }

    /// Puts the GIF's link in the draft at the caret, set off by a space, and closes the picker without sending.
    pub(crate) fn insert_gif_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.gif_picker = None;
        self.composer.update(cx, |state, cx| {
            let text = state.value();
            if !text.is_empty() && !text.ends_with(' ') {
                state.insert(" ", window, cx);
            }
            state.insert(url, window, cx);
            state.focus(window, cx);
        });
        self.has_draft = true;
        self.redraw(Column::Main, cx);
        self.redraw_overlays(cx);
    }

    /// The Friends row at the top of the DM list (.ch.navrow).
    pub(crate) fn friends_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.guild_id.is_none() && self.channel.is_none() && self.requests_page.is_none();
        let pending = self.incoming_requests().count() as u32;
        let state = RowState { selected, unread: false, muted: false, strong: false };
        let row = channel_row("friends-row".into(), "friends-row".into(), state, cx)
            .h_10()
            .gap_3()
            .child(Icon::new(Glyph::Users).size(ui::ICON_XL).flex_none())
            .child(ui::line("Friends").flex_1())
            .when(pending > 0, |r| r.child(ui::Badge::count(pending)))
            .on_click(cx.listener(|this, _, _, cx| this.open_home(cx)));
        ui::icon_area("friends-row", row).into_any_element()
    }

    // The Inbox page: every recent mention, under a header like a channel's.
    pub(crate) fn render_inbox_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let chrome = crate::material::sidebar_fill(cx);
        let header = ui::row()
            .occlude()
            .h(px(crate::layout::HEADER_HEIGHT))
            .pl_4()
            .pr_3()
            .gap_2()
            .window_control_area(WindowControlArea::Drag)
            .text_size(ui::TEXT_MD)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette::strong(cx))
            .child(Icon::new(Glyph::Inbox).size(ui::ICON_XL).text_color(palette::faint(cx)))
            .child("Inbox")
            .child(ui::row().flex_1().justify_end().child(self.caption_clearance(true)));
        ui::col().min_h_0()
            .relative()
            .flex_1()
            .h_full()
            .bg(chrome)
            .text_color(palette::text(cx))
            .text_size(ui::TEXT_SM)
            // The main view's header: a hard edge, never a hairline.
            .child(ui::hard_edge(|| false, cx).child(header))
            .children(self.notice_bar(cx))
            .child(ui::SidebarInset::beside(
                ui::SidebarInset::new(cx).id("inbox-page").flex_1().min_h_0().overflow_y_scrollbar().pt_4().px_4().pb_6().child(
                    ui::row().w_full().justify_center().child(ui::col().w_full().max_w(px(INBOX_WIDTH)).gap_3().child(self.inbox_head(false, window, cx)).child(self.inbox_body(None, cx))),
                ),
                None,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_is_gone_leaves_the_history() {
        let stop = |guild: Option<&str>| Stop { guild_id: guild.map(str::to_owned), channel: None };
        let mut history = History::default();
        for guild in [None, Some("a"), Some("gone"), Some("gone")] {
            history.visit(stop(guild));
        }
        history.forget("gone");
        assert_eq!(history.step(false, stop(None)).and_then(|s| s.guild_id).as_deref(), Some("a"));
        assert_eq!(history.step(false, stop(None)).map(|s| s.guild_id), Some(None));
        assert!(!history.can_step_back());
    }

    #[test]
    fn back_and_forward_walk_visits_and_a_visit_drops_forward() {
        let mut history = History::default();
        history.visit("friends");
        history.visit("general");
        assert_eq!(history.step(false, "dm"), Some("general"));
        assert_eq!(history.step(false, "general"), Some("friends"));
        assert_eq!(history.step(false, "friends"), None);
        assert_eq!(history.step(true, "friends"), Some("general"));
        history.visit("general");
        assert_eq!(history.step(true, "rules"), None);
        assert_eq!(history.step(false, "rules"), Some("general"));
    }
}
