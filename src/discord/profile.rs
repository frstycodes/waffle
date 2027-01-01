use super::*;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Profile {
    pub username: String,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub banner: Option<String>,
    pub accent: Option<u32>,
    pub roles: Vec<String>,
    pub decoration: Option<String>,
    // The card's gradient, top to bottom (`user_profile.theme_colors`); None paints the plain surface.
    pub theme: Option<(u32, u32)>,
    pub badges: Vec<Badge>,
    pub mutual_friends: Vec<User>,
    pub mutual_friend_count: usize,
    pub mutual_server_count: usize,
    // The servers you share, each with their nickname there (`mutual_guilds[]`, `{id, nick}`).
    pub mutual_guilds: Vec<MutualGuild>,
    // Your private note on them (`GET /users/@me/notes/{id}`); None until fetched or when there is none.
    pub note: Option<String>,
    // The note couldn't be fetched, so `note` says nothing.
    #[serde(skip)]
    pub note_failed: bool,
    // They keep it to friends: some of it was left out.
    pub private: bool,
    // The account as it is everywhere, and what this server's profile of theirs changes about it.
    pub account: Option<Box<User>>,
    pub per_server: bool,
    // The app behind a bot.
    pub app: Option<BotApp>,
    pub server_name: Option<String>,
    pub server_avatar: Option<String>,
    // Icons standing for their games, for the demo; a real profile's come from its widgets.
    pub games: Vec<String>,
    // The Board, in their order.
    pub widgets: Vec<Widget>,
    pub linked_apps: Vec<LinkedApp>,
    // When they joined the server the profile was fetched for (`guild_member.joined_at`, ISO 8601).
    pub joined: Option<String>,
    pub connections: Vec<Connection>,
    // The profile effect they wear: its collectible's sku, resolved through `/collectibles-products/{sku}`.
    pub effect_sku: Option<String>,
    // The profile frame they wear (collectible type 3), and its layers once that product is fetched.
    pub frame_sku: Option<String>,
    #[serde(skip)]
    pub frame: Option<ProfileFrame>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BotApp {
    pub id: String,
    pub flags: u64,
    // Its own page to add it from; without one, Discord's, when it can be installed at all.
    pub install_url: Option<String>,
    pub installable: bool,
    pub terms: Option<String>,
    pub privacy: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MutualGuild {
    pub id: String,
    pub nick: Option<String>,
}

// One row of a profile's Recent activity, from their content outbox (`/content-inventory/users/{id}/outbox`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecentEntry {
    pub id: String,
    // Where it opens, and its cover.
    pub url: Option<String>,
    pub image: Option<String>,
    pub kind: RecentKind,
    // The game, show or track.
    pub title: String,
    // The episode, artist, or nothing for a game.
    pub subtitle: Option<String>,
    pub app_id: Option<String>,
    // Discord's traits: first time playing, one long session's hours, days in a row.
    pub first_time: bool,
    pub marathon_hours: Option<u64>,
    pub streak_days: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecentKind {
    #[default]
    Played,
    Watched,
    Listened,
    // An activity played inside Discord.
    Launched,
    // A custom status they set.
    Status,
}

// An account linked on their profile (`connected_accounts[]`); `kind` is Discord's platform type ("spotify").
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Connection {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub verified: bool,
    // `metadata.twitter_verified` == "1": X's own blue check, which Discord shows on its own seal.
    pub twitter_verified: bool,
    // `metadata`, as it came: what the service says about the account.
    #[serde(default)]
    pub about: Vec<(String, String)>,
}

impl Connection {
    pub fn parse(c: &Value) -> Option<Self> {
        let about = c["metadata"].as_object().into_iter().flatten();
        Some(Self {
            kind: c["type"].as_str()?.to_owned(),
            id: c["id"].as_str()?.to_owned(),
            name: c["name"].as_str().unwrap_or_default().to_owned(),
            verified: c["verified"].as_bool() == Some(true),
            twitter_verified: c["metadata"]["twitter_verified"].as_str() == Some("1"),
            about: about.filter_map(|(key, value)| Some((key.clone(), value.as_str().map(str::to_owned).or_else(|| value.as_number().map(ToString::to_string))?))).collect(),
        })
    }
}

// A profile frame: art drawn around the card, authored on a card `inner_width` wide (Discord's 1200) and scaled to
// the real one. Staples hang `overflow_top` above and `overflow_bottom` below it; every layer reaches
// `overflow_horizontal` past each side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileFrame {
    pub inner_width: f32,
    pub overflow_top: f32,
    pub overflow_bottom: f32,
    pub overflow_horizontal: f32,
    pub layers: Vec<FrameLayer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameLayer {
    pub src: String,
    pub kind: FrameKind,
    // Over the card's content, or behind the card.
    pub front: bool,
    pub anchor: FrameAnchor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    // One picture pinned to the top or bottom edge, overhanging it.
    Staple,
    // One picture the card's height, cropped from the top, middle or bottom.
    Rail,
    // A picture repeated down the card.
    Border,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameAnchor {
    Top,
    Center,
    Bottom,
}

// One image of a profile effect, placed in the effect's own pixels (`effects[]` of its config).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectLayer {
    pub src: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub z: i64,
    // Its timeline in milliseconds from the intro's start: shown from `start` for `duration`, then, when it
    // loops, again every `duration + loop_delay`.
    pub start: f32,
    pub duration: f32,
    pub looping: bool,
    pub loop_delay: f32,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Badge {
    // Discord's name for it ("hypesquad_house_1"); empty in a profile saved before it was kept.
    #[serde(default)]
    pub id: String,
    pub description: String,
    pub icon: String,
    // Where a click on it goes (Nitro's page, a quest): Discord's `badges[].link`.
    #[serde(default)]
    pub link: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Member {
    pub user: User,
    pub roles: Vec<String>,
    pub presence: Presence,
    // `premium_since`: when they started boosting this server (ISO 8601), if they do.
    pub boosting_since: Option<String>,
}

// What Mod View reads off a member object beyond its user and roles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberFacts {
    pub user_id: String,
    pub joined_at: Option<chrono::DateTime<chrono::Utc>>,
    pub timed_out_until: Option<chrono::DateTime<chrono::Utc>>,
    pub unusual_dm_until: Option<chrono::DateTime<chrono::Utc>>,
    pub flags: u64,
    pub pending: bool,
}

impl MemberFacts {
    pub fn parse(m: &Value) -> Option<Self> {
        let time = |key: &str| m[key].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&chrono::Utc));
        Some(MemberFacts {
            user_id: m["user"]["id"].as_str()?.to_owned(),
            joined_at: time("joined_at"),
            timed_out_until: time("communication_disabled_until"),
            unusual_dm_until: time("unusual_dm_activity_until"),
            flags: m["flags"].as_u64().unwrap_or(0),
            pending: m["pending"].as_bool().unwrap_or(false),
        })
    }
}

// Lists are almost all members; boxing them would allocate per row to shrink the rare group headers.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum ListItem {
    Group { id: String, count: u32 },
    Member(Member),
}

#[derive(Clone, Debug)]
pub enum ListOp {
    Sync { start: usize, items: Vec<ListItem> },
    Insert { index: usize, item: ListItem },
    Update { index: usize, item: ListItem },
    Delete { index: usize },
}

// When a channel's newest pin was made and the newest one you've seen, in ms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PinMarks {
    pub newest: i64,
    pub seen: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReadState {
    pub last_read: u64,
    pub mentions: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Relation {
    #[default]
    Friend,
    Blocked,
    Incoming,
    Outgoing,
}

impl Relation {
    // Discord's relationship type; 0 is none (someone only ignored).
    pub fn parse(kind: u64) -> Option<Self> {
        match kind {
            1 => Some(Relation::Friend),
            2 => Some(Relation::Blocked),
            3 => Some(Relation::Incoming),
            4 => Some(Relation::Outgoing),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Relationship {
    pub user: User,
    pub kind: Relation,
    // When it became this relationship (ISO 8601): Friends Since for a friend.
    pub since: Option<String>,
    // The name only you see for them; None shows their own.
    pub nickname: Option<String>,
    // What came with a friend request.
    pub note: Option<String>,
    // A request Discord takes for spam, and one from someone you share nothing with.
    pub spam: bool,
    pub stranger: bool,
    pub ignored: bool,
    // The app the request came through, when one sent it.
    pub origin_application_id: Option<String>,
    // Whether Discord wants the change itself announced; only RELATIONSHIP_ADD says so.
    pub should_notify: bool,
}

impl Relationship {
    // READY's `relationships[]` and RELATIONSHIP_ADD.
    pub(super) fn parse(user: User, kind: Relation, r: &Value) -> Self {
        let mut relationship = Self { user, kind, ..Default::default() };
        relationship.apply(r);
        relationship.should_notify = r["should_notify"] == true;
        relationship
    }

    // Takes the fields `r` carries: RELATIONSHIP_UPDATE sends only some of them.
    pub fn apply(&mut self, r: &Value) {
        let text = |key: &str, into: &mut Option<String>| {
            if let Some(v) = r.get(key) {
                *into = v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            }
        };
        text("since", &mut self.since);
        text("nickname", &mut self.nickname);
        text("note", &mut self.note);
        text("origin_application_id", &mut self.origin_application_id);
        let flag = |key: &str, into: &mut bool| {
            if let Some(b) = r[key].as_bool() {
                *into = b;
            }
        };
        flag("is_spam_request", &mut self.spam);
        flag("is_stranger_request", &mut self.stranger);
        flag("user_ignored", &mut self.ignored);
    }
}

// One result from Discord's GIF search (its Tenor proxy). `preview` is an animated GIF gpui can draw.
#[derive(Clone, Debug)]
pub struct Gif {
    pub url: String,
    pub preview: String,
    pub width: f32,
    pub height: f32,
}

pub struct Ready {
    // Channels with a pin, and when you last looked.
    pub pins: Vec<(String, PinMarks)>,
    pub me: User,
    pub status: Status,
    pub custom_status: Option<CustomStatus>,
    pub session_id: String,
    // Which of the account's signed-in sessions this is, as `GET /auth/sessions` names them.
    pub auth_session_hash: String,
    pub guilds: Vec<Guild>,
    pub dms: Vec<Channel>,
    pub read_states: Vec<(String, ReadState)>,
    // Channels whose mention count holds no real mention, and the account's notification flags.
    pub quiet_mentions: Vec<String>,
    pub notification_flags: u64,
    pub event_reads: Vec<(String, ReadState)>,
    // The newest onboarding question seen, by server.
    pub question_reads: Vec<(String, u64)>,
    pub game_friends: Vec<crate::user_menu::game_friends::GameFriend>,
    pub presences: Vec<(String, Presence)>,
    // The rail's order and folders. A folder without an id is a single, unfoldered server.
    pub folders: Vec<Folder>,
    pub relationships: Vec<Relationship>,
    // Settings › Advanced › Developer Mode: shows the Copy … ID items.
    pub developer_mode: bool,
    pub account_settings: AccountSettings,
    pub my_account: MyAccount,
    pub guild_settings: Vec<(String, GuildSettings)>,
    // Users we've ignored (Discord's newer, softer block).
    pub ignored: Vec<String>,
    // Servers Discord can't reach right now.
    pub outages: Vec<String>,
    pub join_requests: Vec<crate::joining::requests::JoinRequest>,
    // What the account must do before it can be used ("REQUIRE_VERIFIED_EMAIL"…).
    pub required_action: Option<String>,
}

// What Settings › My account edits about you, beyond the `User` every screen draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MyAccount {
    pub username: String,
    pub global_name: Option<String>,
    pub banner: Option<String>,
    // Nitro: Discord takes banners and animated avatars only from subscribers.
    pub premium: bool,
    // 0 none, 1 Nitro Classic, 2 Nitro, 3 Nitro Basic: sets the upload cap (`upload_limit`).
    pub premium_type: u8,
    // Discord's answer on viewing age-restricted channels: None until asked, Some(false) under 18.
    pub nsfw_allowed: Option<bool>,
    // None until Discord says: a server's verification level asks for these before you write.
    pub email_verified: Option<bool>,
    pub has_phone: Option<bool>,
    pub mfa_enabled: Option<bool>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub flags: u64,
}

impl MyAccount {
    pub fn parse(user: &Value) -> Self {
        let id = user["id"].as_str().unwrap_or_default();
        let banner = user["banner"].as_str().map(|hash| format!("{CDN}/banners/{id}/{hash}.{}?size=600", if hash.starts_with("a_") { "gif" } else { "png" }));
        Self {
            username: user["username"].as_str().unwrap_or_default().to_owned(),
            global_name: user["global_name"].as_str().map(str::to_owned),
            banner,
            premium: user["premium_type"].as_u64().is_some_and(|t| t > 0),
            premium_type: user["premium_type"].as_u64().unwrap_or(0) as u8,
            nsfw_allowed: user["nsfw_allowed"].as_bool(),
            email_verified: user["verified"].as_bool(),
            mfa_enabled: user["mfa_enabled"].as_bool(),
            has_phone: user.get("phone").map(serde_json::Value::is_string),
            email: user["email"].as_str().map(str::to_owned),
            phone: user["phone"].as_str().map(str::to_owned),
            flags: user["flags"].as_u64().unwrap_or(0) | user["public_flags"].as_u64().unwrap_or(0),
        }
    }
}

// The account-wide settings Waffle shows, from the legacy `user_settings` object (READY, USER_SETTINGS_UPDATE).
// Field names are Discord's; `default_guilds_restricted` and the friend sources are inverted or split in the UI.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AccountSettings {
    pub developer_mode: bool,
    pub render_embeds: bool,
    pub render_reactions: bool,
    pub show_current_game: bool,
    pub default_guilds_restricted: bool,
    // 0 scans no DMs, 1 DMs from non-friends, 2 every DM.
    pub explicit_content_filter: u8,
    pub friends_all: bool,
    pub friends_mutual_friends: bool,
    pub friends_mutual_guilds: bool,
    // Chat and accessibility rows Discord syncs (docs/discord-settings-re.md). Believed, not checked against a
    // live READY: the legacy object carries these keys under the same names as the protobuf fields.
    pub message_display_compact: bool,
    pub inline_attachment_media: bool,
    pub inline_embed_media: bool,
    pub gif_auto_play: bool,
    pub animate_emoji: bool,
    // 0 always, 1 on interaction, 2 never.
    pub animate_stickers: u8,
    pub convert_emoticons: bool,
    // From the settings proto (settings::proto): DmSpamFilterV2, 0 while unset.
    pub dm_spam_filter: u8,
    // TextAndImagesSettings.is_cross_dm_search_enabled: a search in a DM looks through all of them.
    pub search_all_dms: bool,
    // Message Requests on: `default_message_request_restricted` off.
    pub message_requests: bool,
    // Discord's NotificationSettings.notify_friends_on_go_live; unset reads as off, as its client does.
    pub notify_friends_on_go_live: bool,
    // VoiceAndVideoSettings.disable_stream_previews, turned round: others see a preview of your stream before they join.
    pub stream_previews: bool,
    // PrivacySettings.hide_legacy_username: the old-username badge is off your profile.
    pub hide_legacy_username: bool,
    // Servers whose members can't DM you, and servers that don't see your activity.
    pub restricted_guilds: Vec<String>,
    pub activity_restricted_guilds: Vec<String>,
    // Whether servers you join see your activity: 0 unset, 1 all, 2 those of 200 or fewer, 3 none.
    pub default_guilds_activity_restricted: u8,
    // NotificationSettings.quiet_mode: Discord's account-wide switch that silences every notification.
    pub quiet_mode: bool,
    // The soundboard sound that plays when you join a voice channel, as (sound id, the server it belongs to; "0" is Discord's own).
    pub join_sound: Option<(String, String)>,
    // The same for one server alone, by its id, used there instead.
    #[serde(default)]
    pub guild_join_sounds: std::collections::BTreeMap<String, (String, String)>,
    // Servers you moderate whose unusual activity stays off the bar over the page, and those that send no push.
    pub alert_bars_off: std::collections::BTreeSet<String>,
    pub alert_pushes_off: std::collections::BTreeSet<String>,
    // The "Notify me when..." switches; reactions are 0 every message, 1 DMs only, 2 never.
    pub friend_online_notifications: bool,
    pub stream_notifications: bool,
    pub friend_anniversary_notifications: bool,
    pub profile_update_notifications: bool,
    pub reaction_notifications: u8,
    // AppearanceSettings.timestamp_hour_cycle: 0 follows the system, 1 12-hour, 2 24-hour.
    pub hour_cycle: u8,
    #[serde(default)]
    pub sensitive: crate::sensitive::Filters,
    // Servers whose members' first messages don't wait in Message Requests.
    #[serde(default)]
    pub requests_restricted_guilds: Vec<String>,
    // PrivacySettings.activity_joining_restricted_guild_ids: servers whose members can't join your activity.
    pub joining_restricted_guilds: Vec<String>,
    // The emoji picker's folded sections: a server's id, or Discord's word for a group (settings::proto::picks).
    // lint-allow(unbounded-growth): one per section you folded, a server or a group each
    #[serde(default)]
    pub emoji_folded: Vec<String>,
    // The one-value settings the account has set (settings::proto::picks).
    #[serde(skip)]
    pub picks: std::collections::BTreeMap<crate::settings::proto::picks::Pick, u32>,
    // The whole settings proto as last received, which a write builds on (settings::proto).
    #[serde(skip)]
    pub proto: Option<Vec<u8>>,
}

impl Default for AccountSettings {
    fn default() -> Self {
        Self {
            developer_mode: false,
            render_embeds: true,
            render_reactions: true,
            show_current_game: true,
            default_guilds_restricted: false,
            explicit_content_filter: 1,
            friends_all: true,
            friends_mutual_friends: true,
            friends_mutual_guilds: true,
            message_display_compact: false,
            inline_attachment_media: true,
            inline_embed_media: true,
            gif_auto_play: true,
            animate_emoji: true,
            animate_stickers: 0,
            convert_emoticons: true,
            dm_spam_filter: 0,
            search_all_dms: false,
            message_requests: true,
            notify_friends_on_go_live: false,
            stream_previews: true,
            hide_legacy_username: false,
            restricted_guilds: Vec::new(),
            activity_restricted_guilds: Vec::new(),
            default_guilds_activity_restricted: 0,
            emoji_folded: Vec::new(),
            quiet_mode: false,
            join_sound: None,
            guild_join_sounds: Default::default(),
            alert_bars_off: Default::default(),
            alert_pushes_off: Default::default(),
            friend_online_notifications: true,
            stream_notifications: true,
            friend_anniversary_notifications: true,
            profile_update_notifications: true,
            reaction_notifications: 0,
            hour_cycle: 0,
            sensitive: Default::default(),
            requests_restricted_guilds: Vec::new(),
            joining_restricted_guilds: Vec::new(),
            picks: Default::default(),
            proto: None,
        }
    }
}

impl AccountSettings {
    // Takes the fields `v` carries and keeps the rest: USER_SETTINGS_UPDATE sends only what changed.
    pub fn apply(&mut self, v: &Value) {
        let flag = |key: &str, into: &mut bool| {
            if let Some(b) = v[key].as_bool() {
                *into = b;
            }
        };
        flag("developer_mode", &mut self.developer_mode);
        flag("render_embeds", &mut self.render_embeds);
        flag("render_reactions", &mut self.render_reactions);
        flag("show_current_game", &mut self.show_current_game);
        flag("default_guilds_restricted", &mut self.default_guilds_restricted);
        flag("message_display_compact", &mut self.message_display_compact);
        flag("inline_attachment_media", &mut self.inline_attachment_media);
        flag("inline_embed_media", &mut self.inline_embed_media);
        flag("gif_auto_play", &mut self.gif_auto_play);
        flag("animate_emoji", &mut self.animate_emoji);
        flag("convert_emoticons", &mut self.convert_emoticons);
        if let Some(when) = v["animate_stickers"].as_u64() {
            self.animate_stickers = when.min(2) as u8;
        }
        if v["restricted_guilds"].is_array() {
            self.restricted_guilds = strings(&v["restricted_guilds"]);
        }
        if v["activity_restricted_guild_ids"].is_array() {
            self.activity_restricted_guilds = strings(&v["activity_restricted_guild_ids"]);
        }
        if let Some(level) = v["explicit_content_filter"].as_u64() {
            self.explicit_content_filter = level.min(2) as u8;
        }
        if v["friend_source_flags"].is_object() {
            let sources = &v["friend_source_flags"];
            self.friends_all = sources["all"].as_bool().unwrap_or(false);
            self.friends_mutual_friends = self.friends_all || sources["mutual_friends"].as_bool().unwrap_or(false);
            self.friends_mutual_guilds = self.friends_all || sources["mutual_guilds"].as_bool().unwrap_or(false);
        }
    }

    pub fn friend_sources(&self) -> Value {
        json!({ "all": self.friends_all, "mutual_friends": self.friends_mutual_friends, "mutual_guilds": self.friends_mutual_guilds })
    }
}

// One part of a server changing, from GUILD_UPDATE, GUILD_ROLE_*, GUILD_EMOJIS_UPDATE and GUILD_STICKERS_UPDATE.
pub enum GuildChange {
    // The server's own fields (name, icon, owner, features…): apply with `Guild::apply_settings`.
    Settings(Value),
    Role(Role),
    RoleDelete(String),
    Emojis { all: Vec<Emoji>, unavailable: Vec<String> },
    Stickers(Vec<Sticker>),
}

pub enum AccountList {
    Devices,
    Apps,
    Connections,
}

pub struct Push {
    pub title: String,
    pub body: String,
    pub icon: Option<String>,
    // The path a click opens in Discord's app.
    pub route: String,
    // Which kind of news it is, by Discord's tracking name.
    pub kind: String,
}

pub enum Event {
    Ready(Box<Ready>),
    // Account settings changed here or in another client: only the changed fields.
    UserSettings(Value),
    // PreloadedUserSettings (settings-proto type 1) as base64; `partial` carries only the changed top-level fields.
    SettingsProto { proto: String, partial: bool },
    // Settings-proto type 2: favorites and what you use most.
    Favorites { proto: String, partial: bool },
    // A Go Live stream by its key: who is watching, and whether the streamer paused it (Not verified
    // that `paused` is sent here; a stalled stream reads as Stalled without it).
    StreamUpdate { key: String, viewers: Vec<String>, paused: bool },
    // A Go Live stream ended: its viewers and pause go with it.
    StreamDelete { key: String },
    // When each voice channel's current session began (Unix seconds); `all` replaces the server's list.
    VoiceStartTimes { guild_id: String, times: Vec<(String, Option<u64>)>, all: bool },
    // Each voice channel's status ("" for none); `all` replaces the server's list, as CHANNEL_INFO does.
    VoiceStatuses { guild_id: String, statuses: Vec<(String, String)>, all: bool },
    // A channel or thread created or changed in a server.
    ChannelUpsert { guild_id: String, channel: Channel },
    ChannelDelete { guild_id: String, id: String },
    // A scheduled event created or changed, deleted, or someone marked / unmarked Interested.
    ScheduledEvent(ScheduledEvent),
    ScheduledEventDelete { guild_id: String, id: String },
    // One occurrence's exception written (Some) or removed (None, by id).
    ScheduledEventException { guild_id: String, event_id: String, id: String, exception: Option<EventException> },
    ScheduledEventUser(EventAnswer),
    // An event you follow began; `host_id` is who started it.
    ScheduledEventStarting { event: ScheduledEvent, host_id: Option<String> },
    // A server's events read up to `event_id`, on another device.
    // A channel's newest pin, and the newest one you've seen (from another client of yours), in ms.
    PinsUpdate { channel_id: String, newest: i64 },
    PinsAck { channel_id: String, seen: i64 },
    // The account's notification flags changed.
    NotificationFlags(u64),
    GuildEventsAck { guild_id: String, event_id: u64 },
    // FORUM_UNREADS: unread message counts for a forum's posts, (post id, count).
    ForumUnreads { forum_id: String, counts: Vec<(String, u32)> },
    // A post someone just started in a forum (THREAD_CREATE with `newly_created`).
    ForumPostCreated { forum_id: String, post_id: String, owner_id: String },
    // A member's roles, nickname or server avatar changed.
    MemberUpdate { guild_id: String, user: User, roles: Vec<String>, timed_out_until: Option<chrono::DateTime<chrono::Utc>>, membership: Membership },
    // A friend, block or request was added, changed or removed (`None` kind = removed).
    RelationshipChange { user_id: String, relationship: Option<Relationship> },
    // RELATIONSHIP_UPDATE, and someone newly ignored: only the fields that changed.
    RelationshipPatch(Value),
    // A notification Discord's server wrote (a stream starting, a friendship anniversary, a new profile).
    Push(Box<Push>),
    // A list Settings shows changed, here or on another device.
    AccountListChanged(AccountList),
    // Your note on someone, written on another device.
    NoteUpdate { user_id: String, note: Option<String> },
    // A mention dismissed from Recent Mentions elsewhere.
    MentionDelete { message_id: String },
    // A DM or group DM was opened, changed (name, icon, owner, request state) or closed.
    DmUpsert(Channel),
    DmDelete(String),
    // Someone joined or left a group DM (CHANNEL_RECIPIENT_ADD / _REMOVE).
    RecipientChange { channel_id: String, user: User, added: bool },
    // Our membership of a thread changed (joined or left).
    ThreadJoined { id: String, joined: bool },
    // We're in this thread, with these settings.
    ThreadMember(ThreadMembership),
    // People joined or left a thread, us among them perhaps.
    ThreadMembers(Box<ThreadMembersChange>),
    // Everyone in the thread whose member list we asked for.
    ThreadMemberList { guild_id: String, thread_id: String, members: Vec<Member> },
    // The active threads of a server's channels, as they stand.
    ThreadSync(Box<ThreadSync>),
    // A server we left, were removed from, or that was deleted.
    GuildDelete(String),
    GuildChange { guild_id: String, change: GuildChange },
    // Our own account's name or avatar changed.
    // Discord can't reach the server; its GUILD_CREATE says it's back.
    GuildOutage(String),
    MemberJoined { guild_id: String, user: User, roles: Vec<String> },
    MemberLeft { guild_id: String, user_id: String },
    Ban { guild_id: String, user: User, added: bool },
    // Something a server's settings list changed: which gateway event, and what it carried.
    GuildAdmin { guild_id: String, kind: String, data: Value },
    // A bot's commands or their permissions changed, or you added or removed an app.
    CommandsChanged,
    MentionRaid { guild_id: String, raid: Option<super::MentionRaid> },
    // What the account must do before Discord lets it on (verify an email or phone); None once done.
    RequiredAction(Option<String>),
    // A friend began playing something, when Discord wants it announced.
    ActivityStart { user_id: String, game: String },
    // A bookmark or reminder set here or on another device, or taken off.
    SavedMessage { data: Value, gone: bool },
    // `friend`: None once it's over.
    GameFriend { friend: Option<crate::user_menu::game_friends::GameFriend>, user_id: String, app_id: String },
    // The newest onboarding question answered or looked at in a server.
    GuildQuestionsAck { guild_id: String, question_id: u64 },
    // Someone to suggest as a friend, as Discord sent it, or the id of someone taken back.
    FriendSuggestion { added: Option<Value>, removed: Option<String> },
    // Someone's application to join a server, as it now stands; None once it's withdrawn.
    JoinRequest { guild_id: String, user_id: Option<String>, request: Option<crate::joining::requests::JoinRequest> },
    // USER_UPDATE, whole: you changed your profile here or elsewhere.
    MeUpdate(Box<Value>),
    GuildSettings((String, GuildSettings)),
    Batch(Vec<Event>),
    GuildCreate(Guild),
    MessageCreate(Box<Message>),
    // Partial: apply with `apply_update`.
    MessageUpdate(Value),
    MessageDelete { channel_id: String, id: String },
    Reaction { channel_id: String, message_id: String, user_id: String, emoji: Emoji, added: bool },
    // Every reaction on a message, or every one of `emoji`, taken off by a moderator.
    ReactionsCleared { channel_id: String, message_id: String, emoji: Option<Emoji> },
    PollVote { channel_id: String, message_id: String, user_id: String, answer_id: u32, added: bool },
    Typing { channel_id: String, user_id: String, name: Option<String> },
    Presence { user_id: String, presence: Presence },
    // Yours, merged across your sessions (this one, the desktop app, a phone).
    MyPresence(Presence),
    // `id` names the list: a server has one per set of people who can see a channel. Empty means the one on show.
    MemberList { guild_id: String, id: String, groups: Vec<(String, u32)>, ops: Vec<ListOp> },
    MembersChunk { guild_id: String, members: Vec<(User, Vec<String>)>, facts: Vec<MemberFacts> },
    // `manual`: Mark Unread from any of our devices, carrying the mention count after `message_id`.
    Ack { channel_id: String, message_id: u64, manual: Option<u32> },
    // With the session it belongs to: ours, or another client of ours.
    VoiceState(VoiceState, Option<String>),
    // A stage went live or changed topic (`Some`), or ended (`None`).
    StageInstance { guild_id: String, channel_id: String, instance: Option<StageInstance> },
    // A DM or group call started or changed; `ringing` is who it rings now.
    // `region` is where it runs, when Discord says so.
    Call { channel_id: String, ringing: Vec<String>, region: Option<String> },
    // `unavailable`: a voice outage took it, rather than its people leaving.
    CallEnded { channel_id: String, unavailable: bool },
    // Raw voice server info (endpoint, token) for the voice engine.
    VoiceServer(Value),
    // An activity started, changed who's in it, or ended (no participants).
    ActivityInstance(ActivityInstance),
    // A sound or emoji played in a voice channel.
    VoiceEffect(VoiceEffect),
    // A server's whole soundboard (`all`), or sounds added or changed on it.
    SoundboardSounds { guild_id: String, sounds: Vec<SoundboardSound>, all: bool },
    SoundboardSoundDelete { guild_id: String, sound_id: String },
    Disconnected(String),
    // The gateway closed for good, with why: nothing is retrying.
    Stopped(String),
    // A dropped connection picked its session back up: nothing to reload.
    Resumed,
    AuthFailed,
    // Our interaction (by the nonce we sent) was received, answered, or refused; `id` is Discord's id
    // for it, which the app's reply carries in `interaction_metadata.id`.
    InteractionCreate { nonce: String, id: String },
    InteractionSuccess { nonce: String },
    // `reason_code` is Discord's ReasonCodes enum (2 = the app didn't answer in time).
    InteractionFailure { nonce: String, reason_code: Option<u64> },
    ModalCreate(crate::app_commands::Modal),
    Autocomplete { nonce: String, choices: Vec<crate::app_commands::Choice> },
}
