// Desktop notifications and the Dock badge, following Discord's rules: nothing on Do Not Disturb, in quiet
// mode, or for the channel you're looking at; nothing at all from a muted server, category, channel or DM, or
// one set to Nothing; otherwise every message where the level is All messages, and only mentions (past the
// server's suppress rules) where it's Only @mentions. A thread takes its member settings, then its channel's.
use std::sync::{Mutex, OnceLock};

use futures::{StreamExt, channel::mpsc};
use gpui_kit::{AppContext as _, Context, Window};

use crate::{
    Waffle,
    discord::{Channel, ChannelKind, MediaKind, Message, Status},
    link_preview::DiscordLink,
    quiet_mentions::{Weight, plain_weight},
};

mod alerts;
mod badge;
mod ring;
#[cfg(not(target_os = "macos"))]
pub(crate) use badge::Badge;
mod text;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
mod windows_toast;
#[cfg(target_os = "windows")]
use windows_toast as platform;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod toast;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use toast as platform;

// Waffle's AppUserModelID on Windows; the macOS bundle carries the same id in its Info.plist.
#[cfg(target_os = "windows")]
pub const APP_ID: &str = "com.frstycodes.waffle";

static CLICKS: OnceLock<Mutex<Option<mpsc::UnboundedSender<Click>>>> = OnceLock::new();

#[derive(Debug, PartialEq, Eq)]
pub enum Notify {
    None,
    Message,
    Mention,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    All,
    Mentions,
    Nothing,
}

impl Level {
    // `message_notifications`, with 3 ("use the default") already resolved.
    fn from_setting(value: u8) -> Self {
        match value {
            0 => Level::All,
            1 => Level::Mentions,
            _ => Level::Nothing,
        }
    }

    // A thread member's flags: 2 all, 4 mentions, 8 nothing; none set follows the thread's channel.
    fn from_thread_flags(flags: u64) -> Option<Self> {
        [(2, Level::All), (4, Level::Mentions), (8, Level::Nothing)].into_iter().find(|(bit, _)| flags & bit != 0).map(|(_, level)| level)
    }
}

// How a message's place treats it, mutes and levels resolved thread → channel → category → server.
struct Rules {
    dm: bool,
    muted: bool,
    level: Level,
    // A voice channel's chat notifies every message only while we're in that call; otherwise mentions.
    all_here: bool,
    mentioned: bool,
}

fn decide(rules: &Rules) -> Notify {
    if rules.muted || rules.level == Level::Nothing {
        return Notify::None;
    }
    if rules.level == Level::All && rules.all_here {
        return Notify::Message;
    }
    if rules.mentioned { Notify::Mention } else { Notify::None }
}

impl Waffle {
    pub(crate) fn notify_kind(&self, message: &Message, focused_here: bool, cx: &gpui_kit::App) -> Notify {
        let Some(me) = &self.me else { return Notify::None };
        // @silent: no sound and no desktop notification; it still counts as a mention.
        let quiet = self.my_status == Status::Dnd || self.account_settings.quiet_mode;
        // A stranger's message request waits in Message Requests without a sound, as in Discord.
        if self.dm_requests.iter().any(|d| d.id == message.channel_id) {
            return Notify::None;
        }
        if message.author.id == me.id || focused_here || quiet || message.silent() || message.author.spammer || self.hidden_author(&message.author.id).is_some() {
            return Notify::None;
        }
        decide(&self.rules_for(message, cx))
    }

    /// Whether a message adds to its channel's mention count, as Discord's read state counts it: it mentions
    /// you past the server's suppress rules, or it's in an unmuted DM. Yours never do, nor blocked and ignored people's.
    pub(crate) fn counts_as_mention(&self, message: &Message, cx: &gpui_kit::App) -> bool {
        if message.author.id == self.my_id() || self.hidden_author(&message.author.id).is_some() {
            return false;
        }
        let rules = self.rules_for(message, cx);
        if rules.dm { !rules.muted } else { rules.mentioned }
    }

    // How a message adds to its channel's count, if it does.
    pub(crate) fn mention_weight(&self, message: &Message, cx: &gpui_kit::App) -> Option<Weight> {
        if self.counts_as_mention(message, cx) {
            return Some(Weight::Mention);
        }
        if !self.quiet_mentions.counts_all || message.author.id == self.my_id() {
            return None;
        }
        let rules = self.rules_for(message, cx);
        let voice = self.guilds.iter().flat_map(|g| &g.channels).any(|c| c.id == message.channel_id && c.kind == ChannelKind::Voice);
        plain_weight(true, !rules.dm && rules.level == Level::All, rules.muted, voice)
    }

    fn rules_for(&self, message: &Message, cx: &gpui_kit::App) -> Rules {
        let me = self.my_id();
        let guild_id = self.guild_id_of(message);
        // DMs keep their overrides under "@me", which has no server default: All messages.
        let settings = self.settings_for(guild_id.as_deref().unwrap_or("@me"));
        let all = || self.guilds.iter().flat_map(|g| g.channels.iter().chain(g.threads.iter()));
        let here = all().find(|c| c.id == message.channel_id);
        let thread = here.filter(|c| c.kind == ChannelKind::Thread);
        let channel_id = thread.and_then(|t| t.parent_id.clone()).unwrap_or_else(|| message.channel_id.clone());
        let category = all().find(|c| c.id == channel_id).and_then(|c| c.parent_id.clone());
        let category_muted = category.as_ref().is_some_and(|p| settings.channel_muted(p));
        let opted_out = settings.opt_in() && !settings.opted_in(&channel_id) && !category.as_ref().is_some_and(|p| settings.opted_in(p));
        let mut muted = settings.is_muted() || settings.channel_muted(&message.channel_id) || settings.channel_muted(&channel_id) || category_muted || opted_out;
        // 3 means "inherit": channel → category → server.
        let override_of = |id: &String| settings.channels.get(id).map(|c| c.notifications).filter(|l| *l != 3);
        let mut level = Level::from_setting(override_of(&channel_id).or_else(|| category.as_ref().and_then(override_of)).unwrap_or(settings.notifications));
        let direct = message.mentions.iter().any(|u| u.id == me);
        let mut mentioned = direct || (message.mention_everyone && !settings.suppress_everyone) || (!settings.suppress_roles && self.mentions_role(message, cx));
        if let Some(meta) = thread.and_then(|t| t.thread.as_ref()) {
            muted |= meta.is_muted();
            let own = if meta.joined { Level::from_thread_flags(meta.flags) } else { Some(Level::Mentions) };
            if level != Level::Nothing {
                level = own.unwrap_or(level);
            }
            // Suppressing @everyone and roles is a server rule Discord doesn't apply inside threads. A thread you
            // haven't joined stays quiet, except that naming you joins you to it.
            mentioned = direct || (meta.joined && (message.mention_everyone || self.mentions_role(message, cx)));
        }
        let in_voice = |id: &str| self.call.as_ref().is_some_and(|c| c.channel.id == id);
        let all_here = here.is_none_or(|c| c.kind != ChannelKind::Voice || in_voice(&c.id));
        Rules { dm: guild_id.is_none(), muted, level, all_here, mentioned }
    }

    // "Speak all messages" passes over muted places, blocked and ignored people, and messages with no words.
    pub(crate) fn may_speak(&self, message: &Message, cx: &gpui_kit::App) -> bool {
        !message.content.is_empty() && self.hidden_author(&message.author.id).is_none() && !self.rules_for(message, cx).muted
    }

    /// The message's server, or None in a DM. History from REST comes without `guild_id`, so a missing one
    /// is looked up by channel.
    pub(crate) fn guild_id_of(&self, message: &Message) -> Option<String> {
        message.guild_id.clone().or_else(|| self.place_of(None, &message.channel_id).and_then(|(guild, _)| guild))
    }

    pub(crate) fn notify(&self, message: &Message, cx: &gpui_kit::App) {
        if !self.prefs.desktop_notifications {
            return;
        }
        let guild_id = self.guild_id_of(message);
        let title = match &guild_id {
            None => title(&self.notice_name(&message.author.id, &message.author.name), self.dms.iter().find(|d| d.id == message.channel_id), None),
            Some(guild_id) => {
                let places: Vec<&Channel> = self.guilds.iter().filter(|g| &g.id == guild_id).flat_map(|g| g.channels.iter().chain(&g.threads)).collect();
                let find = |id: &String| places.iter().copied().find(|c| &c.id == id);
                let here = find(&message.channel_id);
                title(&message.author.name, here, here.and_then(|c| c.parent_id.as_ref()).and_then(find))
            }
        };
        let image = message.media.iter().find(|m| m.kind == MediaKind::Image && !m.spoiler && m.sensitive == 0 && !self.in_spoilers(message)).map(notice_picture);
        post_note(Note {
            title,
            body: self.notice_body(message, cx),
            link: message_link(guild_id.as_deref(), &message.channel_id, &message.id),
            avatar: Some(message.author.avatar.clone()),
            image,
            reply: true,
        });
        if self.prefs.taskbar_flash {
            crate::taskbar_badge::flash();
        }
    }

    // A friend goes by the name you gave them.
    fn notice_name(&self, user_id: &str, name: &str) -> String {
        self.friend_nickname(user_id).unwrap_or(name).to_owned()
    }

    // A clicked notification brings Waffle forward on what it was about.
    pub(crate) fn open_clicked_notifications(window: &mut Window, cx: &mut Context<Self>) {
        let (sender, mut clicks) = mpsc::unbounded();
        let Ok(mut slot) = CLICKS.get_or_init(Default::default).lock() else { return };
        *slot = Some(sender);
        drop(slot);
        platform::install();
        crate::taskbar_badge::attach(window);
        cx.background_spawn(async { _ = std::fs::remove_dir_all(picture_dir()) }).detach(); // lint-allow(detached-task): deletes last run's pictures once, then ends
        cx.spawn_in(window, async move |this, cx| {
            while let Some(click) = clicks.next().await {
                let link = match click {
                    Click::Open(link) => link,
                    // Answering from the notification leaves the window where it is.
                    Click::Reply { link, text } => match this.update(cx, |this, cx| this.answer_notice(&link, text, cx)) {
                        Ok(()) => continue,
                        Err(_) => return,
                    },
                };
                // Activating doesn't show a window that was closed to the tray. Outside the update below, since
                // showing it sends the window messages that gpui handles at once.
                #[cfg(target_os = "windows")]
                if let Ok(Some(hwnd)) = cx.update(|window, _| crate::tray::hwnd(window)) {
                    crate::tray::show(hwnd);
                }
                let opened = this.update_in(cx, |this, window, cx| {
                    cx.activate(true);
                    window.activate_window();
                    this.open_notice(&link, window, cx);
                });
                if opened.is_err() {
                    return;
                }
            }
        })
        // lint-allow(detached-task): ends when Waffle is dropped (the update fails) or the click channel closes.
        .detach();
    }

    fn open_notice(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        // A notice about Waffle itself (the overlay's) has nothing to open.
        if link.is_empty() {
            return;
        }
        if self.settings.is_some() {
            self.close_settings(cx);
        }
        if let Some(user_id) = link.strip_prefix(DM_WITH) {
            return self.message_user(user_id.to_owned(), window, cx);
        }
        if let Some((guild, channel)) = link.strip_prefix(JOIN).and_then(|place| place.split_once('/')) {
            return self.join_from_notice(guild, channel, window, cx);
        }
        if let Some(user_id) = link.strip_prefix(PENDING) {
            self.open_home(cx);
            self.friends_tab = crate::home::FriendsTab::Pending;
            if let Some(user) = self.relationships.iter().find(|r| r.user.id == user_id).map(|r| r.user.clone()) {
                self.open_full_profile(user, crate::profile::FullTab::Activity, cx);
            }
            return self.redraw(crate::part::Column::Main, cx);
        }
        if link == TRAY_SETTINGS {
            return self.open_settings(crate::settings::Page::Advanced, window, cx);
        }
        self.open_link(link, window, cx);
    }

    // An event or stage that just started: its channel's server, and into the call.
    fn join_from_notice(&mut self, guild_id: &str, channel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.guilds.iter().find(|g| g.id == guild_id).and_then(|g| g.channel(channel_id)).cloned() else { return };
        if self.guild_id.as_deref() != Some(guild_id) {
            self.open_guild(Some(guild_id.to_owned()), window, cx);
        }
        self.join_voice_in(Some(guild_id.to_owned()), channel, cx);
    }

    // The text typed into a notification: a reply in a server, a plain message in a DM.
    fn answer_notice(&mut self, link: &str, text: String, cx: &mut Context<Self>) {
        let Some(DiscordLink::Message { guild, channel, message }) = crate::link_preview::parse(link) else { return };
        let text = text.trim().to_owned();
        let Some(client) = self.client.clone().filter(|_| !text.is_empty()) else { return };
        let reply = (guild != "@me").then_some(message);
        cx.spawn(async move |this, cx| {
            let sent = client.send_message(&channel, &text, &crate::nonce(), reply.as_deref(), true, Default::default()).await;
            if let Err(error) = sent {
                this.update(cx, |this, cx| this.show_failure(format!("Your reply wasn't sent: {error}"), cx)).ok();
            }
        })
        // lint-allow(detached-task): one send request, then it ends
        .detach();
    }
}

// Where a click goes when it isn't a Discord link: someone's DM, and pending friend requests with someone's
// profile over them. Their id follows.
const DM_WITH: &str = "waffle:dm/";
const PENDING: &str = "waffle:pending/";
// Then a server's id and a voice or stage channel's: a click joins it.
const JOIN: &str = "waffle:join/";

pub(crate) fn join_link(guild_id: &str, channel_id: &str) -> String {
    format!("{JOIN}{guild_id}/{channel_id}")
}
// The page that says what closing the window does.
pub(crate) const TRAY_SETTINGS: &str = "waffle:tray-settings";

// Who, and where: a DM is the name alone, a group its own name, a channel its category, a thread or post the
// channel it's in.
fn title(who: &str, here: Option<&Channel>, parent: Option<&Channel>) -> String {
    let Some(here) = here.filter(|c| c.raw_type != 1) else { return who.to_owned() };
    let place = match here.kind {
        ChannelKind::Dm => here.name.clone(),
        _ => format!("#{}", here.name),
    };
    let within = parent.map(|p| match here.kind {
        ChannelKind::Thread => format!(", #{}", p.name),
        _ => format!(", {}", p.name),
    });
    format!("{who} ({place}{})", within.unwrap_or_default())
}

fn message_link(guild_id: Option<&str>, channel_id: &str, message_id: &str) -> String {
    format!("https://discord.com/channels/{}/{channel_id}/{message_id}", guild_id.unwrap_or("@me"))
}

pub(crate) struct Note {
    pub title: String,
    pub body: String,
    // What a click opens: a discord.com link, DM_WITH, PENDING or JOIN; also what names the notification to the system.
    pub link: String,
    // The sender's picture, where the system has a place for one.
    pub avatar: Option<String>,
    // A picture the message holds.
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    pub image: Option<String>,
    // Offers a text reply, on systems that have one.
    pub reply: bool,
}

pub(crate) fn post(title: &str, body: &str, link: String) {
    post_note(Note { title: title.to_owned(), body: body.to_owned(), link, avatar: None, image: None, reply: false });
}

pub(crate) fn post_note(note: Note) {
    if crate::streamer_mode::hides(crate::streamer_mode::Hide::Notifications) {
        return;
    }
    let web = |url: Option<&str>| url.filter(|url| url.starts_with("https://")).map(str::to_owned);
    let (sender, image) = (web(platform::picture_of(&note)), web(platform::image_of(&note)));
    if sender.is_none() && image.is_none() {
        return platform::post(&note, None, None);
    }
    crate::discord::runtime().spawn(async move {
        let fetch = async |url: Option<String>| tokio::time::timeout(PICTURE_WAIT, fetch_picture(&url?)).await.ok().flatten();
        let (sender, image) = tokio::join!(fetch(sender), fetch(image));
        #[cfg(not(target_os = "macos"))]
        let (sender, image) = (sender.map(Picture::keep), image.map(Picture::keep));
        platform::post(&note, sender, image);
    });
}

// A text field and its Send button. The button and the field both go by this name when the answer comes back.
#[cfg(any(target_os = "windows", test))]
const REPLY: &str = "reply";
#[cfg(any(target_os = "windows", test))]
const REPLY_ACTIONS: &str = r#"<actions><input id="reply" type="text" placeHolderContent="Reply"/><action content="Send" arguments="reply" hint-inputId="reply"/></actions>"#;

// A toast's contents as Windows reads them.
#[cfg(any(target_os = "windows", test))]
fn toast_xml(note: &Note, sender: Option<&std::path::Path>, image: Option<&std::path::Path>) -> String {
    let plain = |text: &str| text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let picture = |path: Option<&std::path::Path>, place: &str| path.map(|p| format!(r#"<image {place}src="file:///{}"/>"#, plain(&p.to_string_lossy()))).unwrap_or_default();
    format!(
        r#"<toast><visual><binding template="ToastGeneric">{}<text>{}</text><text>{}</text>{}</binding></visual><audio silent="true"/>{}</toast>"#,
        picture(sender, r#"placement="appLogoOverride" hint-crop="circle" "#),
        plain(&note.title),
        plain(&note.body),
        picture(image, ""),
        if note.reply { REPLY_ACTIONS } else { "" }
    )
}

// A slow picture doesn't hold a notification back longer than this; it then goes out without it.
const PICTURE_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);
// The square a message's picture is fetched to fit, before `sized_image` doubles it for sharp screens.
const PICTURE_SIDE: f32 = 400.;

fn notice_picture(media: &crate::discord::Media) -> String {
    crate::discord::sized_image(&media.url, PICTURE_SIDE, PICTURE_SIDE, (media.width, media.height))
}

// A picture on disk for a notification, deleted once nothing holds it (a fetch given up on included).
pub(crate) struct Picture(std::path::PathBuf);

impl Picture {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    // Leaves the file to a system that reads it whenever it draws; the next start deletes it.
    #[cfg(not(target_os = "macos"))]
    fn keep(self) -> std::path::PathBuf {
        let path = self.0.clone();
        std::mem::forget(self);
        path
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.0);
    }
}

fn picture_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("waffle-notices")
}

// The picture as a PNG file, the one format every system takes.
async fn fetch_picture(url: &str) -> Option<Picture> {
    let bytes = reqwest::get(url).await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let picture = Picture(picture_dir().join(format!("{}.png", crate::nonce())));
        std::fs::create_dir_all(picture_dir()).ok()?;
        image::load_from_memory(&bytes).ok()?.save(picture.path()).ok()?;
        Some(picture)
    })
    .await
    .ok()?
}

#[derive(Debug, PartialEq, Eq)]
enum Click {
    Open(String),
    #[cfg_attr(not(any(target_os = "macos", target_os = "windows")), expect(dead_code, reason = "the freedesktop service has no reply that every desktop shows"))]
    Reply { link: String, text: String },
}

// Called from whichever thread the platform reports the click on.
fn clicked(click: Click) {
    let Some(Ok(slot)) = CLICKS.get().map(Mutex::lock) else { return };
    if let Some(sender) = slot.as_ref() {
        let _ = sender.unbounded_send(click);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_keeps_its_words_out_of_its_markup() {
        let mut note = Note { title: "Mia & co".into(), body: "<b>\"hi\"</b>\u{7}".into(), link: String::new(), avatar: None, image: None, reply: false };
        let xml = toast_xml(&note, Some("C:/a.png".as_ref()), None);
        assert_eq!(xml, r#"<toast><visual><binding template="ToastGeneric"><image placement="appLogoOverride" hint-crop="circle" src="file:///C:/a.png"/><text>Mia &amp; co</text><text>&lt;b&gt;&quot;hi&quot;&lt;/b&gt;</text></binding></visual><audio silent="true"/></toast>"#);
        note.reply = true;
        let xml = toast_xml(&note, None, None);
        assert!(xml.ends_with(&format!("{REPLY_ACTIONS}</toast>")) && REPLY_ACTIONS.matches(&format!("\"{REPLY}\"")).count() == 3, "{xml}");
    }

    #[test]
    fn a_picture_s_file_goes_with_it() {
        let path = std::env::temp_dir().join(format!("waffle-picture-{}.png", crate::nonce()));
        std::fs::write(&path, b"x").unwrap();
        let picture = Picture(path.clone());
        assert!(picture.path().exists());
        drop(picture);
        assert!(!path.exists());
        drop(Picture(path));
    }

    #[test]
    fn a_big_picture_is_asked_for_small() {
        let media = |width, height| crate::discord::Media { url: "https://cdn.discordapp.com/attachments/1/2/a.png?ex=a".into(), width, height, ..Default::default() };
        assert!(notice_picture(&media(4000., 2000.)).ends_with("width=800&height=400"), "{}", notice_picture(&media(4000., 2000.)));
        assert!(!notice_picture(&media(300., 200.)).contains("width=800"));
    }

    #[test]
    fn a_title_says_who_and_where() {
        let place = |name: &str, kind, raw_type: u8| Channel { kind, raw_type, ..crate::discord::parse_channel(&serde_json::json!({ "id": "1", "name": name, "type": 0 }), "g").unwrap() };
        let (dm, group) = (place("Mia", ChannelKind::Dm, 1), place("road-trip", ChannelKind::Dm, 3));
        let (channel, category, thread) = (place("general", ChannelKind::Text, 0), place("Lounge", ChannelKind::Category, 4), place("snacks", ChannelKind::Thread, 11));
        assert_eq!(title("Mia", Some(&dm), None), "Mia");
        assert_eq!(title("Mia", Some(&group), None), "Mia (road-trip)");
        assert_eq!(title("Mia", Some(&channel), Some(&category)), "Mia (#general, Lounge)");
        assert_eq!(title("Mia", Some(&channel), None), "Mia (#general)");
        assert_eq!(title("Mia", Some(&thread), Some(&channel)), "Mia (#snacks, #general)");
        assert_eq!(title("Mia", None, None), "Mia");
    }

    fn rules(level: Level) -> Rules {
        Rules { dm: false, muted: false, level, all_here: true, mentioned: false }
    }

    #[test]
    fn follows_discord_levels() {
        assert_eq!(decide(&rules(Level::All)), Notify::Message);
        assert_eq!(decide(&rules(Level::Mentions)), Notify::None);
        assert_eq!(decide(&Rules { mentioned: true, ..rules(Level::Mentions) }), Notify::Mention);
        assert_eq!(decide(&Rules { mentioned: true, ..rules(Level::Nothing) }), Notify::None, "Nothing means nothing");
    }

    #[test]
    fn muted_places_stay_quiet_even_for_mentions() {
        assert_eq!(decide(&Rules { muted: true, ..rules(Level::All) }), Notify::None);
        assert_eq!(decide(&Rules { muted: true, mentioned: true, ..rules(Level::All) }), Notify::None);
        assert_eq!(decide(&Rules { dm: true, muted: true, ..rules(Level::All) }), Notify::None);
    }

    #[test]
    fn a_voice_chat_away_from_its_call_only_notifies_mentions() {
        assert_eq!(decide(&Rules { all_here: false, ..rules(Level::All) }), Notify::None);
        assert_eq!(decide(&Rules { all_here: false, mentioned: true, ..rules(Level::All) }), Notify::Mention);
    }

    #[test]
    fn reads_levels_and_thread_flags() {
        assert_eq!([0, 1, 2].map(Level::from_setting), [Level::All, Level::Mentions, Level::Nothing]);
        assert_eq!(Level::from_thread_flags(1 | 4), Some(Level::Mentions));
        assert_eq!(Level::from_thread_flags(8), Some(Level::Nothing));
        assert_eq!(Level::from_thread_flags(1), None);
    }
}
