// The Inbox (panels.html#inbox): Unreads, the server channels with messages you haven't read, each with
// Mark read; and Mentions, filtered by visible chips. Shown in the rail's popover and on the Inbox page.
use gpui_kit::{AnyElement, ClickEvent, Context, Div, FontWeight, Window, div, prelude::*};

use crate::ui::Icon;
use crate::{
    Waffle,
    discord::Channel,
    icons::Glyph,
    palette,
    ui::{self},
};

mod reminders;
mod unreads;

pub(crate) use unreads::UnreadState;

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum InboxTab {
    Unreads,
    #[default]
    Mentions,
    // Discord's saved-for-later messages.
    Saved,
    Scheduled,
    Reminders,
}

// Discord answers with this many mentions at a time.
pub(crate) const MENTIONS_PAGE: usize = 25;

// Whether older mentions are left to load, and whether they're on their way.
#[derive(Default)]
pub(crate) struct MentionsPage {
    pub more: bool,
    pub busy: bool,
}

// The bookmarks after those loaded: asked for from `next` on, when there are any.
#[derive(Default)]
pub(crate) struct SavedPage {
    pub next: Option<String>,
    pub busy: bool,
}

/// What the Mentions tab includes, kept across restarts.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct MentionFilters {
    pub everyone: bool,
    pub roles: bool,
    pub this_server: bool,
}

impl Default for MentionFilters {
    fn default() -> Self {
        MentionFilters { everyone: true, roles: true, this_server: false }
    }
}

impl Waffle {
    /// Closes the Inbox, opens the message's channel (a server's or a DM) and scrolls to it, flashed.
    pub(crate) fn open_message(&mut self, guild_id: Option<String>, channel_id: &str, message_id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.inbox_open = false;
        let Some((guild_id, channel)) = self.place_of(guild_id.as_deref(), channel_id) else {
            self.redraw_overlays(cx);
            return self.open_unloaded(channel_id.to_owned(), Some(message_id), window, cx);
        };
        if self.channel.as_ref().is_none_or(|c| c.id != channel.id) {
            self.guild_id = guild_id;
            self.open_channel(channel, window, cx);
        } else {
            self.inbox_page = false;
        }
        self.jump_to(message_id, cx);
    }

    /// Where a channel lives: its server (or None for a DM) and the channel. Messages from REST, such as
    /// the mentions list, can come without `guild_id`, so a missing one is looked up by channel.
    pub(crate) fn place_of(&self, guild_id: Option<&str>, channel_id: &str) -> Option<(Option<String>, Channel)> {
        let in_guild = |g: &crate::discord::Guild| g.channels.iter().chain(&g.threads).find(|c| c.id == channel_id).map(|c| (Some(g.id.clone()), c.clone()));
        match guild_id {
            Some(id) => self.guilds.iter().find(|g| g.id == id).and_then(in_guild),
            None => self.guilds.iter().find_map(in_guild).or_else(|| self.dms.iter().find(|c| c.id == channel_id).map(|c| (None, c.clone()))),
        }
    }

    // A mention cleared on another device leaves the list here too.
    pub(crate) fn mention_gone(&mut self, message_id: &str) {
        if let Some(Some(Ok(list))) = &mut self.inbox {
            list.retain(|m| m.id != message_id);
        }
    }

    pub(crate) fn set_inbox_tab(&mut self, tab: InboxTab, cx: &mut Context<Self>) {
        self.inbox_tab = tab;
        if tab == InboxTab::Mentions && self.inbox.is_none() {
            self.fetch_mentions(cx);
        }
        if tab == InboxTab::Scheduled {
            self.fetch_later(cx);
        }
        if tab == InboxTab::Unreads {
            self.refresh_unreads(cx);
        }
        if tab == InboxTab::Saved && self.saved.is_none() {
            self.fetch_saved(cx);
        }
        cx.notify(); // lint-allow(global-notify): the tab draws in the Inbox popover and on its page
    }

    fn set_mention_filters(&mut self, change: impl FnOnce(&mut MentionFilters), cx: &mut Context<Self>) {
        self.update_prefs(cx, |p| change(&mut p.mention_filters));
        self.fetch_mentions(cx);
    }

    /// ⌘I / Ctrl+I: the rail's Inbox popover, opened or closed.
    pub(crate) fn toggle_inbox(&mut self, cx: &mut Context<Self>) {
        if self.inbox_open {
            self.inbox_open = false;
        } else {
            self.open_inbox(cx);
        }
        cx.notify(); // lint-allow(global-notify): the popover is an overlay, but the rail's Inbox tile also lights while it's open
    }

    /// ⌘⇧E / Ctrl+Shift+E: reads the channel at the top of Unreads, as its own Mark read does.
    pub(crate) fn mark_top_unread_read(&mut self, cx: &mut Context<Self>) {
        let Some(top) = self.unreads().into_iter().next() else { return };
        self.read_from_inbox(&top.channel.id, cx);
    }

    fn ask_mark_all_unreads(&mut self, cx: &mut Context<Self>) {
        self.confirm("Mark all as read?", "This will mark all your unmuted channels as read. Are you sure you want to continue?", "Mark As Read", |this, _, cx| this.mark_all_unreads(cx), cx);
        self.set_dialog_plain();
    }

    fn mark_all_unreads(&mut self, cx: &mut Context<Self>) {
        let channels: Vec<String> = self.unreads().into_iter().map(|u| u.channel.id).collect();
        self.mark_channels_read(&channels, cx);
        let servers: Vec<String> = self.guilds.iter().map(|g| g.id.clone()).collect();
        for guild_id in servers {
            self.ack_events(&guild_id, cx);
        }
    }

    /// The Inbox's title row (Mark all read on Unreads) over its tabs, the Unreads tab counting channels. The
    /// page has its own header, so it takes the row without the title.
    pub(crate) fn inbox_head(&self, titled: bool, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let unread = self.unread_total();
        let mark_all = (self.inbox_tab == InboxTab::Unreads).then(|| {
            ui::Button::new("inbox-mark-all").variant(ui::ButtonVariant::Ghost)
                
                .disabled(unread == 0)
                .child(Icon::new(Glyph::Checks).size(ui::ICON_MD))
                .child("Mark all read")
                .on_click(cx.listener(|this, e: &ClickEvent, _, cx| match e.modifiers().shift {
                    true => this.mark_all_unreads(cx),
                    false => this.ask_mark_all_unreads(cx),
                }))
        });
        let requests = self.incoming_requests().count() as u32;
        let requests = (requests > 0).then(|| {
            ui::Button::new("inbox-friend-requests").variant(ui::ButtonVariant::Ghost).child(Icon::new(Glyph::GroupPlus).size(ui::ICON_MD)).child(ui::Badge::count(requests)).tooltip_text("View Friend Requests").on_click(cx.listener(|this, _, _, cx| {
                this.inbox_open = false;
                this.friends_tab = crate::home::FriendsTab::Pending;
                this.open_home(cx);
            }))
        });
        let title = ui::row()
            .h_8()
            .gap_2()
            .when(titled, |t| t.child(Icon::new(Glyph::Inbox).size(ui::ICON_XL).text_color(palette::faint(cx))).child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child("Inbox")))
            .child(div().flex_1())
            .children(requests)
            .children(mark_all);
        const TABS: [InboxTab; 5] = [InboxTab::Unreads, InboxTab::Mentions, InboxTab::Saved, InboxTab::Reminders, InboxTab::Scheduled];
        let reminders = match self.reminders.count() {
            0 => "Reminders".to_owned(),
            n => format!("Reminders ({n})"),
        };
        let items = [ui::Tab::new("Unreads").count((unread > 0).then_some(unread as u32)), ui::Tab::new("Mentions"), ui::Tab::new("Bookmarks"), ui::Tab::new(reminders), ui::Tab::new("Scheduled")];
        let selected = TABS.iter().position(|t| *t == self.inbox_tab).unwrap_or(1);
        let this = cx.entity().downgrade();
        let tabs = ui::Tabs::new("inbox-tabs").variant(ui::TabsVariant::Line).tabs(&items).value(selected).on_value_change(move |i, _, cx| {
            this.update(cx, |this, cx| this.set_inbox_tab(TABS[i], cx)).ok();
        });
        ui::col().gap_1().child(title).child(tabs)
    }

    /// The open tab's list: Mentions under its filter chips (at most `limit`), or the unread channels.
    pub(crate) fn inbox_body(&self, limit: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        match self.inbox_tab {
            InboxTab::Mentions => ui::col().gap_2().child(self.mention_filters(cx)).child(self.message_cards(&self.inbox, limit, ("You're all caught up!", "Mentions of you and your roles land here."), Self::fetch_mentions, cx)).children(self.more_mentions(limit, cx)).into_any_element(),
            InboxTab::Saved => ui::col()
                .gap_2()
                .child(self.message_cards(&self.saved, None, ("Collect your favorite memories", "Right-click any message and pick Bookmark Message. Find it here, for your eyes only."), Self::fetch_saved, cx))
                .children(self.more_saved(cx))
                .into_any_element(),
            InboxTab::Scheduled => self.later_list(cx),
            InboxTab::Reminders => self.reminder_list(cx),
            InboxTab::Unreads => self.unread_list(cx),
        }
    }

    // Past the newest mentions, the page before them, asked for by a button at the end of the list.
    fn more_mentions(&self, limit: Option<usize>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Some(Ok(list))) = &self.inbox else { return None };
        if limit.is_some() || !self.mentions_page.more || list.is_empty() {
            return None;
        }
        let more = ui::Button::new("mentions-more").variant(ui::ButtonVariant::Secondary).loading(self.mentions_page.busy.then_some("Loading")).child("Load more messages").on_click(cx.listener(|this, _, _, cx| this.fetch_more_mentions(cx)));
        Some(ui::row().justify_center().pt_1().child(more).into_any_element())
    }

    fn more_saved(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.saved_page.next.as_ref()?;
        let more = ui::Button::new("saved-more").variant(ui::ButtonVariant::Secondary).loading(self.saved_page.busy.then_some("Loading")).child("Load more").on_click(cx.listener(|this, _, _, cx| this.fetch_more_saved(cx)));
        Some(ui::row().justify_center().pt_1().child(more).into_any_element())
    }

    fn fetch_more_saved(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(before)) = (self.client.clone(), self.saved_page.next.clone()) else { return };
        if std::mem::replace(&mut self.saved_page.busy, true) {
            return;
        }
        self.redraw_overlays(cx);
        cx.spawn(async move |this, cx| {
            let older = client.saved_messages(Some(&before)).await;
            this.update(cx, |this, cx| {
                // The list was fetched afresh meanwhile.
                if this.saved_page.next.as_ref() != Some(&before) {
                    return;
                }
                this.saved_page.busy = false;
                match (older, &mut this.saved) {
                    (Ok((older, next)), Some(Some(Ok(list)))) => {
                        std::rc::Rc::make_mut(&mut this.saved_ids).extend(older.iter().map(|m| m.id.clone()));
                        list.extend(older);
                        this.saved_page.next = next;
                    }
                    (Err(error), _) => this.show_failure(error, cx),
                    _ => {}
                }
                this.redraw_overlays(cx);
                this.redraw(crate::part::Column::Main, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    fn fetch_more_mentions(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(Some(Ok(list)))) = (self.client.clone(), &self.inbox) else { return };
        let Some(oldest) = list.last().map(|m| m.id.clone()).filter(|_| !self.mentions_page.busy) else { return };
        self.mentions_page.busy = true;
        self.redraw(crate::part::Column::Main, cx);
        let filters = self.prefs.mention_filters;
        let guild = self.guild_id.clone().filter(|_| filters.this_server);
        cx.spawn(async move |this, cx| {
            let older = client.mentions(filters.everyone, filters.roles, guild.as_deref(), Some(&oldest)).await;
            this.update(cx, |this, cx| {
                this.mentions_page.busy = false;
                match (older, &mut this.inbox) {
                    // A list fetched again meanwhile ends somewhere else.
                    (Ok(older), Some(Some(Ok(list)))) if list.last().is_some_and(|m| m.id == oldest) => {
                        this.mentions_page.more = older.len() >= MENTIONS_PAGE;
                        list.extend(older);
                    }
                    (Err(error), _) => this.show_failure(error, cx),
                    _ => {}
                }
                this.redraw(crate::part::Column::Main, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): a one-shot fetch that ends when the request returns, holding a WeakEntity
    }

    // Visible chips, as the design asks, instead of Discord's settings menu.
    fn mention_filters(&self, cx: &mut Context<Self>) -> Div {
        let filters = self.prefs.mention_filters;
        let everyone = ui::Toggle::new("mentions-everyone").size(ui::ToggleSize::Sm).pressed(filters.everyone).icon(Glyph::At).child("Include @everyone").on_click(cx.listener(|this, _, _, cx| this.set_mention_filters(|f| f.everyone = !f.everyone, cx)));
        let roles = ui::Toggle::new("mentions-roles").size(ui::ToggleSize::Sm).pressed(filters.roles).icon(Glyph::Users).child("Include roles").on_click(cx.listener(|this, _, _, cx| this.set_mention_filters(|f| f.roles = !f.roles, cx)));
        // Only meaningful with a server open.
        let here = self.guild_id.is_some().then(|| {
            ui::Toggle::new("mentions-here").size(ui::ToggleSize::Sm).pressed(filters.this_server).icon(Glyph::Filter).child("This server only").on_click(cx.listener(|this, _, _, cx| this.set_mention_filters(|f| f.this_server = !f.this_server, cx)))
        });
        ui::row().items_stretch().flex_wrap().gap_1().child(everyone).child(roles).children(here)
    }

}
