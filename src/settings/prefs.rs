use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ThemePref {
    #[default]
    System,
    Dark,
    Light,
}

// Discord's choices and ranges (docs/discord-settings-re.md).
pub const CHAT_FONT_SIZES: [u8; 7] = [12, 14, 15, 16, 18, 20, 24];
pub const CHAT_FONT_DEFAULT: u8 = 16;
pub const GROUP_SPACINGS: [u8; 5] = [0, 4, 8, 16, 24];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Density {
    Compact,
    #[default]
    Default,
    Spacious,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum RoleStyle {
    #[default]
    InNames,
    NextToNames,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Spoilers {
    #[default]
    OnClick,
    IfModerator,
    Always,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum InputProfile {
    VoiceIsolation,
    Studio,
    #[default]
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum NoiseMode {
    #[default]
    Advanced,
    Standard,
}

// The interface fonts Appearance offers: (family as the OS names it, label), the first the default. Figtree and
// Gabarito are bundled (Figtree's weights cut from its variable font, so gpui can pick each); the rest are macOS's.
// The bundled faces (OFL, in assets/fonts), used until another installed font is picked.
pub const UI_FONT: &str = "Figtree";
pub const MONO_FONT: &str = "Roboto Mono";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemePref,
    // "Don't ask again" ticked: calls from a menu start at once, and an ignored person's profile opens as anyone's.
    pub call_without_asking: bool,
    pub show_ignored_profiles: bool,
    // Your Recent Activity's introduction was dismissed.
    pub recent_intro_seen: bool,
    // The search popover's word that a DM's search covers every DM.
    pub all_dms_tip_seen: bool,
    // "Don't show this again" on taking a request out of spam: whether it's then forwarded to Discord.
    pub not_spam_forwards: Option<bool>,
    pub p2p: crate::p2p::app::P2pPrefs,
    // Each account's own storage for files over the upload limit.
    pub cloud: std::collections::HashMap<String, crate::cloud::Cloud>,
    // Liquid Glass on what floats in the app: off, it's solid. None until it's chosen
    // (`first_run::Step::unset`), when it's on.
    pub glass: Option<bool>,
    // The see-through window: AppKit's sidebar material behind the app, from macOS 27. Apart from `glass`.
    pub native_sidebar: bool,
    // Windows 11's backdrop behind the chrome: Mica, Mica Alt or none.
    pub backdrop: crate::material::Backdrop,
    // Waffle winter's snow and decorations, from 1 December to 6 January.
    pub winter_look: bool,
    // The texture behind the feed: Breakfast unless picked, None for the plain page.
    pub chat_wallpaper: crate::wallpaper::Wallpaper,
    // The winter season (its December's year) whose Christmas wallpaper is on, and the one it replaced.
    pub winter_wallpaper: Option<(i32, crate::wallpaper::Wallpaper)>,
    // The interface's font family: Figtree (bundled) unless picked in Appearance.
    pub ui_font: String,
    pub mono_font: String,
    // Discord's "Enable Reduced Motion": used while `reduce_motion_sync` is off, which follows the OS instead.
    pub reduce_motion: bool,
    pub reduce_motion_sync: bool,
    // Accessibility, kept on this computer as Discord does (docs/discord-settings-re.md §2).
    // Text size in chat, one of `CHAT_FONT_SIZES`.
    pub chat_font_size: u8,
    // Space between message groups, one of `GROUP_SPACINGS`; None follows the display (24 cozy, 0 compact).
    pub group_spacing: Option<u8>,
    pub ui_density: Density,
    // The last first launch that played to the end of signing in (`first_launch::CURRENT`).
    pub first_launch_seen: u8,
    // 0..=1, in 0.05 steps. Leaves images, video and user colours alone unless `desaturate_user_colors`.
    pub saturation: f32,
    pub desaturate_user_colors: bool,
    pub high_contrast: bool,
    // Discord's "Show on/off indicators": a tick or cross inside each switch's thumb.
    pub switch_icons: bool,
    // Advanced › Developer: a framerate counter over the window, for testing.
    pub show_fps: bool,
    pub role_style: RoleStyle,
    pub underline_links: bool,
    pub display_name_styles: bool,
    // Toasts stay at least this long, 3..=20 s.
    pub min_toast_secs: u8,
    // Text-to-speech rate, 0..=10 in 0.25 steps, 1 is normal.
    pub tts_rate: f32,
    // Chat. Not verified: Discord syncs these three, but only in the protobuf settings Waffle doesn't use
    // (`display_compact_avatars`, `render_spoilers`); the send button is local in Discord too.
    pub compact_avatars: bool,
    pub spoilers: Spoilers,
    pub send_button: bool,
    // Waffle's own: known trackers come out of links as they're pasted.
    pub clean_links: bool,
    // Whether a reply pings its author, as last left in each channel; the newest last.
    // lint-allow(unbounded-growth): capped where it's written, in composer/reply_ping.rs
    pub reply_pings: Vec<(String, bool)>,
    pub coat: crate::coat::Coat,
    pub app_icon: crate::app_icon::AppIcon,
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub camera: Option<String>,
    // 0..=2, 1 is 100%.
    pub input_volume: f32,
    pub output_volume: f32,
    pub input_profile: InputProfile,
    pub sensitivity_auto: bool,
    // -100..=0 dB.
    pub sensitivity_db: f32,
    // Discord's "Advanced Voice Activity": a neural speech detector drives automatic sensitivity.
    pub advanced_voice_activity: bool,
    pub noise_suppression: bool,
    // Which suppressor while it's on: DeepFilterNet (Discord's Krisp slot) or WebRTC's.
    pub noise_mode: NoiseMode,
    pub echo_cancellation: bool,
    pub auto_gain: bool,
    // Global Attenuation: percent other apps are lowered (0 = off), and when.
    pub attenuation: u8,
    pub attenuate_self: bool,
    pub attenuate_others: bool,
    pub silence_warning: bool,
    // Discord's "Switch Voice Channel Warning", and the notice when a channel won't let you speak.
    pub switch_warning: bool,
    // Offer an audio device plugged in during a call; the ones told not to suggest, by name.
    pub device_suggestions: bool,
    // lint-allow(unbounded-growth): one per audio device you turned suggestions off for
    pub quiet_devices: Vec<String>,
    // The first stage's welcome was read.
    pub stage_welcomed: bool,
    // The loop before a stage starts.
    pub stage_music: bool,
    // Discord's "Stream Attenuation": streams you watch are turned down by this percent while people talk.
    pub stream_attenuation: bool,
    pub stream_attenuation_strength: u8,
    // Focused and popped-out streams fill their frame rather than fit in it.
    pub fill_streams: bool,
    // Your own stream's preview stops while Waffle isn't the app in front.
    pub pause_unfocused_preview: bool,
    // Your own camera's tile is hidden from you, and whether hiding your own picture still says what it does.
    pub own_camera_hidden: bool,
    pub self_hide_notice: bool,
    // Voice channels whose people show as faces alone in the channel list (Discord's "Hide Names").
    // lint-allow(unbounded-growth): one entry per voice channel you turned it on in, a few dozen at most
    pub hidden_voice_names: Vec<String>,
    // Rail folders left open.
    // lint-allow(unbounded-growth): capped where it's written, in sidebar/folds.rs
    pub open_folders: Vec<String>,
    // The call grid's "Start An Activity" card.
    pub activity_card: bool,
    pub suppressed_notice: bool,
    pub qos: bool,
    pub push_to_talk: bool,
    pub ptt_release_ms: u32,
    pub silenced_cues: Vec<Cue>,
    // Discord's "Disable All Notification Sounds": over the cues' own switches, which keep their state.
    pub all_sounds_off: bool,
    // The cue for a message in the channel you're reading, the one cue that starts off.
    pub message_here_sound: bool,
    pub streamer_mode: crate::streamer_mode::StreamerPrefs,
    pub extras: super::extras::Extras,
    // Waffle winter's sounds in place of the plain ones (Appearance > Christmas).
    pub winter_sounds: bool,
    // The version whose What's New was last shown.
    pub whats_new_seen: Option<String>,
    // The winter season (its December's year) whose welcome has played.
    pub winter_intro_seen: Option<i32>,
    pub keybinds: Vec<Keybind>,
    // Per-user listening volume (0..=2) and local mutes, kept across calls as Discord does.
    // lint-allow(unbounded-growth): one volume per person whose volume you moved, a few dozen at most
    pub user_volumes: HashMap<String, f32>,
    pub local_mutes: Vec<String>,
    // Activities you started, newest first: the launcher's Recent.
    pub recent_activities: Vec<String>,
    // Sites whose links activities may open without asking (Waffle's "Trust this domain").
    // lint-allow(unbounded-growth): domains you chose to trust one by one, a few dozen at most
    pub trusted_link_domains: Vec<String>,
    // Discord's per-user "Mute Soundboard" and "Disable Video", kept locally like the volume.
    pub soundboard_mutes: Vec<String>,
    pub hidden_video: Vec<String>,
    // Voice channels where the call shows only cameras and streams (Discord's "Show Non-Video Participants" off).
    // lint-allow(unbounded-growth): one entry per voice channel you turned it off in, a few dozen at most
    pub video_only_channels: Vec<String>,
    // Discord's "Always preview video": the camera opens in a preview before it goes out.
    pub always_preview_video: bool,
    // Discord's Soundboard Volume as it stores it: amplitude, 100 = as uploaded, 0 = soundboard muted.
    // Shown on its perceptual scale (soundboard::perceptual).
    pub soundboard_volume: f32,
    // Soundboard favorites by sound id, oldest first, and how often we've played each sound. Discord syncs
    // both in its frecency settings; Waffle keeps them here.
    pub soundboard_favorites: Vec<String>,
    // lint-allow(unbounded-growth): one entry per sound ever played, a few dozen at most
    pub soundboard_uses: Vec<(String, u32)>,
    // When we last played each sound (unix ms, the latest ten, oldest first): what its frecency weighs.
    // lint-allow(unbounded-growth): one entry per sound ever played, a few dozen at most
    pub soundboard_recent: Vec<(String, Vec<u64>)>,
    // Voice channels where our own Go Live's preview is hidden (Discord's per-channel "Hide Preview").
    pub hidden_self_streams: Vec<String>,
    // Registered games: ids not to detect, programs added as games, and every game seen here.
    pub games_off: Vec<String>,
    // Channels whose threads are folded away in the channel list.
    pub folded_threads: Vec<String>,
    // Pinned DMs in the order they were dragged into; a DM pinned another way follows them, newest first.
    pub pinned_dm_order: Vec<String>,
    // Servers whose Active Now lists its empty voice channels too.
    pub voice_shown: Vec<String>,
    // Server notices closed for good, as `kind:server`.
    // lint-allow(unbounded-growth): a few per server you run, each closed by hand
    pub notices_closed: Vec<String>,
    pub games_added: Vec<crate::games::Added>,
    pub games_seen: Vec<crate::games::Seen>,
    pub game_overlay: crate::game_overlay::OverlayPrefs,
    // The skin tone the emoji picker gives every emoji that has them: 0 is the default yellow, 1..=5 light to dark.
    pub emoji_skin_tone: u8,
    // How often we've reacted with each emoji, for the "frequently used" rows.
    // lint-allow(unbounded-growth): one entry per distinct emoji you have sent, a few hundred in practice
    pub emoji_uses: Vec<(crate::discord::Emoji, u32)>,
    // When each emoji was last used (unix seconds, newest last, at most FRECENCY_SAMPLES), for Discord's frecency.
    // lint-allow(unbounded-growth): one entry per distinct emoji you have sent, a few hundred in practice, each keeping only its last FRECENCY_SAMPLES times
    pub emoji_times: Vec<(crate::discord::Emoji, Vec<i64>)>,
    // Whose those are; another account starts from its own list on Discord.
    pub emoji_account: Option<String>,
    // lint-allow(unbounded-growth): one entry per distinct sticker you have sent, a few dozen in practice
    pub sticker_uses: Vec<(crate::discord::Sticker, u32)>,
    pub mention_filters: crate::inbox::MentionFilters,
    // The voice channel chat's width beside the call, and the voice channels whose new message
    // previews are off (Discord's "Show New Message Previews", local only).
    pub call_chat_width: f32,
    // Where the main window and the popped-out call were left, and the main window's columns.
    pub window_place: Option<crate::window_place::Place>,
    pub call_window_place: Option<crate::window_place::Place>,
    pub columns: crate::window_place::Columns,
    // The thread left open beside each channel, by channel.
    pub open_threads: crate::panel::OpenThreads,
    // The planned maintenance whose bar was dismissed.
    pub maintenance_seen: Option<String>,
    // The bar about activity in servers you moderate stays away until then (Unix seconds).
    pub server_alerts_hidden_until: i64,
    // The quick switcher has taken you somewhere, so its first lesson is over.
    pub switcher_learned: bool,
    pub call_previews_off: Vec<String>,
    // Go Live quality: height (0 = source), frame rate, and whether the source's sound goes too.
    pub stream_resolution: u32,
    pub stream_fps: u32,
    pub stream_audio: bool,
    // What we last went live with: preselected in the picker, reused by the Toggle Screen Share keybind.
    pub last_share: Option<crate::go_live::LastShare>,
    // Generations of default keybinds this file has been given. A file from before the field reads 0
    // (the field's own default, not `Prefs::default`'s), so it gets newer defaults once; deleting one
    // afterwards sticks.
    #[serde(default)]
    pub keybinds_version: u32,
    // Signed-in accounts (no tokens: those live in the keyring) and the one to start with.
    pub accounts: Vec<crate::accounts::Account>,
    pub account: Option<String>,
    pub desktop_notifications: bool,
    // The unread dot on the app icon; the count of mentions shows whatever this says.
    pub dock_badge: bool,
    // Windows: the taskbar button flashes with a new notification; the close button hides Waffle to the tray.
    pub taskbar_flash: bool,
    pub close_to_tray: bool,
    // The login item (autostart.rs); the file or registry value is rewritten on every change.
    pub open_at_login: bool,
    pub start_minimized: bool,
    // From before the time format was synced: what Auto means here until one is chosen (settings/clock.rs).
    pub clock_24h: bool,
    // What the chosen devices are called, by id, so one that's unplugged keeps its name in the picker.
    // lint-allow(unbounded-growth): only the chosen microphone, speaker and camera are kept
    pub device_names: HashMap<String, String>,
    // Discord keeps this in its protobuf settings (textAndImages.viewImageDescriptions), which Waffle
    // doesn't sync, so it's local.
    pub show_image_descriptions: bool,
    // Discord's "Allow playback and usage of /tts command" (textAndImages.enableTtsCommand), kept locally.
    pub tts_command: bool,
    // "Speak all messages out loud": 0 never, 1 the open channel's, 2 every channel's.
    pub speak_all: u8,
    // Off: the updater still checks and says so, but downloads only when asked.
    pub auto_download_updates: bool,
    // Recent message searches per account id, newest first.
    pub search_history: HashMap<String, Vec<crate::search::Saved>>,
    // Window zoom, 1 = 100% (⌘= / ⌘- / ⌘0).
    pub zoom: f32,
    // The server voice channel (guild, channel) a restart left, offered back once the new session is ready.
    pub rejoin_voice: Option<(String, String)>,
    // The server voice channels you were in last, newest first.
    // lint-allow(unbounded-growth): five at most (go_live/channels.rs)
    pub recent_voice: Vec<String>,
    // Announcement channels whose "Share with your followers!" bump was turned off with Don't show again.
    // lint-allow(unbounded-growth): the posts whose bump notice you hid, a few dozen at most
    pub publish_bump_hidden: Vec<String>,
    // Discord's one playback speed for every voice message.
    pub voice_rate: f32,
    // Where each voice message was left, by attachment id, oldest first; Discord keeps 25.
    pub voice_resume: Vec<(String, f32)>,
    // The server and channel an announcement channel was last followed into.
    pub follow_destination: Option<(String, String)>,
}

pub(super) const KEYBINDS_VERSION: u32 = 4;
pub(super) const STUDIO_THRESHOLD_DB: f32 = -84.;
// TODO: Discord's own default strength wasn't found in its client.
const STREAM_ATTENUATION: u8 = 50;

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            p2p: Default::default(),
            cloud: Default::default(),
            glass: None,
            native_sidebar: true,
            backdrop: crate::material::Backdrop::Mica,
            winter_look: true,
            chat_wallpaper: crate::wallpaper::Wallpaper::Dogs,
            winter_wallpaper: None,
            ui_font: UI_FONT.into(),
            mono_font: MONO_FONT.into(),
            reduce_motion: false,
            reduce_motion_sync: true,
            chat_font_size: CHAT_FONT_DEFAULT,
            group_spacing: None,
            ui_density: Density::Default,
            first_launch_seen: 0,
            saturation: 1.,
            desaturate_user_colors: false,
            high_contrast: false,
            switch_icons: false,
            show_fps: false,
            role_style: RoleStyle::InNames,
            underline_links: false,
            display_name_styles: true,
            min_toast_secs: 3,
            tts_rate: 1.,
            compact_avatars: false,
            spoilers: Spoilers::OnClick,
            send_button: false,
            clean_links: true,
            reply_pings: Vec::new(),
            extras: Default::default(),
            coat: crate::coat::Coat::default(),
            app_icon: crate::app_icon::AppIcon::default(),
            input_device: None,
            output_device: None,
            camera: None,
            input_volume: 1.,
            output_volume: 1.,
            input_profile: InputProfile::Custom,
            sensitivity_auto: true,
            sensitivity_db: -60.,
            advanced_voice_activity: true,
            noise_suppression: true,
            noise_mode: NoiseMode::Advanced,
            echo_cancellation: true,
            auto_gain: true,
            attenuation: 0,
            attenuate_self: false,
            attenuate_others: true,
            switch_warning: true,
            device_suggestions: true,
            quiet_devices: Vec::new(),
            stage_welcomed: false,
            stage_music: true,
            stream_attenuation: false,
            stream_attenuation_strength: STREAM_ATTENUATION,
            fill_streams: false,
            pause_unfocused_preview: false,
            own_camera_hidden: false,
            self_hide_notice: true,
            hidden_voice_names: Vec::new(),
            open_folders: Vec::new(),
            activity_card: true,
            suppressed_notice: true,
            silence_warning: true,
            qos: false,
            push_to_talk: false,
            ptt_release_ms: 20,
            silenced_cues: Vec::new(),
            all_sounds_off: false,
            message_here_sound: false,
            streamer_mode: Default::default(),
            winter_sounds: true,
            whats_new_seen: None,
            winter_intro_seen: None,
            keybinds: vec![Keybind::new(Action::PushToTalk, Some("`".into())), share_keybind(), overlay_keybind(), clip_keybind()],
            user_volumes: HashMap::new(),
            local_mutes: Vec::new(),
            recent_activities: Vec::new(),
            trusted_link_domains: Vec::new(),
            soundboard_mutes: Vec::new(),
            hidden_video: Vec::new(),
            video_only_channels: Vec::new(),
            always_preview_video: false,
            soundboard_volume: 100.,
            soundboard_favorites: Vec::new(),
            soundboard_uses: Vec::new(),
            soundboard_recent: Vec::new(),
            hidden_self_streams: Vec::new(),
            games_off: Vec::new(),
            folded_threads: Vec::new(),
            pinned_dm_order: Vec::new(),
            voice_shown: Vec::new(),
            notices_closed: Vec::new(),
            games_added: Vec::new(),
            games_seen: Vec::new(),
            game_overlay: Default::default(),
            emoji_skin_tone: 0,
            emoji_uses: Vec::new(),
            emoji_times: Vec::new(),
            emoji_account: None,
            sticker_uses: Vec::new(),
            mention_filters: crate::inbox::MentionFilters::default(),
            call_chat_width: crate::call::CHAT_MIN_WIDTH,
            window_place: None,
            call_window_place: None,
            columns: Default::default(),
            open_threads: Default::default(),
            maintenance_seen: None,
            server_alerts_hidden_until: 0,
            switcher_learned: false,
            call_previews_off: Vec::new(),
            stream_resolution: 720,
            stream_fps: 30,
            stream_audio: true,
            last_share: None,
            keybinds_version: KEYBINDS_VERSION,
            accounts: Vec::new(),
            account: None,
            desktop_notifications: true,
            dock_badge: true,
            taskbar_flash: true,
            close_to_tray: true,
            open_at_login: false,
            start_minimized: false,
            clock_24h: false,
            device_names: HashMap::new(),
            show_image_descriptions: false,
            tts_command: true,
            call_without_asking: false,
            show_ignored_profiles: false,
            recent_intro_seen: false,
            all_dms_tip_seen: false,
            not_spam_forwards: None,
            speak_all: 0,
            auto_download_updates: true,
            search_history: HashMap::new(),
            zoom: 1.,
            rejoin_voice: None,
            recent_voice: Vec::new(),
            publish_bump_hidden: Vec::new(),
            voice_rate: 1.,
            voice_resume: Vec::new(),
            follow_destination: None,
        }
    }
}

pub(super) fn share_keybind() -> Keybind {
    Keybind::new(Action::ToggleScreenShare, None)
}

pub(super) fn overlay_keybind() -> Keybind {
    Keybind::new(Action::ToggleGameOverlay, Some(hotkeys::OVERLAY_KEYS.into()))
}

pub(super) fn clip_keybind() -> Keybind {
    Keybind::new(Action::SaveClip, Some("alt+c".into()))
}

impl Prefs {
    pub fn load() -> Self {
        let (mut prefs, text) = prefs_store::load();
        // Before the sync switch, Reduce motion added to the OS setting; a file that had it on keeps it on.
        if prefs.reduce_motion && !text.contains("\"reduce_motion_sync\"") {
            prefs.reduce_motion_sync = false;
        }
        prefs.add_new_keybinds();
        if crate::wallpaper::follow_season(&mut prefs, chrono::Local::now().date_naive()) {
            prefs.save();
        }
        prefs
    }

    pub(super) fn add_new_keybinds(&mut self) {
        if self.keybinds_version >= KEYBINDS_VERSION {
            return;
        }
        let version = self.keybinds_version;
        for old in self.keybinds.iter_mut().filter(|k| version < 3 && k.action == Action::ToggleScreenShare && k.keys.as_deref() == Some(hotkeys::SHARE_KEYS)) {
            old.keys = None;
        }
        // Each default is added once, by the generation that brought it, so a deleted one stays deleted.
        if !self.keybinds.iter().any(|k| k.action == Action::SaveClip) {
            self.keybinds.push(clip_keybind());
        }
        if self.keybinds_version >= 2 {
            self.keybinds_version = KEYBINDS_VERSION;
            return;
        }
        if !self.keybinds.iter().any(|k| k.action == Action::ToggleScreenShare) {
            self.keybinds.push(share_keybind());
        }
        if !self.keybinds.iter().any(|k| k.action == Action::ToggleGameOverlay) {
            self.keybinds.push(overlay_keybind());
        }
        self.keybinds_version = KEYBINDS_VERSION;
    }

    pub fn glazed(&self) -> bool {
        self.glass.unwrap_or(true)
    }

    // Contrast raised or transparency reduced keeps everything solid, whatever `glazed` says.
    pub fn stays_solid(&self) -> bool {
        self.contrasts() || crate::material::system_reduces_transparency()
    }

    pub fn contrasts(&self) -> bool {
        if self.extras.contrast_sync { crate::material::system_high_contrast() } else { self.high_contrast }
    }

    pub fn reduces_motion(&self) -> bool {
        if self.reduce_motion_sync { crate::material::system_reduce_motion() } else { self.reduce_motion }
    }

    // Until it's moved: Discord's widest, 24px, in cozy (Discord's own default is 16) and 0 in compact.
    pub fn group_spacing(&self, compact: bool) -> u8 {
        self.group_spacing.unwrap_or(if compact { 0 } else { 24 })
    }

    pub(crate) fn save(&self) {
        prefs_store::save(self);
    }

    // Discord's input profiles overlay the stored switches (MediaEngineStore `e7`) rather than
    // overwrite them, so going back to Custom restores what was there.
    pub(crate) fn set_profile(&mut self, profile: InputProfile) {
        self.input_profile = profile;
    }
}

impl Prefs {
    pub fn voice_settings(&self) -> voice::VoiceSettings {
        voice::VoiceSettings {
            input_device: self.input_device.clone(),
            output_device: self.output_device.clone(),
            input_volume: self.input_volume,
            output_volume: self.output_volume,
            input_mode: self.input_mode(),
            echo_cancellation: self.echo_cancellation(),
            noise_suppression: self.noise(),
            auto_gain: self.auto_gain(),
            attenuation: self.attenuation(),
            qos: self.qos,
        }
    }

    // Voice Isolation: Krisp-tier suppression, echo cancellation, AGC, automatic sensitivity with
    // Advanced Voice Activity. Studio: everything off, voice activity at a fixed -84 dB.
    pub(super) fn noise(&self) -> voice::NoiseSuppression {
        match (self.input_profile, self.noise_suppression, self.noise_mode) {
            (InputProfile::VoiceIsolation, ..) => voice::NoiseSuppression::Advanced,
            (InputProfile::Studio, ..) | (InputProfile::Custom, false, _) => voice::NoiseSuppression::Off,
            (InputProfile::Custom, true, NoiseMode::Advanced) => voice::NoiseSuppression::Advanced,
            (InputProfile::Custom, true, NoiseMode::Standard) => voice::NoiseSuppression::Standard,
        }
    }

    pub(super) fn echo_cancellation(&self) -> bool {
        self.profile_switch(self.echo_cancellation)
    }

    pub(super) fn auto_gain(&self) -> bool {
        self.profile_switch(self.auto_gain)
    }

    pub(super) fn profile_switch(&self, custom: bool) -> bool {
        match self.input_profile {
            InputProfile::VoiceIsolation => true,
            InputProfile::Studio => false,
            InputProfile::Custom => custom,
        }
    }

    pub(super) fn input_mode(&self) -> voice::InputMode {
        let ptt = voice::InputMode::PushToTalk { release_delay_ms: self.ptt_release_ms };
        match self.input_profile {
            InputProfile::Studio => voice::InputMode::VoiceActivity { auto: false, threshold_db: STUDIO_THRESHOLD_DB, advanced: false },
            _ if self.push_to_talk => ptt,
            InputProfile::VoiceIsolation => voice::InputMode::VoiceActivity { auto: true, threshold_db: self.sensitivity_db, advanced: true },
            InputProfile::Custom => {
                voice::InputMode::VoiceActivity { auto: self.sensitivity_auto, threshold_db: self.sensitivity_db, advanced: self.advanced_voice_activity }
            }
        }
    }

    pub(super) fn attenuation(&self) -> voice::Attenuation {
        voice::Attenuation { strength: self.attenuation.min(100), when_self_speaks: self.attenuate_self, when_others_speak: self.attenuate_others }
    }

    // The percent watched streams drop by while people talk; 0 while the setting is off.
    pub fn stream_attenuation(&self) -> u8 {
        if self.stream_attenuation { self.stream_attenuation_strength.min(100) } else { 0 }
    }

    pub fn apply_to(&self, session: &voice::VoiceSession) {
        session.set_input_device(self.input_device.clone());
        session.set_output_device(self.output_device.clone());
        session.set_input_volume(self.input_volume);
        session.set_output_volume(self.output_volume);
        session.set_input_mode(self.input_mode());
        session.set_echo_cancellation(self.echo_cancellation());
        session.set_noise_suppression(self.noise());
        session.set_auto_gain(self.auto_gain());
        session.set_attenuation(self.attenuation());
        session.set_stream_attenuation(self.stream_attenuation());
    }
}

impl Prefs {
    // By Discord's frecency, topped up with Discord's own defaults when we haven't reacted enough yet.
    // Synced with Discord's settings-proto (frecency_sync.rs).
    pub fn frequent_emojis(&self, n: usize, pad: &[&str]) -> Vec<crate::discord::Emoji> {
        self.frequent_usable_emojis(n, pad, |_| true)
    }

    // The most used of those `usable` allows, topped up from `pad` without repeats.
    pub fn frequent_usable_emojis(&self, n: usize, pad: &[&str], usable: impl Fn(&crate::discord::Emoji) -> bool) -> Vec<crate::discord::Emoji> {
        let now = chrono::Utc::now().timestamp();
        let mut uses = self.emoji_uses.clone();
        uses.sort_by_key(|(emoji, count)| {
            let times = self.emoji_times.iter().find(|(e, _)| e == emoji).map_or(&[][..], |(_, t)| t.as_slice());
            std::cmp::Reverse(frecency(*count, times, now))
        });
        let mut out: Vec<crate::discord::Emoji> = uses.into_iter().map(|(e, _)| e).filter(|e| usable(e)).take(n).collect();
        for name in pad {
            if out.len() >= n {
                break;
            }
            let emoji = crate::discord::Emoji::unicode(name);
            if !out.contains(&emoji) {
                out.push(emoji);
            }
        }
        out
    }

    // Most used first, counted like emoji.
    pub fn frequent_stickers(&self, n: usize) -> Vec<crate::discord::Sticker> {
        let mut uses = self.sticker_uses.clone();
        uses.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        uses.into_iter().map(|(s, _)| s).take(n).collect()
    }

    pub fn record_sticker(&mut self, sticker: &crate::discord::Sticker) {
        match self.sticker_uses.iter_mut().find(|(s, _)| s.id == sticker.id) {
            Some((_, count)) => *count += 1,
            None => self.sticker_uses.push((sticker.clone(), 1)),
        }
    }

    // Uses from another device (Discord's synced frecency): the higher count, and both sets of times.
    pub fn merge_emoji_uses(&mut self, remote: Vec<(crate::discord::Emoji, u32, Vec<i64>)>) {
        for (emoji, total, times) in remote {
            match self.emoji_uses.iter_mut().find(|(e, _)| *e == emoji) {
                Some((_, count)) => *count = (*count).max(total),
                None => self.emoji_uses.push((emoji.clone(), total)),
            }
            match self.emoji_times.iter_mut().find(|(e, _)| *e == emoji) {
                Some((_, kept)) => {
                    kept.extend(times);
                    kept.sort_unstable();
                    kept.dedup();
                    let excess = kept.len().saturating_sub(FRECENCY_SAMPLES);
                    kept.drain(..excess);
                }
                None => self.emoji_times.push((emoji, times.into_iter().rev().take(FRECENCY_SAMPLES).rev().collect())),
            }
        }
    }

    pub fn record_emoji(&mut self, emoji: &crate::discord::Emoji) {
        match self.emoji_uses.iter_mut().find(|(e, _)| e == emoji) {
            Some((_, count)) => *count += 1,
            None => self.emoji_uses.push((emoji.clone(), 1)),
        }
        let now = chrono::Utc::now().timestamp();
        match self.emoji_times.iter_mut().find(|(e, _)| e == emoji) {
            Some((_, times)) => {
                times.push(now);
                let excess = times.len().saturating_sub(FRECENCY_SAMPLES);
                times.drain(..excess);
            }
            None => self.emoji_times.push((emoji.clone(), vec![now])),
        }
    }
}

pub(super) const FRECENCY_SAMPLES: usize = 10;

// Discord's frecency score (its web client, module 283047): each recent use weighs by its age (100 up
// to 3 days, 70 to 15, 50 to 30, 30 to 45, 10 to 80, else 1), and the total use count scales their
// average. A count with no recorded times (from before they were kept) scores as itself.
pub(super) fn frecency(total: u32, times: &[i64], now: i64) -> u64 {
    if times.is_empty() {
        return u64::from(total);
    }
    let weight = |at: &i64| match (now - at) / 86_400 {
        ..=3 => 100,
        4..=15 => 70,
        16..=30 => 50,
        31..=45 => 30,
        46..=80 => 10,
        _ => 1,
    };
    let sum: u64 = times.iter().map(weight).sum();
    (u64::from(total) * sum).div_ceil(times.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::Emoji;

    #[test]
    fn frequent_usable_emojis_skip_locked_and_top_up_without_repeats() {
        let locked = Emoji { id: Some("1".into()), name: "elsewhere".into(), animated: false };
        let prefs = Prefs { emoji_uses: vec![(locked.clone(), 9), (Emoji::unicode("💯"), 5)], ..Default::default() };
        let quick = prefs.frequent_usable_emojis(3, &["💯", "😆", "💖"], |e| e != &locked);
        assert_eq!(quick, ["💯", "😆", "💖"].map(Emoji::unicode));
    }
}
