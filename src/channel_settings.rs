// Channel settings, ported from design/channel-settings.html: Discord's Edit Channel over the whole window.
// Overview and Permissions edits collect in one save bar and go out as PATCH /channels/{id} plus a PUT or
// DELETE per changed permission overwrite; Invites and Webhooks load when the window opens.
use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, Entity, Focusable, FontWeight, IntoElement, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        ActiveTheme, 
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    div,
    px,
};
use crate::ui::Icon;
use crate::discord::Method;
use serde_json::{Map, Value, json};

use crate::{
    Waffle,
    discord::{Channel, ChannelKind, ChannelProps, Event, Overwrite, parse_channel, perm},
    icons::Glyph,
    palette::{self, Level},
    server_settings::leaving::{CAREFUL, Refusal},
    settings::registry::{self, Control, Scope, Setting},
    overwrites::{overwrite_ops, permission_groups, private, set_private, set_tri, synced, tri},
    ui::{self, Notice},
};

mod apply;
mod forum;
mod member_picker;
mod pages;
mod delete;
mod effective;
mod permissions;
mod visibility;
pub(crate) use visibility::SPOILER;
use visibility::Visibility;
mod lists;
mod save;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Permissions,
    Invites,
    Webhooks,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Permissions => "Permissions",
            Page::Invites => "Invites",
            Page::Webhooks => "Integrations",
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Page::Overview => Glyph::Info,
            Page::Permissions => Glyph::Shield,
            Page::Invites => Glyph::Link,
            Page::Webhooks => Glyph::AppWindow,
        }
    }
}

impl Scope for Page {
    fn label(self) -> &'static str {
        Page::label(self)
    }
}

const fn cs(id: &'static str, page: Page, group: &'static str, title: &'static str, caption: Option<&'static str>, keywords: &'static [&'static str], row: &'static str) -> Setting<Page> {
    Setting { id, page, group, title, caption, keywords, control: Control::Custom, row: Some(row) }
}

// Every channel setting for search; `applies` drops the ones a channel type doesn't have.
pub static CHANNEL_SETTINGS: &[Setting<Page>] = &[
    cs("channel-name", Page::Overview, "Name and topic", "Channel name", None, &["rename", "name", "title"], "cs-name"),
    cs("channel-topic", Page::Overview, "Name and topic", "Topic", Some("Shows in the channel header"), &["description", "guidelines", "header", "about"], "cs-topic"),
    cs("bitrate", Page::Overview, "Sound and video", "Bitrate", Some("Higher sounds better and costs slow connections more"), &["audio quality", "kbps", "sound quality"], "cs-bitrate"),
    cs("user-limit", Page::Overview, "Sound and video", "User limit", Some("Members with Move members can still join"), &["max users", "capacity", "cap", "how many"], "cs-limit"),
    cs("video-quality", Page::Overview, "Sound and video", "Video quality", Some("720p sends full quality to everyone watching"), &["camera", "720p", "resolution"], "cs-quality"),
    cs("region", Page::Overview, "Sound and video", "Region", Some("Where the voice server runs"), &["server location", "rtc", "latency", "ping"], "cs-region"),
    cs("slowmode", Page::Overview, "Chat", "Slowmode", Some("Each member sends one message and starts one thread per interval"), &["rate limit", "cooldown", "spam", "slow"], "cs-slowmode"),
    cs("age-restricted", Page::Overview, "Chat", "Age-restricted", Some("People confirm they're over 18 before they see it"), &["nsfw", "18+", "adult", "content visibility"], "cs-nsfw"),
    cs("hide-threads", Page::Overview, "Chat", "Hide threads after", Some("New threads close after this long without activity"), &["archive", "inactivity", "auto archive", "threads"], "cs-archive"),
    cs("private-channel", Page::Permissions, "Permissions", "Private channel", Some("Only the roles and members you add can see it"), &["lock", "hide", "visible", "who can see", "access"], "cs-private"),
    cs("overrides", Page::Permissions, "Roles and members", "Role and member permissions", Some("Deny, inherit or allow each permission"), &["overwrite", "override", "roles", "advanced", "allow", "deny", "sync", "category"], "cs-target-list"),
    cs("invites", Page::Invites, "Invites", "Invites", Some("Revoke links to this channel"), &["invite link", "revoke", "join link"], "cs-invites"),
    cs("webhooks", Page::Webhooks, "Webhooks", "Webhooks", Some("Copy a webhook's URL or delete it"), &["integrations", "bots", "webhook url", "apps"], "cs-webhooks"),
];

// Whether a channel has this setting: voice channels trade topic and thread hiding for sound settings;
// categories keep only their name.
fn applies(id: &str, channel: &Channel) -> bool {
    let voice = matches!(channel.raw_type, 2 | 13);
    match id {
        _ if channel.kind == ChannelKind::Category => matches!(id, "channel-name" | "private-channel" | "overrides" | "invites" | "webhooks"),
        "channel-topic" | "hide-threads" => !voice,
        "bitrate" | "user-limit" | "video-quality" | "region" => voice,
        _ => true,
    }
}

// The pages our permissions on the channel open, in nav order: Discord hides the rest.
pub fn pages(perms: u64) -> Vec<Page> {
    [(Page::Overview, perm::MANAGE_CHANNELS), (Page::Permissions, perm::MANAGE_ROLES), (Page::Invites, perm::MANAGE_CHANNELS), (Page::Webhooks, perm::MANAGE_WEBHOOKS)]
        .into_iter()
        .filter(|(_, bit)| perms & bit != 0)
        .map(|(page, _)| page)
        .collect()
}

pub fn editable(channel: &Channel) -> bool {
    !matches!(channel.kind, ChannelKind::Thread | ChannelKind::Dm)
}

// Everything the save bar tracks. Name and topic live in their inputs and are read back into this.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Draft {
    pub name: String,
    pub topic: String,
    pub props: ChannelProps,
    pub overwrites: Vec<Overwrite>,
    // Type 5 rather than 0 (docs/discord-announcements-re.md, Channel settings toggle).
    pub announcement: bool,
}

impl Draft {
    pub fn of(channel: &Channel) -> Self {
        Self {
            name: channel.name.clone(),
            topic: channel.topic.clone().unwrap_or_default(),
            props: (*channel.props).clone(),
            overwrites: channel.overwrites.clone(),
            announcement: channel.raw_type == ANNOUNCEMENT,
        }
    }
}

const ANNOUNCEMENT: u8 = 5;
const NAME_MAX: usize = 100;

// How long a topic, or a forum's post guidelines, may be.
fn topic_max(raw_type: u8) -> usize {
    if matches!(raw_type, 15 | 16) { 4096 } else { 1024 }
}

// The Modify Channel body: only fields that changed, in Discord's names.
pub fn patch_body(before: &Channel, draft: &Draft) -> Map<String, Value> {
    let mut body = Map::new();
    let (old, new) = (&before.props, &draft.props);
    if draft.name.trim() != before.name {
        body.insert("name".into(), json!(draft.name.trim()));
    }
    if draft.topic.trim() != before.topic.as_deref().unwrap_or_default() {
        body.insert("topic".into(), if draft.topic.trim().is_empty() { Value::Null } else { json!(draft.topic.trim()) });
    }
    if draft.announcement != (before.raw_type == ANNOUNCEMENT) {
        body.insert("type".into(), json!(if draft.announcement { ANNOUNCEMENT } else { 0 }));
    }
    visibility::patch(old, new, &mut body);
    if new.nsfw != old.nsfw {
        body.insert("nsfw".into(), json!(new.nsfw));
    }
    if new.slowmode != old.slowmode {
        body.insert("rate_limit_per_user".into(), json!(new.slowmode));
    }
    if new.bitrate != old.bitrate {
        body.insert("bitrate".into(), json!(new.bitrate));
    }
    if new.user_limit != old.user_limit {
        body.insert("user_limit".into(), json!(new.user_limit));
    }
    if new.rtc_region != old.rtc_region {
        body.insert("rtc_region".into(), json!(new.rtc_region));
    }
    if new.video_full != old.video_full {
        body.insert("video_quality_mode".into(), json!(if new.video_full { 2 } else { 1 }));
    }
    if new.archive_after != old.archive_after {
        body.insert("default_auto_archive_duration".into(), json!(new.archive_after));
    }
    forum::patch(before.raw_type, old, new, &mut body);
    body
}

// Discord's caps by boost level (Modify Channel docs); stages top out at 64 kbps.
pub fn bitrate_cap(premium_tier: u8, stage: bool) -> u32 {
    if stage {
        return 64_000;
    }
    match premium_tier {
        0 => 96_000,
        1 => 128_000,
        2 => 256_000,
        _ => 384_000,
    }
}

// A select's width, the role and member list's, and an invite's expiry column.
const SELECT_WIDTH: f32 = 220.;
const TARGET_LIST_WIDTH: f32 = 200.;
const EXPIRES_WIDTH: f32 = 90.;

// Discord client's slowmode stops; the API takes 0-21600 seconds.
pub(crate) const SLOWMODE: [(u32, &str); 14] = [
    (0, "Off"),
    (5, "5 seconds"),
    (10, "10 seconds"),
    (15, "15 seconds"),
    (30, "30 seconds"),
    (60, "1 minute"),
    (120, "2 minutes"),
    (300, "5 minutes"),
    (600, "10 minutes"),
    (900, "15 minutes"),
    (1800, "30 minutes"),
    (3600, "1 hour"),
    (7200, "2 hours"),
    (21600, "6 hours"),
];

// default_auto_archive_duration, minutes.
const ARCHIVE: [(u32, &str); 4] = [(60, "1 hour"), (1440, "24 hours"), (4320, "3 days"), (10080, "1 week")];

// "Never", "Expired", or how long is left ("in 3 days").
pub fn expires_label(expires_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> String {
    let Some(end) = expires_at.and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) else { return "Never".into() };
    let left = end.with_timezone(&chrono::Utc) - now;
    let (days, hours, minutes) = (left.num_days(), left.num_hours(), left.num_minutes());
    match () {
        _ if minutes <= 0 => "Expired".into(),
        _ if days >= 1 => format!("in {days} {}", if days == 1 { "day" } else { "days" }),
        _ if hours >= 1 => format!("in {hours}h"),
        _ => format!("in {minutes}m"),
    }
}

// An invite's Expires cell: a clock running down, or "Never".
pub(crate) fn expiry_clock(code: &str, expires_at: Option<&str>, window: &mut Window, cx: &mut App) -> AnyElement {
    match expires_at.and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) {
        Some(end) => ui::Countdown::keyed(SharedString::from(format!("invite-expiry-{code}")), end.timestamp_millis(), window, cx).into_any_element(),
        None => div().child("Never").into_any_element(),
    }
}

#[derive(Clone, Debug)]
pub struct Invite {
    code: String,
    inviter: String,
    avatar: Option<String>,
    uses: u64,
    max_uses: u64,
    expires_at: Option<String>,
}

fn parse_invite(v: &Value) -> Option<Invite> {
    let inviter = &v["inviter"];
    Some(Invite {
        code: v["code"].as_str()?.to_owned(),
        inviter: inviter["global_name"].as_str().or(inviter["username"].as_str()).unwrap_or("Unknown").to_owned(),
        avatar: inviter["id"].as_str().map(|id| crate::discord::avatar_url(id, inviter["avatar"].as_str())),
        uses: v["uses"].as_u64().unwrap_or(0),
        max_uses: v["max_uses"].as_u64().unwrap_or(0),
        expires_at: v["expires_at"].as_str().map(str::to_owned),
    })
}

#[derive(Clone, Debug)]
pub struct Webhook {
    id: String,
    name: String,
    by: Option<String>,
    // Incoming webhooks only; ones that follow a channel have no token.
    url: Option<String>,
}

fn parse_webhook(v: &Value) -> Option<Webhook> {
    let id = v["id"].as_str()?.to_owned();
    let url = v["token"].as_str().map(|token| format!("https://discord.com/api/webhooks/{id}/{token}"));
    let user = &v["user"];
    Some(Webhook { name: v["name"].as_str().unwrap_or("Webhook").to_owned(), by: user["global_name"].as_str().or(user["username"].as_str()).map(str::to_owned), url, id })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Select {
    Slowmode,
    ThreadSlowmode,
    Archive,
    Region,
}

#[derive(Clone, PartialEq, Debug)]
enum Save {
    Idle,
    Saving,
    Failed(String),
}

pub struct ChannelSettings {
    // This opening of the window, which every answer is checked against.
    session: u64,
    // The channel as this window last saw it: what the edits are compared with.
    base: Channel,
    pub(crate) guild_id: String,
    channel_id: String,
    page: Page,
    name: Entity<InputState>,
    topic: Entity<TextareaState>,
    draft: Draft,
    // The role or member whose overwrite the permissions page shows.
    target: Option<String>,
    select: Option<Select>,
    save: Save,
    // Close was asked for with unsaved changes: the bar asks to save or discard.
    closing: bool,
    refusal: Refusal,
    invites: Load<Vec<Invite>>,
    webhooks: Load<Vec<Webhook>>,
    regions: Vec<(String, String)>,
    scroll: ScrollHandle,
    search: Entity<InputState>,
    // Narrows the Permissions page's list.
    perm_search: Entity<InputState>,
    // The Permissions page lists every permission too, not just who gets in.
    advanced: bool,
    // The Permissions page shows what the picked role or member ends up able to do.
    effective: bool,
    forum: forum::ForumUi,
    members: member_picker::MemberPicker,
}

// Demo scenes: a page, and made-up invites, webhooks and regions in place of Discord's.
#[cfg(debug_assertions)]
impl ChannelSettings {
    pub fn demo(&mut self, page: Page) {
        let invite = |code: &str, inviter: &str, uses, max_uses, expires_at: Option<&str>| Invite { code: code.into(), inviter: inviter.into(), avatar: None, uses, max_uses, expires_at: expires_at.map(Into::into) };
        let in_days = |d: i64| (chrono::Utc::now() + chrono::Duration::days(d) + chrono::Duration::minutes(5)).to_rfc3339();
        let (three, seven) = (in_days(3), in_days(7));
        (self.page, self.advanced) = (page, true);
        self.invites = Load::Ready(vec![
            invite("7Kq2xQ", "Wren", 12, 25, Some(&three)),
            invite("zP0aWq8rTt4Y", "Bartholomew Featherstonehaugh-Wright", 0, 10, Some(&seven)),
            invite("hangout", "kiwi", 412, 0, None),
        ]);
        self.webhooks = Load::Ready(vec![
            Webhook { id: "w1".into(), name: "Clip bot".into(), by: Some("Wren".into()), url: Some("https://discord.com/api/webhooks/w1/demo".into()) },
            Webhook { id: "w2".into(), name: "Release notes from the build server that runs every night".into(), by: Some("ferris".into()), url: None },
        ]);
        self.regions = [("rotterdam", "Rotterdam"), ("us-east", "US East"), ("japan", "Japan")].map(|(id, name)| (id.to_owned(), name.to_owned())).to_vec();
        self.target = Some("r2".into());
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    pub(crate) fn demo_channel_search(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.channel_settings else { return };
        view.search.update(cx, |s, cx| s.set_value(query.to_owned(), window, cx));
    }

    // An unsaved edit, so the save bar shows.
    pub(crate) fn demo_channel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.channel_settings else { return };
        view.name.update(cx, |s, cx| s.set_value("general-chat", window, cx));
        self.edit_draft(cx, |d| d.props.nsfw = true);
    }
}

impl ChannelSettings {
    pub(crate) fn refusal(&mut self) -> &mut Refusal {
        &mut self.refusal
    }

    pub(crate) fn is_for(&self, channel_id: &str) -> bool {
        self.channel_id == channel_id
    }
}

impl Waffle {
    fn channel_perms(&self, guild_id: &str, channel: &Channel) -> u64 {
        let (Some(me), Some(guild)) = (self.me.as_ref(), self.guilds.iter().find(|g| g.id == guild_id)) else { return 0 };
        guild.channel_permissions(&me.id, channel)
    }

    pub(crate) fn channel_setting_pages(&self, guild_id: &str, channel: &Channel) -> Vec<Page> {
        if !editable(channel) {
            return Vec::new();
        }
        // A category has no invites or webhooks of its own.
        let category = channel.kind == ChannelKind::Category;
        pages(self.channel_perms(guild_id, channel)).into_iter().filter(|page| !category || matches!(page, Page::Overview | Page::Permissions)).collect()
    }

    fn settings_channel(&self) -> Option<&Channel> {
        let view = self.channel_settings.as_ref()?;
        self.guilds.iter().find(|g| g.id == view.guild_id)?.channels.iter().find(|c| c.id == view.channel_id)
    }

    pub(crate) fn open_channel_settings(&mut self, channel: Channel, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.channel_setting_pages(&guild_id, &channel).first().copied() else { return };
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Channel name"));
        name.update(cx, |s, cx| s.set_value(channel.name.clone(), window, cx));
        let topic = cx.new(|cx| TextareaState::new(window, cx).placeholder("Let everyone know how to use this channel"));
        topic.update(cx, |s, cx| s.set_value(channel.topic.clone().unwrap_or_default(), window, cx));
        let kind = channel.raw_type;
        cx.subscribe_in(&name, window, move |_, name, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                name.update(cx, |state, cx| crate::create_channel::reshape(state, kind.into(), window, cx));
            }
            cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        })
        .detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        cx.subscribe(&topic, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        let perm_search = cx.new(|cx| InputState::new(window, cx).placeholder("Search permissions"));
        cx.subscribe(&perm_search, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        let target = channel.overwrites.first().map(|o| o.id.clone());
        self.channel_settings = Some(ChannelSettings {
            session: crate::server_settings::session::next_id(),
            base: channel.clone(),
            guild_id: guild_id.clone(),
            channel_id: channel.id.clone(),
            page,
            name,
            topic,
            draft: Draft::of(&channel),
            target,
            select: None,
            save: Save::Idle,
            closing: false,
            refusal: Refusal::default(),
            invites: Load::Loading,
            webhooks: Load::Loading,
            regions: Vec::new(),
            scroll: ScrollHandle::new(),
            search,
            perm_search,
            effective: false,
            advanced: false,
            forum: Default::default(),
            members: member_picker::MemberPicker::new(window, cx),
        });
        self.menu = None;
        self.load_channel_lists(&channel, cx);
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    pub(crate) fn close_channel_settings(&mut self, force: bool, cx: &mut Context<Self>) {
        if !force && self.channel_dirty(cx) {
            if let Some(view) = &mut self.channel_settings {
                view.closing = true;
            }
            return self.refuse_channel_leave(cx);
        }
        self.channel_settings = None;
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    pub(crate) fn render_channel_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let channel = self.settings_channel().cloned()?;
        self.follow_settings_channel(&channel, window, cx);
        let view = self.channel_settings.as_ref()?;
        let (page, scroll, guild_id) = (view.page, view.scroll.clone(), view.guild_id.clone());
        let sections: Vec<AnyElement> = match page {
            Page::Overview => self.overview_page(&channel, window, cx),
            Page::Permissions => self.permissions_page(&channel, &guild_id, window, cx),
            Page::Invites => self.invites_page(window, cx),
            Page::Webhooks => self.webhooks_page(cx),
        };
        let body = ui::settings_page("channel-settings-scroll", &scroll)
            .child(ui::settings_column(ui::settings_title(page.label(), cx)))
            .children(sections.into_iter().map(ui::settings_column));
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(palette::surface(Level::Page, cx))
            .child(body)
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&scroll))
            .children(self.save_bar(cx))
            .child(ui::settings_close("channel-settings-close", cx.listener(|this, _, _, cx| this.close_channel_settings(false, cx)), cx));
        let nav = self.channel_settings_nav(&channel, &guild_id, cx).into_any_element();
        Some(self.settings_frame("channel-settings", nav, main, cx).into_any_element())
    }

    fn channel_settings_nav(&self, channel: &Channel, guild_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.channel_settings.as_ref().expect("channel settings are open");
        let category = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.channels.iter().find(|c| Some(&c.id) == channel.parent_id.as_ref())).map(|c| c.name.clone());
        let head = ui::row()
            .gap_2p5()
            .px_1p5()
            .pb_3()
            .child(ui::ItemMedia::icon(channel_glyph(channel), palette::selected(cx), palette::strong(cx)).size_10().flex_none())
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .line_height(ui::LINE_DETAIL)
                    .child(ui::line(channel.name.clone()).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)))
                    .child(ui::line(category.unwrap_or_else(|| "Channel settings".into())).text_size(ui::TEXT_XS).text_color(palette::muted(cx))),
            );
        let items: Vec<AnyElement> = self
            .channel_setting_pages(guild_id, channel)
            .into_iter()
            .map(|page| {
                ui::settings_nav_item(SharedString::from(format!("cs-nav-{page:?}")), page.glyph(), page.label(), view.page == page, cx)
                    .on_click(cx.listener(move |this, _, _, cx| _ = this.switch_channel_page(page, cx)))
                    .into_any_element()
            })
            .collect();
        let can_delete = self.channel_perms(guild_id, channel) & perm::MANAGE_CHANNELS != 0;
        let delete = can_delete.then(|| {
            let label = if channel.kind == ChannelKind::Category { "Delete category" } else { "Delete channel" };
            ui::DropdownMenuItem::new("cs-nav-delete", cx)
                .danger(cx)
                .child(Icon::new(Glyph::Trash).size(ui::ICON_LG))
                .child(label)
                .on_click(cx.listener(|this, _, _, cx| this.ask_delete_channel(cx)))
        });
        let rule = div().flex_none().px_2p5().py_2().child(ui::Separator::new().w_full());
        let search = div().flex_none().pb_3().child(ui::InputGroup::search("channel-settings-search", &view.search, cx).on_sidebar());
        let query = view.search.read(cx).value().to_string();
        let items = if query.trim().is_empty() { items } else { self.channel_setting_results(channel, guild_id, &query, cx) };
        ui::settings_sidebar("channel-settings-nav", &self.settings_nav_scroll, cx)
            .child(head)
            .child(search)
            .children(items)
            .child(rule)
            .children(delete)
    }

    // Search results in place of the nav: only settings this channel has and this user may open.
    fn channel_setting_results(&self, channel: &Channel, guild_id: &str, query: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = self.channel_setting_pages(guild_id, channel);
        let hits: Vec<&'static Setting<Page>> = registry::search(CHANNEL_SETTINGS, query).into_iter().filter(|s| open.contains(&s.page) && applies(s.id, channel)).collect();
        if hits.is_empty() {
            return vec![div().px_2p5().py_2().text_color(palette::muted(cx)).child("No settings match").into_any_element()];
        }
        hits.into_iter()
            .map(|setting| {
                let place = format!("{} \u{203a} {}", setting.page.label(), setting.group);
                ui::DropdownMenuItem::new(SharedString::from(format!("cs-result-{}", setting.id)), cx)
                    .h_auto()
                    .py_1p5()
                    .child(
                        ui::col().min_h_0()
                            .flex_1()
                            .child(ui::line(setting.title).text_color(palette::strong(cx)))
                            .child(ui::line(place).text_size(ui::TEXT_XS).text_color(palette::muted(cx))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.jump_to_channel_setting(setting, window, cx)))
                    .into_any_element()
            })
            .collect()
    }

    // Opens the setting's page and lights its row for a moment, as user settings' search does.
    fn jump_to_channel_setting(&mut self, setting: &'static Setting<Page>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.switch_channel_page(setting.page, cx) {
            return;
        }
        let Some(view) = &mut self.channel_settings else { return };
        view.search.update(cx, |state, cx| state.set_value("", window, cx));
        let row = setting.row_id();
        cx.set_global(ui::SettingsHighlight(Some(SharedString::from(row))));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1600)).await;
            let _ = this.update(cx, |_, cx| {
                if cx.try_global::<ui::SettingsHighlight>().and_then(|h| h.0.as_deref()) == Some(row) {
                    cx.set_global(ui::SettingsHighlight(None));
                    cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                }
            });
        })
        .detach(); // lint-allow(detached-task): one timer that ends after the highlight fades, holding only a WeakEntity
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    // A dropdown on this window: the trigger, and its list rising from it while open.
    fn cs_select(&self, select: Select, options: &[(String, String)], chosen: &str, value: String, cx: &mut Context<Self>) -> AnyElement {
        let open = self.channel_settings.as_ref().and_then(|v| v.select) == Some(select);
        let trigger = ui::Select::new(SharedString::from(format!("cs-select-{select:?}")), None, value, open, cx).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(v) = &mut this.channel_settings {
                v.select = if v.select == Some(select) { None } else { Some(select) };
            }
            cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }));
        let list = open.then(|| {
            let (this, close) = (cx.entity(), cx.entity());
            let dismiss = move |_: &mut Window, cx: &mut App| {
                close.update(cx, |this, cx| {
                    if let Some(v) = &mut this.channel_settings {
                        v.select = None;
                    }
                    cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                })
            };
            ui::Select::options(SharedString::from(format!("cs-options-{select:?}")), options, chosen, 40., move |id, _, cx| this.update(cx, |this, cx| this.pick(select, &id, cx)), dismiss, cx)
        });
        div().relative().w_full().child(trigger).children(list).into_any_element()
    }

    fn pick(&mut self, select: Select, id: &str, cx: &mut Context<Self>) {
        match select {
            Select::Slowmode => self.edit_draft(cx, |d| d.props.slowmode = id.parse().unwrap_or(0)),
            Select::ThreadSlowmode => self.edit_draft(cx, |d| d.props.thread_slowmode = id.parse().unwrap_or(0)),
            Select::Archive => self.edit_draft(cx, |d| d.props.archive_after = id.parse().unwrap_or(4320)),
            Select::Region => self.edit_draft(cx, |d| d.props.rtc_region = (!id.is_empty()).then(|| id.to_owned())),
        }
    }

    // Floats over the page bottom while there's something to save, saving, or a refusal to show.
    fn save_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let view = self.channel_settings.as_ref()?;
        let dirty = self.channel_dirty(cx);
        if !dirty && view.save == Save::Idle {
            return None;
        }
        let (saving, refused) = (view.save == Save::Saving, view.refusal.shown());
        let (glyph, ink, title, detail): (Glyph, _, &str, Option<String>) = match &view.save {
            Save::Failed(error) => (Glyph::WarningCircle, palette::danger_ink(cx), "Couldn't save", Some(error.clone())),
            Save::Saving => (Glyph::Pen, palette::muted(cx), "Saving…", None),
            Save::Idle if view.closing => (Glyph::Pen, if refused { palette::danger_ink(cx) } else { palette::accent_ink(cx) }, "Save before you close?", Some("Your changes are lost otherwise.".into())),
            Save::Idle if refused => (Glyph::WarningCircle, palette::danger_ink(cx), CAREFUL, None),
            Save::Idle => (Glyph::Pen, palette::muted(cx), "Unsaved changes", None),
        };
        let wrong = self.channel_draft_problem(cx);
        let detail = wrong.clone().or(detail);
        let title_ink = if refused { palette::danger_ink(cx) } else { palette::strong(cx) };
        let closing = view.closing;
        let reset = ui::Button::new("cs-reset").variant(ui::ButtonVariant::Ghost)
            .disabled(saving)
            .child(if closing { "Discard changes" } else { "Reset" })
            .on_click(cx.listener(move |this, _, window, cx| {
                if closing {
                    this.close_channel_settings(true, cx);
                } else {
                    this.reset_channel_draft(window, cx);
                }
            }));
        let save = ui::Button::new("cs-save").disabled(wrong.is_some()).loading(saving.then_some("Saving")).child("Save changes").on_click(cx.listener(move |this, _, window, cx| this.save_channel_settings(closing, window.window_handle(), cx)));
        let bar = ui::Popover::bar("cs-savebar", cx)
            .child(div().text_color(ink).flex_none().child(Icon::new(glyph).size(ui::ICON_XL)))
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .child(div().font_weight(FontWeight::MEDIUM).text_color(title_ink).child(title))
                    .children(detail.map(|d| div().text_size(ui::TEXT_XS).line_height(gpui_kit::relative(ui::LEADING_BODY)).text_color(palette::muted(cx)).child(d))),
            )
            .child(ui::row().items_stretch().gap_2().flex_none().child(reset).child(save));
        Some(ui::foot_dock(bar, "cs-savebar-in"))
    }
}

fn channel_glyph(channel: &Channel) -> Glyph {
    match (channel.kind, channel.raw_type) {
        (ChannelKind::Category, _) => Glyph::Folder,
        (ChannelKind::Forum, _) => Glyph::Forum,
        (_, 2 | 13) => Glyph::VolumeHigh,
        _ if channel.private => Glyph::HashtagLock,
        _ => Glyph::Hashtag,
    }
}

fn value_text(text: String, cx: &App) -> Div {
    div().flex_none().whitespace_nowrap().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(overwrites: Vec<Overwrite>) -> Channel {
        parse_channel(&json!({ "id": "c", "type": 0, "name": "clips", "topic": "Plays", "rate_limit_per_user": 0 }), "g").map(|c| Channel { overwrites, ..c }).unwrap()
    }

    #[test]
    fn patch_sends_only_what_changed() {
        let before = channel(Vec::new());
        assert!(patch_body(&before, &Draft::of(&before)).is_empty());
        let mut draft = Draft::of(&before);
        draft.name = "  highlights ".into();
        draft.topic = "".into();
        draft.props.slowmode = 30;
        draft.props.video_full = true;
        let body = Value::Object(patch_body(&before, &draft));
        assert_eq!(body, json!({ "name": "highlights", "topic": null, "rate_limit_per_user": 30, "video_quality_mode": 2 }));
        draft.announcement = true;
        assert_eq!(patch_body(&before, &draft)["type"], json!(5));
    }

    #[test]
    fn search_finds_channel_settings_by_synonym() {
        let first = |q: &str| registry::search(CHANNEL_SETTINGS, q).first().map(|s| s.id);
        assert_eq!(first("nsfw"), Some("age-restricted"));
        assert_eq!(first("cooldown"), Some("slowmode"));
        assert_eq!(first("kbps"), Some("bitrate"));
        let mut ids: Vec<&str> = CHANNEL_SETTINGS.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CHANNEL_SETTINGS.len());
    }

    #[test]
    fn voice_and_text_settings_stay_apart() {
        let text = channel(Vec::new());
        let voice = Channel { raw_type: 2, kind: ChannelKind::Voice, ..channel(Vec::new()) };
        assert!(applies("channel-topic", &text) && !applies("bitrate", &text));
        assert!(applies("bitrate", &voice) && !applies("channel-topic", &voice));
    }

    #[test]
    fn pages_follow_permissions() {
        assert_eq!(pages(0), Vec::<Page>::new());
        assert_eq!(pages(perm::MANAGE_ROLES), vec![Page::Permissions]);
        assert_eq!(pages(perm::MANAGE_CHANNELS | perm::MANAGE_WEBHOOKS), vec![Page::Overview, Page::Invites, Page::Webhooks]);
        assert_eq!(pages(u64::MAX).len(), 4);
    }

    #[test]
    fn caps_and_labels() {
        assert_eq!(bitrate_cap(0, false), 96_000);
        assert_eq!(bitrate_cap(3, false), 384_000);
        assert_eq!(bitrate_cap(3, true), 64_000);
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-18T12:00:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(expires_label(None, now), "Never");
        assert_eq!(expires_label(Some("2026-11-21T12:30:00Z"), now), "in 3 days");
        assert_eq!(expires_label(Some("2026-11-18T14:00:00+00:00"), now), "in 2h");
        assert_eq!(expires_label(Some("2026-11-18T11:00:00Z"), now), "Expired");
    }
}
