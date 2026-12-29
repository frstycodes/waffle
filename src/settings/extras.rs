// Waffle's own notification and server defaults, which Discord has no setting for: how loud cues are, one ping
// per DM, what a server you join starts at, and hearing about a new login.
use std::collections::HashMap;

use gpui_kit::{Context, IntoElement, ParentElement, SharedString, Styled, div, px};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{
    Section, Select,
    accessibility::{marks, slider_row},
    proto::picks::Pick,
    registry::{self, Setting, Toggle},
};
use crate::{
    Waffle,
    discord::{AuthSession, Guild, Method, parse_auth_sessions},
    sounds, ui,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extras {
    // 0..=1, over the cues alone.
    pub cue_volume: f32,
    // Sounds in messages, on the soundboard's scale.
    pub soundmoji_volume: f32,
    // A DM sounds once, then stays quiet until it's read.
    pub one_ping_per_dm: bool,
    // How a reply starts in a channel where you haven't chosen.
    pub reply_pings: bool,
    pub new_servers: NewServers,
    pub contrast_sync: bool,
    // The theme follows the account's, and changing it here changes it there.
    pub theme_sync: bool,
    // Other people's themed profiles take the app's light or dark (Discord's syncProfileThemeWithUserTheme).
    pub theme_profiles: bool,
    pub official_style: OfficialStyle,
    // Who's in your call shows in the voice panel.
    pub panel_faces: bool,
    // macOS: Waffle's item in the menu bar.
    pub menu_bar: bool,
    // Windows: told once that closing the window leaves Waffle in the tray.
    pub tray_told: bool,
    // Voice diagnostics, for looking into a problem: a readout on streams, a log file, the mic's last minutes.
    pub stream_info: bool,
    pub debug_log: bool,
    pub record_voice: bool,
    // Windows: the microphone without the effects the system puts on it.
    pub raw_input: bool,
    pub clips: crate::clips::ClipPrefs,
    pub chat_bar: ChatBar,
    pub spellcheck: bool,
    // The language spelling is checked in, by the OS's name for it; None follows the OS.
    pub spell_language: Option<String>,
    // The sticker picker's folded sections: a server's id, a pack's name.
    // lint-allow(unbounded-growth): one per section you folded, a server or a pack each
    pub folded_stickers: Vec<String>,
    // Emoji in your messages, for the picker's Frequently Used and the box's suggestions.
    pub message_emojis: super::emoji_uses::EmojiUses,
    // The sessions last seen on each account, to tell a new one by.
    // lint-allow(unbounded-growth): one list per signed-in account, replaced whole each time
    pub known_sessions: HashMap<String, Vec<String>>,
    // lint-allow(unbounded-growth): one per signed-in account
    pub seen: HashMap<String, super::prefs_sync::Seen>,
    // How loud each streamer's stream plays, by their id; the ones never moved aren't here.
    // lint-allow(unbounded-growth): one per streamer whose stream you turned up, down or off
    pub streams: HashMap<String, super::proto::picks::HeardAs>,
}

impl Default for Extras {
    fn default() -> Self {
        Self { cue_volume: 1., soundmoji_volume: 100., one_ping_per_dm: false, reply_pings: true, new_servers: NewServers::default(), contrast_sync: false, theme_sync: false, theme_profiles: true, official_style: OfficialStyle::Default, panel_faces: false, menu_bar: false, tray_told: false, stream_info: false, debug_log: false, record_voice: false, raw_input: false, clips: Default::default(), chat_bar: ChatBar::default(), spellcheck: true, spell_language: None, folded_stickers: Vec::new(), message_emojis: Default::default(), known_sessions: HashMap::new(), seen: HashMap::new(), streams: HashMap::new() }
    }
}

/// How much of a server's colour an official message there wears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfficialStyle {
    #[default]
    Default,
    NoTextColor,
    NoFill,
    Plain,
}

/// One of Waffle's own on/off settings kept in `Extras`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    ThemeSync,
    ThemeProfiles,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MenuBar,
    StreamInfo,
    DebugLog,
    RecordVoice,
}

impl Own {
    pub fn of(self, extras: &mut Extras) -> &mut bool {
        match self {
            Own::ThemeSync => &mut extras.theme_sync,
            Own::ThemeProfiles => &mut extras.theme_profiles,
            Own::MenuBar => &mut extras.menu_bar,
            Own::StreamInfo => &mut extras.stream_info,
            Own::DebugLog => &mut extras.debug_log,
            Own::RecordVoice => &mut extras.record_voice,
        }
    }
}

/// The buttons at the text box's end. Discord keeps these on the device too.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatBar {
    pub apps: bool,
    pub emoji: bool,
    pub gif: bool,
    pub sticker: bool,
    pub format: PickerFormat,
}

impl Default for ChatBar {
    fn default() -> Self {
        Self { apps: true, emoji: true, gif: true, sticker: true, format: PickerFormat::Flexible }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PickerFormat {
    #[default]
    Flexible,
    Condensed,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarButton {
    Apps,
    Emoji,
    Gif,
    Sticker,
}

impl ChatBar {
    pub fn part(&mut self, button: BarButton) -> &mut bool {
        match button {
            BarButton::Apps => &mut self.apps,
            BarButton::Emoji => &mut self.emoji,
            BarButton::Gif => &mut self.gif,
            BarButton::Sticker => &mut self.sticker,
        }
    }

    /// Whether the button is there: condensed, the emoji one stands for all three.
    pub fn shows(mut self, button: BarButton) -> bool {
        match (button, self.format) {
            (BarButton::Apps, _) | (_, PickerFormat::Flexible) => *self.part(button),
            (button, PickerFormat::Condensed) => button == BarButton::Emoji,
            (_, PickerFormat::Hidden) => false,
        }
    }
}

// What a server is set to as you join it; all as they come unless chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NewServers {
    // `message_notifications` (0 all, 1 mentions, 2 nothing); None leaves the server's own default.
    pub level: Option<u8>,
    pub suppress_everyone: bool,
    pub suppress_roles: bool,
}

impl NewServers {
    fn patch(self) -> Option<Value> {
        let mut body = Map::new();
        if let Some(level) = self.level {
            body.insert("message_notifications".into(), json!(level));
        }
        for (key, on) in [("suppress_everyone", self.suppress_everyone), ("suppress_roles", self.suppress_roles)] {
            if on {
                body.insert(key.into(), json!(true));
            }
        }
        (!body.is_empty()).then_some(Value::Object(body))
    }
}

pub(super) const SERVERS_GROUP: &str = "Servers you join";
pub(super) const DELAY_GROUP: &str = "Mobile Notification Delay";
const LEVELS: [(&str, &str); 4] = [("", "Server default"), ("0", "All Messages"), ("1", "Only @mentions"), ("2", "Nothing")];
const LEVEL_WIDTH: f32 = 220.;
const DELAY_MOST: u32 = 10;
const DELAY_CAPTION: &str = "Discord won't send push notifications to your mobile device while you're active on your computer. Use this setting to choose how long you need to be inactive on desktop before mobile notifications start again.";
// A server counts as just joined this long: one that was already yours also arrives, after an outage.
const JUST_JOINED: chrono::Duration = chrono::Duration::minutes(2);

fn row_of(id: &str) -> &'static Setting {
    registry::SETTINGS.iter().find(|s| s.id == id).expect("these rows are in the registry")
}

// The sessions in `now` that weren't there before.
fn arrived<'a>(before: &[String], now: &'a [AuthSession], mine: &str) -> Vec<&'a AuthSession> {
    now.iter().filter(|s| s.id_hash != mine && !before.contains(&s.id_hash)).collect()
}

fn new_login(session: &AuthSession) -> String {
    let device = [session.os.as_deref(), session.platform.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    let device = if device.is_empty() { "An unknown device".to_owned() } else { device };
    match &session.location {
        Some(place) => format!("New login to your account: {device}, {place}"),
        None => format!("New login to your account: {device}"),
    }
}

impl Waffle {
    pub(super) fn cue_volume_row(&self, line: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let volume = self.prefs.extras.cue_volume.clamp(0., 1.);
        let this = cx.weak_entity();
        let slider = ui::Slider::new("cue-volume-slider").value(volume).on_value_change(move |v, _, cx| {
            let volume = (v.clamp(0., 1.) * 100.).round() / 100.;
            this.update(cx, |this, cx| {
                if this.prefs.extras.cue_volume != volume {
                    this.update_prefs(cx, |p| p.extras.cue_volume = volume);
                }
            })
            .ok();
        });
        let marks = marks(["0%", "50%", "100%"].map(|m| (SharedString::from(m), false)), cx);
        slider_row(row_of("cue-volume"), None, format!("{}%", (volume * 100.).round()), slider.into_any_element(), marks, line, cx)
    }

    pub(super) fn mobile_delay_section(&self, cx: &mut Context<Self>) -> Section {
        let minutes = self.account_settings.pick(Pick::MobileDelay).clamp(1, DELAY_MOST);
        let this = cx.weak_entity();
        let slider = ui::Slider::new("mobile-delay-slider").value((minutes - 1) as f32 / (DELAY_MOST - 1) as f32).on_value_change(move |v, _, cx| {
            let to = 1 + (v.clamp(0., 1.) * (DELAY_MOST - 1) as f32).round() as u32;
            this.update(cx, |this, cx| this.set_mobile_delay(to, cx)).ok();
        });
        let marks = marks((1..=DELAY_MOST).map(|m| (SharedString::from(m.to_string()), m == minutes)), cx);
        let value = if minutes == 1 { "1 minute".to_owned() } else { format!("{minutes} minutes") };
        let row = slider_row(row_of("mobile-delay"), Some(DELAY_CAPTION), value, slider.into_any_element(), marks, false, cx);
        Section::keyed(DELAY_GROUP, ui::settings_group(DELAY_GROUP, cx).child(ui::Card::new(cx).child(row)))
    }

    fn set_mobile_delay(&mut self, minutes: u32, cx: &mut Context<Self>) {
        if self.account_settings.pick(Pick::MobileDelay) == minutes {
            return;
        }
        self.idle.set_afk_timeout(minutes * 60);
        self.save_pick(Pick::MobileDelay, minutes, cx);
    }

    pub(super) fn new_servers_section(&self, window: &mut gpui_kit::Window, cx: &mut Context<Self>) -> Section {
        let chosen = self.prefs.extras.new_servers.level.map(|l| l.to_string()).unwrap_or_default();
        let options: Vec<(String, String)> = LEVELS.iter().map(|(id, label)| ((*id).to_owned(), (*label).to_owned())).collect();
        let label = LEVELS.iter().find(|(id, _)| *id == chosen).map_or(LEVELS[0].1, |(_, label)| label);
        let field = div().w(px(LEVEL_WIDTH)).flex_none().child(self.select_field(Select::NewServerLevel, None, &options, &chosen, label.into(), 36., cx));
        let level = row_of("new-server-level");
        let card = ui::Card::new(cx)
            .child(ui::Item::setting(level.id, false, cx).child(ui::settings_text(level.title, level.caption, cx)).child(field))
            .child(self.toggle_row(row_of("new-server-everyone"), Toggle::NewServerEveryone, true, window, cx))
            .child(self.toggle_row(row_of("new-server-roles"), Toggle::NewServerRoles, true, window, cx));
        Section::keyed(SERVERS_GROUP, ui::settings_group(SERVERS_GROUP, cx).child(card))
    }

    // A server you just joined takes your defaults, unless it already has settings of its own from another time.
    pub(crate) fn set_up_new_server(&mut self, guild: &Guild, cx: &mut Context<Self>) {
        let Some(patch) = self.prefs.extras.new_servers.patch() else { return };
        let joined = guild.me.joined_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok());
        let fresh = joined.is_some_and(|t| chrono::Utc::now().signed_duration_since(t) < JUST_JOINED);
        if fresh && guild.owner_id.as_deref() != Some(self.my_id()) && !self.guilds.iter().any(|g| g.id == guild.id) && !self.guild_settings.contains_key(&guild.id) {
            self.patch_guild_settings(guild.id.clone(), patch, cx);
        }
    }

    // A message notified: its sound, unless this DM already made one you haven't answered to.
    pub(crate) fn message_cue(&self, is_dm: bool, channel_id: &str) {
        let waiting = self.read_states.get(channel_id).map_or(0, |r| r.mentions);
        if is_dm && self.prefs.extras.one_ping_per_dm && waiting > 1 {
            return;
        }
        sounds::play(if is_dm { sounds::Cue::Message } else { sounds::Cue::Mention });
    }

    // Discord says a session came or went without saying which: the list does, against the one last seen.
    pub(super) fn sessions_changed(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(body) = client.call(Method::GET, "/auth/sessions".into(), None).await else { return };
            this.update(cx, |this, cx| this.sessions_seen(&parse_auth_sessions(&body), cx)).ok();
        })
        // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
        .detach();
    }

    fn sessions_seen(&mut self, sessions: &[AuthSession], cx: &mut Context<Self>) {
        let account = self.my_id().to_owned();
        let hashes: Vec<String> = sessions.iter().map(|s| s.id_hash.clone()).filter(|h| !h.is_empty()).collect();
        // The first list ever seen has nothing to be new against.
        let before = self.prefs.extras.known_sessions.insert(account, hashes.clone());
        if before.as_ref() == Some(&hashes) {
            return;
        }
        self.prefs.save();
        for session in arrived(&before.unwrap_or(hashes), sessions, &self.auth_session_hash) {
            self.show_toast(new_login(session), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_server_is_sent_only_what_was_chosen() {
        assert_eq!(NewServers::default().patch(), None);
        let quiet = NewServers { level: Some(1), suppress_everyone: true, suppress_roles: false };
        assert_eq!(quiet.patch(), Some(json!({ "message_notifications": 1, "suppress_everyone": true })));
    }

    #[test]
    fn a_login_is_new_once() {
        let session = |hash: &str| AuthSession { id_hash: hash.into(), os: Some("Windows".into()), platform: Some("Chrome".into()), location: Some("Paris, France".into()), last_used: None };
        let now = [session("me"), session("old"), session("new")];
        let found = arrived(&["old".to_owned()], &now, "me");
        assert_eq!(found.iter().map(|s| s.id_hash.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(new_login(found[0]), "New login to your account: Windows \u{b7} Chrome, Paris, France");
    }

    #[test]
    fn the_picker_format_decides_which_buttons_show() {
        let bar = ChatBar { gif: false, emoji: false, ..Default::default() };
        let shown = |bar: ChatBar| [BarButton::Apps, BarButton::Gif, BarButton::Sticker, BarButton::Emoji].map(|b| bar.shows(b));
        assert_eq!(shown(bar), [true, false, true, false]);
        assert_eq!(shown(ChatBar { format: PickerFormat::Condensed, ..bar }), [true, false, false, true]);
        assert_eq!(shown(ChatBar { format: PickerFormat::Hidden, apps: false, ..bar }), [false; 4]);
    }
}
