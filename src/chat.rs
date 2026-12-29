// The middle column: channel header, transcript and composer, ported from design/messages.html and
// design/navigation.html (channel header).
//
// GAP: hover fades (row fill, toolbar, 150ms) are instant: gpui's `.hover` styles don't transition.
use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use chrono::{DateTime, Local, NaiveDate};
use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, Corners, Div, Focusable, FontWeight, HighlightStyle, Hsla, KeyDownEvent, Pixels, SharedString, Stateful, StyledText, WeakEntity, Window,
    WindowControlArea,
    component::{
        Sizable, Size,
        input::{Input, Textarea},
        text::{InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin, TextView, markdown_ast},
    },
    ListOffset, div, img, linear_color_stop, linear_gradient, list, point, prelude::*, px,
};

pub(crate) use crate::emphasis::emphasised;
use crate::ui::Icon;
use crate::{
    EmojiTarget, Feed, Waffle, components,
    discord::{Channel, ChannelKind, Embed, Emoji, MediaKind, Message, NameEffect, NameStyle, Poll, PollAnswer, SendState, User},
    hidden::{Fold, Hidden, Run},
    icons::Glyph,
    layout::HEADER_HEIGHT,
    mascot::Mood,
    overlays::ComposerPicker,
    palette::{self, Level},
    settings::RoleStyle,
    system_message::{Sentence, notice_line},
    ui::{self, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XS, Squircle},
};

mod ansi;
mod attachments;
mod author;
mod blocks;
pub(crate) mod composer;
mod edit_box;
mod embeds;
mod excerpts;
mod emoji_popout;
mod file_chip;
pub(crate) mod feed_edge;
mod feed_width;
mod format;
mod found;
mod header;
mod history;
pub(crate) mod linked_role;
mod markdown;
mod masked_links;
mod media;
mod official;
mod parts;
mod pills;
mod pin_reads;
mod places;
mod reply;
mod roles;
mod row;
mod skim;
pub(crate) mod row_motion;
mod side_feed;
pub(crate) mod spoiler_links;
mod tables;
mod thread_line;
mod times;
mod unlinked;
mod wire;

pub(crate) use unlinked::unlinked_runs;
pub(crate) use wire::emoji_at;
pub(crate) use roles::{gradient_name, role_badge, role_dot, role_mark, role_marks};
pub(crate) use blocks::discord_breaks;
pub(crate) use tables::TableCache;
pub(crate) use times::{dated, full_stamp, relative};

pub(crate) use attachments::*;
pub(crate) use author::*;
pub(crate) use embeds::*;
pub(crate) use excerpts::excerpt;
pub(crate) use emoji_popout::EmojiPopout;
pub(crate) use format::*;
pub(crate) use history::*;
pub(crate) use markdown::*;
pub(crate) use media::*;
pub(crate) use parts::*;
pub(crate) use pin_reads::PinReads;
pub(crate) use thread_line::ThreadLines;
pub(crate) use reply::*;
pub(crate) use row::*;

// How long a jumped-to message stays marked: its fill and squiggle (the flash in `jump_to`).
pub(crate) const JUMP_FLASH: Duration = Duration::from_millis(2400);

// Messages from one author closer together than this share a header, like Discord.
const GROUP_GAP_SECS: i64 = 7 * 60;
// A lone image fits inside this; galleries and cards fill the media column.
const MAX_IMAGE: (f32, f32) = (400., 320.);
const COLUMN: f32 = 432.;
// Text sizes: a message's body, Discord's "-# " subtext, an embed's text.
pub(crate) const BODY_TEXT: f32 = 16.;
const SUBTEXT: f32 = 14.;
const EMBED_TEXT: f32 = 14.;
const GALLERY_GAP: f32 = 4.;
// A Components V2 gallery's lone item spans its container, up to this tall.
const GALLERY_MAX_H: f32 = 360.;

pub(crate) const AVATAR: f32 = 40.;
// The avatar column plus the gap to the content column: where replies and continuations line up.
pub(crate) const CONTENT_INSET: f32 = AVATAR + GUTTER;
// The unread bar's room at the feed's top: 8 above it, its 36, 8 below.
const UNREAD_BAR_SPACE: f32 = 52.;
// A reply preview's line, above the message it answers.
const REPLY_HEIGHT: f32 = 20.;
// A forwarded copy's card, as the design's `.fwd`.
const FORWARD_WIDTH: f32 = 520.;

// The floating stream player's width; its height keeps 16:9.

impl Waffle {
    pub fn render_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The header and side panel sit on the chrome (the sidebar's fill, or the window's backdrop); the feed is a frame on it.
        let (main, page) = (ui::col().min_h_0().relative().flex_1().h_full().bg(crate::material::sidebar_fill(cx)), crate::material::frame(cx));
        let Some(channel) = self.channel.clone() else {
            if let Some(unreachable) = self.outage_page(cx) {
                return main.bg(page).child(unreachable).child(crate::layout::title_drag_band());
            }
            if self.guild().is_some() {
                let words = "You find yourself in a strange place. You don't have access to any text channels, or there are none in this server.";
                return main.bg(page).child(empty_state("no-channels", crate::illustration::Illustration::SearchEmpty, "No Text Channels", words, cx)).child(crate::layout::title_drag_band());
            }
            return main.bg(page).child(empty_state("idle", Mood::Idle, "No channel open", "Pick a server on the left, then a channel to start reading.", cx)).child(crate::layout::title_drag_band());
        };
        let header = self.channel_header(&channel, window, cx);
        if let Some(gate) = self.age_gate_for(&channel) {
            return main.child(header).child(ui::SidebarInset::new(cx).child(self.render_age_gate(gate, &channel, cx)));
        }
        // A busy channel's catch-up, docked over the composer, takes the unread bar's place (catch_up.rs).
        let unread_bar = self.skim(cx).is_none().then(|| self.unread_bar(&channel.id, cx)).flatten();
        // The feed starts below the unread bar, so it never covers the first rows: opened on its first unread,
        // the NEW line sits just under the bar.
        let top = if unread_bar.is_some() { UNREAD_BAR_SPACE } else { 0. };
        let body = match self.feeds.get(&channel.id) {
            Some(Feed { loaded: true, messages, .. }) if messages.is_empty() && self.channel_facts(&channel).no_history => ui::col().size_full().justify_end().pb(feed_edge::feed_foot(self.composer_space())).child(history_locked(&channel.name, cx)).into_any_element(),
            Some(Feed { loaded: true, messages, .. }) if messages.is_empty() => match self.row_context(messages, Some(&channel), false, COLUMN, cx).history_header(cx) {
                // Nothing said yet: the header rests at the foot of the feed, where the first message will land.
                Some(start) => ui::col().size_full().justify_end().pt(px(top)).pb(feed_edge::feed_foot(self.composer_space())).child(start).into_any_element(),
                None => empty_state("empty", Mood::Happy, "No messages yet", "Be the first to say something.", cx),
            },
            Some(Feed { loaded: true, .. }) => self.render_messages(top, cx).into_any_element(),
            Some(Feed { error: Some(error), .. }) => self.feed_failed(&channel.id, error.clone(), cx),
            _ => skeleton(cx),
        };
        let gate = self.composer_gate(&channel, window, cx);
        let composer = match gate.or_else(|| self.follow_blocker(&channel, cx)) {
            Some(blocker) => blocker,
            None => self.render_composer(window, cx).into_any_element(),
        };
        // The feed and composer are the frame on the chrome (ui::SidebarInset), down to the window's foot.
        let chat = ui::SidebarInset::new(cx)
            .key_context("Chat")
            .children(crate::wallpaper::backdrop(self.prefs.chat_wallpaper, cx))
            .on_action(cx.listener(Self::focus_search))
            // The feed runs under a glass composer, or stops above a solid one (feed_edge.rs).
            .children(self.dm_safety_alert(&channel, cx))
            .child(self.feed_under_composer(body).children(unread_bar).child(composer));
        // The header spans the feed and the side panel; the panel sits under it, with no header of its own.
        let (panel, drop_zone) = (self.slid_panel(window, cx), self.drop_zone(&channel, cx));
        main.child(header).child(ui::SidebarInset::beside_sliding(chat.children(drop_zone), panel, self.panel_beside(window, cx)))
    }

    // The bar over the feed while unread messages wait: jump to the first, or mark the channel read.
    fn unread_bar(&self, channel_id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let read = self.unread_marker?;
        // Gone once the channel is read (a jump, Mark as read, or Discord's ack from another client).
        if !self.unread(channel_id) {
            return None;
        }
        let (count, estimated, first) = fresh(self.feeds.get(channel_id)?, read, self.my_id());
        let first = first?;
        let label = unread_label(count, estimated, &first.timestamp);
        let tint = ui::mix(palette::surface(Level::Page, cx), palette::accent(), 0.16);
        let press = palette::accent().opacity(0.14);
        // lint-allow(custom-button): ui::Button has no scope that washes the accent over a tinted bar
        let button = move |id: &'static str| ui::row().id(id).h_7().px_2().gap_1p5().squircle(RADIUS_XS).cursor_pointer().hover(move |s| s.bg(press));
        // With older unread messages still to load, the first one is found from where you stopped.
        let first_id = if estimated && read > 0 { read.to_string() } else { first.id.clone() };
        let channel_id = channel_id.to_owned();
        Some(
            // lint-allow(custom-badge, custom-mark): ui::Alert::new is inline, not floating over a list; ui::Popover::bar docks at the foot, this one hangs from the feed's top
            ui::row()
                .id("unread-bar")
                // Floats over the feed: the messages under it must not take its hover or clicks.
                .occlude()
                .absolute()
                .top_2()
                .left_2()
                .right_2()
                .min_h_9()
                .pl_3()
                .pr_1()
                .gap_2()
                .squircle(RADIUS_SM)
                .bg(tint)
                .text_size(ui::TEXT_SM)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette::accent_ink(cx))
                .child(
                    button("unread-jump")
                        .flex_1()
                        .min_w_0()
                        // lint-allow(raw-margin): optical, pulls the jump button's wash to the bar's edge past its pl_3
                        .ml_neg_2()
                        .child(Icon::new(Glyph::ArrowUp).size(ui::ICON_MD))
                        .child(ui::line(label))
                        // Discord's body only jumps to the first unread; reading it there is what marks it read.
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to(first_id.clone(), cx))),
                )
                // Read now; the NEW line stays until the channel is left or you post, as Discord's does.
                .child(button("unread-read").child("Mark As Read").child(Icon::new(Glyph::Checkmark).size(ui::ICON_MD)).on_click(cx.listener(move |this, _, _, cx| {
                    this.mark_channel_read(&channel_id, cx);
                    // lint-allow(global-notify): reading a channel clears its unread bar here and its dot in the nav column
                    cx.notify();
                })))
                .into_any_element(),
        )
    }

    /// `top`: how far a header floating over the feed reaches down; the first message rests below it.
    pub(crate) fn render_messages(&self, top: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(channel) = &self.channel else { return div().into_any_element() };
        let Some(feed) = self.feeds.get(&channel.id) else { return div().into_any_element() };
        // A pointer copy: the feed is copy-on-write, so this frame shares it rather than cloning every message.
        let messages = feed.messages.clone();
        let ctx = self.row_context(&messages, Some(channel), feed.has_more, feed_width::content_width(&self.list), cx);
        // What the dog on the unread line carries.
        let unread = self.unread_marker.map(|read| fresh(feed, read, self.my_id())).map(|(count, estimated, _)| unread_badge(count, estimated)).unwrap_or_default();
        let folds = self.folds(&messages, cx);
        self.refold(&channel.id, &messages, &folds);
        let (arrivals, older_failed) = (self.arrivals.clone(), feed.older_failed);
        let newer_failed = feed.newer_failed && feed.has_newer;
        let messages = list(self.list.clone(), move |ix, window, cx| crate::perf::timed("message rows built", || {
            // Near the oldest loaded message, the next page loads; `load_older` keeps it to one at a time.
            if ix < PREFETCH_ROWS && ctx.has_more {
                let this = ctx.this.clone();
                cx.defer(move |cx| {
                    this.update(cx, |this, cx| this.load_older(cx)).ok();
                });
            }
            let Some(message) = messages.get(ix) else { return div().into_any_element() };
            let previous = ix.checked_sub(1).map(|i| &messages[i]);
            let new_day = day(&message.timestamp) != previous.and_then(|p| day(&p.timestamp));
            // A skimmed feed's kept message always shows who wrote it, under its reason.
            let starts_group = new_day || ctx.skim_reasons.contains_key(&message.id) || message.reply.is_some() || message.reply_deleted || previous.is_none_or(|p| crate::system_message::is_notice(p) || !continues(p, message));
            let row = match crate::hidden::run_at(&folds, ix) {
                None => feed_row(&messages, ix, starts_group, &ctx, cx),
                Some(run) => folded_row(&messages, ix, run, starts_group, &ctx, cx),
            };
            // One accent line above the first message after your read position.
            let first_unread = ctx.unread_marker.is_some_and(|read| crate::order(&message.id) > read && previous.is_none_or(|p| crate::order(&p.id) <= read));
            let start = (ix == 0).then(|| ctx.history_header(cx)).flatten();
            // While older history loads, placeholders above the oldest message the reader can scroll into.
            let loading = (ix == 0 && ctx.has_more).then(|| history_top(older_failed, &message.channel_id, &ctx, cx));
            let foot = history_foot(newer_failed && ix + 1 == messages.len(), &message.channel_id, &ctx, cx);
            let row = match new_day || first_unread || start.is_some() || loading.is_some() || foot.is_some() {
                false => row,
                true => ui::col()
                    .w_full()
                    .children(loading)
                    .children(start)
                    .when(new_day, |d| d.child(day_divider(&message.timestamp, cx)))
                    .when(first_unread, |d| d.child(unread_line(unread.clone(), if starts_group { crate::chat::row::group_gap(&ctx) } else { 0. })))
                    .child(row)
                    .children(foot)
                    .into_any_element(),
            };
            row_motion::animate(row, message, &arrivals, &ctx.this, window, cx)
        }))
        .scroll_fade(ui::SCROLL_FADE)
        .size_full()
        .pt(px(top + 12.))
        // Clear of the typing line and the fade at the feed's foot, so the last message rests above both.
        .pb(feed_edge::feed_foot(self.composer_space()));
        div()
            .id("feed")
            .track_focus(&self.feed_focus)
            .on_key_down(cx.listener(Self::on_feed_key))
            .relative()
            .size_full()
            .child(messages)
            .child(feed_width::watch(&self.list, cx.weak_entity()))
            .child(feed_edge::scrollbar(&self.list, self.composer_space()))
            .into_any_element()
    }

    // One surface at the bottom of the chat: bars it gains (reply, attachments) stack inside it above
    // the text, one hairline apart, and popovers rise from its top edge.
    // What every message row reads besides the message: names, colours, who's mentioned, hover and edit
    // state. `column` caps media width: the feed's column, or a narrower panel's.
    /// A row context for messages from any server (the Inbox): channel and role names from all of them.
    pub(crate) fn row_context_everywhere(&self, messages: &[Message], column: f32, cx: &mut Context<Self>) -> Rc<RowContext> {
        let mut ctx = self.row_context(messages, None, false, column, cx);
        if let Some(ctx) = Rc::get_mut(&mut ctx) {
            ctx.prose = Rc::default();
            for guild in &self.guilds {
                Rc::make_mut(&mut ctx.channel_names).extend(guild.channels.iter().map(|c| (c.id.clone(), c.name.clone())));
                Rc::make_mut(&mut ctx.role_names).extend(guild.roles.iter().map(|r| (r.id.clone(), r.name.clone())));
                Rc::make_mut(&mut ctx.names).extend(self.members.read(cx).by_guild.get(&guild.id).into_iter().flat_map(|m| m.values()).map(|u| (u.id.clone(), u.name.clone())));
            }
        }
        ctx
    }

    pub(crate) fn row_context(&self, messages: &[Message], channel: Option<&Channel>, has_more: bool, column: f32, cx: &mut Context<Self>) -> Rc<RowContext> {
        let tables = self.feed_tables(messages, cx);
        Rc::new(RowContext {
            activity_cards: Rc::new(self.chat_cards(messages, cx)),
            me: self.me.clone(),
            uploads: self.uploads.clone(),
            went: crate::cloud::note::notes(self.cloud(), messages),
            refusals: self.desk.refusals.clone(),
            gif_links: self.desk.favorites.gif_links.clone(),
            previews: self.file_previews.clone(),
            embeds: self.account_settings.render_embeds,
            reactions: self.account_settings.render_reactions,
            compact: self.account_settings.message_display_compact,
            compact_avatars: self.prefs.compact_avatars,
            font_size: f32::from(self.prefs.chat_font_size),
            group_spacing: f32::from(self.prefs.group_spacing(self.account_settings.message_display_compact)),
            role_style: self.prefs.role_style,
            underline_links: self.prefs.underline_links,
            name_styles: self.prefs.display_name_styles,
            official: self.official_look(channel, cx),
            media: MediaPrefs { guard: self.sensitive_guard(channel), ..self.media_prefs() },
            names: tables.names,
            // In a server Discord keeps the role colour and draws only the style's font.
            style_ground: self.guild_id.is_none().then(|| palette::surface(palette::Level::Page, cx)),
            colors: tables.colors,
            thread_faces: tables.thread_faces,
            thread_lines: tables.thread_lines,
            games: tables.games,
            held_bar: self.held_bar(),
            author_marks: tables.author_marks,
            original_poster: channel.and_then(|c| self.original_poster(c)),
            post_bar: channel.and_then(|c| self.post_bar(c)),
            mentions_me: tables.mentions_me,
            hidden_replies: tables.hidden_replies,
            channel_names: tables.channel_names,
            channel_marks: tables.channel_marks,
            sounds: tables.sounds,
            prose: tables.prose,
            role_names: tables.role_names,
            role_inks: tables.role_inks,
            mention_fill: palette::accent_soft(cx),
            mention_hover: palette::accent().opacity(0.26),
            mention_ink: palette::accent_ink(cx),
            flash: self.flash.clone(),
            editing: channel.and_then(|_| self.edit_view()),
            message_limit: crate::discord::message_limit(self.my_account.premium_type),
            replying: self.replying.as_ref().map(|m| m.id.clone()),
            hovered: self.hovered_message.clone(),
            hovered_tile: self.hovered_tile.clone(),
            alt_popout: self.alt_popout.clone(),
            image_descriptions: self.prefs.show_image_descriptions,
            focused: self.focused_message.clone(),
            copied: self.copied.clone(),
            revealed: self.revealed.clone(),
            text_files: self.text_files.clone(),
            link_previews: self.link_previews.clone(),
            joined: tables.joined,
            followed_events: tables.followed_events,
            unread_marker: self.unread_marker,
            skim_reasons: Rc::new(self.skim(cx).filter(|_| channel.is_some()).map(|s| s.kept.iter().filter_map(|(ix, r)| messages.get(*ix).map(|m| (m.id.clone(), *r))).collect()).unwrap_or_default()),
            this: cx.weak_entity(),
            has_more,
            guild_id: self.guild_id.clone(),
            channel_id: channel.map(|c| c.id.clone()),
            channel_name: channel.map(|c| c.name.clone()),
            history_start: channel.and_then(|c| self.history_start(c, has_more, cx)),
            column,
            quick_reactions: self.prefs.frequent_usable_emojis(3, &["💯", "😆", "💖"], self.emoji_usable_here()),
            shift: self.shift_held,
            manage_messages: channel.is_some_and(|c| self.can_in(&c.id, crate::discord::perm::MANAGE_MESSAGES)),
            facts: channel.map(|c| self.channel_facts(c)).unwrap_or_default(),
            saved_ids: self.saved_ids.clone(),
            poll_picks: self.poll_picks.clone(),
            poll_peek: self.poll_peek.clone(),
            components: self.component_view(messages, cx),
            announce: self.newsroom(channel),
            notices: self.notice_facts(messages, channel),
        })
    }
}

impl RowContext {
    // What stands over a channel's first message: its start, or why its history isn't there.
    pub(crate) fn history_header(&self, cx: &App) -> Option<AnyElement> {
        if self.facts.no_history
            && let Some(channel) = &self.channel_name
        {
            return Some(history_locked(channel, cx));
        }
        self.history_start.as_ref().map(|s| crate::dm_start::channel_start::history_start_header(s, self, cx))
    }

    // The name this server shows for someone: their nickname once the member is known.
    pub(crate) fn name_of(&self, user: &User) -> String {
        self.names.get(&user.id).cloned().unwrap_or_else(|| crate::streamer_mode::display_name(&user.name, &user.username).into_owned())
    }

    // A person, role or channel this row context knows by id.
    pub(crate) fn name_for_id(&self, id: &str) -> Option<String> {
        self.names.get(id).or_else(|| self.role_names.get(id)).or_else(|| self.channel_names.get(id)).cloned()
    }

    pub(crate) fn column(&self) -> f32 {
        self.column
    }

    pub(crate) fn this(&self) -> WeakEntity<Waffle> {
        self.this.clone()
    }

    // A name's line box at the chat's text size: 22px at 16, Discord's 1.375.
    fn name_line(&self) -> f32 {
        (self.font_size * 1.375).round()
    }

    // The body's first line box (the row's 1.45 line height), which the time beside it centres in.
    pub(crate) fn body_line(&self) -> f32 {
        (self.font_size * 1.45).round()
    }

    pub(crate) fn role_marks(&self, user_id: &str) -> (Option<Hsla>, Option<Hsla>) {
        role_marks(self.role_style, self.colors.get(user_id).copied())
    }
}

pub(crate) struct RowContext {
    author_marks: Rc<HashMap<String, AuthorMarks>>,
    // In a forum post, who posted it, and the toolbar under what they posted.
    original_poster: Option<String>,
    pub(crate) post_bar: Option<crate::forum::post_bar::PostBar>,
    pub(crate) thread_faces: Rc<HashMap<String, Vec<ui::Entry>>>,
    thread_lines: Rc<HashMap<String, Option<thread_line::Said>>>,
    // The games messages were sent from, by app.
    games: Rc<HashMap<String, String>>,
    // The message whose hover bar stays while its picker or More menu is open.
    held_bar: Option<String>,
    pub(crate) me: Option<User>,
    // Files going out with pending messages, by nonce, and their tile pictures.
    uploads: HashMap<String, crate::UploadJob>,
    went: crate::cloud::note::Notes,
    gif_links: std::rc::Rc<std::collections::HashSet<String>>, // lint-allow(unbounded-growth): shared with the favorites, not grown here
    refusals: HashMap<String, crate::sending::refusals::Refusal>, // lint-allow(unbounded-growth): a snapshot cloned per frame, one entry per failed message
    previews: HashMap<std::path::PathBuf, Option<std::sync::Arc<gpui_kit::RenderImage>>>, // lint-allow(unbounded-growth): a snapshot cloned per frame, one entry per pending upload
    // Settings › Chat: Discord's render_embeds and render_reactions.
    embeds: bool,
    reactions: bool,
    // Accessibility and Chat settings: Discord's message display, text size, group spacing, role colours,
    // link underlines, display-name styles and image descriptions.
    compact: bool,
    compact_avatars: bool,
    font_size: f32,
    group_spacing: f32,
    role_style: RoleStyle,
    underline_links: bool,
    name_styles: bool,
    official: Option<official::Look>,
    pub(crate) media: MediaPrefs,
    names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of the visible messages' authors and the server's members
    // The chat's surface, for drawing authors' display-name styles on; None in a server.
    style_ground: Option<Hsla>,
    colors: Rc<HashMap<String, Hsla>>,
    mentions_me: Rc<std::collections::HashSet<String>>,
    // Replied-to messages by someone blocked or ignored, by id: the reply bar doesn't quote them.
    hidden_replies: Rc<HashMap<String, Hidden>>,
    pub(crate) channel_names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of this server's channels
    channel_marks: std::sync::Arc<HashMap<String, wire::ChannelMark>>,
    sounds: std::sync::Arc<HashMap<String, crate::discord::SoundboardSound>>,
    prose: Rc<markdown::ProseCache>,
    role_names: Rc<HashMap<String, String>>, // lint-allow(unbounded-growth): a snapshot of this server's roles
    // A role mention wears its role's colour, as Discord's; roles without one keep the mention badge.
    role_inks: std::sync::Arc<HashMap<String, Hsla>>,
    mention_fill: Hsla,
    mention_hover: Hsla,
    mention_ink: Hsla,
    flash: Option<String>,
    // The message being edited in place, and the most a message may hold.
    editing: Option<crate::composer::edit_box::EditView>,
    message_limit: usize,
    // The message the composer replies to.
    replying: Option<String>,
    hovered: Option<String>,
    // The attachment tile under the pointer, and the picture whose ALT popout is open.
    hovered_tile: Option<String>,
    alt_popout: Option<String>,
    // Settings › Chat › Show image descriptions.
    image_descriptions: bool,
    focused: Option<String>,
    copied: Option<String>,
    revealed: Rc<std::cell::RefCell<std::collections::HashSet<String>>>,
    text_files: Rc<std::cell::RefCell<crate::text_file::TextFiles>>,
    link_previews: crate::link_preview::Previews,
    // Servers you're in, so an invite to one reads "Joined".
    joined: Rc<std::collections::HashSet<String>>,
    followed_events: Rc<std::collections::HashSet<String>>,
    unread_marker: Option<u64>,
    // Why a busy channel's catch-up kept each message open, by id (catch_up.rs).
    pub(crate) skim_reasons: Rc<HashMap<String, crate::catch_up::Reason>>,
    this: WeakEntity<Waffle>,
    // What each activity a message posts is doing now, for its live card.
    activity_cards: Rc<crate::activities::ChatCards>,
    has_more: bool,
    guild_id: Option<String>,
    channel_id: Option<String>,
    channel_name: Option<String>,
    history_start: Option<crate::dm_start::channel_start::HistoryStart>,
    // The toolbar's three quick reactions: most used, padded with 💯 😆 💖.
    quick_reactions: Vec<Emoji>,
    shift: bool,
    manage_messages: bool,
    // What the channel lets you do to a message, for the Shift toolbar (`mine` set per message).
    facts: crate::message_menu::Facts,
    saved_ids: std::rc::Rc<std::collections::HashSet<String>>,
    // The widest media may run.
    column: f32,
    poll_picks: HashMap<String, Vec<u32>>,
    poll_peek: std::collections::HashSet<String>,
    pub(crate) components: crate::components::ComponentView,
    announce: crate::announcements::Newsroom,
    pub(crate) notices: crate::system_message::Facts,
}

// More than a few rows below the viewport: the feed is scrolled away from its newest message.
pub(crate) fn away_from_present(visible_end: usize, count: usize) -> bool {
    visible_end + 4 < count
}

#[cfg(test)]
mod tests {
    #[test]
    fn media_settings_split_uploads_from_link_media() {
        use crate::discord::{File, Media, MediaKind, Message};
        let media = |url: &str| Media { url: url.into(), width: 1., height: 1., kind: MediaKind::Image, ..Default::default() };
        let message = Message { media: vec![media("a.png"), media("b.png"), media("link.png")], media_files: vec![File { name: "a.png".into(), url: "a.png".into(), size: 1, ..Default::default() }, File { name: "b.png".into(), url: "b.png".into(), size: 1, ..Default::default() }], ..Default::default() };
        let mut prefs = super::MediaPrefs { attachments: true, links: true, gifs: true, emoji: true, stickers: crate::stickers::StickerMotion::Always, spoilers: crate::settings::Spoilers::OnClick, guard: Default::default() };
        assert_eq!(super::inline_media(&message, &prefs), [0, 1, 2]);
        prefs.attachments = false;
        assert_eq!(super::inline_media(&message, &prefs), [2]);
        prefs = super::MediaPrefs { attachments: true, links: false, ..prefs };
        assert_eq!(super::inline_media(&message, &prefs), [0, 1]);
        assert!(super::is_gif("https://cdn.discordapp.com/attachments/1/2/Dance.GIF?ex=a") && !super::is_gif("https://x/gif.png?f=.gif"));
    }

    #[test]
    fn unread_bar_says_how_many_since_when() {
        let now = chrono::Utc::now().to_rfc3339();
        assert!(super::unread_label(1, false, &now).starts_with("1 new message since "));
        assert!(super::unread_label(21, false, &now).starts_with("21 new messages since "));
        assert!(super::unread_label(50, true, &now).starts_with("50+ new messages since "));
        assert!(!super::unread_label(2, false, &now).contains(" on "), "today needs no date");
        let lastweek = (chrono::Utc::now() - chrono::Duration::days(7)).to_rfc3339();
        assert!(super::unread_label(2, false, &lastweek).contains(" on "), "another day adds it");
    }

    #[test]
    fn name_styles_colour_per_letter_and_stay_readable() {
        use crate::discord::{NameEffect, NameStyle};
        let (dark, light): (gpui_kit::Hsla, gpui_kit::Hsla) = (crate::palette::data_color(0x1E1F22), crate::palette::data_color(0xFFFFFF));
        let inks = |name: &str, effect, colors: Vec<u32>, ground| super::name_runs(name, &NameStyle { font: 11, effect, colors }, ground).into_iter().map(|(r, h)| (r, h.color.unwrap())).collect::<Vec<_>>();
        let gummy = inks("a bé", NameEffect::Gummy, vec![0xFF0000, 0x0000FF], dark);
        assert_eq!(gummy.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>(), [0..1, 1..2, 2..3, 3..5], "one run per character, by byte");
        assert_eq!(gummy[0].1, gummy[3].1, "letters alternate colours, spaces skipped");
        assert_ne!(gummy[0].1, gummy[2].1);
        let gradient = inks("Wren", NameEffect::Gradient, vec![0x2AAEA6, 0xFFC490], dark);
        assert_ne!(gradient[0].1, gradient[3].1, "the ends differ");
        for (_, ink) in inks("Wren", NameEffect::Solid, vec![0xFFFF00], light) {
            assert!(crate::palette::contrast(ink, light) >= 3., "yellow darkened on white");
        }
        assert!(inks("Wren", NameEffect::Solid, vec![], dark).is_empty(), "solid without colours keeps the theme's");
        assert_eq!(inks("Wren", NameEffect::Neon, vec![], dark).len(), 4, "other effects fall back to Discord's defaults");
    }

    #[test]
    fn inlines_custom_emoji_only() {
        let out = inline_emoji("hi <a:aWonUwu:1328465377218269257> <@1> <:x:2> <unclosed");
        assert!(out.starts_with(r#"hi <img src="https://cdn.discordapp.com/emojis/1328465377218269257.gif?size=48""#), "{out}");
        assert!(out.contains(" <@1> "), "{out}");
        assert!(out.contains("emojis/2.webp"), "{out}");
        assert!(out.ends_with(" <unclosed"), "{out}");
    }

    use super::*;

    #[test]
    fn away_from_present_needs_rows_below() {
        assert!(!away_from_present(0, 0));
        assert!(!away_from_present(10, 12));
        assert!(away_from_present(10, 20));
    }

    #[test]
    fn bare_media_links_are_hidden() {
        let gif = crate::discord::Media { url: "https://t/x.mp4".into(), width: 1., height: 1., kind: crate::discord::MediaKind::Image, ..Default::default() };
        let msg = |content: &str, media: bool| Message { content: content.into(), media: if media { vec![gif.clone()] } else { vec![] }, ..Default::default() };
        assert!(only_media_link(&msg("https://klipy.com/gifs/x", true)));
        assert!(!only_media_link(&msg("look https://klipy.com/gifs/x", true)));
        assert!(!only_media_link(&msg("https://example.com", false)));
    }

    #[test]
    fn jumbo_emoji_detection() {
        let dance = emoji_image("a:dance:2", true, 22.).unwrap();
        assert!(dance.contains("/emojis/2.gif") && dance.contains(r#"alt=":dance:""#) && dance.contains(r#"width="22""#));
        assert!(emoji_image(":blob:1", true, 22.).unwrap().contains("/emojis/1.webp"));
        assert!(emoji_image("a:dance:2", false, 22.).unwrap().contains("/emojis/2.webp"));
        assert_eq!(emoji_image(":bad:x1", true, 22.), None);
        let jumbo = |t: &str| jumbo_parts(t).map(|p| p.len());
        assert_eq!(jumbo("🧇 🍯<:blob:1>"), Some(3));
        assert_eq!(jumbo("👨‍👩‍👧"), Some(1));
        assert_eq!(jumbo("hi 🧇"), None);
        assert_eq!(jumbo("<@5> 🧇"), None);
        assert_eq!(jumbo(&"🧇".repeat(30)), Some(30));
        assert_eq!(jumbo(&"🧇".repeat(31)), None);
    }

    #[test]
    fn reply_quotes_are_plain() {
        assert_eq!(plain("the **new** [@Wren](waffle://user/1) `list`\nok"), "the new @Wren list ok");
        assert_eq!(plain(r"bob\]\*x snake_case"), "bob]*x snake_case");
        assert_eq!(plain("Tag it.\n\n## Before you *post*\n> read\n-# or not #1"), "Tag it. Before you post read or not #1");
        assert_eq!(plain("```\n# kept\n```"), " # kept ");
        let hidden = plain("so ||the ending|| ok || or");
        assert!(!hidden.contains("ending") && hidden.starts_with("so ██") && hidden.ends_with(" ok || or"), "{hidden}");
    }

    #[test]
    fn embed_fields_share_rows_three_across_or_two_beside_a_thumbnail() {
        let f = |inline: bool| (String::new(), String::new(), inline);
        let fields = [f(true), f(true), f(true), f(true), f(false), f(true)];
        assert_eq!(field_rows(&fields, false), vec![vec![0, 1, 2], vec![3], vec![4], vec![5]]);
        assert_eq!(field_rows(&fields, true), vec![vec![0, 1], vec![2, 3], vec![4], vec![5]]);
        assert!(field_rows(&[], false).is_empty());
    }

    #[test]
    fn long_embed_descriptions_fold() {
        assert!(!long_description("short"));
        assert!(!long_description(&"line\n".repeat(12)));
        assert!(long_description(&"line\n".repeat(13)));
        assert!(long_description(&"x".repeat(70 * 12 + 1)));
    }

    #[test]
    fn spoilers_cover_until_revealed() {
        let shut = |text: &str| hide_spoilers(text, &mut |n| (format!("x/{n}"), false));
        let open = |text: &str| hide_spoilers(text, &mut |n| (format!("x/{n}"), true));
        assert_eq!(shut("a ||bc|| d ||e||"), "a [bc](x/0) d [e](x/1)", "each its own cover");
        assert_eq!(open("a ||bc|| d"), "a [bc](x/0) d");
        assert_eq!(shut("||**a**\n[b](https://c.d)||"), "[a](x/0)\n[b](x/0)", "a cover per line");
        assert_eq!(open("||a\nb||"), "a\nb");
        assert_eq!(shut("a || b"), "a || b");
        assert_eq!(shut("`a || b || c`"), "`a || b || c`", "an operator in code");
        assert_eq!(shut("||`x`||"), "[x](x/0)", "code in a spoiler");
    }

    #[test]
    fn subtext_lines_split_out_in_order() {
        assert_eq!(split_subtext("hi\n-# small\n-# **two**\nafter"), [(false, "hi".into()), (true, "small\n**two**".into()), (false, "after".into())]);
        assert_eq!(split_subtext("-# only"), [(true, "only".to_owned())]);
        assert_eq!(split_subtext("```\n-# code\n```"), [(false, "```\n-# code\n```".to_owned())]);
        assert_eq!(split_subtext("-#tight\n -# indented"), [(false, "-#tight\n -# indented".to_owned())]);
    }

    #[test]
    fn line_breaks_and_indents_survive_markdown() {
        let nb = '\u{a0}';
        assert_eq!(discord_breaks("CPU\n   Cooler\n   Board"), format!("CPU  \n{nb}{nb}{nb}Cooler  \n{nb}{nb}{nb}Board"));
        assert_eq!(discord_breaks("a\n\nb"), "a\n\nb", "a blank line stays a paragraph break");
        assert_eq!(discord_breaks("x\n```\n  code\nmore\n```\ny"), "x\n```\n  code\nmore\n```\ny", "fenced code is left alone");
        assert_eq!(discord_breaks("one line"), "one line");
    }

    #[test]
    fn sizes_read_like_discord() {
        assert_eq!(format_size(512), "512 bytes");
        assert_eq!(format_size(2048), "2.00 KB");
        assert_eq!(format_size(3 * 1024 * 1024), "3.00 MB");
        assert_eq!(format_size(2_400_000_000), "2.24 GB");
    }

    #[test]
    fn galleries_fill_the_column_with_four_round_corners() {
        for count in 2..=12 {
            let (height, tiles) = gallery_layout(count);
            assert_eq!(tiles.len(), count.min(10), "{count} items");
            for t in &tiles {
                assert!(t.x >= 0. && t.y >= 0. && t.x + t.w <= COLUMN + 0.01 && t.y + t.h <= height + 0.01, "{count}: {t:?} spills");
            }
            // Tiles and their gaps cover the column: nothing overlaps, nothing is left empty but the gaps.
            let area: f32 = tiles.iter().map(|t| t.w * t.h).sum();
            assert!(area < COLUMN * height && area > COLUMN * height * 0.9, "{count}: area {area}");
            let round = tiles.iter().map(|t| gallery_corners(*t, COLUMN, height, RADIUS_LG)).flat_map(|c| [c.top_left, c.top_right, c.bottom_left, c.bottom_right]).filter(|r| *r == px(RADIUS_LG)).count();
            assert_eq!(round, 4, "{count} items");
        }
    }

    #[test]
    fn typing_reads_like_the_design() {
        let text = |names: &[&str]| typing_parts(names).into_iter().map(|(t, _)| t).collect::<String>();
        assert_eq!(text(&["Mira"]), "Mira is typing…");
        assert_eq!(text(&["Mira", "Theo"]), "Mira and Theo are typing…");
        assert_eq!(text(&["Mira", "Theo", "Ana"]), "Mira, Theo and Ana are typing…");
        assert_eq!(text(&["a", "b", "c", "d"]), "Several people are typing…");
        assert!(typing_parts(&["Mira"])[0].1);
    }

    #[test]
    fn stamps_read_like_discords_header() {
        let now = Local::now();
        assert_eq!(format_stamp(&now.to_rfc3339()), clock(&now.to_rfc3339()));
        assert!(format_stamp(&(now - chrono::TimeDelta::days(1)).to_rfc3339()).starts_with("Yesterday at "));
        let at = |y, m, d| chrono::TimeZone::with_ymd_and_hms(&chrono::Local, y, m, d, 22, 28, 0).single().expect("a plain evening exists in every zone");
        let today = at(2026, 12, 4).date_naive();
        assert_eq!(format::stamp_on(at(2026, 12, 2), today), format!("Dec 2 at {}", at(2026, 12, 2).format(format::time_format(false))));
        assert_eq!(format::stamp_on(at(2025, 12, 30), today), format!("Dec 30, 2025 at {}", at(2025, 12, 30).format(format::time_format(false))));
        assert!(!gutter_clock(&now.to_rfc3339()).contains('M'));
    }

    #[test]
    fn result_pictures_keep_their_shape() {
        use super::fit_frame;
        let max = (280., 220.);
        // A 3:2 photo fits the width; a square fits the height; neither is cropped.
        assert_eq!(fit_frame((1200., 800.), max), (280., 280. / 1.5));
        assert_eq!(fit_frame((800., 800.), max), (220., 220.));
        // Small pictures aren't blown up.
        assert_eq!(fit_frame((100., 50.), max), (100., 50.));
        // A long screenshot is held at 1:2.5 and cropped; an unknown size is a square.
        assert_eq!(fit_frame((400., 4000.), max), (88., 220.));
        assert_eq!(fit_frame((0., 0.), max), (220., 220.));
    }
    #[test]
    fn discord_underline_and_quote_rest() {
        assert_eq!(discord_underline("a __b__ `__c__` ____ __d"), "a <u>b</u> `__c__` ____ __d");
        let address = "https://a.io/pkg/__init__.py";
        assert_eq!(discord_underline(address), address);
        assert_eq!(discord_underline("[__a__](https://a.io/__b__)"), "[<u>a</u>](https://a.io/__b__)");
        assert_eq!(discord_quote_rest("hi\n>>> one\ntwo"), "hi\n> one\n> two");
        assert_eq!(discord_quote_rest("```\n>>> x\n```"), "```\n>>> x\n```");
    }

    #[test]
    fn links_are_underlined_outside_code() {
        assert_eq!(underline_links("see https://a.io/x. ok"), "see <u><https://a.io/x></u>. ok");
        assert_eq!(underline_links("(https://a.io/Rust_(film))"), "(<u><https://a.io/Rust_(film)></u>)");
        assert_eq!(underline_links("[docs](https://a.io) and <https://b.io>"), "<u>[docs](https://a.io)</u> and <u><https://b.io></u>");
        assert_eq!(underline_links("[docs](<https://a.io>)"), "<u>[docs](<https://a.io>)</u>");
        assert_eq!(underline_links("`https://a.io` ```\nhttps://b.io\n```"), "`https://a.io` ```\nhttps://b.io\n```");
        assert_eq!(underline_links("[@wren](waffle://user/1) <img src=\"https://cdn/e.png\" />"), "[@wren](waffle://user/1) <img src=\"https://cdn/e.png\" />");
        assert_eq!(underline_links("an `unclosed https://a.io"), "an `unclosed <u><https://a.io></u>");
    }

    #[test]
    fn code_runs_close_only_on_their_own_length() {
        let upper = |text: &str| outside_code(text, str::to_uppercase);
        assert_eq!(upper("a ``b ` c`` d"), "A ``b ` c`` D");
        assert_eq!(upper("a ```\nb\n``` c `d` e"), "A ```\nb\n``` C `d` E");
    }

    #[test]
    fn remove_embeds_needs_author_or_manage_messages_and_other_content() {
        use crate::discord::{Message, Poll, User, message_flag};
        let mine = Message { author: User { id: "me".into(), ..Default::default() }, content: "look".into(), ..Default::default() };
        let theirs = Message { author: User { id: "them".into(), ..Default::default() }, ..mine.clone() };
        assert!(can_remove_embeds(&mine, Some("me"), false));
        assert!(!can_remove_embeds(&theirs, Some("me"), false));
        assert!(can_remove_embeds(&theirs, Some("me"), true), "Manage Messages");
        let embed_only = Message { content: String::new(), ..mine.clone() };
        assert!(!can_remove_embeds(&embed_only, Some("me"), true), "a bot's embed-only post");
        assert!(can_remove_embeds(&Message { poll: Some(Poll::default()), ..embed_only }, Some("me"), false), "a poll counts");
        assert!(!can_remove_embeds(&Message { flags: message_flag::EPHEMERAL, ..mine.clone() }, Some("me"), true));
        assert!(!can_remove_embeds(&Message { author: User { id: "1".into(), ..Default::default() }, ..mine.clone() }, Some("1"), true), "Discord's own");
        assert!(!can_remove_embeds(&Message { kind: 21, ..mine }, Some("me"), true), "thread starter copy");
    }
}
