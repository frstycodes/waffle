// Channel settings, ported from design/channel-settings.html: Discord's Edit Channel over the whole window.
// Overview and Permissions edits collect in one save bar and go out as PATCH /channels/{id} plus a PUT or
// DELETE per changed permission overwrite; Invites and Webhooks load when the window opens.
use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, Entity, Focusable, FontWeight, IntoElement, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        ActiveTheme, Icon,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    div,
    px,
};
use crate::discord::Method;
use serde_json::{Map, Value, json};

use crate::{
    Waffle,
    discord::{Channel, ChannelKind, ChannelProps, Event, Overwrite, parse_channel, perm},
    icons::Glyph,
    palette::{self, Level},
    settings::registry::{self, Control, Scope, Setting},
    overwrites::{overwrite_ops, permission_groups, private, set_private, set_tri, synced, tri},
    ui::{self, Notice, Squircle},
};

mod forum;
mod member_picker;
mod pages;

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

#[derive(Clone, Debug)]
pub struct Invite {
    code: String,
    inviter: String,
    uses: u64,
    max_uses: u64,
    expires_at: Option<String>,
}

fn parse_invite(v: &Value) -> Option<Invite> {
    let inviter = &v["inviter"];
    Some(Invite {
        code: v["code"].as_str()?.to_owned(),
        inviter: inviter["global_name"].as_str().or(inviter["username"].as_str()).unwrap_or("Unknown").to_owned(),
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
    Archive,
    Region,
    AddRole,
}

#[derive(Clone, PartialEq, Debug)]
enum Save {
    Idle,
    Saving,
    Failed(String),
}

pub struct ChannelSettings {
    guild_id: String,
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
    asking_delete: bool,
    invites: Load<Vec<Invite>>,
    webhooks: Load<Vec<Webhook>>,
    regions: Vec<(String, String)>,
    scroll: ScrollHandle,
    search: Entity<InputState>,
    forum: forum::ForumUi,
    members: member_picker::MemberPicker,
}

// Demo scenes: a page, and made-up invites, webhooks and regions in place of Discord's.
#[cfg(debug_assertions)]
impl ChannelSettings {
    pub fn demo(&mut self, page: Page) {
        let invite = |code: &str, inviter: &str, uses, max_uses, expires_at: Option<&str>| Invite { code: code.into(), inviter: inviter.into(), uses, max_uses, expires_at: expires_at.map(Into::into) };
        let in_days = |d: i64| (chrono::Utc::now() + chrono::Duration::days(d) + chrono::Duration::minutes(5)).to_rfc3339();
        let (three, seven) = (in_days(3), in_days(7));
        self.page = page;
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

impl Waffle {
    fn channel_perms(&self, guild_id: &str, channel: &Channel) -> u64 {
        let (Some(me), Some(guild)) = (self.me.as_ref(), self.guilds.iter().find(|g| g.id == guild_id)) else { return 0 };
        guild.channel_permissions(&me.id, channel)
    }

    pub(crate) fn channel_setting_pages(&self, guild_id: &str, channel: &Channel) -> Vec<Page> {
        if !editable(channel) {
            return Vec::new();
        }
        pages(self.channel_perms(guild_id, channel))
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
        cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        cx.subscribe(&topic, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task, global-notify): the input subscription ends with its entity, and the dialog it redraws is built by render_root
        let target = channel.overwrites.first().map(|o| o.id.clone());
        self.channel_settings = Some(ChannelSettings {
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
            asking_delete: false,
            invites: Load::Loading,
            webhooks: Load::Loading,
            regions: Vec::new(),
            scroll: ScrollHandle::new(),
            search,
            forum: forum::ForumUi::new(&channel.props, window, cx),
            members: member_picker::MemberPicker::new(window, cx),
        });
        self.menu = None;
        self.load_channel_lists(&channel, cx);
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    fn load_channel_lists(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let (id, voice) = (channel.id.clone(), channel.kind == ChannelKind::Voice);
        cx.spawn(async move |this, cx| {
            let invites = client.call(Method::GET, format!("/channels/{id}/invites"), None).await;
            let webhooks = client.call(Method::GET, format!("/channels/{id}/webhooks"), None).await;
            let regions = if voice { client.call(Method::GET, "/voice/regions".into(), None).await.ok() } else { None };
            this.update(cx, |this, cx| {
                let Some(view) = this.channel_settings.as_mut().filter(|v| v.channel_id == id) else { return };
                view.invites = load_list(invites, parse_invite);
                view.webhooks = load_list(webhooks, parse_webhook);
                view.regions = regions
                    .and_then(|r| r.as_array().cloned())
                    .into_iter()
                    .flatten()
                    .filter(|r| !r["deprecated"].as_bool().unwrap_or(false))
                    .filter_map(|r| Some((r["id"].as_str()?.to_owned(), r["name"].as_str()?.to_owned())))
                    .collect();
                cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request that ends when the lists land, holding only a WeakEntity
    }

    fn current_draft(&self, cx: &App) -> Option<Draft> {
        let view = self.channel_settings.as_ref()?;
        Some(Draft { name: view.name.read(cx).value().to_string(), topic: view.topic.read(cx).value().to_string(), ..view.draft.clone() })
    }

    fn channel_dirty(&self, cx: &App) -> bool {
        let (Some(channel), Some(draft)) = (self.settings_channel(), self.current_draft(cx)) else { return false };
        !patch_body(channel, &draft).is_empty() || !overwrite_ops(&channel.overwrites, &draft.overwrites).is_empty()
    }

    pub(crate) fn close_channel_settings(&mut self, force: bool, cx: &mut Context<Self>) {
        if !force && self.channel_dirty(cx) {
            if let Some(view) = &mut self.channel_settings {
                view.closing = true;
            }
            return cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }
        self.channel_settings = None;
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    fn edit_draft(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Draft)) {
        if let Some(view) = &mut self.channel_settings {
            change(&mut view.draft);
            view.select = None;
            if view.save != Save::Saving {
                view.save = Save::Idle;
            }
        }
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    fn reset_channel_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.settings_channel().cloned() else { return };
        let Some(view) = &mut self.channel_settings else { return };
        view.draft = Draft::of(&channel);
        (view.save, view.closing) = (Save::Idle, false);
        view.name.update(cx, |s, cx| s.set_value(channel.name.clone(), window, cx));
        view.topic.update(cx, |s, cx| s.set_value(channel.topic.clone().unwrap_or_default(), window, cx));
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    // Sends the edits, then reads the channel back so what's shown is what Discord kept. Nothing changes
    // locally until Discord answers; a refusal stays in the bar in Discord's words.
    fn save_channel_settings(&mut self, close_after: bool, cx: &mut Context<Self>) {
        let (Some(client), Some(channel), Some(draft)) = (self.client.clone(), self.settings_channel().cloned(), self.current_draft(cx)) else { return };
        let Some(view) = &mut self.channel_settings else { return };
        if draft.name.trim().is_empty() {
            view.save = Save::Failed("Channel name can't be empty.".into());
            return cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        }
        view.save = Save::Saving;
        let guild_id = view.guild_id.clone();
        let body = patch_body(&channel, &draft);
        let mut requests: Vec<(Method, String, Option<Value>)> = Vec::new();
        if !body.is_empty() {
            requests.push((Method::PATCH, format!("/channels/{}", channel.id), Some(Value::Object(body))));
        }
        requests.extend(overwrite_ops(&channel.overwrites, &draft.overwrites).iter().map(|op| op.request(&channel.id)));
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
        cx.spawn(async move |this, cx| {
            let mut failed = None;
            for (method, path, body) in requests {
                if let Err(error) = client.call(method, path, body).await {
                    failed = Some(error);
                    break;
                }
            }
            let fresh = client.call(Method::GET, format!("/channels/{}", channel.id), None).await.ok().and_then(|v| parse_channel(&v, &guild_id));
            this.update(cx, |this, cx| {
                if let Some(fresh) = fresh.clone() {
                    this.on_event(Event::ChannelUpsert { guild_id: guild_id.clone(), channel: fresh }, cx);
                }
                let Some(view) = this.channel_settings.as_mut().filter(|v| v.channel_id == channel.id) else { return };
                match failed {
                    Some(error) => view.save = Save::Failed(error),
                    None => {
                        view.save = Save::Idle;
                        if let Some(fresh) = &fresh {
                            view.draft = Draft { name: view.draft.name.clone(), topic: view.draft.topic.clone(), ..Draft::of(fresh) };
                        }
                        if close_after {
                            this.channel_settings = None;
                        }
                    }
                }
                cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request that ends when Discord answers the save, holding only a WeakEntity
    }

    pub(crate) fn render_channel_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let channel = self.settings_channel().cloned()?;
        let view = self.channel_settings.as_ref()?;
        let (page, scroll, guild_id) = (view.page, view.scroll.clone(), view.guild_id.clone());
        let sections: Vec<AnyElement> = match page {
            Page::Overview => self.overview_page(&channel, window, cx),
            Page::Permissions => self.permissions_page(&channel, &guild_id, window, cx),
            Page::Invites => self.invites_page(cx),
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(view) = &mut this.channel_settings {
                            (view.page, view.select, view.asking_delete) = (page, None, false);
                            view.scroll.set_offset(Default::default());
                        }
                        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                    }))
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
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(view) = &mut this.channel_settings {
                        view.asking_delete = !view.asking_delete;
                    }
                    cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                }))
        });
        let ask = if view.asking_delete { Some(self.delete_ask(channel, cx).into_any_element()) } else { None };
        let rule = div().flex_none().px_2p5().py_2().child(ui::Separator::new().w_full());
        let search = div().flex_none().pb_3().child(ui::InputGroup::search("channel-settings-search", &view.search, cx));
        let query = view.search.read(cx).value().to_string();
        let items = if query.trim().is_empty() { items } else { self.channel_setting_results(channel, guild_id, &query, cx) };
        ui::settings_sidebar("channel-settings-nav", &self.settings_nav_scroll, cx)
            .child(head)
            .child(search)
            .children(items)
            .child(rule)
            .children(delete)
            .children(ask)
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
        let Some(view) = &mut self.channel_settings else { return };
        (view.page, view.select, view.asking_delete) = (setting.page, None, false);
        view.scroll.set_offset(Default::default());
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

    // Delete asks in place, as Log out does in settings: what goes, then Keep or Delete.
    fn delete_ask(&self, channel: &Channel, cx: &mut Context<Self>) -> impl IntoElement {
        let id = channel.id.clone();
        let what = if channel.kind == ChannelKind::Category { format!("Delete the {} category? Its channels stay, without a category.", channel.name) } else { format!("Delete #{}? Its messages go with it. This can't be undone.", channel.name) };
        ui::col()
            .my_1() // lint-allow(raw-margin): optical space around the inline ask in the nav list, whose column sets no gap
            .p_2p5()
            .squircle(ui::RADIUS_MD)
            .bg(palette::danger().opacity(0.1))
            .gap_2()
            .child(div().text_color(palette::strong(cx)).child(what))
            .child(
                ui::row().items_stretch()
                    .gap_2()
                    .child(ui::Button::new("cs-delete-keep").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).flex_1().child("Keep").on_click(cx.listener(|this, _, _, cx| {
                        if let Some(view) = &mut this.channel_settings {
                            view.asking_delete = false;
                        }
                        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                    })))
                    .child(ui::Button::new("cs-delete-yes").variant(ui::ButtonVariant::Destructive).size(ui::ButtonSize::Sm).flex_1().child("Delete").on_click(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.rest(Method::DELETE, format!("/channels/{id}"), None, move |this, cx| {
                            this.on_event(Event::ChannelDelete { guild_id: this.channel_settings.as_ref().map(|v| v.guild_id.clone()).unwrap_or_default(), id: id.clone() }, cx);
                            this.channel_settings = None;
                        }, cx);
                    }))),
            )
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
            Select::Archive => self.edit_draft(cx, |d| d.props.archive_after = id.parse().unwrap_or(4320)),
            Select::Region => self.edit_draft(cx, |d| d.props.rtc_region = (!id.is_empty()).then(|| id.to_owned())),
            Select::AddRole => {
                let id = id.to_owned();
                self.edit_draft(cx, |d| {
                    if !d.overwrites.iter().any(|o| o.id == id) {
                        d.overwrites.push(Overwrite { id: id.clone(), ..Default::default() });
                    }
                });
                if let Some(view) = &mut self.channel_settings {
                    view.target = Some(id);
                }
            }
        }
    }

    // Floats over the page bottom while there's something to save, saving, or a refusal to show.
    fn save_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let view = self.channel_settings.as_ref()?;
        let dirty = self.channel_dirty(cx);
        if !dirty && view.save == Save::Idle {
            return None;
        }
        let saving = view.save == Save::Saving;
        let (glyph, ink, title, detail): (Glyph, _, &str, Option<String>) = match &view.save {
            Save::Failed(error) => (Glyph::WarningCircle, palette::danger_ink(cx), "Couldn't save", Some(error.clone())),
            Save::Saving => (Glyph::Pen, palette::muted(cx), "Saving…", None),
            Save::Idle if view.closing => (Glyph::Pen, palette::accent_ink(cx), "Save before you close?", Some("Your changes are lost otherwise.".into())),
            Save::Idle => (Glyph::Pen, palette::muted(cx), "Unsaved changes", None),
        };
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
        let save = ui::Button::new("cs-save").loading(saving.then_some("Saving")).child("Save changes").on_click(cx.listener(move |this, _, _, cx| this.save_channel_settings(closing, cx)));
        let bar = ui::Popover::bar("cs-savebar", cx)
            .child(div().text_color(ink).flex_none().child(Icon::new(glyph).size(ui::ICON_XL)))
            .child(
                ui::col().min_h_0()
                    .flex_1()
                    .child(div().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(title))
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

fn load_list<T>(result: Result<Value, String>, parse: fn(&Value) -> Option<T>) -> Load<Vec<T>> {
    match result {
        Ok(v) => Load::Ready(v.as_array().into_iter().flatten().filter_map(parse).collect()),
        Err(e) => Load::Failed(e),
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
