// The list pages: expressions, members (`members` draws its table) and prune, invites, apps and webhooks, AutoMod, the audit log,
// bans, community and onboarding, and the template. Each loads when first opened and acts at once:
// what can't be taken back asks in place first, and what can offers Undo.
use std::collections::HashSet;

use gpui_kit::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        input::{InputEvent, InputState},
    },
    div,
};
use serde_json::Value;

mod assets;
mod audit_page;
mod automod_page;
mod ban_card;
mod bans;
mod community;
mod invites;
mod prune;
mod template;

pub use invites::{Invite, parse_invite};
pub use template::{Template, parse_template};

use super::{
    access::Page,
    api::{self, AuditQuery, AutomodAction},
    audit::{self, Directory},
    members::Members,
    perms,
    view::{failed, link_out, loading_rows, plural},
};
use crate::{
    Waffle,
    channel_settings::Load,
    discord::{avatar_url, perm},
    icons::Glyph,
    ui::{self},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expression {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    pub by_id: Option<String>,
    pub by: Option<String>,
    pub by_avatar: Option<String>,
    pub animated: bool,
    // A sticker's alt text and related emoji as Discord keeps it.
    pub description: String,
    pub tag: String,
    // A sound's emoji and how loud it plays, 0 to 1.
    pub emoji: Option<crate::discord::Emoji>,
    pub volume: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    // A ban's reason.
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hook {
    pub id: String,
    pub name: String,
    pub channel_id: String,
    pub by: Option<String>,
    pub avatar: Option<String>,
    pub url: Option<String>,
    // The app that made it.
    pub app_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub trigger_type: u8,
    pub words: Vec<String>,
    pub content: super::automod_words::Content,
    pub actions: Vec<AutomodAction>, // lint-allow(unbounded-growth): parsed whole from one rule, at most one per action type
    pub exempt_roles: Vec<String>,
    pub exempt_channels: Vec<String>,
}

#[derive(Default)]
pub struct AuditView {
    // lint-allow(unbounded-growth): pages of 50 loaded on demand while the window is open, dropped when it closes
    pub entries: Vec<audit::Entry>,
    pub names: Directory,
    pub query: AuditQuery,
    pub next: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub open: HashSet<String>,
}

impl AuditView {
    // Asks for the page after what is shown, or again for the one that failed.
    fn more(&mut self) {
        if let Some(next) = self.next.take() {
            self.query.before = Some(next);
        }
        (self.loading, self.error) = (true, None);
    }
}

pub struct Lists {
    pub emojis: Load<Vec<Expression>>,
    pub stickers: Load<Vec<Expression>>,
    pub sounds: Load<Vec<Expression>>,
    pub names: assets::Names,
    pub members: Members,
    pub invites: Load<Vec<Invite>>,
    pub profile: Load<super::public_profile::PublicProfile>,
    pub profile_games: super::profile_games::ProfileGames,
    pub integrations: Load<Vec<super::integration::Integration>>,
    pub webhooks: Load<Vec<Hook>>,
    pub rules: Load<Vec<Rule>>,
    pub hook_edit: Option<super::webhooks::HookEdit>,
    pub rule_edit: Option<super::automod_rule::RuleEdit>,
    pub welcome: Load<super::welcome::Welcome>,
    // The key of the open `ss_picker`.
    pub picker: Option<&'static str>,
    pub words: Entity<InputState>,
    pub finder: super::finder::Finder,
    pub audit: AuditView,
    pub applications: super::applications::Queue,
    pub bans: Load<Vec<Person>>,
    pub ban_search: Entity<InputState>,
    pub ban_hits: bans::Hits,
    pub ban_pages: bans::Pages,
    pub onboarding: Load<Value>,
    pub templates: Load<Vec<Template>>,
    pub template_name: Entity<InputState>,
    pub template_description: Entity<InputState>,
    // The template whose words the two boxes were last filled with.
    pub template_shown: Option<Template>,
    // The row asking "are you sure" in place: its id.
    pub asking: Option<String>,
}

impl Lists {
    pub fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let members = Members::new(window, cx);
        let finder = super::finder::Finder::new(window, cx);
        let mut input = |placeholder: &'static str| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(detached-task): the subscription ends when the input entity it watches is dropped with the settings state
            state
        };
        let lists = Lists {
            emojis: Load::Loading,
            stickers: Load::Loading,
            sounds: Load::Loading,
            names: Default::default(),
            members,
            invites: Load::Loading,
            profile: Load::Loading,
            profile_games: Default::default(),
            integrations: Load::Loading,
            webhooks: Load::Loading,
            rules: Load::Loading,
            hook_edit: None,
            rule_edit: None,
            welcome: Load::Loading,
            picker: None,
            words: input("Words to block, separated by commas"),
            finder,
            audit: AuditView { loading: true, ..Default::default() },
            applications: Default::default(),
            bans: Load::Loading,
            ban_search: input("Search Bans by User Id or Username"),
            ban_hits: Default::default(),
            ban_pages: Default::default(),
            onboarding: Load::Loading,
            templates: Load::Loading,
            template_name: input("Who is this server for? A school club, an art crew"),
            template_description: input("What will people do in this server?"),
            template_shown: None,
            asking: None,
        };
        bans::watch(&lists.ban_search, cx);
        lists
    }

    // Puts what `page` lists back to loading, for asking again.
    pub fn reset(&mut self, page: Page) {
        match page {
            Page::Emoji => self.emojis = Load::Loading,
            Page::Stickers => self.stickers = Load::Loading,
            Page::Soundboard => self.sounds = Load::Loading,
            Page::Members => self.members.rows = Load::Loading,
            Page::Invites => self.invites = Load::Loading,
            Page::Integrations => (self.integrations, self.webhooks) = (Load::Loading, Load::Loading),
            Page::AutoMod => self.rules = Load::Loading,
            Page::Bans => self.bans = Load::Loading,
            Page::Applications => self.applications.reset(),
            Page::Welcome => self.welcome = Load::Loading,
            Page::Onboarding => self.onboarding = Load::Loading,
            Page::Template => self.templates = Load::Loading,
            Page::Profile => self.profile = Load::Loading,
            Page::Tag | Page::Engagement | Page::BoostPerks | Page::Roles | Page::Access | Page::Safety | Page::AuditLog | Page::Community | Page::Insights | Page::Delete => {}
        }
    }
}

fn name_of(user: &Value) -> Option<String> {
    user["global_name"].as_str().or(user["username"].as_str()).map(str::to_owned)
}

pub fn parse_emoji(v: &Value) -> Option<Expression> {
    let id = v["id"].as_str()?.to_owned();
    let ext = if v["animated"].as_bool().unwrap_or(false) { "gif" } else { "png" };
    Some(Expression { url: Some(format!("https://cdn.discordapp.com/emojis/{id}.{ext}?size=48")), name: v["name"].as_str().unwrap_or_default().to_owned(), by_id: v["user"]["id"].as_str().map(str::to_owned), by: name_of(&v["user"]), by_avatar: face_of(&v["user"]), animated: ext == "gif", id, ..Default::default() })
}

fn face_of(user: &Value) -> Option<String> {
    Some(crate::discord::avatar_url(user["id"].as_str()?, user["avatar"].as_str()))
}

pub fn parse_sticker(v: &Value) -> Option<Expression> {
    let id = v["id"].as_str()?.to_owned();
    let url = match v["format_type"].as_u64() {
        Some(3) => format!("https://discord.com/stickers/{id}.json"),
        _ => format!("https://media.discordapp.net/stickers/{id}.png?size=80"),
    };
    Some(Expression { url: Some(url), name: v["name"].as_str().unwrap_or_default().to_owned(), by_id: v["user"]["id"].as_str().map(str::to_owned), by: name_of(&v["user"]), by_avatar: face_of(&v["user"]), description: v["description"].as_str().unwrap_or_default().to_owned(), tag: v["tags"].as_str().unwrap_or_default().to_owned(), id, ..Default::default() })
}

pub fn parse_sound(v: &Value) -> Option<Expression> {
    let sound = crate::discord::SoundboardSound::parse(v)?;
    Some(Expression { id: sound.id, name: sound.name, by_id: v["user"]["id"].as_str().map(str::to_owned), by: name_of(&v["user"]), by_avatar: face_of(&v["user"]), emoji: sound.emoji, volume: sound.volume, ..Default::default() })
}

impl Lists {
    // Someone was banned or unbanned while the window is open.
    pub(crate) fn ban_changed(&mut self, user: crate::discord::User, added: bool) {
        let Load::Ready(bans) = &mut self.bans else { return };
        if !added {
            bans.retain(|b| b.id != user.id);
            self.ban_hits.found.retain(|b| b.id != user.id);
        } else if !bans.iter().any(|b| b.id == user.id) {
            bans.insert(0, Person { id: user.id, name: user.name, avatar: Some(user.avatar), note: None });
        }
    }
}

pub fn parse_ban(v: &Value) -> Option<Person> {
    let user = &v["user"];
    let id = user["id"].as_str()?.to_owned();
    Some(Person { name: name_of(user).unwrap_or_else(|| id.clone()), avatar: user["avatar"].as_str().map(|h| avatar_url(&id, Some(h))), note: v["reason"].as_str().map(str::to_owned), id })
}

pub fn parse_hook(v: &Value) -> Option<Hook> {
    if crate::announcements::is_follower_webhook(v) {
        return None;
    }
    let id = v["id"].as_str()?.to_owned();
    Some(Hook {
        url: v["token"].as_str().map(|token| format!("https://discord.com/api/webhooks/{id}/{token}")),
        name: v["name"].as_str().unwrap_or("Webhook").to_owned(),
        channel_id: v["channel_id"].as_str().unwrap_or_default().to_owned(),
        by: name_of(&v["user"]),
        app_id: v["application_id"].as_str().map(str::to_owned),
        avatar: v["avatar"].as_str().map(|_| crate::discord::avatar_url(&id, v["avatar"].as_str())),
        id,
    })
}

pub fn parse_rule(v: &Value) -> Option<Rule> {
    Some(Rule {
        id: v["id"].as_str()?.to_owned(),
        name: v["name"].as_str().unwrap_or_default().to_owned(),
        enabled: v["enabled"].as_bool().unwrap_or(false),
        trigger_type: v["trigger_type"].as_u64().unwrap_or(0) as u8,
        words: v["trigger_metadata"]["keyword_filter"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_owned)).collect(),
        content: super::automod_words::Content::parse(&v["trigger_metadata"]),
        actions: v["actions"].as_array().into_iter().flatten().filter_map(AutomodAction::parse).collect(),
        exempt_roles: ids(&v["exempt_roles"]),
        exempt_channels: ids(&v["exempt_channels"]),
    })
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_owned)).collect()
}

fn list<T>(result: Result<Value, String>, parse: fn(&Value) -> Option<T>) -> Load<Vec<T>> {
    match result {
        Ok(v) => Load::Ready(v.as_array().into_iter().flatten().filter_map(parse).collect()),
        Err(e) => Load::Failed(e),
    }
}

impl Waffle {
    pub(super) fn lists(&mut self) -> Option<&mut Lists> {
        self.server_settings.as_mut().map(|v| &mut v.lists)
    }

    // Asks Discord for what `page` lists, once per opening (Undo and refreshes reload it).
    pub(crate) fn load_server_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return };
        let g = guild_id.as_str();
        match page {
            Page::Profile => self.load_public_profile(g, cx),
            Page::Engagement => self.settings_call(api::widget(g), |this, result, _| {
                if let Some(view) = &mut this.server_settings {
                    view.widget = match result {
                        Ok(w) => Load::Ready((w["enabled"].as_bool().unwrap_or(false), w["channel_id"].as_str().map(str::to_owned))),
                        Err(e) => Load::Failed(e),
                    };
                }
            }, cx),
            Page::Roles => self.load_roles(cx),
            Page::Members => self.load_members(cx),
            Page::Applications => self.load_applications(true, cx),
            Page::Emoji => self.settings_call(api::emojis(g), |this, r, _| _ = this.lists().map(|l| l.emojis = list(r, parse_emoji)), cx),
            Page::Stickers => self.settings_call(api::stickers(g), |this, r, _| _ = this.lists().map(|l| l.stickers = list(r, parse_sticker)), cx),
            Page::Soundboard => self.settings_call(api::sounds(g), |this, r, _| {
                // Discord wraps this list: { items: [...] }.
                let r = r.map(|v| v.get("items").cloned().unwrap_or(v));
                _ = this.lists().map(|l| l.sounds = list(r, parse_sound));
            }, cx),
            Page::Invites => self.settings_call(api::invites(g), |this, r, _| _ = this.lists().map(|l| l.invites = list(r, parse_invite)), cx),
            Page::Integrations => {
                self.settings_call(api::integrations(g), |this, r, _| _ = this.lists().map(|l| l.integrations = list(r, super::integration::Integration::parse)), cx);
                let guild = guild_id.clone();
                self.settings_call(api::webhooks(g), move |this, r, cx| {
                    this.store_followed_channels(guild, &r);
                    _ = this.lists().map(|l| l.webhooks = list(r, parse_hook));
                    this.fill_app_hooks(cx);
                }, cx);
            }
            Page::Welcome => self.load_welcome(cx),
            Page::AutoMod => self.settings_call(api::automod_rules(g), |this, r, _| _ = this.lists().map(|l| l.rules = list(r, parse_rule)), cx),
            Page::AuditLog => {
                if let Some(l) = self.lists() {
                    l.audit = AuditView { query: std::mem::take(&mut l.audit.query), loading: true, ..Default::default() };
                }
                self.load_audit(cx);
            }
            Page::Bans => self.load_bans(cx),
            Page::Onboarding => self.settings_call(api::onboarding(g), |this, r, _| _ = this.lists().map(|l| l.onboarding = match r { Ok(v) => Load::Ready(v), Err(e) => Load::Failed(e) }), cx),
            Page::Template => self.settings_call(api::templates(g), |this, r, _| _ = this.lists().map(|l| l.templates = list(r, parse_template)), cx),
            _ => {}
        }
    }

    // Appends the next page of the log (or the first, after a filter change). An answer to filters since
    // changed is dropped, and a refused page can be asked for again.
    pub(super) fn load_audit(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.server_settings else { return };
        let asked = view.lists.audit.query.clone();
        let call = api::audit_log(&view.guild_id, &asked);
        let guild = self.guilds.iter().find(|g| g.id == view.guild_id).cloned();
        self.settings_call(call, move |this, result, _| {
            let Some(l) = this.lists().filter(|l| l.audit.query == asked) else { return };
            l.audit.loading = false;
            match result {
                Ok(body) => {
                    let mut page = audit::parse(&body);
                    if let Some(guild) = &guild {
                        page.names.roles.extend(guild.roles.iter().map(|r| (r.id.clone(), r.name.clone())));
                        page.names.channels.extend(guild.channels.iter().map(|c| (c.id.clone(), c.name.clone())));
                    }
                    l.audit.next = audit::next_before(&page);
                    l.audit.entries.extend(page.entries);
                    merge(&mut l.audit.names, page.names);
                    l.audit.error = None;
                }
                Err(e) => l.audit.error = Some(e),
            }
        }, cx);
    }

    pub(super) fn load_more_audit(&mut self, cx: &mut Context<Self>) {
        if let Some(l) = self.lists() {
            l.audit.more();
        }
        self.load_audit(cx);
    }

    pub(super) fn ask(&mut self, id: impl Into<String>, cx: &mut Context<Self>) {
        let id = id.into();
        if let Some(l) = self.lists() {
            l.asking = if l.asking.as_deref() == Some(id.as_str()) { None } else { Some(id) };
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn asking(&self, id: &str) -> bool {
        self.server_settings.as_ref().and_then(|v| v.lists.asking.as_deref()) == Some(id)
    }

    // Runs a change that can't be taken back, then drops the row and reloads the page from Discord.
    pub(super) fn act_and_reload(&mut self, call: api::Call, page: Page, cx: &mut Context<Self>) {
        self.settings_call(call, move |this, result, cx| {
            if let Some(l) = this.lists() {
                l.asking = None;
            }
            match result {
                Ok(_) => this.reload_server_page(page, cx),
                Err(error) => this.show_toast(error, cx),
            }
        }, cx);
    }

    pub(crate) fn list_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match page {
            Page::Emoji | Page::Stickers | Page::Soundboard => self.ss_expressions_page(page, window, cx),
            Page::Members => self.ss_members_page(cx),
            Page::Invites => self.ss_invites_page(window, cx),
            Page::Access => vec![link_out("access", "Rules screening is set up on Discord", "Server rules members agree to before chatting, and age restriction, use routes outside Discord's public API.", "https://discord.com/app", cx)],
            Page::Integrations => self.ss_integrations_page(cx),
            Page::AuditLog => self.ss_audit_page(cx),
            Page::Bans => self.ss_bans_page(cx),
            Page::Applications => self.ss_applications_page(cx),
            Page::AutoMod => self.ss_automod_page(window, cx),
            Page::Community => self.ss_community_page(window, cx),
            Page::Welcome => self.ss_welcome_page(cx),
            Page::Onboarding => self.ss_onboarding_page(cx),
            Page::Insights => {
                let guild_id = self.server_settings.as_ref().map(|v| v.guild_id.clone()).unwrap_or_default();
                vec![link_out("insights", "Server insights open on Discord", "Discord doesn't let user apps read a server's analytics.", api::insights_url(&guild_id), cx)]
            }
            Page::Template => self.ss_template_page(window, cx),
            _ => Vec::new(),
        }
    }

    // Delete, then in place: Keep / Delete <name>.
    pub(super) fn ss_delete_control(&self, ask_id: &str, label: &str, call: api::Call, page: Page, cx: &mut Context<Self>) -> AnyElement {
        let ask = ask_id.to_owned();
        if !self.asking(ask_id) {
            return ui::Button::new(SharedString::from(format!("ss-{ask_id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text(format!("Delete {label}")).on_click(cx.listener(move |this, _, _, cx| this.ask(ask.clone(), cx))).into_any_element();
        }
        let keep = ui::Button::new(SharedString::from(format!("ss-keep-{ask_id}"))).variant(ui::ButtonVariant::Secondary).child("Keep").on_click(cx.listener(move |this, _, _, cx| this.ask(ask.clone(), cx)));
        let call = std::cell::Cell::new(Some(call));
        let yes = ui::Button::new(SharedString::from(format!("ss-yes-{ask_id}"))).variant(ui::ButtonVariant::Destructive).child("Delete").on_click(cx.listener(move |this, _, _, cx| {
            if let Some(call) = call.take() {
                this.act_and_reload(call, page, cx);
            }
        }));
        ui::row().items_stretch().gap_1p5().flex_none().child(keep).child(yes).into_any_element()
    }

    // The members table (`members`), then Prune for those who may kick.
    fn ss_members_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return Vec::new() };
        let mut out = vec![self.members_group(cx)];
        if self.with_access(&guild_id, |me| me.can_prune()).unwrap_or(false) {
            out.push(self.ss_prune_row(guild_id, cx));
        }
        out
    }

    fn ss_prune_row(&self, guild_id: String, cx: &mut Context<Self>) -> AnyElement {
        let open = ui::Button::new("ss-prune-open").variant(ui::ButtonVariant::Secondary).child("Prune Members").on_click(cx.listener(move |this, _, _, cx| drop(this.open_prune(guild_id.clone(), cx))));
        let row = ui::Item::setting("ss-prune", false, cx).child(ui::settings_text("Prune inactive members", Some("Removes members without a role who haven't been online. They can rejoin with an invite."), cx)).child(div().flex_none().child(open));
        ui::Card::new(cx).child(row).into_any_element()
    }

    fn ss_integrations_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let (manage_guild, manage_hooks) = self.with_access(&guild_id, |me| (me.has(perms::MANAGE_GUILD), me.has(perm::MANAGE_WEBHOOKS))).unwrap_or_default();
        let mut out = Vec::new();
        if manage_guild {
            let apps: Vec<AnyElement> = match &view.lists.integrations {
                Load::Loading => vec![loading_rows()],
                Load::Failed(e) => vec![failed("Couldn't load apps", e, cx)],
                Load::Ready(apps) => apps
                    .iter()
                    .enumerate()
                    .map(|(i, app)| {
                        let opened = app.clone();
                        let row = ui::Item::setting(SharedString::from(format!("ss-app-{}", app.id)), i > 0, cx).child(app.mark(cx)).child(ui::settings_text(app.name.clone(), app.added_line(), cx));
                        ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.open_integration(opened.clone(), cx))).into_any_element()
                    })
                    .collect(),
            };
            out.push(ui::settings_group("Bots and apps", cx).child(ui::Card::new(cx).id("ss-integrations").children(apps)).into_any_element());
        }
        if manage_hooks {
            out.push(self.followed_channels_group(&guild_id, None, cx));
            out.push(self.ss_webhooks_group(&guild_id, cx));
        }
        out.push(link_out("app-directory", "App directory", "Find and add apps on Discord.", format!("https://discord.com/application-directory?guild_id={guild_id}"), cx));
        out
    }

    fn ss_onboarding_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let onboarding = match &view.lists.onboarding {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(e) => return vec![failed("Couldn't load onboarding", e, cx)],
            Load::Ready(v) => v.clone(),
        };
        let enabled = onboarding["enabled"].as_bool().unwrap_or(false);
        let prompts = onboarding["prompts"].as_array().map_or(0, Vec::len) as u64;
        let defaults = onboarding["default_channel_ids"].as_array().map_or(0, Vec::len) as u64;
        let guild_id = view.guild_id.clone();
        let preview = self.with_access(&guild_id, |me| me.has(crate::server_settings::perms::ADMINISTRATOR)).unwrap_or(false).then(|| {
            let button = ui::Button::new("ss-onboarding-preview").variant(ui::ButtonVariant::Secondary).child("Preview").on_click(cx.listener(move |this, _, _, cx| this.start_view_as(&guild_id, Vec::new(), cx)));
            ui::Item::setting("ss-onboarding-view", true, cx).child(ui::settings_text("Preview as a New Member", Some("See the channels someone finds before they pick any roles."), cx)).child(button)
        });
        vec![
            ui::Card::new(cx)
                .child(ui::Item::setting("onboarding", false, cx).child(ui::settings_text("Onboarding", Some(if enabled { "On: new members answer questions before they arrive" } else { "Off" }), cx)))
                .child(ui::Item::setting("ss-onboarding-prompts", true, cx).child(ui::settings_text("Questions", Some(plural(prompts, "question", "questions")), cx)))
                .child(ui::Item::setting("ss-onboarding-defaults", true, cx).child(ui::settings_text("Default channels", Some(plural(defaults, "channel", "channels")), cx)))
                .children(preview)
                .into_any_element(),
            link_out("onboarding-edit", "Edit questions and channels on Discord", "Onboarding's question builder isn't in Waffle yet.", "https://discord.com/app", cx),
        ]
    }

}

fn merge(into: &mut Directory, from: Directory) {
    into.users.extend(from.users);
    into.faces.extend(from.faces);
    into.roles.extend(from.roles);
    into.channels.extend(from.channels);
    into.webhooks.extend(from.webhooks);
    into.integrations.extend(from.integrations);
    into.rules.extend(from.rules);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_lists() {
        let e = parse_emoji(&json!({ "id": "5", "name": "wave", "animated": true, "user": { "id": "u", "username": "mika" } })).unwrap();
        assert_eq!((e.url.as_deref(), e.by.as_deref()), (Some("https://cdn.discordapp.com/emojis/5.gif?size=48"), Some("mika")));
        let b = parse_ban(&json!({ "reason": null, "user": { "id": "9", "username": "spam_bot" } })).unwrap();
        assert_eq!((b.name.as_str(), b.note), ("spam_bot", None));
        let r = parse_rule(&json!({ "id": "1", "name": "Words", "enabled": true, "trigger_type": 1, "trigger_metadata": { "keyword_filter": ["a", "b"] } })).unwrap();
        assert_eq!(r.words, vec!["a", "b"]);
        let h = parse_hook(&json!({ "id": "7", "token": "t", "channel_id": "c" })).unwrap();
        assert_eq!(h.url.as_deref(), Some("https://discord.com/api/webhooks/7/t"));
    }
}
