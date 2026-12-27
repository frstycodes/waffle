// Release builds are a GUI app on Windows, so no console window opens beside it; debug builds keep it for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod blocked_account;
#[cfg(feature = "shots")]
mod shots;
mod startup;
mod boot;
mod camera_preview;
mod connection_notice;
mod whats_new;
mod composer;
mod compose_slot;
mod gateway;
mod live_call;
mod lookups;
mod navigation;
mod sending;
mod sensitive;
mod voice_calls;
mod app_commands;
mod app_modal;
mod command_line;
mod command_picker;
mod recent_commands;
mod components;
mod interactions;
mod active_now;
mod activities;
mod activity_feed;
mod activity_launcher;
mod toast;
mod attachments;
mod send_later;
mod send_options;
mod app_keys;
mod crash;
mod add_app;
mod admin_dialog;
mod create_channel;
mod create_server;
mod modify_attachment;
#[cfg_attr(not(feature = "p2p"), path = "p2p_off.rs")]
mod p2p;
mod cloud;
mod clip_dialog;
mod crop_dialog;
mod restart;
mod feed_keys;
mod auth;
mod autostart;
mod ban;
mod cache;
mod downloads;
mod launch;
mod snapshot;
mod presences;
mod members;
mod store;
mod streamer_mode;
#[cfg(target_os = "macos")]
mod app_menus;
mod taskbar_badge;
mod tiered;
mod captcha;
mod query;
mod builtin_commands;
mod call;
mod emphasis;
mod call_controls;
mod call_issues;
mod call_previews;
mod call_session;
mod channel_menu;
mod channel_settings;
mod dm_call;
mod dm_ring;
mod device_prompt;
mod pick_card;
mod window_level;
mod dm_start;
mod announcements;
mod chat;
mod catch_up;
mod glide;
mod age_gate;
mod reminders;
mod chat_guard;
mod composer_emoji;
#[cfg(debug_assertions)]
mod demo;
mod discord;
mod drafts;
mod expression_favorites;
mod frecency_sync;
mod drag;
mod favorites;
mod emoticons;
mod icons;
mod illustration;
mod wallpaper;
mod winter;
mod images;
mod layout;
mod user_panel;
mod link_preview;
mod login;
mod lottie;
mod mascot;
mod material;
mod forum;
mod forward;
mod events;
mod report;
mod group_dm;
mod reactions;
mod feed_window;
mod idle;
mod my_status;
mod notice_bar;
mod mfa;
mod required_action;
mod status_page;
mod unknown_mentions;
mod window_place;
mod relations;
mod moderation;
mod requests;
mod gif;
mod game_invites;
mod game_profile;
mod games;
mod game_overlay;
mod go_live;
mod h264;
mod hidden;
mod home;
mod os_image;
mod notification_settings;
mod quiet_mentions;
mod overlays;
mod overwrites;
mod audio;
mod playback;
mod audio_player;
mod poll;
mod inbox;
mod invite;
mod joining;
mod status_menu;
mod stickers;
mod memory;
mod name_fonts;
mod menu;
mod message_menu;
mod mod_view;
mod motion;
mod palette;
mod pip;
mod presence;
mod profile;
mod notify;
mod panel;
mod part;
mod perf;
mod completion;
use completion::{complete_mention, wire_text};
use sending::reacting::adjust_reaction;
mod rail_drag;
mod role_popout;
mod sidebar;
mod sortable;
mod search;
mod search_filters;
mod search_menu;
mod search_results;
mod security_actions;
mod server_settings;
mod settings;
mod shortcuts;
mod autoscroll;
mod frame_rate;
mod shell;
mod user_menu;
mod video;
mod viewer;
mod hotkeys;
mod key_hook;
mod sounds;
mod soundboard;
mod soundboard_fx;
mod spotify;
mod switcher;
mod window_title;
mod system_message;
#[cfg(target_os = "windows")]
mod thumbbar;
#[cfg(target_os = "windows")]
mod tray;
mod text_file;
mod ui;
mod setup;
mod stage;
mod stage_audience;
mod stage_dialogs;
mod stage_floor;
mod stage_view;
mod update_card;
mod updater;
#[cfg(debug_assertions)]
mod design_system;
mod app_icon;
mod coat;
mod first_launch;
mod fonts;
mod voice;
mod voice_gate;
mod voice_message;
mod voice_status;
mod thread_state;
mod window_controls;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use discord::{Channel, ChannelKind, Client, Emoji, Event, Folder, Guild, ListItem, ListOp, Message, ReadState, Relationship, SendState, User};
use futures::StreamExt;
use gpui_kit::{
    AppContext, Context, Entity, FocusHandle, Hsla, RenderImage, ListAlignment, ListOffset, ListState, SharedString, Task, TitlebarOptions, Window,
    WindowOptions,
    component::input::{InlineToken, InputContent, InputEvent, InputState as SearchState, TextareaState},
    px, size,
};
use gpui_motion_kit::Motions;
use icons::Assets;
use login::Login;
use panel::RightPanel;
use feed_window::Feed;

const TYPING_TTL: Duration = Duration::from_secs(10);
const TYPING_SEND_EVERY: Duration = Duration::from_secs(8);
const DRAFTS_SAVE_AFTER: Duration = Duration::from_millis(500);

// Counts every allocation so the memory report can show Rust's own share (see memory.rs); the
// dhat-heap build records where each one comes from instead.
#[cfg(not(feature = "dhat-heap"))]
#[global_allocator]
static ALLOCATOR: memory::Counting = memory::Counting;
#[cfg(feature = "dhat-heap")]
#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

fn main() {
    // Run as the setup .exe, with --uninstall or by an update, Waffle does that job instead.
    if updater::adopt_instead() || setup::run_instead() {
        return;
    }
    #[cfg(target_os = "windows")]
    if !tray::claim_single_instance() {
        return;
    }
    crash::install();
    autostart::read_launch_args();
    #[cfg(feature = "dhat-heap")]
    memory::start_heap_profile();
    memory::start_reporting();
    ui::feel::install();
    startup::deep_links::listening(gpui_kit::application().with_assets(Assets)).run(move |cx| {
        gpui_kit::init(cx);
        app_keys::init(cx);
        call_controls::init(cx);
        shortcuts::init(cx);
        cx.text_system().add_fonts(fonts::bundled()).expect("bundled fonts");
        name_fonts::start(cx);
        // The design is drawn with `-webkit-font-smoothing: antialiased`; macOS smoothing would thicken every stroke.
        cx.text_system().set_font_smoothing(false);
        cx.set_http_client(std::sync::Arc::new(discord::Images::default()));
        cx.set_reduce_motion(settings::Prefs::load().reduces_motion());
        let mut prefs = settings::Prefs::load();
        prefs.app_icon.apply();
        autostart::sync(&mut prefs);
        // Re-pointed each launch, so a moved or updated app keeps its login item.
        if prefs.open_at_login {
            autostart::apply(true, prefs.start_minimized);
        }
        // WAVE_DESIGN=1 opens only the design system gallery, no sign-in needed.
        #[cfg(debug_assertions)]
        if std::env::var_os("WAVE_DESIGN").is_some() {
            design_system::open(cx);
            return;
        }

        #[cfg(debug_assertions)]
        if let Ok(scene @ ("updating" | "launching")) = std::env::var("WAFFLE_DEMO").as_deref() {
            demo::splash(scene == "launching", cx);
            return;
        }
        updater::clean_up();
        cx.background_spawn(async { attachments::sweep() }).detach(); // lint-allow(detached-task): one pass over the temp folder, then it ends
        let signed_in = first_launch::opens_signed_in();
        if let Some(staged) = updater::enabled().then(updater::pending).flatten() {
            startup::install_then_open(staged, signed_in, cx);
            return;
        }
        // Signed in: a small splash window shows while the main window loads hidden behind it.
        let demo = cfg!(debug_assertions) && std::env::var_os("WAFFLE_DEMO").is_some();
        // A minimized start has no window to cover, so no splash either.
        let splash = if signed_in && !demo && !autostart::start_minimized() { boot::splash::open("Signing in…", cx) } else { None };
        startup::open_main(splash, cx);
    });
}

enum Status {
    SignedOut(Login),
    Connecting,
    Online,
    Reconnecting,
    // The gateway refused us for good; nothing is retrying.
    Stopped,
}

#[derive(Clone)]
pub(crate) struct Typer {
    user_id: String,
    name: String,
    until: Instant,
}

use composer::suggest::{Autocomplete, SuggestLead};
pub(crate) use live_call::{Call, LIVE_LAPSE, NoticeWhy, REJOIN_AFTER, STAGE_CHANNEL, STAGE_WATCH_TIMEOUT, STREAM_FAILED_TO_START, STREAM_RECONNECTING, STREAM_VIEW_LOW_FPS, TAKEN_ELSEWHERE_WINDOW, VoiceNotice, WATCH_TIMEOUT, WatchState, Watching};

// Where Waffle keeps its files (store.rs).
use store::data_dir;

// The quietest mic level the meters show, in dBFS.
const SILENCE_DB: f32 = -100.;

// Where a picked emoji goes.
#[derive(Clone)]
enum EmojiTarget {
    Composer,
    // The box a sent message is edited in.
    Edit,
    Reaction(Box<Message>),
    CustomStatus,
    // A forum's tag being edited, and its default reaction, in channel settings.
    ForumTag,
    ForumReaction,
    // An answer's emoji in the poll creator, by row.
    PollAnswer(usize),
    ForwardNote,
    VoiceStatus,
    // A reaction to someone's status, avatar or activity from their profile.
    ProfileReaction,
    // A sticker's or sound's related emoji, in its server settings dialog.
    ServerAsset,
    RoleIcon,
    ServerTrait,
    // The name field in channel settings.
    ChannelName,
    // Your bio, on the Profiles page or your own full profile.
    Bio(Entity<gpui_kit::component::input::TextareaState>),
    // A message to someone, on their profile.
    ProfileMessage(Entity<gpui_kit::component::input::TextareaState>),
}

impl EmojiTarget {
    // A field in a settings window or a dialog over it: the picker is drawn above them, not under with the overlays.
    fn over_settings(&self) -> bool {
        matches!(self, EmojiTarget::ForumTag | EmojiTarget::ForumReaction | EmojiTarget::ServerAsset | EmojiTarget::RoleIcon | EmojiTarget::ServerTrait | EmojiTarget::ChannelName | EmojiTarget::Bio(_))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Channels,
    Panel,
    // The nav column of the settings views (app, server, channel), one width for all three.
    Settings,
    // The voice channel's chat beside the call, growing leftward.
    CallChat,
}

struct Drag {
    edge: Edge,
    start_x: f32,
    start_width: f32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Part {
    Pill(String),
    RailDm(String),
    Fold(String),
    Chevron(String),
}

type ComposerState = TextareaState;

pub struct Waffle {
    status: Status,
    launch: launch::Launch,
    client: Option<Client>,
    // The connected account's token, filed under its id once READY names the user.
    token: Option<String>,
    _session: Option<Task<()>>,
    me: Option<User>,
    my_status: discord::Status,
    custom_status: Option<discord::CustomStatus>,
    // When a status picked "For 1 hour" and the like falls back to Online.
    status_until: Option<chrono::DateTime<chrono::Local>>,
    idle: idle::Idle,
    notices: notice_bar::Notices,
    status_editor: Option<status_menu::StatusEditor>,
    poll_creator: Option<poll::PollCreator>,
    // Answers picked on a poll before Vote, and polls showing their results before you vote, by message.
    poll_picks: HashMap<String, Vec<u32>>,
    poll_peek: HashSet<String>,
    // Folded runs of joins opened to their lines, by the run's first message.
    open_join_runs: HashSet<String>,
    forward_dialog: Option<forward::ForwardDialog>,
    // Our interactions in flight, by the nonce we sent.
    interactions: HashMap<String, interactions::PendingInteraction>,
    command_picker: command_picker::CommandPicker,
    component_state: components::ComponentState,
    app_modal: Option<app_modal::AppModal>,
    announcements: announcements::Announcements,
    events: events::Events,
    report_dialog: Option<report::ReportDialog>,
    group_dialog: Option<group_dm::GroupDialog>,
    status_flyout: status_menu::Flyout,
    status_input: Entity<SearchState>,
    clear_after: status_menu::ClearAfter,
    guilds: Vec<Guild>,
    folders: Vec<Folder>,
    open_folders: HashSet<String>,
    // The dragged server has left the folder it came from this drag; that folder folds shut too.
    rail_left_folder: bool,
    // Reorderable lists by drag (sortable.rs): the rail and its folders, the channel list, roles.
    rail_board: sortable::Board,
    channel_board: sortable::Board,
    role_board: sortable::Board,
    tag_board: sortable::Board,
    favorite_board: sortable::Board,
    dm_board: sortable::Board,
    // Where a dragged channel would land: the row's id and above/below it.
    // What a drag in the rail or channel list carries, and what it is landing.
    drag_motion: drag::DragMotion,
    // Every server's members, roles and member list: a store of its own, so member updates redraw only their readers.
    members: Entity<members::Members>,
    dms: Vec<Channel>,
    // DMs waiting in Message Requests, requests and spam both; kept out of `dms` until accepted.
    dm_requests: Vec<Channel>,
    request_previews: requests::preview::Previews,
    // None shows direct messages.
    guild_id: Option<String>,
    channel: Option<Channel>,
    // lint-allow(unbounded-growth): one entry per server visited, bounded by the servers the user is in
    last_channel: HashMap<Option<String>, String>,
    feeds: HashMap<String, Feed>,
    list: ListState,
    // Where each channel left scrolled up was read from (a message id and how far into it), so coming
    // back opens there; a channel left at the bottom has none and opens on the newest message.
    scroll_anchors: HashMap<String, (String, gpui_kit::Pixels)>,
    read_states: HashMap<String, ReadState>,
    quiet_mentions: quiet_mentions::Quiet,
    // How far each server's events are read, by server.
    event_reads: HashMap<String, ReadState>,
    // lint-allow(unbounded-growth): one u64 per channel the gateway reported, bounded by the user's channel count
    last_message: HashMap<String, u64>,
    presences: Entity<presences::Presences>,
    // lint-allow(unbounded-growth): one pair per (server, channel) member range asked for, bounded by the user's channel count
    requested_members: HashSet<(String, String)>,
    // lint-allow(unbounded-growth): one entry per channel with someone typing; each typer expires after TYPING_TTL, bounded by the user channel count
    typing: HashMap<String, Vec<Typer>>,
    last_typing_sent: Option<Instant>,
    right_panel: RightPanel,
    composer: Entity<ComposerState>,
    // The composer not in use (the thread pane's or the channel's), and the thread while its composer is the live one.
    compose_slot: Option<compose_slot::ComposeSlot>,
    compose_thread: Option<Channel>,
    threads: thread_state::ThreadState,
    search_input: Entity<SearchState>,
    // The search popover: the keyboard's row, the calendar's day.
    search_pick: Option<usize>,
    search_day: chrono::NaiveDate,
    has_draft: bool,
    // Each channel's unsent composer, and its pending write to disk.
    drafts: drafts::Drafts,
    drafts_save: Option<Task<()>>,
    send_error: Option<SharedString>,
    replying: Option<Message>,
    // Discord's "@ ON / OFF" on the reply bar: whether the reply pings its author.
    reply_ping: bool,
    // Files picked, pasted or dropped, waiting to go out with the next message.
    pending_files: Vec<attachments::PendingFile>,
    // Each pending file's tile picture by path; None once the OS had none to give.
    file_previews: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    // Uploads in flight or failed, by the nonce of the message carrying them, kept for Resend.
    uploads: HashMap<String, UploadJob>,
    // Each running upload's task by nonce; dropping it (Cancel, Delete) stops the bytes going out.
    upload_tasks: HashMap<String, Task<()>>,
    talk_key_down: bool,
    prefs: settings::Prefs,
    settings: Option<settings::SettingsView>,
    first_run: Option<settings::first_run::FirstRun>,
    first_launch: Option<first_launch::FirstLaunch>,
    captcha: Option<Entity<captcha::dialog::CaptchaDialog>>,
    channel_settings: Option<channel_settings::ChannelSettings>,
    server_settings: Option<server_settings::view::ServerSettings>,
    settings_search: Entity<SearchState>,
    hotkeys: Option<hotkeys::Hotkeys>,
    // Keybinds the system refused because another app holds them.
    keybind_errors: Vec<String>,
    // Our mic level in dBFS, from the call or the mic test.
    mic_level: f32,
    mic_test: Option<settings::MicTestRun>,
    // Each slider's last painted bounds, so a click or drag maps to a value.
    slider_bounds: Rc<RefCell<HashMap<SharedString, gpui_kit::Bounds<gpui_kit::Pixels>>>>,
    // The open voice channel's call view replaces the chat.
    call_view: bool,
    // The voice panel's open popover: the connection's details, or noise suppression.
    voice_popover: Option<call::VoicePopover>,
    muted_cue: user_panel::MutedCue,
    device_menu: Option<call::DeviceMenu>,
    menu: Option<menu::OpenMenu>,
    // Go Live thumbnails by streamer: the CDN url and when it was fetched.
    // lint-allow(unbounded-growth): one thumbnail url per streamer seen, a handful of live streams at a time
    stream_previews: HashMap<String, (String, Instant, u32)>,
    // Forum channels' archived posts and post previews, by forum id.
    // lint-allow(unbounded-growth): one forum state per forum channel opened, bounded by the user's forum channels
    forums: HashMap<String, forum::ForumState>,
    developer_mode: bool,
    account_settings: crate::discord::AccountSettings,
    my_account: crate::discord::MyAccount,
    // Notification settings per server, "@me" for DMs.
    guild_settings: HashMap<String, discord::GuildSettings>,
    ignored: HashSet<String>,
    // Folds of hidden messages opened with Show, by the run's first message id.
    shown_folds: HashSet<String>,
    catch_up: catch_up::CatchUp,
    glide_task: Option<gpui_kit::Task<()>>,
    // The open feed's folds as last drawn; when they change, the list re-measures their rows.
    fold_layout: std::cell::RefCell<hidden::FoldLayout>,
    table_cache: chat::TableCache,
    // A DM call we started: ring them once the call connects.
    ring_on_connect: Option<String>,
    // The DM call we're ringing out on; its ringtone plays until someone joins, we leave, or a minute passes.
    ringing_out: Option<String>,
    // DM and group calls going on now, by channel, with who each still rings.
    dm_calls: HashMap<String, Vec<String>>,
    // Who is in each DM call: voice states with no server.
    dm_voice: Vec<discord::VoiceState>,
    // The DM call ringing us; its ringtone plays until we answer or decline, or it stops ringing.
    ringing_in: Option<String>,
    // The DM call we just left, its length, and when: its window reads "Call ended" briefly (dm_call.rs).
    dm_call_ended: Option<(String, u64, Instant)>,
    // A video call we started: the camera turns on once it connects.
    camera_on_connect: bool,
    // Voice channels whose member list is collapsed (Discord's "Hide Names").
    // Shift held: Discord's hover bar shows Delete instead of More.
    shift_held: bool,
    // The stream hover card under the pointer, which keeps it open off the row.
    stream_card_hover: Option<String>,
    // The open stream card's bounds as last drawn, the pointer's tunnel toward it, and the row whose
    // card the tunnel is holding open.
    stream_card_bounds: Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    stream_tunnel: ui::Tunnel,
    stream_hold: Option<String>,
    activity_feed: activity_feed::ActivityFeed,
    // A stream to start watching as soon as the call we're joining connects.
    watch_on_connect: Option<String>,
    // The window is in front; notifications for the open channel are skipped then.
    window_active: bool,
    // Since when the window has been hidden (minimized, to the tray), for Discord's video cut-off.
    window_hidden_since: Option<Instant>,
    // When each camera in the call was last on screen, for Discord's off-screen cut-off.
    // lint-allow(unbounded-growth): pruned to the call's cameras on every sync (`sync_video_wants`)
    camera_seen: HashMap<String, Instant>,
    // The open channel should land on its first unread once its messages are in.
    unread_scroll_pending: bool,
    // The channel last marked unread by hand: auto-read leaves it alone until it's opened again or we send there.
    // Not verified: Discord's exact rule for when the open channel reads itself again after Mark Unread.
    pub(crate) held_unread: Option<String>,
    dialog: Option<menu::Dialog>,
    // The ⌘/ Keyboard combos dialog (shortcuts.rs).
    keyboard_combos: bool,
    create_channel: Option<create_channel::CreateChannel>,
    admin_dialog: Option<admin_dialog::AdminDialog>,
    create_server: Option<create_server::CreateServer>,
    invite: Option<invite::Invite>,
    notification_settings: Option<notification_settings::NotificationSettings>,
    stage_topic: Option<stage_dialogs::StageTopic>,
    modify_attachment: Option<modify_attachment::ModifyAttachment>,
    clip_dialog: Option<clip_dialog::ClipDialog>,
    crop: Option<crop_dialog::CropDialog>,
    dialog_input: Entity<SearchState>,
    // Modify Attachment's Description (Alt Text).
    alt_input: Entity<TextareaState>,
    // A short notice at the bottom, e.g. why a moderation action failed.
    toast: Option<toast::Toast>,
    // A toast that carries a way back (Rejoin): its line under the title and its one action.
    toast_action: Option<toast::ToastAction>,
    // The Friends page's Add friend tab: the username field and how the last request went.
    add_friend_input: Entity<SearchState>,
    add_friend_note: Entity<TextareaState>,
    add_friend_result: Option<Result<SharedString, SharedString>>,
    // Set while a one-second repaint runs for Active Now's play clocks.
    active_now_ticking: Rc<std::cell::Cell<bool>>,
    // The gateway refused the token once and REST accepted it; set until the next READY.
    // The last 4004 was for a token the REST API still takes, and no READY has come since.
    auth_retried: bool,
    // The background updater: its status (a staged update installs on Restart or the next launch).
    updates: updater::Updates,
    // The Go Live picker: None closed, Some(None) loading, Some(Some(..)) listed.
    share_picker: Option<go_live::SharePicker>,
    // The source picked in the Go Live window, waiting for "Go Live".
    share_choice: Option<voice::ShareSource>,
    share_choice_label: Option<String>,
    // Who watches each Go Live we've heard of, by stream key (STREAM_UPDATE).
    // lint-allow(unbounded-growth): one entry per live stream we have heard of, replaced on every STREAM_UPDATE
    stream_viewers: HashMap<String, Vec<String>>,
    // Go Lives their streamer paused, by stream key (STREAM_UPDATE).
    stream_paused: HashSet<String>,
    // When we first saw each Go Live by stream key; Discord sends no start time.
    stream_live_since: HashMap<String, Instant>,
    // When the pointer last moved over the call view; the bar and header fade out after a while.
    call_pointer_at: Instant,
    call_pointer_inside: bool,
    // On the stage's own chrome (controls, header buttons): it stays up while the pointer rests there.
    call_pointer_on_chrome: bool,
    stage_ui: crate::call::StageUi,
    // Our stream's self-view: shown, and which corner of the stage it sits in.
    // Where a released self-view glides from, and when it let go.
    // The launch window while the hidden main window signs in and loads; None once it's gone.
    splash: Option<gpui_kit::WindowHandle<boot::splash::Splash>>,
    main_window: gpui_kit::AnyWindowHandle,
    // A server joined from an invite, opened when its GUILD_CREATE arrives.
    joining: Option<String>,
    // Bumped on each Go Live so an earlier stream's preview uploads stop.
    preview_generation: u64,
    // The call view filling the screen on its own, as Discord's full screen does.
    call_fullscreen: bool,
    // The voice channel's own chat, open beside the call.
    call_chat: bool,
    // New messages in the call's voice channel, floating over the stage while its chat is closed.
    call_previews: call_previews::CallPreviews,
    // When the call channel's unread count last changed, for the chat button's highlight.
    call_unread_at: Option<Instant>,
    // Voice channel → when its current session began (Unix seconds), from CHANNEL_INFO.
    voice_start: HashMap<String, u64>,
    // Voice channel → its status as Discord sends it (custom emoji as `<:name:id>`); absent when it has none.
    voice_status: HashMap<String, voice_status::ChannelStatus>,
    voice_status_dialog: Option<voice_status::VoiceStatusDialog>,
    // The running version's notes while What's New is open.
    whats_new: Option<Vec<whats_new::Section>>,
    // The winter welcome while it plays.
    winter_intro: Option<gpui_kit::Entity<winter::Intro>>,
    // Servers whose channel info we've asked for since connecting.
    channel_info_requested: HashSet<String>,
    // Each call participant's avatar colour for their tile; None while loading or when it failed.
    // lint-allow(unbounded-growth): one colour per person seen in a call, a few dozen at most
    avatar_colors: HashMap<String, Option<Hsla>>,
    pins: Option<Option<Result<Vec<Message>, SharedString>>>,
    // Messages whose spoilers were clicked open.
    revealed: Rc<RefCell<HashSet<String>>>,
    text_files: Rc<RefCell<text_file::TextFiles>>,
    relationships: Vec<Relationship>,
    friends_tab: home::FriendsTab,
    friends: home::FriendsUi,
    // Who was sent an invite to which server from the user menu, as (server, person), so its row says so.
    // lint-allow(unbounded-growth): one per invite you send by hand this session
    invited_to: HashSet<(String, String)>,
    // Your recent mentions once fetched (None while loading); kept after the popover closes for the page.
    inbox: Option<Option<Result<Vec<Message>, SharedString>>>,
    mentions_page: inbox::MentionsPage,
    // Your saved-for-later messages once fetched for the Inbox's Saved tab, and the ids of every saved
    // one (loaded on connect) for Save's label. Rc so each render's row context shares it.
    saved: Option<Option<Result<Vec<Message>, SharedString>>>,
    saved_ids: std::rc::Rc<HashSet<String>>,
    // The selected text or link a message menu opened over.
    menu_under: message_menu::Under,
    // A reaction frecency save is waiting out FRECENCY_SAVE_DELAY, so a burst of reactions sends once.
    frecency: frecency_sync::Synced,
    // The inbox popover, rising from the rail's Inbox tile.
    inbox_open: bool,
    inbox_tab: inbox::InboxTab,
    inbox_unreads: inbox::UnreadState,
    saved_page: inbox::SavedPage,
    // A jump waiting for the opened channel's history to land.
    pending_jump: Option<(String, String)>,
    // Where the pins popover or a reaction's emoji picker was opened from, so it rises from its trigger.
    popover_at: gpui_kit::Point<gpui_kit::Pixels>,
    // The full Inbox page in the content column ("See all").
    inbox_page: bool,
    // The Message Requests page, on its tab; None while it's closed.
    requests_page: Option<requests::RequestsTab>,
    // Joining a server: invite screen, onboarding, rules, Channels & Roles and the Server Guide.
    join: joining::Join,
    // A server page open in the content column instead of a channel (Server Guide, Channels & Roles).
    guild_page: Option<joining::GuildPage>,
    // The GIF picker: None closed.
    gif_picker: Option<overlays::GifPicker>,
    // Which tab the GIF picker shows; stickers share its frame.
    picker_tab: stickers::PickerTab,
    sticker_packs: Option<Result<Vec<discord::StickerPack>, SharedString>>,
    sticker_search: Entity<SearchState>,
    gif_search: Entity<SearchState>,
    // The channel open when Waffle last quit, reopened once the gateway is ready.
    restore: Option<(Option<String>, String)>,
    editing: Option<composer::edit_box::EditBox>,
    // lint-allow(unbounded-growth): one entry per mention or emoji picked in the composer this session, a few hundred at most
    mention_wire: HashMap<String, String>,
    autocomplete: Option<Autocomplete>,
    // What one composer keeps beyond its text, and what both share (composer/desk.rs).
    extras: composer::desk::Extras,
    desk: composer::desk::Desk,
    // Discord's "Hold Up!" over the composer: Enter on a mass ping waits for Send Now.
    hold_up: Option<send_options::HoldUp>,
    // The suggestion list's scroll, kept on the highlighted row.
    autocomplete_scroll: gpui_kit::ScrollHandle,
    channels_scroll: gpui_kit::ScrollHandle,
    rail_scroll: gpui_kit::ScrollHandle,
    panel_scroll: gpui_kit::ScrollHandle,
    flash: Option<String>,
    muted: bool,
    deafened: bool,
    call: Option<Call>,
    activities: activities::Activities,
    voice_error: Option<SharedString>,
    // The banner over the main column after another client of ours took the call.
    voice_notice: Option<VoiceNotice>,
    // The call that just ended, for a notice that explains it after the fact.
    last_call: Option<VoiceNotice>,
    // Our gateway session, to tell our voice state apart from another client's.
    gateway_session: String,
    // Which of the account's signed-in sessions this app is (Settings › Devices lists it first).
    auth_session_hash: String,
    // The call connecting now replaced one in the same server (our pick or a moderator's move):
    // it ended that one without a disconnect, and connecting sounds as a move.
    call_switched: bool,
    viewer: Option<viewer::Viewer>,
    profile_card: Option<profile::ProfileCard>,
    role_popout: role_popout::RolePopouts,
    emoji_popout: Option<chat::EmojiPopout>,
    tag_card: Option<profile::OpenTag>,
    linked_role: Option<chat::linked_role::OpenLinkedRole>,
    pin_reads: chat::PinReads,
    thread_lines: chat::ThreadLines,
    // The message whose hover bar opened the menu, and where that menu dropped.
    bar_menu: Option<(String, gpui_kit::Point<gpui_kit::Pixels>)>,
    status_menu: bool,
    // Debug builds only: the design system shown in place of the whole app.
    #[cfg(debug_assertions)]
    design_system: Option<Entity<design_system::DesignSystem>>,
    // The channel or DM row under the pointer, which shows its hover-only controls.
    hovered_row: Option<String>,
    // The message under the pointer, which shows its toolbar and, on a continuation, its time.
    hovered_message: Option<String>,
    // The attachment tile under the pointer (a waiting file, a sent picture), which shows its actions.
    hovered_tile: Option<String>,
    // The sent picture whose ALT popout is open, as `{message id}#{index}`.
    alt_popout: Option<String>,
    // The message with keyboard focus in the feed (feed_keys.rs); kept only while `feed_focus` holds focus.
    focused_message: Option<String>,
    feed_focus: FocusHandle,
    // The call card shown big (`call::tile_key`), or None for the even grid.
    call_focus: Option<String>,
    // The call stage's measured card area, which the grid is fitted to.
    // Profiles by user and server, shown at once from the last fetch while a fresh one loads.
    profiles: query::Query<discord::Profile>,
    // Profile effect layers by sku; None while fetching or after it failed, which draws no effect.
    profile_effects: profile::ProfileEffects,
    catalogue: game_profile::Catalogue,
    // Apps linked to your account, once a bot's DM asked.
    authorized_apps: Option<Vec<discord::AuthorizedApp>>,
    // Previews of Discord's own links (messages, invites), shared with the rows that draw them.
    link_previews: link_preview::Previews,
    // Who reacted, by message and emoji (`Emoji::path`), fetched on a pill's first hover; dropped when it changes.
    reactors: HashMap<(String, String), reactions::Reactors>,
    reactions_dialog: Option<reactions::ReactionsDialog>,
    games: games::Games,
    spotify: spotify::Spotify,
    emoji_picker: Option<EmojiTarget>,
    emoji_search: Entity<SearchState>,
    soundboard: soundboard::Soundboard,
    switcher: Option<switcher::Switcher>,
    places: switcher::Places,
    switcher_input: Entity<SearchState>,
    // The read position when the open channel was opened: messages after it sit under the NEW line.
    unread_marker: Option<u64>,
    // Scrolled well above the newest message: shows Discord's "Jump to Present" bar.
    scrolled_up: bool,
    // The floating composer's height, measured as it paints; the feed keeps that much room at its foot.
    composer_height: Rc<std::cell::Cell<f32>>,
    guard: chat_guard::GuardClock,
    age_gate: age_gate::AgeGate,
    reminders: reminders::Reminders,
    // The header pin button's centre, where Pinned Messages opens from wherever it's asked for.
    pins_list: ListState,
    pins_page: navigation::PinsPage,
    pip: pip::Pip,
    copied: Option<String>,
    focus: FocusHandle,
    channels_width: f32,
    settings_width: f32,
    // The settings views' nav list; one is open at a time.
    settings_nav_scroll: gpui_kit::ScrollHandle,
    panel_width: f32,
    // The side panel is one switch, open or closed, whatever `right_panel` has it show.
    panel_open: bool,
    // The pins' and threads' own widths, kept apart from the members' as the panel switches between them.
    side_widths: panel::SideWidths,
    drag: Option<Drag>,
    history: home::History<home::Stop>,
    folded: HashSet<String>,
    fold_save: sidebar::FoldSave,
    rail_marks: Vec<sidebar::Mark>,
    file_hover: Option<sidebar::FileHover>,
    // The channel the list was last scrolled for.
    list_revealed: Option<String>,
    banner_play: sidebar::BannerPlay,
    // A row to bring into view once, ahead of the open channel's.
    reveal_row: Option<String>,
    window_title: String,
    favorites: favorites::Favorites,
    // Set while the channel list shows Favorites: the channel opened from it, "" before one is.
    favorites_open: Option<String>,
    hovered: Option<String>,
    // The member row under the pointer: its avatar and decoration animate, as Discord's do.
    member_hover: Option<String>,
    motions: Motions<Part>,
    // The DM tiles on the rail with their counts, leaving ones included until their exit settles; None until
    // DMs first load, so the ones there at launch never animate in.
    rail_dms_shown: Option<Vec<(Channel, u32)>>,
    // Live messages pop in; history never animates. Shared with the list's row closure.
    arrivals: Rc<RefCell<Arrivals>>,
    reaction_syncs: Vec<sending::reacting::ReactionSync>,
    parts: part::Parts,
}

#[derive(Default)]
struct Arrivals {
    fresh: HashSet<String>,
    // Messages on their way out, with when they started and the row height they close from.
    leaving: HashMap<String, (Instant, f32)>,
}


// Servers by their index in `Waffle::guilds`: the rail is built every frame, and a cloned `Guild`
// carries all its channels.
enum RailEntry {
    Guild(usize),
    Folder(Folder, Vec<usize>),
}

// gpui's render images are BGRA, which is what the decoder produces, so the bytes go in as they are.
// Takes the pixels without a copy when nothing else holds the frame (a decoded remote picture).
fn render_image(frame: Arc<voice::VideoFrame>) -> Option<Arc<RenderImage>> {
    let (width, height) = (frame.width, frame.height);
    let bgra = Arc::try_unwrap(frame).map_or_else(|shared| shared.bgra.clone(), |frame| frame.bgra);
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

// Pending ids sort after every real snowflake.
fn order(id: &str) -> u64 {
    id.parse().unwrap_or(u64::MAX)
}

// A channel as the composer and drop zone name it: @someone in a DM, #channel elsewhere.
fn channel_mention(channel: &Channel) -> String {
    match channel.kind {
        ChannelKind::Dm => format!("@{}", channel.name),
        _ => format!("#{}", channel.name),
    }
}

// A message's files on their way, kept until Discord takes it so Resend can run it again.
#[derive(Clone)]
struct UploadJob {
    channel_id: String,
    files: Vec<discord::Upload>,
    cloud: Vec<cloud::share::CloudFile>,
    content: String,
    reply_to: Option<String>,
    ping: bool,
    options: discord::SendOptions,
    // Discord's refusal, verbatim, once it fails.
    error: Option<String>,
}

pub(crate) fn nonce() -> String {
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    // A snowflake-shaped number, as Discord's own clients send.
    ((millis.saturating_sub(1_420_070_400_000) << 22) | u64::from(std::process::id() % 4096)).to_string()
}

// One entry per person in a server's (or the DMs') voice list, since Discord has each user in one
// channel at a time. Updated in place while they stay in the channel, so the list keeps join order and
// the call stage never reshuffles on a mute or a Go Live.
fn upsert_voice_state(states: &mut Vec<discord::VoiceState>, state: discord::VoiceState) {
    if let Some(slot) = states.iter_mut().find(|v| v.user_id == state.user_id && state.channel_id.is_some() && v.channel_id == state.channel_id) {
        *slot = state;
        return;
    }
    states.retain(|v| v.user_id != state.user_id);
    if state.channel_id.is_some() {
        states.push(state);
    }
}

// One entry per person, in the order given, with you moved to the end.
fn mention_order(users: impl Iterator<Item = User>, me: Option<&str>) -> Vec<User> {
    let mut seen = std::collections::HashSet::new();
    let (mine, others): (Vec<User>, Vec<User>) = users.filter(|u| seen.insert(u.id.clone())).partition(|u| Some(u.id.as_str()) == me);
    others.into_iter().chain(mine).collect()
}

// A finished call's video frames, handed back: each is a texture in gpui's atlas until dropped, so a
// call that ended without this kept every last stream, camera and self-view frame on the GPU.
fn release_frames(mut call: Call, cx: &mut gpui_kit::App) {
    let frames = call.watching.drain(..).filter_map(|w| w.frame).chain(call.cameras.drain().map(|(_, frame)| frame)).chain(call.self_view.take().map(|(frame, _)| frame)).chain(call.share_face.take().and_then(|face| face.icon));
    for frame in frames {
        cx.drop_image(frame, None);
    }
}

fn fail_watch(watching: &mut Watching, cx: &mut Context<Waffle>) {
    watching.state = WatchState::Failed(STREAM_FAILED_TO_START);
    if let Some(frame) = watching.frame.take() {
        cx.drop_image(frame, None);
    }
    // lint-allow(waffle-notify): a stream's state shows on its tile, in the voice list and on the call bar
    cx.notify();
}

// STREAM_DELETE's own reasons, as opposed to a transport error that dropped the connection.
fn is_delete_reason(reason: &str) -> bool {
    [voice::STREAM_DELETE_ENDED, voice::STREAM_DELETE_RATE_LIMITED, "user_requested"].contains(&reason)
}

#[cfg(test)]
mod tests {
    fn voice(user: &str, channel: Option<&str>, guild: Option<&str>) -> discord::VoiceState {
        discord::VoiceState { user_id: user.into(), channel_id: channel.map(Into::into), guild_id: guild.map(Into::into), ..Default::default() }
    }

    #[test]
    fn a_person_is_listed_once_in_voice() {
        // Guild payloads list voice states without a guild id; live updates carry one.
        let mut states = vec![voice("me", Some("a"), None), voice("pal", Some("a"), None)];
        upsert_voice_state(&mut states, voice("me", Some("a"), Some("g")));
        assert_eq!(states.iter().filter(|v| v.user_id == "me").count(), 1);
        assert_eq!(states[0].user_id, "me", "an update in the same channel keeps its place");
        upsert_voice_state(&mut states, voice("me", Some("b"), Some("g")));
        assert_eq!(states.iter().filter(|v| v.user_id == "me").count(), 1);
        assert_eq!(states.last().unwrap().channel_id.as_deref(), Some("b"), "a move rejoins at the end");
        upsert_voice_state(&mut states, voice("me", None, Some("g")));
        assert!(states.iter().all(|v| v.user_id != "me"), "leaving drops them");
    }

    use super::*;

    struct Draft(Entity<ComposerState>);

    impl gpui_kit::Render for Draft {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
            gpui_kit::component::input::Textarea::new(&self.0)
        }
    }

    #[gpui_kit::test]
    fn a_picked_mention_becomes_a_chip_with_the_caret_after_its_space(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::component::init);
        let (draft, cx) = cx.add_window_view(|window, cx| Draft(cx.new(|cx| ComposerState::new(window, cx))));
        let state = cx.read(|cx| draft.read(cx).0.clone());
        cx.update(|window, cx| {
            state.update(cx, |state, cx| {
                state.set_value("hi @fe", window, cx);
                complete_mention(state, 3..6, InlineToken::new("<@42>", "@Ferris"), window, cx);
            })
        });
        let (content, caret) = cx.read(|cx| (state.read(cx).content(), state.read(cx).cursor()));
        assert_eq!(content.text().as_ref(), "hi @Ferris ");
        assert_eq!(caret, "hi @Ferris ".len(), "caret after the chip and its space");
        assert_eq!(content.tokens().len(), 1);
        assert_eq!(content.tokens()[0].range(), 3..10);
        assert_eq!(wire_text(&content), "hi <@42> ");
    }

    #[test]
    fn mentions_list_you_last_once() {
        let user = |id: &str| User { id: id.into(), name: id.into(), ..Default::default() };
        let order = mention_order([user("me"), user("pal"), user("me"), user("friend")].into_iter(), Some("me"));
        assert_eq!(order.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["pal", "friend", "me"]);
    }

    #[test]
    fn reactions_count_once_per_toggle() {
        let mut m = Message::default();
        let thumbs = Emoji::unicode("👍");
        adjust_reaction(&mut m, &thumbs, true, true, false);
        // The gateway echo of our own optimistic add.
        adjust_reaction(&mut m, &thumbs, true, true, true);
        assert_eq!(m.reactions[0].count, 1);
        adjust_reaction(&mut m, &thumbs, true, false, true);
        assert_eq!(m.reactions[0].count, 2);
        adjust_reaction(&mut m, &thumbs, false, true, false);
        assert_eq!((m.reactions[0].count, m.reactions[0].me), (1, false));
        adjust_reaction(&mut m, &thumbs, false, true, true);
        assert_eq!(m.reactions[0].count, 1);
    }

    #[test]
    fn pending_sorts_after_real_ids() {
        assert!(order("pending-1") > order("1300000000000000000"));
    }

    #[test]
    fn nonce_looks_like_a_snowflake() {
        assert!(nonce().parse::<u64>().unwrap() > 1 << 40);
    }
}
