// Settings › Profiles, Discord's two tabs: your main profile, and how you show on each server. Fields edit a
// local draft that the preview (the real popout) draws as you type; nothing reaches Discord until Save
// changes. While something differs the bar names it, and a switch of tab or server is refused with a shake.
// What Discord lets only Nitro set shares one row that opens Discord.
use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, AppContext, Context, Div, Entity, Focusable, IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
    component::{
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    div,
    px,
};
use serde_json::Value;

mod avatars;
mod in_place;
mod select_image;
mod looks;
mod server;

use super::{
    Page, Section,
    profile_draft::{self as draft, AvatarChoice, Field, Looks, MainProfile, RecentAvatar, Request, ServerProfile, TagGuild},
};
use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{Client, GuildTag},
    icons::Glyph,
    motion,
    palette::{self, Level},
    ui,
};

const DISCORD: &str = "https://discord.com/app";
const UNDO_FOR: Duration = Duration::from_secs(6);
const SHAKE: Duration = Duration::from_millis(360);
const SLOT: f32 = 56.;
// The empty recent-avatar slot's dashed edge, and the width of the avatar-removed toast.
const SLOT_DASH: f32 = 1.5;
const UNDO_WIDTH: f32 = 380.;
// The page holds the editor and the preview side by side, so it runs wider than other settings pages.
pub(super) const PAGE_WIDTH: f32 = 960.;
pub(super) const MAIN_GROUP: &str = "Main Profile";
pub(super) const SERVER_GROUP: &str = "Per-server Profiles";
// Discord's role colour presets, offered as banner colours to people without Nitro.
const BANNER_COLOURS: [u32; 10] = [0x1ABC9C, 0x2ECC71, 0x3498DB, 0x9B59B6, 0xE91E63, 0xF1C40F, 0xE67E22, 0xE74C3C, 0x95A5A6, 0x607D8B];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ProfileTab {
    Main,
    Server,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Menu {
    Tag,
    Server,
}

pub(crate) struct ProfileEditor {
    tab: ProfileTab,
    // None until Discord answers.
    saved: Option<MainProfile>,
    load_error: Option<String>,
    // Your popout as Discord last sent it; the preview keeps its banner, theme and badges.
    shown: crate::discord::Profile,
    avatar: AvatarChoice,
    accent: Option<u32>,
    tag_guild: Option<String>,
    // The old username the profile still carries; None hides the switch.
    legacy_username: Option<String>,
    hide_legacy: bool,
    looks: Looks,
    // What you own in the Shop; None until Discord answers.
    owned: Option<Result<Vec<looks::Owned>, String>>,
    name: Entity<InputState>,
    pronouns: Entity<InputState>,
    bio: Entity<TextareaState>,
    guild_id: Option<String>,
    server_saved: Option<ServerProfile>,
    nick: Entity<InputState>,
    server_pronouns: Entity<InputState>,
    server_bio: Entity<TextareaState>,
    server_avatar: AvatarChoice,
    // What your avatar shows, for people who can't see it.
    avatar_about: Entity<InputState>,
    recent: Vec<RecentAvatar>,
    removing: Option<Removal>,
    tags: Vec<TagGuild>,
    menu: Option<Menu>,
    // The field open on your own full profile; the rest read as text.
    writing: Option<Field>,
    saving: bool,
    error: Option<String>,
    // Bumped by each refused switch: the bar shakes once per bump.
    shakes: u32,
}

// The profile as it was when Save was pressed.
enum Sent {
    Main(MainProfile),
    Server(String, ServerProfile),
}

// A recent avatar taken off the list, deleted on Discord once its Undo runs out.
struct Removal {
    avatar: RecentAvatar,
    index: usize,
    undone: Rc<Cell<bool>>,
}

impl ProfileEditor {
    fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let bio = limited_textarea("Tell everyone a bit about yourself", window, cx);
        Self {
            tab: ProfileTab::Main,
            saved: None,
            load_error: None,
            shown: Default::default(),
            avatar: AvatarChoice::Current,
            accent: None,
            tag_guild: None,
            legacy_username: None,
            hide_legacy: false,
            looks: Looks::default(),
            owned: None,
            name: limited_input(draft::DISPLAY_NAME_MAX, "", window, cx),
            pronouns: limited_input(draft::PRONOUNS_MAX, "Add your pronouns", window, cx),
            bio,
            guild_id: None,
            server_saved: None,
            nick: limited_input(draft::NICK_MAX, "", window, cx),
            server_pronouns: limited_input(draft::PRONOUNS_MAX, "Uses your main pronouns", window, cx),
            server_bio: limited_textarea("Uses your main bio", window, cx),
            server_avatar: AvatarChoice::Current,
            avatar_about: limited_input(draft::AVATAR_ABOUT_MAX, "Optional", window, cx),
            recent: Vec::new(),
            removing: None,
            tags: Vec::new(),
            menu: None,
            writing: None,
            saving: false,
            error: None,
            shakes: 0,
        }
    }

    fn main_draft(&self, cx: &App) -> Option<MainProfile> {
        self.saved.as_ref()?;
        Some(MainProfile {
            display_name: self.name.read(cx).value().to_string(),
            pronouns: self.pronouns.read(cx).value().to_string(),
            bio: self.bio.read(cx).value().to_string(),
            accent: self.accent,
            tag_guild: self.tag_guild.clone(),
            avatar: self.avatar.clone(),
            avatar_about: self.avatar_about.read(cx).value().to_string(),
            hide_legacy: self.hide_legacy,
            looks: self.looks.clone(),
        })
    }

    fn server_draft(&self, cx: &App) -> Option<ServerProfile> {
        self.server_saved.as_ref()?;
        let saved = self.server_saved.as_ref()?;
        Some(ServerProfile {
            nick: self.nick.read(cx).value().to_string(),
            pronouns: self.server_pronouns.read(cx).value().to_string(),
            bio: self.server_bio.read(cx).value().to_string(),
            avatar_url: saved.avatar_url.clone(),
            avatar: self.server_avatar.clone(),
        })
    }

    // What differs on the open tab.
    fn changes(&self, cx: &App) -> Vec<Field> {
        match self.tab {
            ProfileTab::Main => self.saved.as_ref().zip(self.main_draft(cx)).map(|(saved, now)| draft::main_changes(saved, &now)).unwrap_or_default(),
            ProfileTab::Server => self.server_saved.as_ref().zip(self.server_draft(cx)).map(|(saved, now)| draft::server_changes(saved, &now)).unwrap_or_default(),
        }
    }

    fn requests(&self, cx: &App) -> Vec<Request> {
        match self.tab {
            ProfileTab::Main => self.saved.as_ref().zip(self.main_draft(cx)).map(|(saved, now)| draft::main_requests(saved, &now)).unwrap_or_default(),
            ProfileTab::Server => match (&self.guild_id, &self.server_saved, self.server_draft(cx)) {
                (Some(guild_id), Some(saved), Some(now)) => draft::server_requests(guild_id, saved, &now),
                _ => Vec::new(),
            },
        }
    }

    fn tag_label(&self, guild_id: &str) -> Option<String> {
        self.tags.iter().find(|t| t.guild_id == guild_id).map(|t| format!("{} ({})", t.name, t.tag))
    }
}

// A bio box: a textarea takes no validator, so a paste past the limit is cut back to it.
fn limited_textarea(placeholder: &'static str, window: &mut Window, cx: &mut Context<Waffle>) -> Entity<TextareaState> {
    let bio = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).auto_grow(3, 8));
    cx.subscribe_in(&bio, window, |_, bio, _: &InputEvent, window, cx| {
        let text = bio.read(cx).value();
        if text.chars().count() > draft::BIO_MAX {
            let kept: String = text.chars().take(draft::BIO_MAX).collect();
            bio.update(cx, |s, cx| s.set_value(kept, window, cx));
        }
        cx.notify();
    })
    // lint-allow(detached-task): the subscription ends with the entity it watches, which the view owns
    .detach();
    bio
}

fn limited_input(max: usize, placeholder: &'static str, window: &mut Window, cx: &mut Context<Waffle>) -> Entity<InputState> {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).validate(move |t, _| t.chars().count() <= max));
    // lint-allow(detached-task): the subscription ends with the entity it watches, which the view owns
    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
    input
}

// The draft being worked on: the Profiles page's, or the one on your open full profile. Never two at once.
fn open_editor<'a>(settings: &'a mut Option<super::SettingsView>, card: &'a mut Option<crate::profile::ProfileCard>) -> Option<&'a mut ProfileEditor> {
    settings.as_mut().and_then(|v| v.profiles.as_mut()).or_else(|| card.as_mut()?.edit.as_deref_mut())
}

impl Waffle {
    pub(crate) fn profile_editor(&mut self) -> Option<&mut ProfileEditor> {
        open_editor(&mut self.settings, &mut self.profile_card)
    }

    pub(crate) fn profile_editor_ref(&self) -> Option<&ProfileEditor> {
        self.settings.as_ref().and_then(|v| v.profiles.as_ref()).or_else(|| self.profile_card.as_ref()?.edit.as_deref())
    }

    // Your own full profile is its editor: the same draft, kept on the card.
    pub(crate) fn edit_profile_in_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.profile_card.as_mut().filter(|c| c.edit.is_none()) else { return };
        let guild_id = card.guild_id.clone();
        let mut editor = ProfileEditor::new(window, cx);
        if guild_id.is_some() {
            (editor.tab, editor.guild_id) = (ProfileTab::Server, guild_id.clone());
        }
        card.edit = Some(Box::new(editor));
        self.load_main_profile(window, cx);
        if let Some(guild_id) = guild_id {
            self.load_server_profile(guild_id, window, cx);
        }
    }

    // Run as the page draws: makes the editor the first time, and follows a search jump to the other tab.
    pub(crate) fn ensure_profile_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.settings else { return };
        if view.profiles.is_none() {
            view.profiles = Some(ProfileEditor::new(window, cx));
            self.load_main_profile(window, cx);
            self.load_collectibles(cx);
        }
        match self.settings.as_ref().and_then(|v| v.pending_jump) {
            Some(SERVER_GROUP) => self.switch_profile_tab(ProfileTab::Server, window, cx),
            Some(MAIN_GROUP) => self.switch_profile_tab(ProfileTab::Main, window, cx),
            _ => {}
        }
    }

    fn load_main_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let body = client.my_profile(&me.id, None).await;
            let recent = client.recent_avatars().await.map(|b| draft::recent_from(&b, &me.id)).unwrap_or_default();
            let worn = body.as_ref().ok().and_then(|b| draft::main_from(b, false).tag_guild);
            // Not verified: Discord marking the servers that have a tag with the GUILD_TAGS feature.
            let Ok(candidates) = this.update(cx, |this, _| this.guilds.iter().filter(|g| g.has_feature("GUILD_TAGS") || Some(&g.id) == worn.as_ref()).map(|g| (g.id.clone(), g.name.clone())).collect::<Vec<_>>()) else { return };
            let mut tags = Vec::new();
            for (id, name) in candidates {
                if let Ok(profile) = client.guild_profile(&id).await {
                    tags.extend(draft::tag_from(&profile, &id, &name));
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let me_id = me.id.clone();
                let hide_legacy = this.account_settings.hide_legacy_username;
                let Some(editor) = this.profile_editor() else { return };
                (editor.recent, editor.tags) = (recent, tags);
                match body {
                    Ok(body) => {
                        editor.shown = crate::discord::parse_profile(&me_id, &body);
                        editor.legacy_username = draft::legacy_username_from(&body);
                        editor.saved = Some(draft::main_from(&body, hide_legacy));
                        this.reset_main_profile(window, cx);
                    }
                    Err(error) => editor.load_error = Some(error),
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // The main tab's fields back to what Discord has.
    fn reset_main_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.profile_editor() else { return };
        let Some(saved) = editor.saved.clone() else { return };
        editor.name.update(cx, |s, cx| s.set_value(saved.display_name.clone(), window, cx));
        editor.pronouns.update(cx, |s, cx| s.set_value(saved.pronouns.clone(), window, cx));
        editor.bio.update(cx, |s, cx| s.set_value(saved.bio.clone(), window, cx));
        editor.avatar_about.update(cx, |s, cx| s.set_value(saved.avatar_about.clone(), window, cx));
        (editor.avatar, editor.accent, editor.tag_guild, editor.hide_legacy, editor.looks, editor.error) = (AvatarChoice::Current, saved.accent, saved.tag_guild, saved.hide_legacy, saved.looks, None);
        editor.writing = None;
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    fn reset_server_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.my_account.username.clone();
        let Some(editor) = self.profile_editor() else { return };
        let saved = editor.server_saved.clone().unwrap_or_default();
        let display = editor.saved.as_ref().map(|s| s.display_name.clone()).filter(|n| !n.is_empty()).unwrap_or(username);
        editor.nick.update(cx, |s, cx| {
            s.set_value(saved.nick.clone(), window, cx);
            s.set_placeholder(display, window, cx);
        });
        editor.server_pronouns.update(cx, |s, cx| s.set_value(saved.pronouns.clone(), window, cx));
        editor.server_bio.update(cx, |s, cx| s.set_value(saved.bio.clone(), window, cx));
        (editor.server_avatar, editor.error, editor.writing) = (AvatarChoice::Current, None, None);
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(crate) fn reset_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.profile_editor_ref().map(|e| e.tab) {
            Some(ProfileTab::Main) => self.reset_main_profile(window, cx),
            Some(ProfileTab::Server) => self.reset_server_profile(window, cx),
            None => {}
        }
    }

    pub(super) fn unsaved_profile(&self, cx: &App) -> bool {
        self.profile_editor_ref().is_some_and(|e| !e.changes(cx).is_empty())
    }

    // Refused with unsaved changes, as Discord does: the bar shakes instead.
    pub(crate) fn refuse_if_unsaved(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.profile_editor() else { return true };
        if editor.changes(cx).is_empty() {
            return false;
        }
        editor.shakes += 1;
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        true
    }

    pub(crate) fn switch_profile_tab(&mut self, tab: ProfileTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile_editor_ref().is_none_or(|e| e.tab == tab) || self.refuse_if_unsaved(cx) {
            return;
        }
        let first = self.guild_id.clone().or_else(|| self.guilds.first().map(|g| g.id.clone()));
        let Some(editor) = self.profile_editor() else { return };
        (editor.tab, editor.menu) = (tab, None);
        if tab == ProfileTab::Server && editor.guild_id.is_none() && let Some(first) = first {
            self.choose_profile_server(first, window, cx);
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(crate) fn choose_profile_server(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.profile_editor() {
            editor.menu = None;
        }
        if self.profile_editor_ref().is_none_or(|e| e.guild_id.as_ref() == Some(&guild_id)) || self.refuse_if_unsaved(cx) {
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            return cx.notify();
        }
        let Some(editor) = self.profile_editor() else { return };
        (editor.guild_id, editor.server_saved) = (Some(guild_id.clone()), None);
        self.reset_server_profile(window, cx);
        self.load_server_profile(guild_id, window, cx);
    }

    fn load_server_profile(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let body = client.my_profile(&me.id, Some(&guild_id)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(editor) = this.profile_editor().filter(|e| e.guild_id.as_ref() == Some(&guild_id)) else { return };
                match body {
                    Ok(body) => {
                        editor.server_saved = Some(draft::server_from(&body, &guild_id));
                        this.reset_server_profile(window, cx);
                    }
                    Err(error) => editor.error = Some(error),
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    pub(crate) fn edit_profile(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ProfileEditor)) {
        if let Some(editor) = self.profile_editor() {
            change(editor);
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    pub(crate) fn save_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let Some(editor) = self.profile_editor() else { return };
        let requests = editor.requests(cx);
        let sent = match editor.tab {
            ProfileTab::Main => editor.main_draft(cx).map(Sent::Main),
            ProfileTab::Server => editor.guild_id.clone().zip(editor.server_draft(cx)).map(|(guild_id, draft)| Sent::Server(guild_id, draft)),
        };
        let Some(sent) = sent else { return };
        if editor.saving || requests.is_empty() {
            return;
        }
        let Some(client) = client else { return };
        (editor.saving, editor.error) = (true, None);
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut user = None;
            let mut result = Ok(());
            for request in requests {
                let answer = match request {
                    Request::Setting(edit) => super::account_sync::write_proto(&this, &client, edit, cx).await.map(|_| None),
                    request => send(&client, request).await,
                };
                match answer {
                    Ok(answer) => user = answer.or(user),
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                }
            }
            let _ = this.update_in(cx, |this, window, cx| this.profile_saved(sent, result, user, window, cx));
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    // Discord's answer is the truth: the updated user shows everywhere, and the draft becomes what's saved.
    // What was typed since it was sent stays a change.
    fn profile_saved(&mut self, sent: Sent, result: Result<(), String>, user: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(user) = &user {
            self.my_account = crate::discord::MyAccount::parse(user);
            let updated = crate::discord::parse_user(user);
            if let Some(me) = &mut self.me {
                (me.name, me.avatar, me.decoration, me.name_style) = (updated.name, updated.avatar, updated.decoration, updated.name_style);
            }
        }
        let me_id = self.me.as_ref().map(|m| m.id.clone()).unwrap_or_default();
        let Some(editor) = open_editor(&mut self.settings, &mut self.profile_card) else { return };
        editor.saving = false;
        if let Err(error) = result {
            editor.error = Some(error);
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            return cx.notify();
        }
        let mut server_reload = None;
        let mut avatar_changed = false;
        match sent {
            Sent::Main(draft) => {
                let worn = draft.tag_guild.as_ref().and_then(|g| editor.tags.iter().find(|t| &t.guild_id == g)).map(|t| GuildTag { text: t.tag.clone(), badge: t.badge.clone(), guild_id: Some(t.guild_id.clone()) });
                avatar_changed = draft.avatar != AvatarChoice::Current;
                if editor.avatar == draft.avatar {
                    editor.avatar = AvatarChoice::Current;
                }
                let hide_legacy = draft.hide_legacy;
                editor.saved = Some(MainProfile { avatar: AvatarChoice::Current, ..draft });
                if let Some(me) = &mut self.me {
                    me.tag = worn;
                }
                self.account_settings.hide_legacy_username = hide_legacy;
            }
            Sent::Server(guild_id, draft) => {
                if editor.guild_id.as_ref() == Some(&guild_id) {
                    if editor.server_avatar == draft.avatar {
                        editor.server_avatar = AvatarChoice::Current;
                    }
                    server_reload = (draft.avatar != AvatarChoice::Current).then_some(guild_id);
                    editor.server_saved = Some(ServerProfile { avatar: AvatarChoice::Current, ..draft });
                }
            }
        }
        if let Some(guild_id) = server_reload {
            self.reload_server_avatar(guild_id, window, cx);
        }
        self.profile_changed(&me_id);
        if avatar_changed {
            self.reload_recent_avatars(window, cx);
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    // The server avatar's new address, leaving the fields as they're being typed.
    fn reload_server_avatar(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(client), Some(me)) = (self.client.clone(), self.me.clone()) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(body) = client.my_profile(&me.id, Some(&guild_id)).await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(saved) = this.profile_editor().filter(|e| e.guild_id.as_ref() == Some(&guild_id)).and_then(|e| e.server_saved.as_mut()) else { return };
                saved.avatar_url = draft::server_from(&body, &guild_id).avatar_url;
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            });
        })
        // lint-allow(detached-task): a one-shot task that ends when its request answers, and it updates through a WeakEntity so a closed view drops the result
        .detach();
    }

    pub(super) fn profiles_page(&self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(editor) = self.profile_editor_ref() else { return Vec::new() };
        let this = cx.entity();
        let tabs = ui::Tabs::new("profile-tabs").variant(ui::TabsVariant::Line).tabs(&[ui::Tab::new("Main Profile"), ui::Tab::new("Per-server Profiles")]).value(if editor.tab == ProfileTab::Main { 0 } else { 1 }).on_value_change(move |i, window, cx| this.update(cx, |this, cx| this.switch_profile_tab(if i == 0 { ProfileTab::Main } else { ProfileTab::Server }, window, cx)));
        let (groups, group): (Vec<AnyElement>, &'static str) = match (&editor.saved, &editor.load_error) {
            (_, Some(error)) => {
                let retry = ui::Button::retry("pf-retry").on_click(cx.listener(|this, _, window, cx| {
                    this.edit_profile(cx, |editor| editor.load_error = None);
                    this.load_main_profile(window, cx);
                }));
                (vec![ui::Alert::load_failed("Couldn't load your profile", error.clone(), cx).child(retry).into_any_element()], MAIN_GROUP)
            }
            (None, None) => (vec![ui::Card::new(cx).child(ui::Skeleton::rows("pf-loading", 3, false)).into_any_element()], MAIN_GROUP),
            (Some(_), None) if editor.tab == ProfileTab::Main => (self.main_profile_groups(editor, cx), MAIN_GROUP),
            (Some(_), None) => (self.server_profile_groups(editor, cx), SERVER_GROUP),
        };
        let fields = ui::col().min_h_0().flex_1().gap_6().child(tabs).children(groups);
        let body = ui::row().items_start().gap_8().child(fields).children(editor.saved.is_some().then(|| self.profile_preview_column(editor, cx)));
        vec![Section::keyed(group, body)]
    }

    fn main_profile_groups(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut groups = Vec::new();
        let name_count = editor.name.read(cx).value().chars().count();
        let pronoun_count = editor.pronouns.read(cx).value().chars().count();
        let identity = ui::Card::new(cx)
            .child(field_row("pf-name", false, "Display name", text_input("pf-name-input", &editor.name, cx), count_hint("Shown instead of your username", name_count, draft::DISPLAY_NAME_MAX, cx), cx))
            .child(field_row("pf-pronouns", true, "Pronouns", text_input("pf-pronouns-input", &editor.pronouns, cx), count_hint("", pronoun_count, draft::PRONOUNS_MAX, cx), cx));
        groups.push(ui::settings_group("Identity", cx).child(identity).into_any_element());
        groups.push(ui::settings_group("Avatar", cx).child(ui::Card::new(cx).child(self.avatar_row(editor, cx)).child(self.recent_avatars_row(editor, cx)).child(self.avatar_about_row(editor, cx))).into_any_element());
        if !self.my_account.premium {
            let caption = "Without Nitro, Discord shows this colour where a banner would be.";
            groups.push(ui::settings_group("Banner colour", cx).child(ui::Card::new(cx).child(self.banner_colour_row(editor, cx))).child(ui::settings_caption(caption, cx)).into_any_element());
        }
        let bio_count = editor.bio.read(cx).value().chars().count();
        let bio_focus = editor.bio.read(cx).focus_handle(cx);
        let bio = ui::Textarea::new("pf-bio-input", Textarea::new(&editor.bio).appearance(false).px_0().text_size(ui::TEXT_SM), &bio_focus);
        let bio = with_emoji("pf-bio-emoji", bio, &editor.bio, cx);
        let about = ui::Card::new(cx).child(field_row("pf-bio", false, "About me", bio, count_hint("You can use markdown and links if you'd like.", bio_count, draft::BIO_MAX, cx), cx));
        groups.push(ui::settings_group("About me", cx).child(about).into_any_element());
        if !editor.tags.is_empty() || editor.tag_guild.is_some() {
            groups.push(ui::settings_group("Server tag", cx).child(ui::Card::new(cx).child(self.server_tag_row(editor, cx))).into_any_element());
        }
        if let Some(name) = &editor.legacy_username {
            groups.push(ui::settings_group("Legacy username", cx).child(ui::Card::new(cx).child(self.legacy_username_row(name, editor.hide_legacy, cx))).into_any_element());
        }
        if self.my_account.premium {
            groups.push(self.name_style_group(editor, cx));
        }
        groups.extend(self.collectible_groups(editor, cx));
        let (title, caption) = if self.my_account.premium { ("Nameplate, frame and theme", "Set these on Discord. Yours show here as they are.") } else { ("Display name style, nameplate, frame and theme", "Discord only lets Nitro set these. Yours show here as they are.") };
        let nitro = nitro_row("pf-nitro", title, caption, cx);
        groups.push(ui::settings_group("Nitro", cx).child(ui::Card::new(cx).child(nitro)).into_any_element());
        groups
    }

    // The old-username badge: shown on your profile unless hidden. Saved with the rest of the page.
    fn legacy_username_row(&self, name: &str, hidden: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let detail = (!hidden).then(|| format!("Display {name} on your profile."));
        let row = ui::Item::setting("pf-legacy", false, cx).child(ui::settings_text("Legacy Username Badge", detail, cx)).child(ui::Switch::new("pf-legacy-switch").checked(!hidden));
        ui::settings_choice(row, cx).on_click(cx.listener(|this, _, _, cx| this.edit_profile(cx, |e| e.hide_legacy = !e.hide_legacy)))
    }

    fn banner_colour_row(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Stateful<Div> {
        let ring = palette::surface(Level::Group, cx);
        let mut colours = BANNER_COLOURS.to_vec();
        if let Some(saved) = editor.saved.as_ref().and_then(|s| s.accent).filter(|c| !colours.contains(c)) {
            colours.insert(0, saved);
        }
        let none = ui::Toggle::new("pf-accent-default").pressed(editor.accent.is_none()).child("Default").on_click(cx.listener(|this, _, _, cx| this.edit_profile(cx, |e| e.accent = None)));
        let swatches = colours.into_iter().map(|colour| {
            ui::swatch(SharedString::from(format!("pf-accent-{colour:06x}")), palette::data_color(colour), editor.accent == Some(colour), ring).on_click(cx.listener(move |this, _, _, cx| this.edit_profile(cx, |e| e.accent = Some(colour))))
        });
        ui::Item::setting("pf-accent", false, cx).child(ui::row().flex_wrap().gap_2().child(none).children(swatches))
    }

    fn server_tag_row(&self, editor: &ProfileEditor, cx: &mut Context<Self>) -> Stateful<Div> {
        let select = self.server_tag_select(editor, cx);
        let field = ui::Field::new("Server tag", cx).flex_1().child(select).child(ui::FieldDescription::new("Choose a server tag to rep next to your name across Discord.", None, cx));
        ui::Item::setting("pf-tag", false, cx).child(field)
    }

    // A dropdown on this page: its trigger, and its list while open.
    #[allow(clippy::too_many_arguments)]
    fn profile_select(
        &self,
        id: &'static str,
        menu: Menu,
        glyph: Option<Glyph>,
        value: String,
        options: &[(String, String)],
        chosen: &str,
        open: bool,
        pick: impl Fn(String, &mut Waffle, &mut Window, &mut Context<Waffle>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let trigger = ui::Select::new(id, glyph, value, open, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_profile(cx, |e| e.menu = if e.menu == Some(menu) { None } else { Some(menu) })));
        let list = open.then(|| {
            let (this, close) = (cx.entity(), cx.entity());
            let dismiss = move |_: &mut Window, cx: &mut App| close.update(cx, |this, cx| this.edit_profile(cx, |e| e.menu = None));
            ui::Select::options(SharedString::from(format!("{id}-options")), options, chosen, 40., move |value, window, cx| this.update(cx, |this, cx| pick(value, this, window, cx)), dismiss, cx)
        });
        div().relative().w_full().child(trigger).children(list)
    }

    // Slides up while something differs: what changed (or Discord's refusal, verbatim), Reset and Save changes.
    pub(crate) fn profiles_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.profile_editor_ref()?;
        let changes = editor.changes(cx);
        if changes.is_empty() && !editor.saving {
            return None;
        }
        let (message, ink) = match &editor.error {
            Some(error) => (error.clone(), palette::danger_ink(cx)),
            None => (format!("Careful, you have unsaved changes: {}", draft::changed_names(&changes)), palette::strong(cx)),
        };
        let reset = ui::Button::new("pf-reset").variant(ui::ButtonVariant::Link).disabled(editor.saving).child("Reset").on_click(cx.listener(|this, _, window, cx| this.reset_profile(window, cx)));
        let save = ui::Button::new("pf-save").loading(editor.saving.then_some("Saving…")).child("Save changes").on_click(cx.listener(|this, _, window, cx| this.save_profile(window, cx)));
        let bar = ui::Popover::bar("pf-savebar", cx)
            .child(div().flex_1().min_w_0().text_color(ink).child(message))
            .child(ui::row().flex_none().gap_2().child(reset).child(save));
        let shaken = ui::row().items_stretch().w_full().justify_center().child(bar).with_animation(SharedString::from(format!("pf-shake-{}", editor.shakes)), Animation::new(SHAKE), |el, t| el.translate_x(px(shake_offset(t))));
        // lint-allow(raw-px): the slide-in distance is computed from the animation progress
        let slid = div().w_full().child(shaken).with_animation("pf-savebar-in", Animation::new(ui::DUR_PANEL).with_easing(|t| motion::ease_out().sample(t)), |el, t| el.opacity(t).translate_y(px(16. * (1. - t))));
        Some(div().absolute().bottom_4().left_10().right_10().child(slid).into_any_element())
    }

}

// Demo scenes: the editor filled as Discord would answer, without asking it.
#[cfg(debug_assertions)]
impl Waffle {
    pub(crate) fn demo_profile_editor(&mut self, tab: ProfileTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Page::Profiles, window, cx);
        self.ensure_profile_editor(window, cx);
        let guild = self.guilds.first().map(|g| g.id.clone());
        let Some(editor) = self.profile_editor() else { return };
        editor.saved = Some(MainProfile { display_name: "kiwi".into(), pronouns: "they/them".into(), bio: "Plays support. Will heal you, will **not** carry you.".into(), accent: Some(0x1ABC9C), tag_guild: guild.clone(), avatar: AvatarChoice::Current, hide_legacy: false, looks: Looks::default(), ..Default::default() });
        editor.legacy_username = Some("kiwi#4821".into());
        editor.shown = crate::discord::Profile { username: "kiwi.dev".into(), ..Default::default() };
        editor.recent = ["peek", "riso", "sticker", "blueprint"].iter().enumerate().map(|(i, n)| RecentAvatar { id: format!("a{i}"), url: format!("brand/icons/{n}.png") }).collect();
        editor.tags = guild.iter().map(|g| TagGuild { guild_id: g.clone(), name: "Night Shift".into(), tag: "NITE".into(), badge: Some("brand/icons/sticker.png".into()) }).collect();
        self.reset_main_profile(window, cx);
        match tab {
            ProfileTab::Main => {
                let Some(editor) = self.profile_editor() else { return };
                editor.name.update(cx, |s, cx| s.set_value("kiwi, healer", window, cx));
                editor.bio.update(cx, |s, cx| s.set_value("Plays support. Will heal you, will **not** carry you.\nAsk me about _gpui_.", window, cx));
                editor.accent = Some(0x9B59B6);
            }
            ProfileTab::Server => {
                self.switch_profile_tab(ProfileTab::Server, window, cx);
                if let Some(editor) = self.profile_editor() {
                    editor.server_saved = Some(ServerProfile::default());
                }
                self.reset_server_profile(window, cx);
            }
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }
}

// A labelled field filling a settings row: the label, the input, the hint and count under it.
fn field_row(id: &'static str, line: bool, label: &'static str, input: impl IntoElement, hint: Div, cx: &App) -> Stateful<Div> {
    ui::Item::setting(id, line, cx).child(ui::Field::new(label, cx).flex_1().child(input).child(hint))
}

fn text_input(id: &'static str, state: &Entity<InputState>, cx: &App) -> impl IntoElement {
    ui::Input::new(id, Input::new(state).appearance(false), &state.read(cx).focus_handle(cx))
}

// A bio box with the emoji picker beside it.
fn with_emoji(id: &'static str, field: impl IntoElement, bio: &Entity<TextareaState>, cx: &mut Context<Waffle>) -> Div {
    let bio = bio.clone();
    let pick = ui::Button::new(id).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::Emoji).tooltip_text("Select emoji").on_click(cx.listener(move |this, _, window, cx| this.open_emoji_picker(crate::EmojiTarget::Bio(bio.clone()), window, cx)));
    ui::row().items_end().gap_1().child(div().flex_1().min_w_0().child(field)).child(div().flex_none().child(pick))
}

// Help under a field with its count, which turns red only at the limit.
fn count_hint(text: impl Into<SharedString>, count: usize, max: usize, cx: &App) -> Div {
    let ink = if count >= max { palette::danger_ink(cx) } else { palette::faint(cx) };
    ui::row().items_stretch().justify_between().gap_2().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(text.into()).child(div().flex_none().text_color(ink).child(ui::FieldDescription::count(count, max)))
}

fn nitro_row(id: &'static str, title: &'static str, caption: &'static str, cx: &mut Context<Waffle>) -> Stateful<Div> {
    let open = ui::Button::new(SharedString::from(format!("{id}-open"))).variant(ui::ButtonVariant::Secondary).child(Icon::new(Glyph::Open).size(ui::ICON_MD)).child("Set on Discord").on_click(|_, _, cx| cx.open_url(DISCORD));
    ui::Item::setting(id, false, cx).child(div().flex_none().text_color(palette::muted(cx)).child(Icon::new(Glyph::Gem).size(ui::ICON_XL))).child(ui::settings_text(title, Some(caption), cx)).child(open)
}

// A short horizontal shake, settling to rest.
fn shake_offset(t: f32) -> f32 {
    8. * (t * 4. * std::f32::consts::PI).sin() * (1. - t)
}

// One save request against its endpoint; the user PATCH answers with the updated user.
async fn send(client: &Client, request: Request) -> Result<Option<Value>, String> {
    match request {
        Request::User(body) => client.modify_me(body).await.map(Some),
        Request::Profile(body) => client.modify_my_profile(body).await.map(|_| None),
        // Built on the settings as they stand, so `save_profile` sends it (account_sync::write_proto).
        Request::Setting(_) => Ok(None),
        Request::ServerTag(guild_id) => client.set_server_tag(guild_id.as_deref()).await.map(|_| None),
        Request::Member { guild_id, body } => client.modify_my_member(&guild_id, body).await.map(|_| None),
        Request::GuildProfile { guild_id, body } => client.modify_guild_profile(&guild_id, body).await.map(|_| None),
    }
}
