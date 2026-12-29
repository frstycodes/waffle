// Every setting, once: where it lives (page, then the group it sits in), what it's called, the words people
// search it by, and what draws it. New pages render straight from here; older pages draw their own rows
// (`Control::Custom`) and are listed so search can reach them. Each settings window is a scope with its own
// page enum and table (`SETTINGS` is the user's); `search` and `groups` work on any of them.
use super::{
    Page, extras,
    proto::{Flag, picks::Pick},
};
use super::extras::{BarButton, Own};
use crate::{game_overlay::notices::Notice, streamer_mode::Part};

// A settings window's pages: user settings here, channel and server settings in their own modules.
pub trait Scope: Copy + PartialEq + 'static {
    fn label(self) -> &'static str;
}

impl Scope for Page {
    fn label(self) -> &'static str {
        Page::label(self)
    }
}

pub struct Setting<P: Scope = Page> {
    pub id: &'static str,
    pub page: P,
    // The group title, which is also the page section a jump scrolls to.
    pub group: &'static str,
    pub title: &'static str,
    pub caption: Option<&'static str>,
    // Synonyms and the words people type for it ("dark" for Theme, "mic" for Input device).
    pub keywords: &'static [&'static str],
    pub control: Control,
    // The element id of the row to highlight after a jump, when it differs from `id`.
    pub row: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    // Drawn by its page's own code.
    Custom,
    // Managed on discord.com: the row opens it there.
    Link(&'static str),
    Switch(Toggle),
    Choice(Choice),
}

// An on/off setting: local ones live in settings.json, the rest on the Discord account.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toggle {
    DesktopNotifications,
    DockBadge,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    TaskbarFlash,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    CloseToTray,
    AllSoundsOff,
    Streamer(Part),
    // A synced "Notify me when..." switch (settings::proto).
    Notify(Flag),
    // A synced switch, by where it's kept (settings::proto::picks).
    Pick(Pick),
    // Shown on while the account's value is off.
    PickOff(Pick),
    OnePingPerDm,
    ReplyPings,
    Bar(BarButton),
    NewServerEveryone,
    NewServerRoles,
    ContrastSync,
    Own(Own),
    OpenAtLogin,
    StartMinimized,
    ImageDescriptions,
    AutoDownloadUpdates,
    RenderEmbeds,
    RenderReactions,
    TtsCommand,
    DeveloperMode,
    ShareActivity,
    FriendsAll,
    FriendsMutualFriends,
    FriendsMutualGuilds,
    InlineEmbedMedia,
    InlineAttachmentMedia,
    CompactAvatars,
    ConvertEmoticons,
    SendButton,
    CleanLinks,
    UnderlineLinks,
    DisplayNameStyles,
    DesaturateUserColors,
    HighContrast,
    SwitchIcons,
    ShowFps,
    ReduceMotion,
    ReduceMotionSync,
    GifAutoPlay,
    AnimateEmoji,
    GameOverlay,
    OverlayChatToasts,
    OverlayOnlyTalking,
    OverlayNotice(Notice),
}

// One of several, drawn as radio rows filling its group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    ProfileVisibility,
    SearchScope,
    PickerFormat,
    Spoilers,
    ReactionNotifications,
    TimeFormat,
    SpeakAll,
    RoleStyle,
    OfficialMessages,
    StickerAnimation,
    SpamFilter,
    OverlayCorner,
    OverlayRoster,
}

impl Choice {
    // (stored value, title, detail), in the order shown.
    pub fn options(self) -> &'static [(u8, &'static str, Option<&'static str>)] {
        match self {
            Choice::ProfileVisibility => &[
                (3, "Friends & All Servers", Some("Your full profile is visible to friends and any server you join.")),
                (2, "Friends & Small Servers Only", Some("Your full profile is visible to friends and any server you join with 200 or fewer members. Everyone else sees a limited version.")),
                (1, "Friends Only", Some("Your full profile is visible to friends. Everyone else sees a limited version.")),
            ],
            Choice::SearchScope => &[(0, "Searches only in the selected DM", None), (1, "Searches across all my DMs", None)],
            Choice::PickerFormat => &[
                (0, "Flexible", Some("Show the emoji, GIF, and sticker buttons separately. Each one can be toggled individually.")),
                (1, "Condensed", Some("Combine the emoji, GIF, and sticker buttons into a single button in the chat input.")),
                (2, "Hidden", Some("Hide the emoji, GIF, and sticker buttons from the chat input entirely.")),
            ],
            Choice::Spoilers => &[(0, "On click", None), (1, "On servers I moderate", None), (2, "Always", None)],
            Choice::ReactionNotifications => &[(0, "All Messages", None), (1, "Only Direct Messages", None), (2, "Never", None)],
            Choice::TimeFormat => &[(0, "Auto", Some("Follows your computer's setting")), (1, "12-hour", None), (2, "24-hour", None)],
            Choice::SpeakAll => &[(2, "For all channels", None), (1, "Only for currently selected channel", None), (0, "Never", None)],
            Choice::RoleStyle => &[(0, "In names", None), (1, "Next to names", None), (2, "Don't show role colors", None)],
            Choice::OfficialMessages => &[(0, "Default", None), (1, "No text color", None), (2, "No background color", None), (3, "No styling", None)],
            Choice::StickerAnimation => &[
                (0, "Always animate", None),
                (1, "Animate on interaction", Some("Stickers animate when you hover over them")),
                (2, "Never animate", None),
            ],
            // DmSpamFilterV2's values (settings::proto).
            Choice::SpamFilter => &[(3, "Filter all spam", None), (2, "Filter messages from non-friends (Recommended)", None), (1, "Don't filter spam", None)],
            // Indexes into game_overlay::Corner::ALL and RosterView::ALL.
            Choice::OverlayCorner => &[(0, "Top left", None), (1, "Top right", None), (2, "Bottom left", None), (3, "Bottom right", None)],
            Choice::OverlayRoster => &[(0, "Avatars and names", None), (1, "Avatars only", None), (2, "Names only", Some("The speaking ring wraps the name")), (3, "Avatars, with names only while speaking", None)],
        }
    }
}

const DISCORD: &str = "https://discord.com/app";
const OVERLAY_NOTICES: &str = "Overlay notifications";
const STREAMER_HIDES: &str = "If Streamer Mode is enabled...";

const fn s(id: &'static str, page: Page, group: &'static str, title: &'static str, caption: Option<&'static str>, keywords: &'static [&'static str], control: Control) -> Setting {
    Setting { id, page, group, title, caption, keywords, control, row: None }
}

const fn on_row(mut setting: Setting, row: &'static str) -> Setting {
    setting.row = Some(row);
    setting
}

use Control::{Custom, Link, Switch};
use Page::*;

pub static SETTINGS: &[Setting] = &[
    // My account
    on_row(s("display-name", Account, "Account info", "Display name", None, &["name", "nickname", "rename"], Custom), "acct-name"),
    on_row(s("username", Account, "Account info", "Username", Some("Your unique @name; Discord asks for your password to change it"), &["handle", "@", "tag", "rename"], Custom), "acct-username"),
    on_row(s("avatar", Account, "Account info", "Avatar", None, &["profile picture", "pfp", "photo", "image"], Custom), "change-avatar"),
    on_row(s("banner", Account, "Account info", "Banner", Some("Needs Nitro; without it, Discord sets it"), &["cover", "header image", "background"], Custom), "change-banner"),
    on_row(s("user-id", Account, "Account info", "User ID", Some("Copy it to share or report"), &["id", "copy id", "snowflake"], Custom), "acct-id"),
    on_row(s("email", Account, "Account info", "Email", Some("Hidden until you reveal it"), &["email", "address", "verify", "contact"], Custom), "acct-email"),
    on_row(s("phone", Account, "Account info", "Phone number", Some("Hidden until you reveal it"), &["phone", "number", "mobile", "contact"], Custom), "acct-phone"),
    s("account-standing", Account, "Account standing", "Account standing", Some("Whether your account has violations, and what they are"), &["violation", "ban", "suspended", "warning", "rules", "limited", "at risk"], Custom),
    s("profile", Account, "On discord.com", "Profile effects and decorations", Some("Decorations, effects, nameplates and name styles"), &["decoration", "effect", "nameplate", "nitro"], Link(DISCORD)),
    s("password", Account, "On discord.com", "Password", None, &["change password", "security", "login"], Link(DISCORD)),
    s("two-factor", Account, "On discord.com", "Two-factor authentication", Some("Authenticator app, security keys and backup codes"), &["2fa", "mfa", "authenticator", "security key", "passkey", "backup codes"], Link(DISCORD)),
    s("email-phone", Account, "On discord.com", "Email and phone", None, &["email", "phone", "contact", "verify"], Link(DISCORD)),
    s("family-center", Account, "On discord.com", "Family Center", None, &["parent", "teen", "guardian", "family"], Link(DISCORD)),
    s("billing", Account, "On discord.com", "Nitro and billing", Some("Subscriptions, boosts, gifts and payment methods"), &["nitro", "subscription", "payment", "gift", "boost", "billing", "card"], Link(DISCORD)),
    s("data", Account, "On discord.com", "Request your data", Some("A copy of what Discord stores about you"), &["privacy", "export", "download data", "gdpr", "data and privacy"], Link(DISCORD)),
    s("delete-account", Account, "On discord.com", "Disable or delete account", None, &["delete", "remove account", "deactivate", "close account"], Link(DISCORD)),
    // Devices and Authorized Apps: lists from Discord, drawn by settings/access.rs.
    s("connections", Connections, "Connections", "Connections", Some("Link Spotify, Steam, GitHub and more, and choose what your profile shows"), &["spotify", "steam", "xbox", "playstation", "github", "twitch", "youtube", "linked accounts", "link account"], Custom),
    s("devices", Devices, "Devices", "Devices", Some("Where you're signed in, and logging out of them"), &["sessions", "log out everywhere", "signed in", "log out"], Custom),
    s("authorized-apps", AuthorizedApps, "Authorized Apps", "Authorized Apps", Some("Apps with access to your account, and taking it back"), &["oauth", "apps", "integrations", "permissions", "deauthorize", "bots"], Custom),
    // Profiles: one group per tab, so a jump opens the right one.
    on_row(s("profile-display-name", Profiles, "Main Profile", "Display name", Some("Shown instead of your username"), &["name", "global name", "rename"], Custom), "pf-name"),
    on_row(s("pronouns", Profiles, "Main Profile", "Pronouns", None, &["she", "he", "they", "pronoun"], Custom), "pf-pronouns"),
    on_row(s("profile-avatar", Profiles, "Main Profile", "Avatar", None, &["profile picture", "pfp", "photo", "image"], Custom), "pf-avatar"),
    on_row(s("recent-avatars", Profiles, "Main Profile", "Recent avatars", Some("Your last 6 avatars, to use one again"), &["avatar history", "previous avatar", "old pfp"], Custom), "pf-recent"),
    on_row(s("banner-colour", Profiles, "Main Profile", "Banner colour", Some("Without Nitro, a colour where a banner would be"), &["banner color", "accent", "colour", "color"], Custom), "pf-accent"),
    on_row(s("about-me", Profiles, "Main Profile", "About me", None, &["bio", "description", "markdown"], Custom), "pf-bio"),
    on_row(s("server-tag", Profiles, "Main Profile", "Server tag", Some("A server's tag next to your name across Discord"), &["clan", "guild tag", "tag", "badge"], Custom), "pf-tag"),
    on_row(s("profile-nitro", Profiles, "Main Profile", "Decoration, nameplate, effect, frame and theme", Some("Nitro only; set on Discord"), &["decoration", "nameplate", "effect", "frame", "theme", "nitro"], Custom), "pf-nitro"),
    on_row(s("server-nickname", Profiles, "Per-server Profiles", "Server nickname", Some("Empty uses your display name"), &["nick", "nickname", "per server", "guild"], Custom), "pf-nick"),
    on_row(s("server-pronouns", Profiles, "Per-server Profiles", "Server pronouns", None, &["pronouns", "per server"], Custom), "pf-server-pronouns"),
    on_row(s("server-profile-nitro", Profiles, "Per-server Profiles", "Server avatar, banner, bio and nameplate", Some("Nitro only; set on Discord"), &["server avatar", "server banner", "server bio", "nitro"], Custom), "pf-server-nitro"),
    // Content & social
    s("dm-server", ContentSocial, "DM Permissions", "Server", Some("One server's own answer, or the one for servers you join"), &["per server", "dm", "privacy"], Custom),
    s("dm-server-members", ContentSocial, "DM Permissions", "Allow DMs from other server members", Some("People who share a server with you can message you"), &["dm", "direct messages", "privacy", "strangers", "message requests"], Custom),
    s("message-requests", ContentSocial, "DM Permissions", "Message requests", Some("Filter messages from server members you may not know."), &["message requests", "dm", "strangers", "requests", "inbox"], Custom),
    on_row(s("sensitive-media", ContentSocial, "Sensitive content filters", "Sensitive content filters", Some("Show, blur or block flagged media, by where it comes from"), &["explicit", "nsfw", "sensitive media", "filter", "blur", "graphic", "gore", "safe"], Custom), "media-2"),
    s("dm-spam-filter", ContentSocial, "Automatically filter suspected spam messages", "Automatically filter suspected spam messages", Some("Discord can filter out some messages that contain spam. These messages go to your Spam inbox."), &["dm spam filter", "spam", "messages", "inbox", "message requests"], Control::Choice(Choice::SpamFilter)),
    s("request-notes", ContentSocial, "Direct messages", "Show personalized messages", Some("Show personalized messages on incoming friend requests. If you accept, the message will still appear in your DMs."), &["requests", "note", "message"], Switch(Toggle::PickOff(Pick::HideRequestNotes))),
    s("dm-safety-alerts", ContentSocial, "Direct messages", "Show alerts in direct messages", Some("Display an alert when a possible risk to your safety is detected."), &["safety", "alert", "warning", "scam"], Switch(Toggle::Pick(Pick::DmSafetyAlerts))),
    s("adult-app-commands", ContentSocial, "Direct messages", "Allow access to age-restricted commands from apps in DMs", Some("Allows people 18+ to access commands marked as age-restricted in DMs. Applies to all apps."), &["nsfw", "apps", "bots", "commands", "18"], Switch(Toggle::Pick(Pick::AdultAppCommands))),
    s("profile-visibility", ContentSocial, "Share my full profile with", "Share my full profile with", None, &["profile", "privacy", "who can see", "visibility"], Control::Choice(Choice::ProfileVisibility)),
    s("share-profile-updates", ContentSocial, "Profile updates", "Share when I update my profile", Some("Allow friends to receive a push notification when you update your profile."), &["profile", "notify friends", "privacy"], Switch(Toggle::Pick(Pick::ShareProfileUpdates))),
    s("friends-all", ContentSocial, "Who can send you a friend request", "Everyone", None, &["friend request", "who can add me", "add friend"], Switch(Toggle::FriendsAll)),
    s("friends-mutual-friends", ContentSocial, "Who can send you a friend request", "Friends of friends", None, &["friend request", "mutual friends"], Switch(Toggle::FriendsMutualFriends)),
    s("friends-mutual-guilds", ContentSocial, "Who can send you a friend request", "Server members", None, &["friend request", "mutual servers"], Switch(Toggle::FriendsMutualGuilds)),
    on_row(s("data-improve", ContentSocial, "How Discord uses your data", "Use data to improve Discord", None, &["privacy", "data", "analytics", "telemetry", "tracking"], Custom), "data-usage_statistics"),
    on_row(s("data-personalize", ContentSocial, "How Discord uses your data", "Use data to personalize my Discord experience", None, &["privacy", "data", "recommendations", "personalization"], Custom), "data-personalization"),
    s("blocked-accounts", ContentSocial, "Blocked accounts", "Blocked accounts", Some("The people you blocked, and Unblock"), &["block", "blocked", "unblock"], Custom),
    s("ignored-accounts", ContentSocial, "Ignored accounts", "Ignored accounts", Some("The people you ignore, and Unignore"), &["ignore", "ignored", "unignore"], Custom),
    s("trusted-links", ContentSocial, "Trusted links", "Trusted links", Some("The sites and apps that open without asking first, and Remove"), &["link", "leaving discord", "domain", "website", "trust", "url"], Custom),
    // Appearance
    s("theme", Appearance, "Theme", "Theme", Some("Light, dark or whatever your system uses"), &["dark", "light", "midnight", "mode", "night"], Custom),
    s("theme-profiles", Appearance, "Theme", "Apply theme to other users' profiles", None, &["profile", "theme", "profile color", "sync"], Switch(Toggle::Own(Own::ThemeProfiles))),
    s("theme-sync", Appearance, "Theme", "Sync theme across my devices", None, &["sync", "devices", "account", "phone"], Switch(Toggle::Own(Own::ThemeSync))),
    s("coat", Appearance, "Primary colour", "Primary colour", Some("Buttons, switches, mentions and the dog"), &["primary", "colour", "color", "accent", "palette", "theme", "tennis ball", "puddle", "tongue", "raincoat"], Custom),
    on_row(s("winter-look", Appearance, "Christmas", "Winter edition", Some("Hats, a reindeer and friends on the composer, and the Christmas wallpaper, from 1 December to 6 January"), &["christmas", "holiday", "winter", "xmas", "festive", "snow", "reindeer", "decorations", "season"], Custom), "row-set-winter-look"),
    on_row(s("winter-sounds", Appearance, "Christmas", "Winter sounds", Some("Sleigh bells and fairy dust on Waffle's sounds"), &["christmas", "holiday", "winter", "xmas", "festive", "sleigh bells", "jingle", "sound pack", "soundpack"], Custom), "row-set-winter-sounds"),
    #[cfg(target_os = "macos")]
    s("glass", Appearance, "Liquid Glass", "Liquid Glass", Some("Buttons, menus and bars that float let what's behind them through"), &["glass", "liquid glass", "translucent", "transparent", "transparency", "blur", "solid", "opaque"], Custom),
    #[cfg(target_os = "macos")]
    s("native-sidebar", Appearance, "Window", "See-through window", Some("Lets your wallpaper's colour through the window"), &["see through", "glass window", "glass", "translucent", "transparent", "transparency", "vibrancy", "blur", "wallpaper", "sidebar", "solid", "opaque"], Custom),
    #[cfg(target_os = "windows")]
    s("native-sidebar", Appearance, "Window", "Window material", Some("Mica or Mica Alt behind the window"), &["mica", "mica alt", "backdrop", "glass", "translucent", "transparent", "vibrancy", "blur", "wallpaper"], Custom),
    s("ui-font", Appearance, "Text", "Interface font", Some("Menus, messages and everything else"), &["font", "typeface", "text", "figtree", "type"], Custom),
    s("mono-font", Appearance, "Text", "Code font", Some("Code blocks and inline code"), &["font", "monospace", "mono", "code", "roboto mono", "typeface"], Custom),
    s("chat-wallpaper", Appearance, "Chat wallpaper", "Chat wallpaper", Some("A faint texture behind your messages"), &["wallpaper", "background", "texture", "pattern", "doodles", "theme"], Custom),
    s("app-icon", Appearance, "App icon", "App icon", Some("How Waffle looks in your Dock"), &["dock icon", "logo", "icon"], Custom),
    // Streamer Mode
    s("streamer-mode", Appearance, "Streamer Mode", "Enable Streamer Mode", Some("Streamer Mode hides your personal info so others watching your stream can\u{2019}t see it."), &["stream", "streaming", "privacy", "hide", "obs", "broadcast"], Switch(Toggle::Streamer(Part::Enabled))),
    s("streamer-auto", Appearance, "Streamer Mode", "Automatically enable Streamer Mode if OBS or XSplit are running", None, &["stream", "obs", "xsplit", "streamlabs", "automatic"], Switch(Toggle::Streamer(Part::Auto))),
    s("streamer-personal", Appearance, STREAMER_HIDES, "Hide my personal information, such as email, connected accounts, and notes", None, &["stream", "email", "notes", "username", "devices"], Switch(Toggle::Streamer(Part::Personal))),
    s("streamer-invites", Appearance, STREAMER_HIDES, "Hide invite links to my Discord servers", None, &["stream", "invite", "link", "code"], Switch(Toggle::Streamer(Part::Invites))),
    s("streamer-sounds", Appearance, STREAMER_HIDES, "Disable all sound effects", None, &["stream", "sound", "mute"], Switch(Toggle::Streamer(Part::Sounds))),
    s("streamer-notifications", Appearance, STREAMER_HIDES, "Disable notifications", None, &["stream", "notification", "alerts"], Switch(Toggle::Streamer(Part::Notifications))),
    s("streamer-window", Appearance, STREAMER_HIDES, "Hide Waffle Window from Screen Capture", Some("Hides most Waffle windows from most screen capture software."), &["stream", "capture", "screenshot", "obs", "window"], Switch(Toggle::Streamer(Part::Window))),
    s("streamer-overlay", Appearance, STREAMER_HIDES, "Hide overlay widgets", None, &["stream", "overlay", "widget", "game"], Switch(Toggle::Streamer(Part::Overlay))),
    // Voice and video
    s("input-device", VoiceVideo, "Voice", "Input device", None, &["mic", "microphone", "input"], Custom),
    s("output-device", VoiceVideo, "Voice", "Output device", None, &["speaker", "headphones", "audio", "output"], Custom),
    s("input-volume", VoiceVideo, "Voice", "Input volume", None, &["mic volume", "gain", "loudness"], Custom),
    s("output-volume", VoiceVideo, "Voice", "Output volume", None, &["speaker volume", "volume", "loudness"], Custom),
    s("soundboard-volume", VoiceVideo, "Voice", "Soundboard Volume", None, &["soundboard", "sounds", "volume"], Custom),
    s("soundmoji-volume", VoiceVideo, "Voice", "Soundmoji Volume", None, &["soundmoji", "sounds", "volume"], Custom),
    s("mic-test", VoiceVideo, "Voice", "Mic test", Some("Hear yourself back"), &["test", "loopback", "hear myself"], Custom),
    s("input-profile", VoiceVideo, "Input profile", "Input profile", Some("Voice isolation, studio or custom"), &["voice isolation", "studio", "custom", "preset"], Custom),
    s("input-mode", VoiceVideo, "Input mode", "Input mode", Some("Voice activity or push to talk"), &["push to talk", "ptt", "voice activity", "vad", "open mic"], Custom),
    on_row(s("input-sensitivity", VoiceVideo, "Input mode", "Input sensitivity", None, &["threshold", "gate", "sensitivity"], Custom), "input-sensitivity"),
    on_row(s("noise-suppression", VoiceVideo, "Voice processing", "Noise suppression", None, &["krisp", "background noise", "deepfilter", "noise"], Custom), "noise"),
    on_row(s("echo-cancellation", VoiceVideo, "Voice processing", "Echo cancellation", None, &["echo", "feedback"], Custom), "row-set-echo"),
    #[cfg(windows)]
    s("raw-input", VoiceVideo, "Voice processing", "Bypass System Audio Input Processing", Some("System audio processing may interfere with Waffle's audio processing"), &["raw", "driver", "effects", "microphone", "enhancements"], Custom),
    s("camera", VoiceVideo, "Camera", "Camera", None, &["webcam", "video", "preview"], Custom),
    s("stream-previews", VoiceVideo, "Streaming", "Show Stream Previews", Some("Allows others to see a preview of your stream before they join."), &["go live", "screen share", "thumbnail", "privacy"], Custom),
    s("stream-attenuation", VoiceVideo, "Streaming", "Stream Attenuation", Some("Automatically reduce stream volume when people are talking."), &["duck", "stream volume", "go live"], Custom),
    s("voice-sounds", VoiceVideo, "Sounds", "Voice sounds", Some("Join, leave, mute and deafen cues"), &["join sound", "leave sound", "cues", "sound effects"], Custom),
    s("entrance-sound", VoiceVideo, "Entrance Sounds", "Entrance sound", Some("A soundboard sound that plays when you join a voice channel"), &["entrance", "join sound", "soundboard", "intro", "nitro"], Custom),
    on_row(s("reset-voice", VoiceVideo, "Advanced", "Reset voice and video settings", None, &["defaults", "reset"], Custom), "reset"),
    // Accessibility: Discord's sections and rows, in its order (docs/discord-settings-re.md §2).
    s("chat-font-size", Accessibility, "Text readability", "Text size in chat", Some("Adjust the size of the chat font."), &["font size", "font scaling", "text size", "bigger text", "smaller text"], Custom),
    s("underline-links", Accessibility, "Text readability", "Always underline links", Some("Make links stand out more."), &["links", "underline"], Switch(Toggle::UnderlineLinks)),
    s("display-name-styles", Accessibility, "Text readability", "Display name styles", Some("Show the fonts, colours and effects people give their names."), &["name font", "name style", "nameplate", "gradient"], Switch(Toggle::DisplayNameStyles)),
    s("ui-density", Accessibility, "Visual density", "UI density", Some("Adjust the space between server, channel, and member lists."), &["list spacing", "density", "compact", "spacious"], Custom),
    s("message-display", Accessibility, "Visual density", "Chat message display", Some("Change the appearance of chat messages."), &["compact", "cozy", "message display", "irc"], Custom),
    s("group-spacing", Accessibility, "Visual density", "Space between message groups", Some("Adjust the spacing between message groups."), &["spacing", "gap", "padding"], Custom),
    s("zoom", Accessibility, "Visual density", "Zoom level", Some("Adjust the size of the interface."), &["zoom", "scale", "size", "bigger", "smaller"], Custom),
    s("saturation", Accessibility, "Colour and contrast", "Saturation", Some("Reduce the saturation of colors within the app"), &["color", "colour", "saturation", "grayscale", "greyscale"], Custom),
    s("desaturate-user-colors", Accessibility, "Colour and contrast", "Apply saturation setting to custom colors", Some("Apply the above setting to custom color choices, like role colors."), &["role colors", "saturation"], Switch(Toggle::DesaturateUserColors)),
    s("high-contrast", Accessibility, "Colour and contrast", "Enable high contrast mode", Some("Enhance visibility with bold colors and sharp contrast."), &["contrast", "high contrast"], Switch(Toggle::HighContrast)),
    s("contrast-sync", Accessibility, "Colour and contrast", "Sync contrast settings", Some("Follow your computer's contrast setting."), &["contrast", "high contrast", "system"], Switch(Toggle::ContrastSync)),
    s("switch-icons", Accessibility, "Colour and contrast", "Show on/off indicators", Some("On forms, menus and settings, on/off toggles will have icons."), &["toggle", "switch", "indicator", "icons"], Switch(Toggle::SwitchIcons)),
    s("role-style", Accessibility, "Role colors", "Role colors", Some("Choose how you would like role colors to be displayed."), &["role color", "role colour", "name color", "dot"], Control::Choice(Choice::RoleStyle)),
    s("official-messages", Accessibility, "Official Messages", "Official Messages", None, &["official", "announcement", "highlight", "server color", "colour"], Control::Choice(Choice::OfficialMessages)),
    s("reduce-motion", Accessibility, "Reduced motion", "Enable reduced motion", Some("Reduce the amount and intensity of animations, hover effects, and other moving effects."), &["animation", "motion", "springs", "reduce motion"], Custom),
    s("reduce-motion-sync", Accessibility, "Reduced motion", "Sync with computer setting", None, &["animation", "motion", "system"], Custom),
    s("min-toast", Accessibility, "Reduced motion", "Minimum notification duration", Some("Keep pop-up notifications on screen for at least this long."), &["toast", "notification", "duration", "popup"], Custom),
    s("gif-autoplay", Accessibility, "Reduced motion", "Play GIFs when Waffle is focused", None, &["gif", "autoplay", "animation"], Custom),
    s("animate-emoji", Accessibility, "Reduced motion", "Play animated emoji", None, &["emoji", "animated", "animation"], Custom),
    s("sticker-animation", Accessibility, "Play sticker animations", "Play sticker animations", None, &["sticker", "animation", "animate"], Control::Choice(Choice::StickerAnimation)),
    s("tts-rate", Accessibility, "Audio and screen reader", "Text-to-speech rate", Some("Control the speed at which text is read aloud"), &["tts", "speech", "speak", "voice", "rate", "read aloud"], Custom),
    s("image-descriptions", Accessibility, "Audio and screen reader", "Show image descriptions", Some("Image descriptions are used to describe images for screen readers."), &["alt text", "description", "screen reader"], Custom),
    // Chat: Discord's Messages and Chat Box rows (Appearance there).
    s("inline-embed-media", Chat, "Show images, videos, and lolcats", "When posted as links to chat", None, &["images", "videos", "media", "links", "inline"], Switch(Toggle::InlineEmbedMedia)),
    s("inline-attachment-media", Chat, "Show images, videos, and lolcats", "When uploaded directly to Discord", None, &["images", "videos", "media", "uploads", "attachments", "inline"], Switch(Toggle::InlineAttachmentMedia)),
    s("render-embeds", Chat, "Display", "Show embeds and link previews", None, &["links", "preview", "unfurl", "embeds"], Switch(Toggle::RenderEmbeds)),
    s("render-reactions", Chat, "Display", "Show emoji reactions", None, &["reactions", "emoji"], Switch(Toggle::RenderReactions)),
    s("tts-command", Chat, "Display", "Allow playback and usage of /tts command", Some("Using the /tts command speaks your message out loud. Turn this off if you prefer to see /tts messages as text only."), &["tts", "text to speech", "speak", "read aloud", "voice"], Switch(Toggle::TtsCommand)),
    s("threads-beside", Chat, "Display", "Open threads in split view", None, &["thread", "sidebar", "panel", "beside", "full view"], Switch(Toggle::Pick(Pick::ThreadsBeside))),
    s("compact-avatars", Chat, "Display", "Show user avatars", None, &["avatars", "compact", "pictures"], Switch(Toggle::CompactAvatars)),
    s("time-format", Chat, "Time format", "Time format", None, &["time", "timestamp", "am pm", "clock", "24h", "24-hour clock", "12-hour"], Control::Choice(Choice::TimeFormat)),
    s("search-scope", Chat, "By default, searching in DMs...", "By default, searching in DMs...", None, &["search", "dm", "all dms"], Control::Choice(Choice::SearchScope)),
    s("speak-all", Chat, "Speak all messages out loud", "Speak all messages out loud", Some("Speaks messages out loud, even if they weren't using the /tts command."), &["tts", "text to speech", "speak", "read aloud", "voice"], Control::Choice(Choice::SpeakAll)),
    s("spoilers", Chat, "Show spoiler content", "Show spoiler content", None, &["spoiler", "hidden", "blur", "reveal"], Control::Choice(Choice::Spoilers)),
    s("live-preview", Chat, "Chat box", "Preview emoji, mentions, and markdown syntax as you type", None, &["markdown", "preview", "bold", "formatting", "rich text"], Switch(Toggle::Pick(Pick::LivePreview))),
    s("convert-emoticons", Chat, "Chat box", "Automatically convert emoticons in your messages to emoji", Some("For example, when you type :) Waffle will convert it to \u{1f642}"), &["emoticon", "smiley", ":)", "emoji"], Switch(Toggle::ConvertEmoticons)),
    s("sticker-suggestions", Chat, "Chat box", "Show stickers in autocomplete results", None, &["stickers", "autocomplete", "suggestions", "emoji"], Switch(Toggle::Pick(Pick::StickerSuggestions))),
    s("game-suggestions", Chat, "Chat box", "Show games in autocomplete results", Some("Waffle doesn't suggest games yet. This is for your other Discord apps."), &["games", "autocomplete", "suggestions", "mention"], Switch(Toggle::Pick(Pick::GameSuggestions))),
    s("send-button", Chat, "Chat box", "Show send message button", None, &["send", "button", "enter"], Switch(Toggle::SendButton)),
    s("clean-links", Chat, "Chat box", "Remove tracking from pasted links", Some("Takes known tracking parameters, like utm_source, out of links you paste"), &["tracking", "privacy", "url", "utm", "paste"], Switch(Toggle::CleanLinks)),
    s("reply-pings", Chat, "Chat box", "Mention people when I reply", Some("How the @ switch starts on a reply. Each channel keeps the last choice you made there."), &["reply", "ping", "mention", "@ on", "@ off"], Switch(Toggle::ReplyPings)),
    s("apps-button", Chat, "Chat box", "Show apps button", None, &["apps", "commands", "chat bar", "button"], Switch(Toggle::Bar(BarButton::Apps))),
    s("emoji-button", Chat, "Chat box", "Show emoji button", None, &["emoji", "chat bar", "button"], Switch(Toggle::Bar(BarButton::Emoji))),
    s("gif-button", Chat, "Chat box", "Show GIF button", None, &["gif", "chat bar", "button"], Switch(Toggle::Bar(BarButton::Gif))),
    s("sticker-button", Chat, "Chat box", "Show sticker button", None, &["sticker", "chat bar", "button"], Switch(Toggle::Bar(BarButton::Sticker))),
    s("picker-format", Chat, "Expression picker format", "Expression picker format", None, &["emoji", "gif", "sticker", "picker", "condensed", "flexible", "chat bar"], Control::Choice(Choice::PickerFormat)),
    // Notifications
    s("desktop-notifications", Notifications, "Desktop", "Desktop notifications", Some("For DMs, mentions and what your server settings ask for"), &["alerts", "banner", "popup", "toast", "notify"], Switch(Toggle::DesktopNotifications)),
    s("dock-badge", Notifications, "Desktop", "Enable Unread Message Badge", Some("Shows a red badge on the app icon when you have unread messages."), &["badge", "count", "dock", "mentions", "unread", "dot", "taskbar"], Switch(Toggle::DockBadge)),
    #[cfg(target_os = "windows")]
    s("taskbar-flash", Notifications, "Desktop", "Enable Taskbar Flashing", Some("Flashes the app in your taskbar when you have new notifications."), &["flash", "blink", "taskbar", "attention"], Switch(Toggle::TaskbarFlash)),
    s("friend-online-notifications", Notifications, "Notify me when...", "Friends come online", None, &["friend", "online", "presence", "status", "notify"], Switch(Toggle::Notify(Flag::FriendOnline))),
    s("stream-notifications", Notifications, "Notify me when...", "People I know start streaming in small servers", None, &["go live", "stream", "screen share", "notify"], Switch(Toggle::Notify(Flag::StreamStarts))),
    s("anniversary-notifications", Notifications, "Notify me when...", "A friend and I reach a friendship anniversary", None, &["friend", "anniversary", "notify"], Switch(Toggle::Notify(Flag::FriendAnniversary))),
    s("profile-update-notifications", Notifications, "Notify me when...", "Friends update their profile", None, &["friend", "profile", "avatar", "notify"], Switch(Toggle::Notify(Flag::ProfileUpdates))),
    s("reaction-notifications", Notifications, "Someone reacts to my messages", "Someone reacts to my messages", None, &["reaction", "react", "emoji", "notify"], Control::Choice(Choice::ReactionNotifications)),
    s("message-sounds", Notifications, "Sounds", "Message and mention sounds", None, &["sound", "ding", "ping", "audio", "ringtone", "incoming ring"], Custom),
    s("one-ping-per-dm", Notifications, "Sounds", "One sound per DM until I read it", Some("Only the first message in a row pings. The rest still show and count."), &["ping", "spam", "repeated", "dm", "quiet"], Custom),
    s("cue-volume", Notifications, "Sounds", "Sound volume", Some("How loud Waffle's own sounds are, apart from voices and the soundboard."), &["volume", "loud", "quiet", "notification volume"], Custom),
    s("all-sounds-off", Notifications, "Sounds", "Disable All Notification Sounds", Some("Disables all notification sounds, including voice & video sound effects. Your individual sound preferences will be saved and restored if you turn this on."), &["mute", "silence", "quiet", "sound", "sounds off"], Custom),
    s("mobile-delay", Notifications, extras::DELAY_GROUP, "Mobile Notification Delay", Some("How long you're away from this computer before your phone is notified"), &["phone", "push", "afk", "idle", "timeout"], Custom),
    s("new-server-level", Notifications, extras::SERVERS_GROUP, "Notify me about", Some("Set as you join a server. The ones you're in stay as they are."), &["new server", "default", "mentions only", "join", "all messages"], Custom),
    s("new-server-everyone", Notifications, extras::SERVERS_GROUP, "Suppress @everyone and @here", None, &["new server", "everyone", "here", "default"], Custom),
    s("new-server-roles", Notifications, extras::SERVERS_GROUP, "Suppress All Role @mentions", None, &["new server", "role", "default"], Custom),
    s("email-notifications", Notifications, "Email notifications", "Email notifications", Some("Which emails Discord sends you, and Unsubscribe"), &["email", "newsletter", "marketing", "unsubscribe", "tips"], Custom),
    // Keybinds
    s("keybinds", Keybinds, "Your keybinds", "Your keybinds", Some("Shortcuts that work while another app is in front"), &["shortcut", "hotkey", "global", "push to talk key"], Custom),
    s("default-keybinds", Keybinds, "Default keybinds", "Default keybinds", None, &["shortcut", "hotkey", "keyboard"], Custom),
    // Cloud storage
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("cloud-storage", CloudStorage, "Files over your upload limit", "Cloud storage", Some("Send files too big for Discord as links to your own Google Drive, OneDrive, pCloud or S3 bucket"), &["google drive", "onedrive", "pcloud", "s3", "bucket", "r2", "big files", "large files", "upload limit", "rclone"], Custom),
    // Waffle P2P
    #[cfg(feature = "p2p")]
    s("p2p-auto", WaffleP2p, "Auto-download", "Auto-download", Some("Fetch Waffle P2P files before you open them, from the people you choose"), &["p2p", "peer", "auto download", "big files", "large files"], Custom),
    #[cfg(feature = "p2p")]
    s("p2p-cache", WaffleP2p, "Cache", "Cache", Some("How much space Waffle P2P files may take, and Clear Cache"), &["p2p", "cache", "storage", "disk", "space", "clear"], Custom),
    // Advanced
    s("developer-mode", Advanced, "Developer", "Developer mode", Some("Adds Copy ID to the menus of servers, channels, people and messages"), &["copy id", "developer", "debug", "ids"], Switch(Toggle::DeveloperMode)),
    s("show-fps", Advanced, "Developer", "Show framerate counter", Some("A readout of how many frames the app draws each second; it keeps the window drawing while it is on."), &["fps", "frame rate", "framerate", "performance", "debug", "counter"], Switch(Toggle::ShowFps)),
    s("open-at-login", Advanced, "System", "Open Waffle", Some("Automatically open Waffle when your computer starts up"), &["startup", "login", "boot", "autostart", "launch"], Switch(Toggle::OpenAtLogin)),
    #[cfg(target_os = "windows")]
    s("close-to-tray", Advanced, "System", "Minimize Waffle to System Tray", Some("Clicking X minimizes Waffle instead of closing it completely."), &["tray", "close", "quit", "minimise", "background"], Switch(Toggle::CloseToTray)),
    #[cfg(target_os = "macos")]
    s("menu-bar", Advanced, "System", "Show Waffle in the menu bar", Some("Mute, deafen and open Waffle from the menu bar"), &["menu bar", "tray", "status", "icon", "mute"], Switch(Toggle::Own(Own::MenuBar))),
    s("start-minimized", Advanced, "System", "Start Waffle minimized", Some("Start Waffle in the background, out of your way."), &["startup", "login", "minimised", "background", "hidden"], Switch(Toggle::StartMinimized)),
    // Listed while Developer mode is on.
    s("stream-info", Advanced, "Diagnostics", "Stream Info Overlay", Some("Display stream information on video tiles on mouseover"), &["stream", "fps", "resolution", "bitrate", "stats", "debug"], Custom),
    s("debug-logging", Advanced, "Diagnostics", "Debug Logging", Some("Keeps what Waffle logs in a file, to attach when you report a bug"), &["log", "debug", "file", "bug"], Custom),
    s("record-voice", Advanced, "Diagnostics", "Diagnostic Audio Recording", Some("Diagnostic audio recording is used for analyzing audio problems. The last five minutes of your microphone are saved when a call ends."), &["audio", "record", "microphone", "debug", "wav"], Custom),
    s("crash-logs", Advanced, "Crash logs", "Crash logs", Some("Save a crash report to attach to a bug"), &["crash", "log", "report", "bug", "debug", "panic"], Custom),
    // Experiments: changes on trial, listed while Developer mode is on and removed once they're the default.
    // Updates
    // One row holds the version, the status and its action (check, download, or restart to update).
    on_row(s("check-for-updates", Updates, "Waffle", "Check for updates", Some("The version you're on, and Restart to update once one is downloaded"), &["update", "version", "upgrade", "release", "about", "latest", "restart to update", "install", "restart"], Custom), "update-status"),
    s("whats-new", Updates, "Waffle", "What's new", Some("Release notes on GitHub"), &["release notes", "changelog", "release", "version", "update"], Custom),
    s("last-checked", Updates, "Waffle", "Last checked", None, &["update", "check", "version"], Custom),
    s("auto-download-updates", Updates, "Automatic updates", "Download updates automatically", Some("Off, Waffle still checks and tells you, then downloads when you ask"), &["update", "upgrade", "auto update", "background", "download", "release"], Switch(Toggle::AutoDownloadUpdates)),
    // Activity privacy
    s("share-activity", ActivityPrivacy, "Activity status", "Share your activity status", Some("What you're playing or listening to, as Discord's apps detect it"), &["game", "playing", "spotify", "rich presence", "status", "activity"], Switch(Toggle::ShareActivity)),
    s("share-online", ActivityPrivacy, "Activity status", "Share when I come online", Some("Allow friends to receive a push notification when you come online."), &["online", "notify friends", "presence"], Switch(Toggle::Pick(Pick::ShareComingOnline))),
    s("share-streaming", ActivityPrivacy, "Activity status", "Share when I start streaming", Some("Allow members that you interact with the most to get a notification when you start streaming in small servers."), &["go live", "stream", "notify"], Switch(Toggle::Pick(Pick::ShareStreaming))),
    s("join-friends", ActivityPrivacy, "Activity joining", "Allow friends to join my game", Some("Allows friends to join without sending a request."), &["game", "join", "invite"], Switch(Toggle::Pick(Pick::JoinFromFriends))),
    s("join-voice", ActivityPrivacy, "Activity joining", "Allow voice channel participants to join my game", Some("Allow anyone in a shared voice channel to join my game without sending a request. This feature only works in non-Community-enabled servers."), &["game", "join", "voice"], Switch(Toggle::Pick(Pick::JoinFromVoice))),
    s("activity-join-default", ActivityPrivacy, "Where I share activity", "Automatically share my activity with", Some("Whether servers you join see your activity, then a switch for each server you're in"), &["server", "guild", "per server", "activity", "privacy", "hide", "200 members", "joining a server"], Custom),
    // Game overlay
    s("game-overlay", GameOverlay, "Game overlay", "Enable in-game overlay", Some("Over a game running in a window or borderless full screen. Toggle Overlay Lock (in Keybinds) opens it."), &["overlay", "in game", "hud", "game", "shift tab"], Switch(Toggle::GameOverlay)),
    s("overlay-chat-toasts", GameOverlay, "Game overlay", "Show text chat notifications", Some("Messages that would notify you also show over the game"), &["overlay", "notification", "toast", "message"], Switch(Toggle::OverlayChatToasts)),
    s("overlay-only-talking", GameOverlay, "Game overlay", "Show only who's talking", Some("Everyone else in voice is counted"), &["overlay", "voice", "speaking", "roster"], Switch(Toggle::OverlayOnlyTalking)),
    s("overlay-lock", GameOverlay, "Shortcut", "Toggle Overlay Lock", Some("Also listed under Keybinds"), &["overlay", "keybind", "shortcut", "lock", "open"], Custom),
    s("overlay-watch-stream", GameOverlay, OVERLAY_NOTICES, "Watch Stream", Some("Tells you when a stream starts in your current voice channel, with a shortcut to watch in Overlay."), &["overlay", "stream", "go live", "notification"], Switch(Toggle::OverlayNotice(Notice::WatchStream))),
    s("overlay-now-playing", GameOverlay, OVERLAY_NOTICES, "Now Playing", Some("Notifies you when a friend starts playing the game you are currently playing."), &["overlay", "friend", "playing", "notification"], Switch(Toggle::OverlayNotice(Notice::NowPlaying))),
    s("overlay-other-games", GameOverlay, OVERLAY_NOTICES, "Now Playing - Other Games You Play", Some("Shows notifications for friends playing other games from your play history."), &["overlay", "friend", "playing", "history"], Switch(Toggle::OverlayNotice(Notice::OtherGames))),
    s("overlay-go-live", GameOverlay, OVERLAY_NOTICES, "Go Live", Some("Lets you know when you are able to stream a game when the overlay first opens."), &["overlay", "stream", "share"], Switch(Toggle::OverlayNotice(Notice::GoLive))),
    s("overlay-game-activity", GameOverlay, OVERLAY_NOTICES, "Game Activity", Some("Shows friends who are currently playing, or have recently played the game you're currently playing."), &["overlay", "friend", "recently"], Switch(Toggle::OverlayNotice(Notice::GameActivity))),
    s("overlay-welcome", GameOverlay, OVERLAY_NOTICES, "Welcome", Some("Shows a notice every time the overlay opens to let you know that the overlay is now active."), &["overlay", "ready", "start", "notification"], Switch(Toggle::OverlayNotice(Notice::Welcome))),
    s("overlay-corner", GameOverlay, "Notification position", "Notification position", Some("Where toasts land over the game"), &["overlay", "corner", "position", "notification"], Control::Choice(Choice::OverlayCorner)),
    s("overlay-roster", GameOverlay, "Voice roster while playing", "Voice roster while playing", Some("What the pinned voice widget shows of each person"), &["overlay", "voice", "avatar", "names", "roster"], Control::Choice(Choice::OverlayRoster)),
    s("overlay-voice-scale", GameOverlay, "Voice roster size", "Voice roster size", Some("How big the pinned voice roster draws over the game. Toasts and the open overlay keep their size."), &["overlay", "scale", "size", "zoom", "bigger", "smaller", "roster", "voice"], Custom),
    s("overlay-max-users", GameOverlay, "Max Users Displayed", "Max Users Displayed", Some("How many people the voice roster lists, whoever\u{2019}s talking first. Off lists everyone."), &["overlay", "max", "users", "limit", "roster", "voice"], Custom),
    s("overlay-games", GameOverlay, "Games", "Games", Some("A switch for each game played here"), &["overlay", "game", "per game", "disable"], Custom),
    s("overlay-report", GameOverlay, "Troubleshooting", "Report a Problem", Some("If Overlay isn't working as expected, let us know so we can fix it."), &["overlay", "bug", "issue", "broken", "help"], Control::Link("https://github.com/frstycodes/waffle/issues")),
    // Clips
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("clips-enabled", Clips, "Clips", "Enable Clipping", Some("Enables you to capture clips while you're streaming by using the clipping keybind."), &["clip", "record", "stream", "replay", "video"], Custom),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("clips-length", Clips, "Clips", "Clip Length", Some("By default, clips are 30 seconds long."), &["clip", "duration", "seconds", "minutes"], Custom),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("clips-key", Clips, "Clips", "Save Clip", Some("Also listed under Keybinds"), &["clip", "keybind", "shortcut"], Custom),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("clips-reminders", Clips, "Clips", "Clip Reminders", Some("After a clip is captured, show a reminder for new clips"), &["clip", "toast", "notification"], Custom),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("clips-folder", Clips, "Clips", "Storage Location", Some("Choose where to store your clips."), &["clip", "folder", "save", "path"], Custom),
    s("clips-voice", Clips, "Your voice", "Allow my voice to be recorded in Clips", Some("By turning on this setting, your voice may be included when someone in the same voice channel uses Clips."), &["clip", "consent", "privacy", "record"], Switch(Toggle::Pick(Pick::ClipVoice))),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    s("clips-all", Clips, "All Clips", "All Clips", None, &["clip", "library", "saved", "videos"], Custom),
    s("registered-games", ActivityPrivacy, "Registered games", "Registered games", Some("Games detected here, each with its own switch, and Add it! for one that isn't"), &["game", "detect", "detection", "add it", "registered", "playing"], Custom),
];

impl<P: Scope> Setting<P> {
    pub fn row_id(&self) -> &'static str {
        self.row.unwrap_or(self.id)
    }
}

// The groups a page shows, in registry order.
pub fn groups<P: Scope>(table: &'static [Setting<P>], page: P) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for setting in table.iter().filter(|s| s.page == page) {
        if !out.contains(&setting.group) {
            out.push(setting.group);
        }
    }
    out
}

// Settings matching every word of `query`, best first: the exact title, then an exact synonym ("mic" is the
// input device, not Mic test), then a title starting with it; per word, a title word beats a synonym, which
// beats the group or page name, which beats the caption. Ties keep registry order (page order, then on the page).
pub fn search<P: Scope>(table: &'static [Setting<P>], query: &str) -> Vec<&'static Setting<P>> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let phrase = words.join(" ");
    let mut hits: Vec<(u32, usize, &'static Setting<P>)> = table
        .iter()
        .enumerate()
        .filter_map(|(i, setting)| {
            let title = setting.title.to_lowercase();
            let mut total = match () {
                _ if title == phrase => 400,
                _ if setting.keywords.iter().any(|k| *k == phrase) => 300,
                _ if title.starts_with(&phrase) => 250,
                _ => 0,
            };
            for word in &words {
                total += word_score(setting, word)?;
            }
            Some((total, i, setting))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|(_, _, s)| s).collect()
}

fn word_score<P: Scope>(setting: &Setting<P>, word: &str) -> Option<u32> {
    let starts = |text: &str| text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word));
    if starts(setting.title) {
        return Some(60);
    }
    if setting.keywords.iter().any(|k| starts(k)) {
        return Some(45);
    }
    if starts(setting.group) || starts(Scope::label(setting.page)) {
        return Some(25);
    }
    setting.caption.filter(|c| c.to_lowercase().contains(word)).map(|_| 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[Page] = &[Account, Profiles, ContentSocial, AuthorizedApps, Devices, Connections, Appearance, Accessibility, VoiceVideo, Chat, Notifications, Keybinds, #[cfg(any(target_os = "macos", target_os = "windows"))] CloudStorage, #[cfg(feature = "p2p")] WaffleP2p, Advanced, Updates, ActivityPrivacy, GameOverlay, Clips, Experiments];

    #[test]
    fn ids_and_rows_are_unique() {
        let mut ids: Vec<&str> = SETTINGS.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), SETTINGS.len(), "duplicate setting id");
        let mut rows: Vec<&str> = SETTINGS.iter().map(|s| s.row_id()).collect();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.len(), SETTINGS.len(), "two settings highlight the same row");
    }

    #[test]
    fn update_words_find_the_updates_page() {
        for word in ["update", "version", "upgrade", "release", "restart to update"] {
            assert_eq!(search(SETTINGS, word).first().map(|s| s.page), Some(Updates), "{word}");
        }
        assert_eq!(search(SETTINGS, "auto update").first().map(|s| s.id), Some("auto-download-updates"));
    }

    #[test]
    fn every_page_has_settings() {
        // Experiments is empty between trials; the nav leaves it out then (Page::listed).
        for page in ALL.iter().copied().filter(|&page| page != Experiments) {
            assert!(!groups(SETTINGS, page).is_empty(), "{page:?} lists nothing");
        }
    }

    #[test]
    fn a_page_keeps_each_group_together() {
        for &page in ALL {
            let order: Vec<&str> = SETTINGS.iter().filter(|s| s.page == page).map(|s| s.group).collect();
            let mut seen: Vec<&str> = Vec::new();
            for (i, group) in order.iter().enumerate() {
                assert!(i == 0 || order[i - 1] == *group || !seen.contains(group), "{page:?}: {group} is split");
                seen.push(group);
            }
        }
    }

    #[test]
    fn synonyms_find_their_setting_first() {
        let first = |q: &str| search(SETTINGS, q).first().map(|s| s.id);
        assert_eq!(first("dark"), Some("theme"));
        assert_eq!(first("mic"), Some("input-device"));
        assert_eq!(first("ptt"), Some("input-mode"));
        assert_eq!(first("2fa"), Some("two-factor"));
        let copy_id: Vec<&str> = search(SETTINGS, "copy id").iter().take(2).map(|s| s.id).collect();
        assert!(copy_id.contains(&"user-id") && copy_id.contains(&"developer-mode"), "{copy_id:?}");
        assert_eq!(first("spotify").map(|id| id == "connections" || id == "share-activity"), Some(true));
    }

    #[test]
    fn a_title_match_beats_a_caption_match() {
        let hits: Vec<&str> = search(SETTINGS, "noise").iter().map(|s| s.id).collect();
        assert_eq!(hits.first(), Some(&"noise-suppression"));
        assert!(hits.contains(&"input-profile") || hits.len() == 1);
    }

    #[test]
    fn every_word_must_match() {
        assert!(search(SETTINGS, "friend request").iter().take(3).all(|s| s.group.starts_with("Who can")));
        assert!(search(SETTINGS, "theme xyzzy").is_empty());
        assert!(search(SETTINGS, "   ").is_empty());
    }

    #[test]
    fn exact_title_ranks_above_prefix() {
        let hits: Vec<&str> = search(SETTINGS, "camera").iter().map(|s| s.id).collect();
        assert_eq!(hits.first(), Some(&"camera"));
    }
}
