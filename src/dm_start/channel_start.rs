// The top of a channel's history: a DM's header, or Discord's channel intro for a server channel (a 68px
// disc with the channel's glyph, "Welcome to #name!", "This is the start of the #name channel." and its
// topic, then Edit Channel for whoever can manage it). Like the DM header, it is the feed's first item once
// the beginning is loaded, and rests at the foot of an empty channel.
use gpui_kit::{
    AnyElement, App, FontWeight, Hsla, SharedString, WeakEntity,
    component::ActiveTheme,
    div,
    prelude::*,
    px,
};

use super::{DmStart, dm_start_header};
use crate::ui::Icon;
use crate::{
    Waffle,
    chat::{BODY_TEXT, RowContext, rich_text},
    discord::{Channel, ChannelKind, User, perm},
    icons::Glyph,
    palette,
    ui::{self},
};

// Discord's intro disc, and the glyph inside it.
const DISC: f32 = 68.;
const DISC_GLYPH: f32 = 40.;

#[derive(Clone)]
pub(crate) enum HistoryStart {
    Dm(Box<DmStart>),
    Channel(Box<ChannelStart>),
    Server(Box<super::server_start::ServerStart>),
    Thread(Box<ThreadStart>),
}

// Discord's thread intro: its glyph in the disc, its name, and who started it.
#[derive(Clone)]
pub(crate) struct ThreadStart {
    name: String,
    // Who started it, in their role colour.
    starter: Option<(User, Option<Hsla>)>,
    private: bool,
}

#[derive(Clone)]
pub(crate) struct ChannelStart {
    channel: Channel,
    guild_id: String,
    can_edit: bool,
    // Whether we may let more people into it.
    can_add: bool,
}

impl Waffle {
    pub(crate) fn history_start(&self, channel: &Channel, has_more: bool, cx: &gpui_kit::App) -> Option<HistoryStart> {
        if let Some(dm) = self.dm_start(channel, has_more, cx) {
            return Some(HistoryStart::Dm(Box::new(dm)));
        }
        if channel.kind == ChannelKind::Thread && !has_more {
            let owner = channel.thread.as_ref().and_then(|t| t.owner_id.as_deref());
            let starter = owner.and_then(|id| self.known_users(cx).into_iter().find(|u| u.id == id)).map(|user| {
                let ink = self.role_color(self.guild_id.as_ref(), &user.id, None, cx.theme().is_dark(), cx);
                (user, ink)
            });
            return Some(HistoryStart::Thread(Box::new(ThreadStart { name: channel.name.clone(), starter, private: channel.private })));
        }
        if !matches!(channel.kind, ChannelKind::Text | ChannelKind::Voice) || has_more {
            return None;
        }
        if let Some(server) = self.server_start(channel) {
            return Some(HistoryStart::Server(Box::new(server)));
        }
        let guild_id = self.guild_id.clone()?;
        let can_add = channel.private && self.can_in(&channel.id, perm::MANAGE_ROLES);
        Some(HistoryStart::Channel(Box::new(ChannelStart { channel: channel.clone(), guild_id, can_edit: self.can_in(&channel.id, perm::MANAGE_CHANNELS), can_add })))
    }
}

pub(crate) fn history_start_header(start: &HistoryStart, ctx: &RowContext, cx: &App) -> AnyElement {
    let this = ctx.this();
    match start {
        HistoryStart::Dm(dm) => dm_start_header(dm, this, cx),
        HistoryStart::Channel(channel) => channel_start_header(channel, ctx, cx),
        HistoryStart::Server(server) => super::server_start::server_start_header(server, ctx, cx),
        HistoryStart::Thread(thread) => thread_start_header(thread, this, cx),
    }
}

// Discord's copy: "This is the start of the #name channel." or "…the #name **private** channel.", then the topic, all as
// markdown. Only a text channel's name takes the hash.
pub(crate) fn intro(name: &str, private: bool, topic: Option<&str>) -> String {
    let name: String = name.chars().flat_map(|c| c.is_ascii_punctuation().then_some('\\').into_iter().chain([c])).collect();
    let private = if private { "**private** " } else { "" };
    let topic = topic.filter(|t| !t.trim().is_empty()).map(|t| format!(" {t}")).unwrap_or_default();
    format!("This is the start of the {name} {private}channel.{topic}")
}

fn channel_start_header(start: &ChannelStart, ctx: &RowContext, cx: &App) -> AnyElement {
    let channel = &start.channel;
    let shown = if channel.kind == ChannelKind::Text { format!("#{}", channel.name) } else { channel.name.clone() };
    let disc = ui::row().size(px(DISC)).flex_none().rounded_full().justify_center().bg(palette::hover(cx)).text_color(palette::strong(cx)).child(crate::sidebar::channel_glyph(channel).size(px(DISC_GLYPH)));
    let button = |id: &str, glyph: Glyph, label: &'static str| ui::Button::new(SharedString::from(format!("{id}-{}", channel.id))).variant(ui::ButtonVariant::Secondary).child(Icon::new(glyph).size(ui::ICON_MD)).child(label);
    let (add_this, add_channel, add_guild) = (ctx.this(), channel.clone(), start.guild_id.clone());
    let add = start.can_add.then(|| {
        button("add-to-channel", Glyph::GroupPlus, "Add members or roles").on_click(move |_, window, cx| {
            cx.stop_propagation();
            add_this.update(cx, |this, cx| this.open_channel_members(add_channel.clone(), add_guild.clone(), window, cx)).ok();
        })
    });
    let (this, edited, guild_id) = (ctx.this(), channel.clone(), start.guild_id.clone());
    let edit = start.can_edit.then(|| {
        button("edit-channel", Glyph::Pen, "Edit Channel").on_click(move |_, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.open_channel_settings(edited.clone(), guild_id.clone(), window, cx)).ok();
        })
    });
    let buttons = (add.is_some() || edit.is_some()).then(|| ui::row().pt_2().flex_wrap().gap_2().children(add).children(edit));
    let id = format!("channel-start-{}", channel.id);
    ui::col()
        .w_full()
        .px(px(crate::chat::GUTTER))
        .pt_4()
        .pb_4()
        .items_start()
        .gap_2()
        .child(disc)
        .child(ui::line(format!("Welcome to {shown}!")).max_w_full().text_size(ui::TEXT_XL).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)))
        .child(div().w_full().text_size(ui::TEXT_MD).text_color(palette::text(cx)).child(rich_text(&id, &intro(&shown, channel.private, channel.topic.as_deref()), BODY_TEXT, ctx, cx)))
        .children(buttons)
        .into_any_element()
}

fn thread_start_header(start: &ThreadStart, this: WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let disc = ui::row().size(px(DISC)).flex_none().rounded_full().justify_center().bg(palette::hover(cx)).text_color(palette::strong(cx)).child(Icon::new(Glyph::Thread).size(px(DISC_GLYPH)));
    let starter = start.starter.clone().map(|(user, ink)| {
        let name = div()
            .id(SharedString::from(format!("thread-starter-{}", user.id)))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink.unwrap_or_else(|| palette::strong(cx)))
            .hover(|s| s.underline())
            .child(user.name.clone())
            .on_click(move |event, _, cx| {
                cx.stop_propagation();
                let at = event.position();
                this.update(cx, |this, cx| this.open_profile(user.clone(), at, cx)).ok();
            });
        ui::row().gap_1().text_size(ui::TEXT_MD).text_color(palette::muted(cx)).child("Started by").child(name)
    });
    let private = start.private.then(|| div().text_size(ui::TEXT_MD).text_color(palette::text(cx)).child("@mention users to add them to this private thread."));
    ui::col()
        .w_full()
        .px(px(crate::chat::GUTTER))
        .pt_4()
        .pb_4()
        .items_start()
        .gap_2()
        .child(disc)
        .child(ui::line(start.name.clone()).max_w_full().text_size(ui::TEXT_XL).font_weight(FontWeight::BOLD).text_color(palette::strong(cx)))
        .children(starter)
        .children(private)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::intro;

    #[test]
    fn intro_reads_like_discords() {
        assert_eq!(intro("general", false, None), "This is the start of the general channel.");
        assert_eq!(intro("#a_b", true, Some("Be **nice**")), r"This is the start of the \#a\_b **private** channel. Be **nice**");
    }
}
