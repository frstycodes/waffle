// Announcement channels (docs/discord-announcements-re.md; design/explore-forums-announcements-events.html,
// #publish and #follow): Publish from the hover toolbar, the message menu and the bump under a fresh message,
// with its confirm and rate-limit alert; Follow from the header or the blocker that replaces the composer, with
// its destination dialog and success card; how a crosspost reads in the following server; the copy that warns
// before a published message is edited or deleted, and its 3-an-hour edit limit; the source server's card a
// crosspost's author opens; the Channels Followed list on the Integrations page, with Unfollow.
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use gpui_kit::{AnyElement, Context, Div, FontWeight, MouseButton, Pixels, Point, SharedString, Window, div, prelude::*, px};
use rand::seq::SliceRandom;
use crate::ui::Icon;
use crate::discord::Method;
use serde_json::{Value, json};

use crate::{
    Waffle,
    channel_settings::Load,
    discord::{CDN, Channel, ChannelKind, Guild, Message, SendState, perm},
    icons::Glyph,
    menu::{Entry, item},
    overlays::backdrop,
    palette::{self, Level},
    ui::{self, RADIUS_MD, Squircle},
};

mod edit;
mod follow;
mod views;

pub(crate) use views::{publish_bump, publish_button, server_tag, source_deleted, source_trigger};
use follow::Follow;
use views::{alert_dialog, dialog_title, followed_dialog, footer, quota};

const ANNOUNCEMENT: u8 = 5;
const NEWS: &str = "NEWS";
const EPHEMERAL: u64 = 1 << 6;
// Discord's publish cap per channel, from its 429 copy.
const PUBLISH_LIMIT: usize = 10;
const HOUR: Duration = Duration::from_secs(60 * 60);
// The blocker's follower line shows from this many viewers, rounded down to the thousand.
const FOLLOWING_FLOOR: u64 = 1000;
const TOO_MANY_WEBHOOKS: u64 = 30007;
const EDIT_RATE_LIMITED: u64 = 20022;
// Discord's webhook type for a channel follow: what Unfollow deletes.
const FOLLOWER_WEBHOOK: u64 = 2;
// Discord's own community-updates server, and the author its official messages come from: their crossposts
// read OFFICIAL, not SERVER (the web client's module 124759).
const COMMUNITY_UPDATES_GUILD: &str = "667560445975986187";
const COMMUNITY_UPDATES_AUTHOR: &str = "669627189624307712";
const SOURCE_CARD_WIDTH: f32 = 300.;
// The follow bar's minimum height, as tall as the composer it replaces.
const BLOCKER_HEIGHT: f32 = 56.;
const DIALOG_WIDTH: f32 = 440.;
const ADJECTIVES: [&str; 10] = ["spiffy", "good", "dapper", "swanky", "snazzy", "dandy", "cozy", "nifty", "neato", "lively"];

const EDIT_BODY: &str = "This message will also be updated in all servers following this channel. It may take some time before all servers are updated.";
const DELETE_BODY: &str = "This message will be deleted in all servers following this channel. It may take some time before it's removed from all servers.";
const SOMETHING_WRONG: &str = "Sorry, something went wrong.";
const TOO_MANY_WEBHOOKS_TEXT: &str = "The selected channel has too many webhooks. Please remove a webhook or select another channel.";
const UNFOLLOW_BODY: &str = "Are you sure you want to unfollow this channel? You can refollow it in the future by visiting the server it's from.";
const UNFOLLOW_FAILED: &str = "Error Removing Followed Channel";
const INTERNAL_ERROR: &str = "An internal server error has occurred.";
const ALERT_TITLE: &str = "Uh-oh, a pop up box.";
const FOLLOW_FAILED: &str = "Failed to follow the channel, please try again.";
const NO_WEBHOOK_SERVERS: &str = "Uh oh, you don't have webhook permissions in any server you're in. Ask your server admin to give you the permission or ask them to come follow themselves!";

#[derive(Default)]
pub(crate) struct Announcements {
    // Messages showing "Share with your followers!"; switching channels clears them, as Discord's store does.
    bumps: HashSet<String>,
    // ponytail: only Waffle's own publishes, per channel, so the hourly count runs low when other moderators
    // publish too; Discord exposes no remaining count.
    published: HashMap<String, Vec<Instant>>, // lint-allow(unbounded-growth): one entry per announcement channel you publish in, a few dozen at most
    // Follower stats by channel and when they were asked for; Discord refetches after an hour.
    stats: HashMap<String, (Instant, FollowerStats)>,
    dialog: Option<Dialog>,
    // Each server's Channels Followed, from its Integrations page's webhook list.
    followed: HashMap<String, Load<Vec<Followed>>>, // lint-allow(unbounded-growth): one entry per server whose Integrations page was opened, a few dozen at most
    source_card: Option<SourceCard>,
}

// A channel this server follows: a type-2 webhook posting another server's announcements into `channel_id`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Followed {
    id: String,
    name: String,
    channel_id: String,
    source_guild: String,
    source_icon: Option<String>,
    source_channel: String,
}

// Who a crosspost came from, read off the message: its reference and the webhook's "<Server> #<channel>" name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Source {
    guild_id: String,
    channel_id: String,
    name: String,
    channel: String,
    avatar: String,
    official: bool,
}

struct SourceCard {
    source: Source,
    at: Point<Pixels>,
}

#[derive(Clone, Copy, Default)]
struct FollowerStats {
    guilds_following: Option<u64>,
    users_seen_ever: Option<u64>,
}

enum Dialog {
    Publish { message: Box<Message>, publishing: bool },
    // What went wrong, under its title and an Okay.
    Alert { title: &'static str, body: String },
    Follow(Box<Follow>),
    Followed(&'static str),
}

// What a message row needs to offer Publish: the channel is an announcement channel in a NEWS server, and
// what you may do in it.
#[derive(Clone, Default)]
pub(crate) struct Newsroom {
    followable: bool,
    can_send: bool,
    manage: bool,
    bumps: HashSet<String>,
}

impl Newsroom {
    // Discord's `canPublish`: Send Messages, and your own message or Manage Messages.
    pub(crate) fn can_publish(&self, message: &Message, mine: bool) -> bool {
        self.followable && self.can_send && (mine || self.manage) && publishable(message)
    }

    fn shows_bump(&self, message: &Message, mine: bool) -> bool {
        self.bumps.contains(&message.id) && !published(message) && self.can_publish(message, mine)
    }
}

// Discord's publishable message: a sent DEFAULT message, not a poll, ephemeral or a forward.
pub(crate) fn publishable(message: &Message) -> bool {
    message.state == SendState::Sent && message.kind == 0 && message.poll.is_none() && message.flags & EPHEMERAL == 0 && message.forward.is_none()
}

pub(crate) fn published(message: &Message) -> bool {
    message.flags & Message::CROSSPOSTED != 0
}

pub(crate) fn is_crosspost(message: &Message) -> bool {
    message.flags & Message::IS_CROSSPOST != 0
}

fn has_news(guild: &Guild) -> bool {
    guild.features.iter().any(|f| f == NEWS)
}

fn followable(guild: &Guild, channel: &Channel) -> bool {
    channel.raw_type == ANNOUNCEMENT && has_news(guild)
}

// Discord's Announcement Channel switch: text and announcement channels in a NEWS server, but never its rules
// or community-updates channel.
pub(crate) fn offers_announcement_switch(guild: &Guild, channel: &Channel) -> bool {
    let reserved = [&guild.rules_channel_id, &guild.public_updates_channel_id].into_iter().any(|id| id.as_deref() == Some(channel.id.as_str()));
    has_news(guild) && matches!(channel.raw_type, 0 | ANNOUNCEMENT) && !reserved
}

pub(crate) fn is_follower_webhook(webhook: &Value) -> bool {
    webhook["type"].as_u64() == Some(FOLLOWER_WEBHOOK)
}

// Not verified: `source_guild.id` and `source_guild.icon`; Discord's client reads only the two names.
fn parse_followed(webhook: &Value) -> Option<Followed> {
    if !is_follower_webhook(webhook) {
        return None;
    }
    let source = &webhook["source_guild"];
    let source_icon = source["id"].as_str().zip(source["icon"].as_str()).map(|(id, hash)| format!("{CDN}/icons/{id}/{hash}.png?size=96"));
    Some(Followed {
        id: webhook["id"].as_str()?.to_owned(),
        name: webhook["name"].as_str().unwrap_or("Followed channel").to_owned(),
        channel_id: webhook["channel_id"].as_str().unwrap_or_default().to_owned(),
        source_guild: source["name"].as_str().unwrap_or("Unknown server").to_owned(),
        source_icon,
        source_channel: webhook["source_channel"]["name"].as_str().unwrap_or("announcements").to_owned(),
    })
}

// Discord's client takes the server's name as everything before the last space; the channel is the last word.
fn split_author(name: &str) -> (&str, &str) {
    match name.rsplit_once(' ') {
        Some((server, channel)) => (server, channel.trim_start_matches('#')),
        None => (name, ""),
    }
}

impl Source {
    fn of(message: &Message) -> Option<Source> {
        if !is_crosspost(message) {
            return None;
        }
        let from = message.crosspost_from.as_ref()?;
        let (name, channel) = split_author(&message.author.name);
        Some(Source {
            guild_id: from.guild_id.clone(),
            channel_id: from.channel_id.clone(),
            name: name.to_owned(),
            channel: channel.to_owned(),
            avatar: message.author.avatar.clone(),
            official: is_official(message),
        })
    }
}

fn is_official(message: &Message) -> bool {
    let from_updates = is_crosspost(message) && message.crosspost_from.as_ref().is_some_and(|f| f.guild_id == COMMUNITY_UPDATES_GUILD);
    from_updates || message.author.id == COMMUNITY_UPDATES_AUTHOR
}

// Discord's 429 math for publishing: whole minutes, rounded down.
pub(crate) fn retry_minutes(body: &Value) -> u64 {
    (body["retry_after"].as_f64().unwrap_or(0.).max(0.) / 60.).floor() as u64
}

// The 20022 alert's math for editing a published message: whole minutes, rounded up.
fn edit_retry_minutes(body: &Value) -> u64 {
    (body["retry_after"].as_f64().unwrap_or(0.).max(0.) / 60.).ceil() as u64
}

fn edit_rate_limited(minutes: u64) -> String {
    format!("To keep announcements speedy, published messages can only be edited 3 times per hour. Please try again in {}.", plural(minutes, "minute"))
}

// The minutes to wait when a failed edit was Discord's 3-an-hour limit.
fn edit_limit(result: &Result<(u16, Value), String>) -> Option<u64> {
    let Ok((_, body)) = result else { return None };
    (body["code"].as_u64() == Some(EDIT_RATE_LIMITED)).then(|| edit_retry_minutes(body))
}

fn rate_limited(minutes: u64) -> String {
    format!("You've reached your 10 published messages per-hour limit. But we love the enthusiasm, so please try again in {}.", plural(minutes, "minute"))
}

// What deleting a message asks: a published one is deleted in every following server too.
pub(crate) fn delete_body(message: &Message) -> &'static str {
    if published(message) { DELETE_BODY } else { "Are you sure you want to delete this message?" }
}

fn plural(n: u64, noun: &str) -> String {
    format!("{} {noun}{}", thousands(n), if n == 1 { "" } else { "s" })
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// Not verified: the wire names; Discord's client reads them as `guildsFollowing` and `usersSeenEver`.
fn parse_stats(body: &Value) -> FollowerStats {
    let read = |snake: &str, camel: &str| body[snake].as_u64().or(body[camel].as_u64());
    FollowerStats { guilds_following: read("guilds_following", "guildsFollowing"), users_seen_ever: read("users_seen_ever", "usersSeenEver") }
}

// The confirm's body, with the server count in bold once it's known.
fn publish_text(guilds_following: Option<u64>) -> Vec<(String, bool)> {
    let tail = "You can edit or delete this message later, and it will update correspondingly in each following server.";
    match guilds_following {
        Some(n) => vec![("This message will be sent to ".into(), false), (plural(n, "server"), true), (format!(" following this channel. {tail}"), false)],
        None => vec![(format!("This message will be sent to all servers following this channel. {tail}"), false)],
    }
}

// "Over 2,000 other people are also following.", from 1,000 viewers on.
fn following_line(stats: FollowerStats) -> Option<String> {
    let seen = stats.users_seen_ever.filter(|n| *n >= FOLLOWING_FLOOR)?;
    Some(format!("Over {} other people are also following.", thousands(seen / 1000 * 1000)))
}

// A new server's channel: the one named general, else the first.
fn default_channel(channels: &[&Channel]) -> Option<String> {
    channels.iter().find(|c| c.name == "general").or(channels.first()).map(|c| c.id.clone())
}

fn succeeded(result: &Result<(u16, Value), String>) -> bool {
    matches!(result, Ok((status, _)) if (200..300).contains(status))
}

impl Waffle {
    fn channel_by_id(&self, id: &str) -> Option<(&Guild, &Channel)> {
        self.guilds.iter().find_map(|g| Some((g, g.channel(id)?)))
    }

    pub(crate) fn newsroom(&self, channel: Option<&Channel>) -> Newsroom {
        let Some((guild, channel)) = channel.and_then(|c| self.channel_by_id(&c.id)) else { return Newsroom::default() };
        if !followable(guild, channel) {
            return Newsroom::default();
        }
        let bits = guild.channel_permissions(self.my_id(), channel);
        Newsroom { followable: true, can_send: bits & perm::SEND_MESSAGES != 0, manage: bits & perm::MANAGE_MESSAGES != 0, bumps: self.announcements.bumps.clone() }
    }

    fn newsroom_of(&self, message: &Message) -> Newsroom {
        let channel = self.channel_by_id(&message.channel_id).map(|(_, c)| c.clone());
        self.newsroom(channel.as_ref())
    }

    // The message menu's Publish, or its disabled Published.
    pub(crate) fn publish_entry(&self, message: &Message) -> Option<Entry> {
        let mine = message.author.id == self.my_id();
        if !self.newsroom_of(message).can_publish(message, mine) {
            return None;
        }
        if published(message) {
            return Some(item("Published", |_, _, _| {}).icon(Glyph::Megaphone).disabled().entry());
        }
        let m = message.clone();
        Some(item("Publish", move |this, _, cx| this.open_publish(m.clone(), cx)).icon(Glyph::Megaphone).entry())
    }

    // MESSAGE_CREATE: the bump goes under a message you may publish, unless this channel's was turned off.
    pub(crate) fn offer_publish_bump(&mut self, message: &Message) {
        if self.prefs.publish_bump_hidden.contains(&message.channel_id) || published(message) {
            return;
        }
        let mine = message.author.id == self.my_id();
        if self.newsroom_of(message).can_publish(message, mine) {
            self.announcements.bumps.insert(message.id.clone());
        }
    }

    pub(crate) fn announcement_channel_opened(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        self.announcements.bumps.clear();
        if self.newsroom(Some(channel)).followable {
            self.fetch_follower_stats(&channel.id, cx);
        }
    }

    fn fetch_follower_stats(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        if self.announcements.stats.get(channel_id).is_some_and(|(asked, _)| asked.elapsed() < HOUR) {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        self.announcements.stats.insert(channel_id.to_owned(), (Instant::now(), FollowerStats::default()));
        let id = channel_id.to_owned();
        cx.spawn(async move |this, cx| {
            let Ok(body) = client.call(Method::GET, format!("/channels/{id}/follower-stats"), None).await else { return };
            this.update(cx, |this, cx| {
                this.announcements.stats.insert(id, (Instant::now(), parse_stats(&body)));
                cx.notify(); // lint-allow(global-notify): the follower count draws in the main column's follow bar and in the Overlays view's dialogs
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    fn follower_stats(&self, channel_id: &str) -> FollowerStats {
        self.announcements.stats.get(channel_id).map(|(_, stats)| *stats).unwrap_or_default()
    }

    fn published_this_hour(&self, channel_id: &str) -> usize {
        self.announcements.published.get(channel_id).map_or(0, |times| times.iter().filter(|t| t.elapsed() < HOUR).count())
    }

    pub(crate) fn open_publish(&mut self, message: Message, cx: &mut Context<Self>) {
        self.announcements.bumps.remove(&message.id);
        self.fetch_follower_stats(&message.channel_id, cx);
        self.announcements.dialog = Some(Dialog::Publish { message: Box::new(message), publishing: false });
        self.redraw_overlays(cx);
    }

    fn dismiss_publish_bump(&mut self, message_id: &str, cx: &mut Context<Self>) {
        self.announcements.bumps.remove(message_id);
        cx.notify(); // lint-allow(global-notify): a message's publish bump draws in the main column and a thread's side panel
    }

    fn hide_publish_bumps(&mut self, channel_id: String, cx: &mut Context<Self>) {
        let in_channel: Vec<String> = self.feeds.get(&channel_id).map(|f| f.messages.iter().map(|m| m.id.clone()).collect()).unwrap_or_default();
        self.announcements.bumps.retain(|id| !in_channel.contains(id));
        if !self.prefs.publish_bump_hidden.contains(&channel_id) {
            self.prefs.publish_bump_hidden.push(channel_id);
            self.prefs.save();
        }
        cx.notify(); // lint-allow(global-notify): a message's publish bump draws in the main column and a thread's side panel
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(Dialog::Publish { message, publishing }) = &mut self.announcements.dialog else { return };
        if *publishing {
            return;
        }
        *publishing = true;
        let message = (**message).clone();
        cx.spawn(async move |this, cx| {
            let result = client.call_raw(Method::POST, format!("/channels/{}/messages/{}/crosspost", message.channel_id, message.id), None).await;
            this.update(cx, |this, cx| {
                this.settle_publish(&message, result);
                cx.notify(); // lint-allow(global-notify): the dialog is drawn by the Overlays view and the message's published state in the main column and side panel
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    // The CROSSPOSTED flag shows at once; Discord's MESSAGE_UPDATE carries it too.
    fn settle_publish(&mut self, message: &Message, result: Result<(u16, Value), String>) {
        self.announcements.dialog = match result {
            Ok((status, _)) if (200..300).contains(&status) => {
                self.announcements.published.entry(message.channel_id.clone()).or_default().push(Instant::now());
                if let Some(m) = self.message_mut(&message.channel_id, &message.id) {
                    m.flags |= Message::CROSSPOSTED;
                }
                None
            }
            Ok((429, body)) => Some(Dialog::Alert { title: ALERT_TITLE, body: rate_limited(retry_minutes(&body)) }),
            _ => Some(Dialog::Alert { title: ALERT_TITLE, body: SOMETHING_WRONG.into() }),
        };
    }

    // Saving an edit to a published message asks first, in Discord's words.
    pub(crate) fn save_edit(&mut self, original: Message, content: String, cx: &mut Context<Self>) {
        if !published(&original) {
            return self.edit(original, content, cx);
        }
        self.confirm("Are you sure?", EDIT_BODY, "Confirm", move |this, _, cx| this.edit_published(original.clone(), content.clone(), cx), cx);
        if let Some(dialog) = &mut self.dialog {
            dialog.danger = false;
        }
    }

    // As `edit`, but sent once with no retry so Discord's 3-an-hour limit (20022) reaches its own alert.
    fn edit_published(&mut self, original: Message, content: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        if let Some(m) = self.message_mut(&original.channel_id, &original.id) {
            (m.content, m.edited) = (content.clone(), true);
        }
        cx.spawn(async move |this, cx| {
            let result = client.call_raw(Method::PATCH, format!("/channels/{}/messages/{}", original.channel_id, original.id), Some(json!({ "content": content }))).await;
            if succeeded(&result) {
                return;
            }
            this.update(cx, |this, cx| {
                this.settle_failed_edit(original, &result, cx);
                cx.notify(); // lint-allow(global-notify): the dialog is drawn by the Overlays view and the message's published state in the main column and side panel
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        cx.notify(); // lint-allow(global-notify): a message's publish bump draws in the main column and a thread's side panel
    }

    fn settle_failed_edit(&mut self, original: Message, result: &Result<(u16, Value), String>, cx: &mut Context<Self>) {
        self.edit_failed(&original, "Couldn't save your edit", cx);
        if let Some(minutes) = edit_limit(result) {
            self.announcements.dialog = Some(Dialog::Alert { title: "You are being rate limited.", body: edit_rate_limited(minutes) });
        }
    }

    pub(crate) fn store_followed_channels(&mut self, guild_id: String, result: &Result<Value, String>) {
        let list = match result {
            Ok(body) => Load::Ready(body.as_array().into_iter().flatten().filter_map(parse_followed).collect()),
            Err(error) => Load::Failed(error.clone()),
        };
        self.announcements.followed.insert(guild_id, list);
    }

    // One channel's follows, read from its own webhooks, in place of what the server's list had for it.
    pub(crate) fn store_channel_follows(&mut self, guild_id: String, channel_id: &str, result: &Result<Value, String>) {
        let Ok(body) = result else { return };
        let fresh = body.as_array().into_iter().flatten().filter_map(parse_followed);
        let list = self.announcements.followed.entry(guild_id).or_insert_with(|| Load::Ready(Vec::new()));
        let mut kept = match std::mem::replace(list, Load::Loading) {
            Load::Ready(all) => all,
            Load::Loading | Load::Failed(_) => Vec::new(),
        };
        kept.retain(|f| f.channel_id != channel_id);
        kept.extend(fresh);
        *list = Load::Ready(kept);
    }

    fn ask_unfollow(&mut self, guild_id: String, followed: Followed, cx: &mut Context<Self>) {
        let title = format!("Unfollow {}", followed.name);
        self.confirm(title, UNFOLLOW_BODY, "Unfollow", move |this, _, cx| this.unfollow(guild_id.clone(), followed.id.clone(), cx), cx);
    }

    // Unfollowing deletes the follow's webhook in this server.
    fn unfollow(&mut self, guild_id: String, webhook_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = client.call_raw(Method::DELETE, format!("/webhooks/{webhook_id}"), None).await;
            this.update(cx, |this, cx| {
                this.settle_unfollow(&guild_id, &webhook_id, &result);
                cx.notify(); // lint-allow(global-notify): the Integrations page and the alert dialog are drawn outside the columns, by the settings window and the Overlays view
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
    }

    fn settle_unfollow(&mut self, guild_id: &str, webhook_id: &str, result: &Result<(u16, Value), String>) {
        if !succeeded(result) {
            self.announcements.dialog = Some(Dialog::Alert { title: UNFOLLOW_FAILED, body: INTERNAL_ERROR.into() });
            return;
        }
        if let Some(Load::Ready(list)) = self.announcements.followed.get_mut(guild_id) {
            list.retain(|f| f.id != webhook_id);
        }
    }

    // The Integrations page's Channels Followed: each follow with where it posts, and Unfollow. `into` keeps one channel's.
    pub(crate) fn followed_channels_group(&self, guild_id: &str, into: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = match self.announcements.followed.get(guild_id) {
            None | Some(Load::Loading) => vec![crate::server_settings::view::loading_rows()],
            Some(Load::Failed(error)) => vec![crate::server_settings::view::failed("Couldn't load followed channels", error, cx)],
            Some(Load::Ready(list)) if !list.iter().any(|f| into.is_none_or(|id| f.channel_id == id)) => vec![ui::Item::setting("ss-followed-empty", false, cx).child(ui::settings_text("No Channels Followed", None::<String>, cx)).into_any_element()],
            Some(Load::Ready(list)) => list.iter().filter(|f| into.is_none_or(|id| f.channel_id == id)).enumerate().map(|(i, followed)| self.followed_row(guild_id, followed, i > 0, cx)).collect(),
        };
        ui::settings_group("Channels Followed", cx).child(ui::Card::new(cx).id("ss-followed").children(rows)).into_any_element()
    }

    fn followed_row(&self, guild_id: &str, followed: &Followed, line: bool, cx: &mut Context<Self>) -> AnyElement {
        let into = self.channel_by_id(&followed.channel_id).map(|(_, c)| format!(", into #{}", c.name)).unwrap_or_default();
        let detail = format!("#{} from {}{into}", followed.source_channel, followed.source_guild);
        let (guild, target) = (guild_id.to_owned(), followed.clone());
        let edit = ui::Button::new(SharedString::from(format!("ss-followed-edit-{}", followed.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Pen).tooltip_text("Edit").on_click(cx.listener(move |this, _, window, cx| this.edit_followed(&guild, &target, window, cx)));
        let (guild, target) = (guild_id.to_owned(), followed.clone());
        let unfollow = ui::Button::new(SharedString::from(format!("ss-unfollow-{}", followed.id))).variant(ui::ButtonVariant::Secondary)
            
            .child("Unfollow")
            .on_click(cx.listener(move |this, _, _, cx| this.ask_unfollow(guild.clone(), target.clone(), cx)));
        ui::Item::setting(SharedString::from(format!("ss-followed-{}", followed.id)), line, cx)
            .child(ui::server_tile(followed.source_icon.as_deref(), &followed.source_guild, 32., cx))
            .child(ui::settings_text(followed.name.clone(), Some(detail), cx))
            .child(edit)
            .child(unfollow)
            .into_any_element()
    }

    fn open_source_card(&mut self, source: Source, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.announcements.source_card = Some(SourceCard { source, at });
        self.redraw_overlays(cx);
    }

    // Go to Server for a server you're in: its source channel when you can see it, else the server.
    fn go_to_source(&mut self, source: &Source, window: &mut Window, cx: &mut Context<Self>) {
        self.announcements.source_card = None;
        let me = self.my_id().to_owned();
        let Some(guild) = self.guilds.iter().find(|g| g.id == source.guild_id) else { return };
        let channel = guild.channel(&source.channel_id).filter(|c| guild.can_view(&me, c)).cloned();
        if self.guild_id.as_deref() != Some(source.guild_id.as_str()) {
            self.open_guild(Some(source.guild_id.clone()), window, cx);
        }
        if let Some(channel) = channel {
            self.open_channel(channel, window, cx);
        }
        cx.notify(); // lint-allow(global-notify): opening a server and channel changes what every column draws
    }

    // The source server's card: its icon and name, the followed channel, and the way there.
    fn source_card_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.announcements.source_card.as_ref()?;
        let source = card.source.clone();
        let member = self.guilds.iter().find(|g| g.id == source.guild_id);
        let name: SharedString = member.map_or(source.name.clone(), |g| g.name.clone()).into();
        let icon = member.map_or(Some(source.avatar.clone()).filter(|a| !a.is_empty()), |g| g.icon.clone());
        let head = ui::row()
            .gap_3()
            .child(ui::server_tile(icon.as_deref(), &name, 48., cx))
            .child(
                ui::col()
                    .gap_1()
                    .child(ui::row().gap_1p5().child(ui::line(name.clone()).font_weight(FontWeight::SEMIBOLD).text_color(palette::strong(cx))).child(ui::Badge::new(if source.official { "Official" } else { "Server" }).variant(ui::BadgeVariant::Accent)))
                    .child(ui::row().gap_1().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(Icon::new(Glyph::Megaphone).size(ui::ICON_SM)).child(ui::line(source.channel.clone()))),
            );
        let action = match member {
            Some(_) => ui::Button::new("source-card-go").w_full().child("Go to Server").on_click(cx.listener(move |this, _, window, cx| this.go_to_source(&source, window, cx))),
            // It opens to look around first; its notice bar holds the way in.
            None => {
                let guild_id = source.guild_id.clone();
                ui::Button::new("source-card-join").w_full().child("Join Server").on_click(cx.listener(move |this, _, _, cx| {
                    this.announcements.source_card = None;
                    this.redraw_overlays(cx);
                    this.preview_guild(guild_id.clone(), cx);
                }))
            }
        };
        let surface = ui::PopoverContent::new(cx)
            .id("source-card")
            .occlude()
            .w(px(SOURCE_CARD_WIDTH))
            .p_4()
            .gap_4()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(head)
            .child(action);
        let viewport = window.viewport_size();
        let right = f32::from(card.at.x) + SOURCE_CARD_WIDTH + 8. > f32::from(viewport.width);
        let rise = ui::rise(surface.transform_origin(ui::corner(right, false)), "source-card-rise", std::time::Duration::ZERO);
        // lint-allow(raw-floating): placed inside the overlay backdrop, which already occludes; the card occludes itself.
        let placed = gpui_kit::anchored().position(card.at).snap_to_window_with_margin(ui::FLOAT_EDGES).child(rise);
        Some(crate::overlays::backdrop("source-card-backdrop", cx).child(placed).into_any_element())
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_announcement_stats(&mut self, channel_id: &str, publishes: usize) {
        self.announcements.stats.insert(channel_id.into(), (Instant::now(), FollowerStats { guilds_following: Some(12), users_seen_ever: Some(2_480) }));
        self.announcements.published.insert(channel_id.into(), vec![Instant::now(); publishes]);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_publish_limit(&mut self, retry_after: f64) {
        self.announcements.dialog = Some(Dialog::Alert { title: ALERT_TITLE, body: rate_limited(retry_minutes(&json!({ "retry_after": retry_after }))) });
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_followed_channels(&mut self, guild_id: &str, webhooks: Value) {
        self.store_followed_channels(guild_id.to_owned(), &Ok(webhooks));
    }

    #[cfg(debug_assertions)]
    pub(crate) fn demo_source_card(&mut self, message: &Message, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(source) = Source::of(message) {
            self.open_source_card(source, at, cx);
        }
    }

    pub(crate) fn dismiss_announcement_dialog(&mut self) -> bool {
        self.announcements.dialog.take().is_some() | self.announcements.source_card.take().is_some()
    }

    fn close_announcement_dialog(&mut self, cx: &mut Context<Self>) {
        self.announcements.dialog = None;
        self.redraw_overlays(cx);
    }

    // The header's Follow, on announcement channels in NEWS servers; members see it too.
    pub(crate) fn follow_button(&self, channel: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.newsroom(Some(channel)).followable {
            return None;
        }
        let source = channel.clone();
        Some(
            ui::Button::new("follow-button").variant(ui::ButtonVariant::Secondary)
                
                .occlude()
                .child(Icon::new(Glyph::Plus).size(ui::ICON_MD))
                .child("Follow")
                .on_click(cx.listener(move |this, _, window, cx| this.open_follow(source.clone(), window, cx)))
                .into_any_element(),
        )
    }

    // In place of the composer for someone who can't post here: Follow, and how many already do.
    pub(crate) fn follow_blocker(&self, channel: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        let newsroom = self.newsroom(Some(channel));
        if !newsroom.followable || newsroom.can_send {
            return None;
        }
        let source = channel.clone();
        let text = ui::col().min_h_0()
            .flex_1()
            .child(div().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child("Follow to get this channel's updates in your own server."))
            .children(following_line(self.follower_stats(&channel.id)).map(|line| div().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child(line)));
        let card = ui::Alert::strip(ui::StripFill::Raised, cx)
            .id("follow-blocker")
            .occlude()
            .min_h(px(BLOCKER_HEIGHT))
            .py_2p5()
            .pl_4()
            .gap_3()
            .child(Icon::new(Glyph::Megaphone).size(ui::ICON_XL).text_color(palette::muted(cx)))
            .child(text)
            .children(self.previewing(self.guild_id.as_ref()).then(|| self.join_previewed_button("follow-blocker-join", cx)))
            .child(ui::Button::new("follow-blocker-button").child("Follow").on_click(cx.listener(move |this, _, window, cx| this.open_follow(source.clone(), window, cx))));
        Some(div().absolute().left_0().right_0().bottom_0().px_4().pb_2().child(card).into_any_element())
    }

    pub(crate) fn announcement_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(dialog) = self.announcements.dialog.as_ref() else { return self.source_card_overlay(window, cx) };
        let (width, body) = match dialog {
            Dialog::Publish { message, publishing } => (DIALOG_WIDTH, self.publish_dialog(message, *publishing, cx)),
            Dialog::Alert { title, body } => (DIALOG_WIDTH, alert_dialog(title, body.clone(), cx)),
            Dialog::Follow(follow) => (follow::FOLLOW_WIDTH, self.follow_dialog(follow, cx)),
            Dialog::Followed(adjective) => (DIALOG_WIDTH, followed_dialog(adjective, cx)),
        };
        Some(ui::Dialog::modal(backdrop("announcement-backdrop", cx), ui::Dialog::new("announcement-dialog", width, body, window, cx), cx))
    }

    fn publish_dialog(&self, message: &Message, publishing: bool, cx: &mut Context<Self>) -> Div {
        let text = publish_text(self.follower_stats(&message.channel_id).guilds_following);
        ui::DialogContent::new()
            .child(dialog_title("Are you sure?", cx))
            .child(div().line_height(ui::LINE_SM).text_color(palette::muted(cx)).child(crate::chat::emphasised(&text, palette::strong(cx))))
            .child(quota(self.published_this_hour(&message.channel_id), cx))
            .child(
                footer()
                    .child(self.cancel_button("publish-cancel", cx))
                    .child(ui::Button::new("publish-confirm").loading(publishing.then_some("Publishing…")).child("Confirm").on_click(cx.listener(|this, _, _, cx| this.publish(cx)))),
            )
    }

    fn cancel_button(&self, id: &'static str, cx: &mut Context<Self>) -> ui::Button {
        ui::Button::new(id).variant(ui::ButtonVariant::Secondary).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_announcement_dialog(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_rounds_down_to_minutes() {
        assert_eq!(retry_minutes(&json!({ "retry_after": 1415.3 })), 23);
        assert_eq!(retry_minutes(&json!({ "retry_after": 59.9 })), 0);
        assert_eq!(retry_minutes(&json!({})), 0);
        assert!(rate_limited(23).ends_with("try again in 23 minutes."));
        assert!(rate_limited(1).ends_with("try again in 1 minute."));
    }

    #[test]
    fn publish_needs_a_plain_message_and_the_right_to_send() {
        let newsroom = Newsroom { followable: true, can_send: true, manage: false, bumps: HashSet::new() };
        let plain = Message { kind: 0, ..Default::default() };
        assert!(newsroom.can_publish(&plain, true));
        assert!(!newsroom.can_publish(&plain, false), "someone else's needs Manage Messages");
        assert!(Newsroom { manage: true, ..newsroom.clone() }.can_publish(&plain, false));
        assert!(!Newsroom { can_send: false, manage: true, ..newsroom.clone() }.can_publish(&plain, true));
        assert!(!Newsroom::default().can_publish(&plain, true), "not an announcement channel in a NEWS server");
        assert!(!newsroom.can_publish(&Message { kind: 19, ..Default::default() }, true), "replies aren't DEFAULT");
        assert!(!newsroom.can_publish(&Message { flags: EPHEMERAL, ..Default::default() }, true));
        assert!(!newsroom.can_publish(&Message { forward: Some(Box::default()), ..Default::default() }, true));
        assert!(!newsroom.can_publish(&Message { state: SendState::Sending, ..Default::default() }, true));
    }

    #[test]
    fn edit_limit_rounds_up_to_minutes() {
        let limited = |retry_after: f64| edit_limit(&Ok((429, json!({ "code": 20022, "retry_after": retry_after })))).map(edit_rate_limited);
        assert!(limited(61.).unwrap().ends_with("Please try again in 2 minutes."));
        assert!(limited(60.).unwrap().ends_with("Please try again in 1 minute."));
        assert!(limited(0.5).unwrap().ends_with("Please try again in 1 minute."));
        assert_eq!(edit_limit(&Ok((429, json!({ "code": 20028, "retry_after": 30. })))), None, "another 429 isn't the edit limit");
        assert_eq!(edit_limit(&Err("offline".into())), None);
    }

    #[test]
    fn announcement_switch_skips_rules_and_updates_channels() {
        let channel = |id: &str, kind: u8| crate::discord::parse_channel(&json!({ "id": id, "type": kind, "name": id }), "g").unwrap();
        let guild = Guild { features: vec![NEWS.into()], rules_channel_id: Some("rules".into()), public_updates_channel_id: Some("updates".into()), ..Default::default() };
        assert!(offers_announcement_switch(&guild, &channel("general", 0)));
        assert!(offers_announcement_switch(&guild, &channel("news", ANNOUNCEMENT)));
        assert!(!offers_announcement_switch(&guild, &channel("rules", 0)));
        assert!(!offers_announcement_switch(&guild, &channel("updates", ANNOUNCEMENT)));
        assert!(!offers_announcement_switch(&guild, &channel("voice", 2)));
        assert!(!offers_announcement_switch(&Guild { features: Vec::new(), ..guild.clone() }, &channel("general", 0)), "needs NEWS");
    }

    #[test]
    fn followed_channels_are_follower_webhooks() {
        let hooks = json!([
            { "id": "w1", "type": 1, "name": "Deploys", "channel_id": "c" },
            { "id": "w2", "type": 2, "name": "Bevy #announcements", "channel_id": "c", "source_guild": { "id": "g", "name": "Bevy", "icon": "abc" }, "source_channel": { "id": "s", "name": "announcements" } },
        ]);
        let followed: Vec<Followed> = hooks.as_array().unwrap().iter().filter_map(parse_followed).collect();
        assert_eq!(followed.len(), 1);
        assert_eq!((followed[0].source_guild.as_str(), followed[0].source_channel.as_str()), ("Bevy", "announcements"));
        assert_eq!(followed[0].source_icon.as_deref(), Some("https://cdn.discordapp.com/icons/g/abc.png?size=96"));
    }

    #[test]
    fn crosspost_author_names_its_server_and_channel() {
        assert_eq!(split_author("Night Owls Club #patch-notes"), ("Night Owls Club", "patch-notes"));
        assert_eq!(split_author("Solo"), ("Solo", ""));
        let from = |guild: &str| Some(crate::discord::CrosspostSource { guild_id: guild.into(), channel_id: "c".into() });
        let crosspost = Message { flags: Message::IS_CROSSPOST, crosspost_from: from("1"), ..Default::default() };
        assert!(!is_official(&crosspost));
        assert!(is_official(&Message { crosspost_from: from(COMMUNITY_UPDATES_GUILD), ..crosspost.clone() }));
        assert_eq!(Source::of(&Message { flags: 0, ..crosspost }), None, "only crossposts have a source");
    }

    #[test]
    fn follower_counts_read_like_discord() {
        assert_eq!(following_line(FollowerStats { users_seen_ever: Some(2_480), ..Default::default() }).as_deref(), Some("Over 2,000 other people are also following."));
        assert_eq!(following_line(FollowerStats { users_seen_ever: Some(999), ..Default::default() }), None);
        assert_eq!(publish_text(Some(1))[1].0, "1 server");
        assert_eq!(publish_text(Some(12))[1].0, "12 servers");
    }
}
