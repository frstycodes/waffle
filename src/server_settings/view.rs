// The server settings window on the shared settings shell. The profile, Engagement, Boost perks and
// Safety pages edit one draft of the server (the save bar sends only what changed); a role's editor keeps
// its own draft in the same bar. List pages load when first opened and act at once, confirming deletes in
// place and offering Undo where Discord can take the change back.
use std::collections::HashSet;

use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, Entity, Focusable, FontWeight, IntoElement, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
    component::{
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
    },
    div, px,
};
use serde_json::Value;

use super::{
    access::{self, Me, Page},
    api::{self, Call, Overview},
    audit,
    lists::Lists,
    registry::SERVER_SETTINGS,
    roles::RolesView,
};
use crate::ui::Icon;
use crate::{
    Waffle,
    channel_settings::Load,
    discord::ChannelKind,
    icons::Glyph,
    palette::{self, Level},
    settings::registry,
    ui::{self, Notice},
};

// How wide a select sits at the end of a settings row.
pub const SELECT_WIDTH: f32 = 220.;

// What GET /guilds/{id} tells the window beyond the draft.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub saved: Overview,
    pub features: Vec<String>,
    pub premium_tier: u8,
    pub boosts: u64,
    pub vanity: Option<String>,
    pub members: u64,
    pub online: u64,
}

impl Info {
    pub fn parse(g: &Value) -> Self {
        Info {
            saved: Overview::parse(g),
            features: g["features"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_owned)).collect(),
            premium_tier: g["premium_tier"].as_u64().unwrap_or(0) as u8,
            boosts: g["premium_subscription_count"].as_u64().unwrap_or(0),
            vanity: g["vanity_url_code"].as_str().map(str::to_owned),
            members: g["approximate_member_count"].as_u64().unwrap_or(0),
            online: g["approximate_presence_count"].as_u64().unwrap_or(0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Select {
    SystemChannel,
    AfkChannel,
    AfkTimeout,
    SafetyChannel,
    HookChannel,
    WidgetChannel,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Save {
    Idle,
    Saving,
    Failed(String),
}

// A change that went out and can be taken back from the page it happened on.
#[derive(Clone, Debug)]
pub struct Undo {
    pub label: String,
    pub call: Call,
    pub page: Page,
}

pub struct ServerSettings {
    // This opening of the window, which every answer is checked against.
    pub session: u64,
    pub guild_id: String,
    pub page: Page,
    pub scroll: ScrollHandle,
    pub info: Load<Info>,
    pub draft: Overview,
    // The icon just picked, to show before it's saved.
    pub icon_picked: Option<crate::crop_dialog::Picked>,
    pub name: Entity<InputState>,
    pub description: Entity<TextareaState>,
    pub search: Entity<InputState>,
    // What the name and description boxes were last filled from.
    pub texts: (String, String),
    pub save: Save,
    pub closing: bool,
    pub refusal: super::leaving::Refusal,
    pub select: Option<Select>,
    pub roles: RolesView,
    pub lists: Lists,
    pub undo: Option<Undo>,
    // Pages whose lists were asked for, so each loads once.
    pub loaded: HashSet<Page>,
    pub widget: Load<(bool, Option<String>)>,
    pub asking_delete: bool,
    pub delete_name: Entity<InputState>,
}

impl Waffle {
    pub(crate) fn server_me(&self, guild_id: &str) -> Option<(String, bool, u64, i64)> {
        let me = self.me.as_ref()?;
        let guild = self.guilds.iter().find(|g| g.id == guild_id)?;
        Some((me.id.clone(), guild.owner_id.as_deref() == Some(me.id.as_str()), guild.permissions(&me.id), guild.top_position(&me.id)))
    }

    // What this member may do here, with the server's features.
    pub(crate) fn with_access<R>(&self, guild_id: &str, then: impl FnOnce(&Me) -> R) -> Option<R> {
        let (id, owner, permissions, top_position) = self.server_me(guild_id)?;
        let features = self.guilds.iter().find(|g| g.id == guild_id).map(|g| g.features.clone()).unwrap_or_default();
        Some(then(&Me { id: &id, owner, permissions, top_position, features: &features }))
    }

    pub(crate) fn can_open_server_settings(&self, guild_id: &str) -> bool {
        self.with_access(guild_id, |me| me.any_page()).unwrap_or(false)
    }

    pub(crate) fn open_server_settings(&mut self, guild_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.with_access(&guild_id, |me| me.nav().first().and_then(|(_, pages)| pages.first().copied())).flatten() else { return };
        let mut input = |placeholder: &'static str, cx: &mut Context<Self>| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(global-notify, detached-task): the server settings window is built by the root render over the columns, so every column's draw reads it; the subscription ends when the input entity it watches is dropped with the settings state
            state
        };
        let name = input("Server name", cx);
        let search = input("Search", cx);
        let delete_name = input("Server name", cx);
        let description = cx.new(|cx| TextareaState::new(window, cx).placeholder("How did your server get started? Why should people join?"));
        cx.subscribe(&description, |_, _, _: &InputEvent, cx| cx.notify()).detach(); // lint-allow(global-notify, detached-task): the server settings window is built by the root render over the columns, so every column's draw reads it; the subscription ends when the input entity it watches is dropped with the settings state
        let roles = RolesView::new(window, cx);
        let lists = Lists::new(window, cx);
        self.server_settings = Some(ServerSettings {
            session: super::session::next_id(),
            guild_id: guild_id.clone(),
            page,
            scroll: ScrollHandle::new(),
            info: Load::Loading,
            draft: Overview::default(),
            name,
            description,
            search,
            texts: Default::default(),
            save: Save::Idle,
            icon_picked: None,
            closing: false,
            refusal: Default::default(),
            select: None,
            roles,
            lists,
            undo: None,
            loaded: HashSet::new(),
            widget: Load::Loading,
            asking_delete: false,
            delete_name,
        });
        self.menu = None;
        self.load_server_info(cx);
        self.open_server_page(page, cx);
        self.load_template_state(cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn load_server_info(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.server_settings else { return };
        let guild_id = view.guild_id.clone();
        self.settings_call(api::guild(&guild_id.clone()), move |this, result, cx| match result {
            Ok(body) => this.guild_answered(&guild_id, &body, cx),
            Err(error) => _ = this.server_settings.as_mut().map(|v| v.info = Load::Failed(error)),
        }, cx);
    }

    // Runs a call off the UI thread and hands its result back, Discord's error text untouched.
    pub(crate) fn server_call(&mut self, call: Call, then: impl FnOnce(&mut Waffle, Result<Value, String>, &mut Context<Waffle>) + 'static, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = match client {
                Some(client) => call.send(&client).await,
                None => Err("Not connected to Discord.".into()),
            };
            this.update(cx, |this, cx| {
                then(this, result, cx);
                cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): holds a WeakEntity and ends when its work finishes or the update fails
    }

    pub(crate) fn open_server_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        (view.page, view.select, view.asking_delete) = (page, None, false);
        view.scroll.set_offset(gpui_kit::Point::default());
        let guild_id = view.guild_id.clone();
        if view.loaded.insert(page) {
            self.load_server_page(page, cx);
        }
        if page == Page::Applications {
            self.join.requests.waiting.remove(&guild_id);
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(crate) fn close_server_settings(&mut self, force: bool, cx: &mut Context<Self>) {
        if !force && self.ask_unsaved_rule(|this, _, cx| this.close_server_settings(false, cx), cx) {
            return;
        }
        if !force && self.server_dirty(cx) {
            if let Some(view) = &mut self.server_settings {
                view.closing = true;
            }
            return self.refuse_server_leave(cx);
        }
        self.server_settings = None;
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(super) fn current_overview(&self, cx: &App) -> Option<(Overview, Overview)> {
        let view = self.server_settings.as_ref()?;
        let Load::Ready(info) = &view.info else { return None };
        let description = view.description.read(cx).value().to_string();
        let draft = Overview { name: view.name.read(cx).value().to_string(), description: (!description.trim().is_empty()).then_some(description), ..view.draft.clone() };
        Some((info.saved.clone(), draft))
    }

    pub(crate) fn server_dirty(&self, cx: &App) -> bool {
        let overview = self.current_overview(cx).is_some_and(|(saved, draft)| !api::overview_patch(&saved, &draft).is_empty());
        overview || self.role_dirty(cx) || self.template_edited(cx).is_some()
    }

    pub(crate) fn edit_server_draft(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Overview)) {
        if let Some(view) = &mut self.server_settings {
            change(&mut view.draft);
            view.select = None;
            if view.save != Save::Saving {
                view.save = Save::Idle;
            }
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    pub(crate) fn render_server_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.follow_server_texts(window, cx);
        let view = self.server_settings.as_ref()?;
        let (page, scroll, guild_id) = (view.page, view.scroll.clone(), view.guild_id.clone());
        let community = self.with_access(&guild_id, |me| me.feature("COMMUNITY")).unwrap_or(false);
        let sections: Vec<AnyElement> = match &view.info {
            Load::Failed(error) => {
                let retry = ui::Button::retry("ss-server-retry").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(view) = &mut this.server_settings {
                        view.info = Load::Loading;
                    }
                    this.load_server_info(cx);
                }));
                vec![ui::Alert::with_actions(Notice::Danger, Glyph::WarningCircle, "Couldn't load this server", error.clone(), ui::row().justify_end().child(retry), cx).into_any_element()]
            },
            _ => self.server_page(page, window, cx),
        };
        let undo = self.undo_bar(page, cx);
        let body = ui::settings_page("server-settings-scroll", &scroll).child(ui::settings_column(ui::col().gap_8().child(ui::settings_title(page.label(community), cx)).children(undo).children(sections)));
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(palette::surface(Level::Page, cx))
            .child(body)
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&scroll))
            .children(self.server_save_bar(cx))
            .children(self.member_bulk_bar(cx))
            .children(self.rule_bar(cx))
            .children(self.role_member_picker(window, cx))
            .child(ui::settings_close("server-settings-close", cx.listener(|this, _, _, cx| this.close_server_settings(false, cx)), cx));
        let nav = self.server_settings_nav(&guild_id, cx).into_any_element();
        Some(self.settings_frame("server-settings", nav, main, cx).into_any_element())
    }

    fn server_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if matches!(self.server_settings.as_ref().map(|v| &v.info), Some(Load::Loading)) && matches!(page, Page::Profile | Page::Engagement | Page::BoostPerks | Page::Safety | Page::Community | Page::Delete) {
            return vec![loading_rows()];
        }
        match page {
            Page::Profile => {
                let mut out = Vec::new();
                if let Some(Load::Ready(profile)) = self.server_settings.as_ref().map(|v| &v.lists.profile) {
                    out.extend(self.ss_profile_card(profile, cx));
                }
                out.extend(self.ss_profile_page(cx));
                out.extend(self.ss_public_profile(window, cx));
                out
            }
            Page::Tag => vec![link_out("server-tag", "Server tags are set up on Discord", "Choosing a tag's name, badge and colour isn't in Discord's public API yet.", "https://discord.com/app", cx)],
            Page::Engagement => self.ss_engagement_page(window, cx),
            Page::BoostPerks => self.ss_boost_page(window, cx),
            Page::Safety => self.ss_safety_page(window, cx),
            Page::Roles => self.ss_roles_page(window, cx),
            Page::Delete => self.ss_delete_page(cx),
            other => self.list_page(other, window, cx),
        }
    }

    fn server_settings_nav(&self, guild_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.server_settings.as_ref().expect("server settings are open");
        let guild = self.guilds.iter().find(|g| g.id == guild_id);
        let name = guild.map(|g| g.name.clone()).unwrap_or_default();
        let icon: AnyElement = match guild.and_then(|g| g.icon.clone()) {
            Some(url) => ui::Avatar::new(url, 40.).flex_none().into_any_element(),
            None => ui::AvatarFallback::new(&name, 40.).flex_none().into_any_element(),
        };
        let head = ui::row()
            .gap_2p5()
            .px_1p5()
            .pb_3()
            .child(icon)
            .child(ui::col().min_h_0().flex_1().line_height(ui::LINE_DETAIL).child(ui::line(name).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx))).child(ui::line("Server settings").text_size(ui::TEXT_XS).text_color(palette::muted(cx))));
        let search = ui::InputGroup::search("ss-search", &view.search, cx).on_sidebar().into_any_element();
        let query = view.search.read(cx).value().to_string();
        let mut out = vec![head.into_any_element(), div().pb_2().child(search).into_any_element()];
        if !query.trim().is_empty() {
            out.extend(self.server_search_results(&query, cx));
            return ui::settings_sidebar("server-settings-nav", &self.settings_nav_scroll, cx).children(out);
        }
        let community = self.with_access(guild_id, |me| me.feature("COMMUNITY")).unwrap_or(false);
        let nav = self.with_access(guild_id, |me| me.nav()).unwrap_or_default();
        let waiting = self.join.requests.unseen(guild_id);
        let stale = matches!(&view.lists.templates, Load::Ready(t) if t.first().is_some_and(|t| t.dirty));
        for (title, pages) in nav {
            if let Some(title) = title {
                out.push(div().px_2p5().pt_3p5().pb_1().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::muted(cx)).child(title).into_any_element());
            } else if out.len() > 2 {
                out.push(div().px_2p5().py_2().flex_none().child(ui::Separator::new().w_full()).into_any_element());
            }
            for page in pages {
                let item = if page == Page::Delete {
                    ui::DropdownMenuItem::new("ss-nav-Delete", cx).plays(ui::IconPlay::Always).danger(cx).toggled(view.page == page, cx).child(Icon::new(Glyph::Trash).size(ui::ICON_LG)).child(page.label(community))
                } else {
                    ui::settings_nav_item(SharedString::from(format!("ss-nav-{page:?}")), glyph(page), page.label(community), view.page == page, cx).children((page == Page::Applications && waiting > 0).then(|| ui::Badge::count(waiting))).children((page == Page::Template && stale).then(ui::Badge::dot))
                };
                out.push(item.on_click(cx.listener(move |this, _, _, cx| this.switch_server_page(page, cx))).into_any_element());
            }
        }
        ui::settings_sidebar("server-settings-nav", &self.settings_nav_scroll, cx).children(out)
    }

    fn server_search_results(&self, query: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(guild_id) = self.server_settings.as_ref().map(|v| v.guild_id.clone()) else { return Vec::new() };
        let hits: Vec<_> = registry::search(SERVER_SETTINGS, query).into_iter().filter(|s| self.with_access(&guild_id, |me| me.can_open(s.page)).unwrap_or(false)).collect();
        if hits.is_empty() {
            return vec![div().px_2p5().py_2().text_color(palette::muted(cx)).child("No settings match").into_any_element()];
        }
        hits.into_iter()
            .map(|setting| {
                let place = format!("{} \u{203a} {}", registry::Scope::label(setting.page), setting.group);
                ui::DropdownMenuItem::new(SharedString::from(format!("ss-result-{}", setting.id)), cx)
                    .h_auto()
                    .py_1p5()
                    .child(ui::col().min_h_0().flex_1().child(ui::line(setting.title).text_color(palette::strong(cx))).child(ui::line(place).text_size(ui::TEXT_XS).text_color(palette::muted(cx))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(view) = &this.server_settings {
                            view.search.update(cx, |s, cx| s.set_value("", window, cx));
                        }
                        cx.set_global(ui::SettingsHighlight(Some(SharedString::from(setting.row_id()))));
                        this.switch_server_page(setting.page, cx);
                    }))
                    .into_any_element()
            })
            .collect()
    }

    // The profile: icon, banner, name and description.
    fn ss_profile_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.server_settings.as_ref().expect("server settings are open");
        let draft = &view.draft;
        let guild_id = view.guild_id.clone();
        let banner_open = self.with_access(&guild_id, |me| me.feature(access::BANNER.0)).unwrap_or(false);
        let icon_row = image_row("ss-icon", "Server icon", "Square, at least 512 × 512. Shows in the server list and on invites.", draft.icon.is_some(), true, ImageField::Icon, false, cx);
        let banner_row = image_row("ss-banner", "Banner", if banner_open { "16:9, at least 960 × 540. Sits behind the server name above your channels." } else { "Unlocks at boost level 2." }, draft.banner.is_some(), banner_open, ImageField::Banner, true, cx);
        let name_focus = view.name.read(cx).focus_handle(cx);
        let name = ui::Field::new("Server name", cx).child(ui::Input::new("ss-name", Input::new(&view.name).appearance(false), &name_focus));
        let description_focus = view.description.read(cx).focus_handle(cx);
        let count = view.description.read(cx).value().chars().count();
        let description = ui::Field::new("Description", cx)
            .child(ui::Textarea::new("ss-description", Textarea::new(&view.description).appearance(false).px_0().text_size(ui::TEXT_SM), &description_focus).error(count > super::save::DESCRIPTION_MAX))
            .child(ui::FieldDescription::new("Shows on invites and in Server Discovery.", Some(format!("{count} / {}", super::save::DESCRIPTION_MAX).into()), cx));
        vec![
            ui::settings_group("Icon and banner", cx).child(ui::Card::new(cx).child(icon_row).child(banner_row)).into_any_element(),
            ui::settings_group("Name", cx).child(ui::Card::new(cx).p_4().gap_4().child(name).child(description)).into_any_element(),
        ]
    }

    fn ss_engagement_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use api::system_flags::*;
        let view = self.server_settings.as_ref().expect("server settings are open");
        let draft = view.draft.clone();
        let channels = self.text_channels(&view.guild_id, ChannelKind::Text);
        let voice = self.text_channels(&view.guild_id, ChannelKind::Voice);
        let mut none = vec![(String::new(), "No system messages".to_owned())];
        none.extend(channels.iter().cloned());
        let system = ui::Item::setting("ss-system-channel", false, cx).child(ui::settings_text("System messages channel", Some("Where Discord posts joins, boosts and tips"), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(self.ss_select(Select::SystemChannel, &none, draft.system_channel_id.as_deref().unwrap_or_default(), cx)));
        let flag_rows = [(JOIN, "Welcome people when they join", "A random greeting with their name", "ss-flag-join"), (JOIN_STICKER_REPLIES, "Suggest a sticker reply to welcomes", "Members see a wave button under the greeting", "ss-flag-sticker"), (BOOSTS, "Thank people who boost", "A message when someone boosts this server", "ss-flag-boost"), (SETUP_TIPS, "Send setup tips", "Helpful tips for setting up the server", "ss-flag-tips")].map(|(bit, title, detail, id)| {
            // The flags are "suppress" bits: on means the message is sent.
            let on = draft.system_channel_flags & bit == 0;
            ui::settings_switch(id, title, detail, on, true, window, cx).on_click(cx.listener(move |this, _, _, cx| this.edit_server_draft(cx, |d| d.system_channel_flags ^= bit))).into_any_element()
        });
        let mut afk = vec![(String::new(), "No inactive channel".to_owned())];
        afk.extend(voice);
        let timeouts: Vec<(String, String)> = api::AFK_TIMEOUTS.iter().map(|s| (s.to_string(), minutes(*s))).collect();
        let afk_channel = ui::Item::setting("ss-afk-channel", false, cx).child(ui::settings_text("Inactive channel", Some("Where idle members are moved, muted"), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(self.ss_select(Select::AfkChannel, &afk, draft.afk_channel_id.as_deref().unwrap_or_default(), cx)));
        let afk_timeout = ui::Item::setting("ss-afk-timeout", true, cx).child(ui::settings_text("Move after", Some("Counted from their last sound"), cx)).child(div().w(px(SELECT_WIDTH)).flex_none().child(self.ss_select(Select::AfkTimeout, &timeouts, &draft.afk_timeout.to_string(), cx)));
        let mut out = vec![
            ui::settings_group("System messages", cx).child(ui::Card::new(cx).child(system).children(flag_rows)).into_any_element(),
            ui::settings_group("Inactive voice", cx).child(ui::Card::new(cx).child(afk_channel).child(afk_timeout)).into_any_element(),
        ];
        out.splice(1..1, self.ss_default_notifications(cx));
        out.extend(self.ss_activity_feed(window, cx));
        out.push(self.ss_widget_group(&channels, window, cx));
        out
    }

    fn ss_boost_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.server_settings.as_ref().expect("server settings are open");
        let Load::Ready(info) = &view.info else { return Vec::new() };
        let draft = view.draft.clone();
        let next = [2u64, 7, 14].get(info.premium_tier as usize).copied();
        let progress = match next {
            Some(goal) => format!("{} · {} more to level {}", plural(info.boosts, "boost", "boosts"), goal.saturating_sub(info.boosts), info.premium_tier + 1),
            None => format!("{} · the top level", plural(info.boosts, "boost", "boosts")),
        };
        let level = ui::Item::setting("ss-boost-level", false, cx).child(ui::settings_text("Boost level", Some(progress), cx)).child(value_text(if info.premium_tier == 0 { "None".into() } else { format!("Level {}", info.premium_tier) }, cx));
        let bar = ui::settings_switch("ss-progress-bar", "Show the boost progress bar", "Above your channels, so members see how close the next level is", draft.premium_progress_bar_enabled, true, window, cx)
            .on_click(cx.listener(|this, _, _, cx| this.edit_server_draft(cx, |d| d.premium_progress_bar_enabled = !d.premium_progress_bar_enabled)));
        let splash_open = info.features.iter().any(|f| f == access::INVITE_SPLASH.0);
        let splash = image_row("ss-splash", "Invite background", if splash_open { "16:9, shown behind your invite page." } else { "Unlocks at boost level 1." }, draft.splash.is_some(), splash_open, ImageField::Splash, false, cx);
        let vanity_open = info.features.iter().any(|f| f == access::VANITY_URL.0);
        let vanity = ui::Item::setting("ss-vanity", false, cx).child(ui::settings_text(
            match &info.vanity {
                Some(_) if crate::streamer_mode::hides(crate::streamer_mode::Hide::Invites) => crate::streamer_mode::INVITES_HIDDEN.into(),
                Some(code) => format!("discord.gg/{code}"),
                None => "No custom link".into(),
            },
            Some(if vanity_open { "Anyone with the link can join. Change it on Discord; the public API can't set it." } else { "Unlocks at boost level 3." }),
            cx,
        ));
        let vanity = match (&info.vanity, vanity_open) {
            (Some(code), true) => {
                let link = format!("https://discord.gg/{code}");
                vanity.child(ui::Button::new("ss-vanity-copy").variant(ui::ButtonVariant::Secondary).child("Copy link").on_click(cx.listener(move |this, _, _, cx| this.copy_text(link.clone(), cx))))
            }
            _ => vanity,
        };
        vec![
            ui::settings_group("Progress", cx).child(ui::Card::new(cx).child(level).child(bar)).into_any_element(),
            ui::settings_group("Invite background", cx).child(ui::Card::new(cx).child(splash)).into_any_element(),
            ui::settings_group("Custom invite link", cx).child(ui::Card::new(cx).child(vanity)).child(ui::settings_caption("Locked rows say which level opens them.", cx)).into_any_element(),
        ]
    }

    fn ss_delete_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.server_settings.as_ref().expect("server settings are open");
        let name = self.guilds.iter().find(|g| g.id == view.guild_id).map(|g| g.name.clone()).unwrap_or_default();
        let typed = view.delete_name.read(cx).value().to_string();
        let matches = typed.trim() == name.trim() && !name.is_empty();
        let focus = view.delete_name.read(cx).focus_handle(cx);
        let guild_id = view.guild_id.clone();
        // Discord asks an account with 2FA for its code instead of the server's name.
        let coded = self.my_account.mfa_enabled.unwrap_or(false);
        let asked = name.clone();
        let field = ui::Field::new(format!("Type {name} to confirm"), cx).child(ui::Input::new("ss-delete-name", Input::new(&view.delete_name).appearance(false), &focus));
        let delete = ui::Button::new("ss-delete-server").variant(ui::ButtonVariant::Destructive).disabled(!matches && !coded).child("Delete server").on_click(cx.listener(move |this, _, _, cx| {
            let guild_id = guild_id.clone();
            if coded {
                return this.confirm(format!("Delete '{asked}'"), format!("Are you sure you want to delete {asked}? This action cannot be undone."), "Delete Server", move |this, _, cx| this.delete_server(guild_id.clone(), cx), cx);
            }
            this.delete_server(guild_id, cx);
        }));
        vec![
            ui::Alert::new(Notice::Danger, Glyph::Trash, format!("Deleting {name} can't be undone"), "Every channel, message and role goes, for everyone.", cx).into_any_element(),
            ui::Card::new(cx).p_4().gap_4().children((!coded).then_some(field)).child(ui::row().items_stretch().justify_end().child(delete)).into_any_element(),
        ]
    }

    fn delete_server(&mut self, guild_id: String, cx: &mut Context<Self>) {
        self.server_call(api::delete_guild(&guild_id), move |this, result, cx| match result {
            Ok(_) => this.guild_removed(&guild_id, cx),
            Err(error) => this.show_failure(error, cx),
        }, cx);
    }

    // Text or voice channels of the server as (id, "#name") options, in channel order.
    pub(crate) fn text_channels(&self, guild_id: &str, kind: ChannelKind) -> Vec<(String, String)> {
        let Some(guild) = self.guilds.iter().find(|g| g.id == guild_id) else { return Vec::new() };
        guild
            .channels
            .iter()
            .filter(|c| if kind == ChannelKind::Voice { matches!(c.raw_type, 2 | 13) } else { c.kind == ChannelKind::Text && !matches!(c.raw_type, 2 | 13) })
            .map(|c| (c.id.clone(), if kind == ChannelKind::Voice { c.name.clone() } else { format!("#{}", c.name) }))
            .collect()
    }

    pub(crate) fn ss_select(&self, select: Select, options: &[(String, String)], chosen: &str, cx: &mut Context<Self>) -> AnyElement {
        let open = self.server_settings.as_ref().and_then(|v| v.select) == Some(select);
        let value = options.iter().find(|(id, _)| id == chosen).map(|(_, n)| n.clone()).or_else(|| options.first().map(|(_, n)| n.clone())).unwrap_or_default();
        let trigger = ui::Select::new(SharedString::from(format!("ss-select-{select:?}")), None, value, open, cx).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(v) = &mut this.server_settings {
                v.select = if v.select == Some(select) { None } else { Some(select) };
            }
            cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        }));
        let list = open.then(|| {
            let (this, close) = (cx.entity(), cx.entity());
            let dismiss = move |_: &mut Window, cx: &mut App| {
                close.update(cx, |this, cx| {
                    if let Some(v) = &mut this.server_settings {
                        v.select = None;
                    }
                    cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
                })
            };
            ui::Select::options(SharedString::from(format!("ss-options-{select:?}")), options, chosen, 40., move |id, _, cx| this.update(cx, |this, cx| this.ss_pick(select, &id, cx)), dismiss, cx)
        });
        div().relative().w_full().child(trigger).children(list).into_any_element()
    }

    fn ss_pick(&mut self, select: Select, id: &str, cx: &mut Context<Self>) {
        let some = (!id.is_empty()).then(|| id.to_owned());
        match select {
            Select::SystemChannel => self.edit_server_draft(cx, |d| d.system_channel_id = some),
            Select::AfkChannel => self.edit_server_draft(cx, |d| d.afk_channel_id = some),
            Select::AfkTimeout => self.edit_server_draft(cx, |d| d.afk_timeout = id.parse().unwrap_or(300)),
            Select::SafetyChannel => self.edit_server_draft(cx, |d| d.safety_alerts_channel_id = some),
            Select::HookChannel => self.pick_hook_channel(id, cx),
            Select::WidgetChannel => {
                let enabled = matches!(self.server_settings.as_ref().map(|v| &v.widget), Some(Load::Ready((true, _))));
                if let Some(view) = &mut self.server_settings {
                    view.select = None;
                }
                self.set_widget(enabled, some, cx);
            }
        }
    }

    // Pick an image and crop it, then hold it in the draft as a data URI until the save goes out.
    fn pick_image(&mut self, field: ImageField, cx: &mut Context<Self>) {
        let session = self.settings_session();
        let (mask, output) = field.shape();
        self.pick_cropped(mask, output, move |this, cut, cx| {
            if this.settings_session() == session {
                if let Some(view) = this.server_settings.as_mut().filter(|_| field == ImageField::Icon) {
                    view.icon_picked = Some(cut.picked());
                }
                this.edit_server_draft(cx, |d| *field.slot(d) = Some(cut.data));
            }
        }, cx);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageField {
    Icon,
    Banner,
    Splash,
}

impl ImageField {
    // The crop's shape and the most pixels it is sent at.
    fn shape(self) -> (ui::CropMask, (u32, u32)) {
        match self {
            ImageField::Icon => (ui::CropMask::Ratio(1.), (1024, 1024)),
            ImageField::Banner => (ui::CropMask::Ratio(16. / 9.), (2400, 1350)),
            ImageField::Splash => (ui::CropMask::Ratio(16. / 9.), (1920, 1080)),
        }
    }

    fn slot(self, draft: &mut Overview) -> &mut Option<String> {
        match self {
            ImageField::Icon => &mut draft.icon,
            ImageField::Banner => &mut draft.banner,
            ImageField::Splash => &mut draft.splash,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn image_row(id: &'static str, title: &'static str, detail: &'static str, has: bool, open: bool, field: ImageField, line: bool, cx: &mut Context<Waffle>) -> gpui_kit::Stateful<Div> {
    let upload = ui::Button::new(SharedString::from(format!("{id}-upload"))).variant(ui::ButtonVariant::Secondary).disabled(!open).child(Icon::new(Glyph::Upload).size(ui::ICON_MD)).child(if has { "Change" } else { "Upload" }).on_click(cx.listener(move |this, _, _, cx| this.pick_image(field, cx)));
    let remove = has.then(|| ui::Button::new(SharedString::from(format!("{id}-remove"))).variant(ui::ButtonVariant::Ghost).child("Remove").on_click(cx.listener(move |this, _, _, cx| this.edit_server_draft(cx, |d| *field.slot(d) = None))));
    ui::Item::setting(id, line, cx).child(ui::settings_text(title, Some(detail), cx)).child(ui::row().items_stretch().gap_2().flex_none().child(upload).children(remove))
}

fn mime(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        _ => "image/jpeg",
    }
}

pub(crate) fn mime_of(path: &std::path::Path) -> &'static str {
    mime(path)
}

pub fn glyph(page: Page) -> Glyph {
    match page {
        Page::Profile => Glyph::Info,
        Page::Tag => Glyph::Tag,
        Page::Engagement => Glyph::ChatRound,
        Page::BoostPerks => Glyph::Stream,
        Page::Emoji => Glyph::Emoji,
        Page::Stickers => Glyph::Image,
        Page::Soundboard => Glyph::Soundboard,
        Page::Members => Glyph::Users,
        Page::Applications => Glyph::Clock,
        Page::Roles => Glyph::Id,
        Page::Invites => Glyph::Link,
        Page::Access => Glyph::DoorOpen,
        Page::Integrations => Glyph::AppWindow,
        Page::Safety => Glyph::Shield,
        Page::AuditLog => Glyph::Note,
        Page::Bans => Glyph::Gavel,
        Page::AutoMod => Glyph::Prohibit,
        Page::Community => Glyph::GroupPlus,
        Page::Welcome => Glyph::BookOpen,
        Page::Onboarding => Glyph::HandWaving,
        Page::Insights => Glyph::Activities,
        Page::Template => Glyph::Copy,
        Page::Delete => Glyph::Trash,
    }
}


pub fn value_text(text: String, cx: &App) -> Div {
    div().flex_none().whitespace_nowrap().font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx)).child(text)
}

// A settings list loading: skeleton rows shaped like the ones on their way.
pub fn loading_rows() -> AnyElement {
    ui::Skeleton::rows("ss-loading", 4, true).into_any_element()
}

pub use super::session::failed;

// A row that sends the member to Discord for what a user client can't do through the API.
pub fn link_out(id: &'static str, title: &'static str, detail: &'static str, url: impl Into<String>, cx: &mut Context<Waffle>) -> AnyElement {
    let url = url.into();
    let open = ui::Button::new(SharedString::from(format!("{id}-open"))).variant(ui::ButtonVariant::Secondary).child("Open Discord").child(Icon::new(Glyph::Open).size(ui::ICON_SM)).on_click(move |_, _, cx| cx.open_url(&url));
    ui::Card::new(cx).child(ui::Item::setting(id, false, cx).child(ui::settings_text(title, Some(detail), cx)).child(open)).into_any_element()
}

pub fn plural(n: u64, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

fn minutes(seconds: u32) -> String {
    match seconds {
        3600 => "1 hour".into(),
        s => plural(u64::from(s / 60), "minute", "minutes"),
    }
}

// A snowflake's creation time, in the reader's local time.
pub fn snowflake_time(id: &str) -> String {
    chrono::DateTime::from_timestamp_millis(snowflake_ms(id)).map(|t| t.with_timezone(&chrono::Local).format(&format!("%-d %b %Y at {}", crate::chat::time_format(false))).to_string()).unwrap_or_default()
}

// When a snowflake was made, in epoch milliseconds.
pub fn snowflake_ms(id: &str) -> i64 {
    ((id.parse::<u64>().unwrap_or(0) >> 22) + 1_420_070_400_000) as i64
}

pub fn sentence_spans(segs: &[audit::Seg], cx: &App) -> Div {
    let (strong, text) = (palette::strong(cx), palette::text(cx));
    ui::row().items_stretch().flex_wrap().children(segs.iter().map(|s| match s {
        audit::Seg::Name(n) => div().font_weight(FontWeight::MEDIUM).text_color(strong).child(n.clone()),
        audit::Seg::Text(t) => div().text_color(text).whitespace_nowrap().child(t.clone()),
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn info_reads_guild() {
        let info = Info::parse(&json!({ "name": "Night Shift", "features": ["BANNER", "COMMUNITY"], "premium_tier": 2, "premium_subscription_count": 9, "approximate_member_count": 120, "vanity_url_code": null }));
        assert_eq!((info.saved.name.as_str(), info.premium_tier, info.boosts), ("Night Shift", 2, 9));
        assert_eq!(info.features, vec!["BANNER", "COMMUNITY"]);
    }

    #[test]
    fn labels() {
        assert_eq!(minutes(300), "5 minutes");
        assert_eq!(minutes(60), "1 minute");
        assert_eq!(minutes(3600), "1 hour");
        // 2015-01-01T00:00:00Z plus zero: Discord's epoch.
        assert!(snowflake_time("0").contains("2015") || snowflake_time("0").contains("2014"));
    }
}
