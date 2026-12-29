// Links to places in Discord besides a message, channel or invite: who opens where, and what happens when you can't.
use gpui_kit::{Context, Window};
use serde_json::Value;

use super::DiscordLink;
use crate::{
    Waffle,
    discord::{self, Channel, Method, User},
    joining::GuildPage,
    settings::Page,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerPage {
    Guide,
    ChannelsRoles,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    // `/channels/@me`.
    Friends,
    // `/channels/{id}`, on one of its own pages when the link names one.
    Server { guild: String, page: Option<ServerPage> },
    User(String),
    Settings(Page),
}

// What another app opens, asked about first. Anything else that isn't the web (`file:`, `smb:`) runs or mounts what it
// names, so it's dropped.
const APP_SCHEMES: [&str; 5] = ["spotify", "steam", "mailto", "tel", "sms"];

// A link's path past the host, on Discord's site. `discord.new` and the rest have their own hosts.
pub(super) fn parse(host: &str, parts: &[&str], query: &str) -> Option<DiscordLink> {
    let app = super::is_app_host(host);
    let id = |s: &str| super::snowflake(s).then(|| s.to_owned());
    let place = |place: Place| Some(DiscordLink::Place(place));
    match parts {
        [code] if host == "discord.new" => template(code),
        _ if !app => None,
        ["template", code] => template(code),
        ["events", guild, event] | ["events", guild, event, _] => Some(DiscordLink::Event { guild: id(guild)?, event: id(event)? }),
        ["users", user] => place(Place::User(id(user)?)),
        ["channels", "@me"] => place(Place::Friends),
        ["channels", guild] => place(Place::Server { guild: id(guild)?, page: None }),
        ["channels", guild, page] => {
            let page = match *page {
                "@home" => ServerPage::Guide,
                "customize-community" | "channel-browser" => ServerPage::ChannelsRoles,
                _ => return None,
            };
            place(Place::Server { guild: id(guild)?, page: Some(page) })
        }
        ["settings"] => place(Place::Settings(Page::Account)),
        ["settings", page, ..] => place(Place::Settings(settings_page(page))),
        ["application-directory", app, ..] | ["discovery", "applications", app, ..] | ["activities", app] => Some(DiscordLink::App(id(app)?)),
        ["oauth2", "authorize"] => param(query, "client_id").and_then(|v| id(&v)).map(DiscordLink::App),
        _ => None,
    }
}

pub(super) fn param(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value.to_owned()))
}

fn template(code: &str) -> Option<DiscordLink> {
    super::is_code(code).then(|| DiscordLink::Template(code.to_owned()))
}

// Discord's settings paths. One with no page here opens the account's.
fn settings_page(name: &str) -> Page {
    match name {
        "profile" | "profile-customization" | "user-profile" => Page::Profiles,
        "privacy-and-safety" | "content-and-social" | "data-and-privacy" => Page::ContentSocial,
        "connections" => Page::Connections,
        "authorized-apps" => Page::AuthorizedApps,
        "sessions" | "devices" => Page::Devices,
        "appearance" => Page::Appearance,
        "accessibility" => Page::Accessibility,
        "voice" | "voice-and-video" => Page::VoiceVideo,
        "text" | "text-and-images" | "chat" => Page::Chat,
        "notifications" => Page::Notifications,
        "keybinds" => Page::Keybinds,
        "advanced" => Page::Advanced,
        "activity-privacy" => Page::ActivityPrivacy,
        "overlay" | "game-overlay" => Page::GameOverlay,
        "clips" => Page::Clips,
        _ => Page::Account,
    }
}

// How a link that isn't to Discord is treated.
#[derive(Debug, PartialEq)]
pub(super) enum Outside {
    // A site, by the domain the confirm trusts.
    Site(String),
    // Another app's own address (`spotify:track:…`), by its scheme.
    App(String),
    Malformed,
    Refused,
}

pub(super) fn outside(url: &str) -> Outside {
    let url = url.trim_start();
    let scheme = url.split(':').next().unwrap_or_default().to_ascii_lowercase();
    if super::is_web(url) || matches!(scheme.as_str(), "http" | "https") {
        return super::web_host(url).filter(|_| super::is_web(url)).map_or(Outside::Malformed, Outside::Site);
    }
    match APP_SCHEMES.contains(&scheme.as_str()) && url.len() > scheme.len() {
        true => Outside::App(scheme),
        false => Outside::Refused,
    }
}

impl Waffle {
    pub(super) fn open_place(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        match place {
            Place::Friends => {
                self.open_guild(None, window, cx);
                self.open_home(cx);
            }
            Place::Server { guild, page } => {
                if !self.guilds.iter().any(|g| g.id == guild) {
                    return self.no_access(cx);
                }
                self.open_guild(Some(guild), window, cx);
                match page {
                    Some(ServerPage::Guide) => self.open_guild_page(GuildPage::Guide, cx),
                    Some(ServerPage::ChannelsRoles) => self.open_guild_page(GuildPage::ChannelsRoles, cx),
                    None => {}
                }
            }
            Place::User(id) => self.open_linked_user(id, window, cx),
            Place::Settings(page) => self.open_settings(page, window, cx),
        }
    }

    fn open_linked_user(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position();
        if let Some(user) = self.known_users(cx).into_iter().find(|u| u.id == id) {
            return self.open_profile(user, at, cx);
        }
        self.fetch_link(format!("/users/{id}"), move |this, found, _, cx| match found.as_ref().map(discord::parse_user) {
            Some(user) if user.id == id => this.open_profile(User { ..user }, at, cx),
            _ => this.notice("You don't have access to this link.", "This link is to a user you don't have access to.", "Okay", cx),
        }, window, cx);
    }

    pub(super) fn no_access(&mut self, cx: &mut Context<Self>) {
        self.notice("You don't have access to this link.", "This link is to a server or channel you don't have access to.", "Okay", cx);
    }

    // Asks Discord for what a link names when it isn't loaded here, then goes on with it (None: it refused).
    fn fetch_link(&mut self, path: String, then: impl FnOnce(&mut Waffle, Option<Value>, &mut Window, &mut Context<Waffle>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let found = client.call(Method::GET, path, None).await.ok();
            this.update_in(cx, |this, window, cx| then(this, found, window, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): one fetch: ends when the request returns, or when Waffle is dropped
    }

    // A channel nothing here holds: an archived or unjoined thread, or a DM that was closed.
    pub(crate) fn open_unloaded(&mut self, channel_id: String, message_id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.fetch_link(format!("/channels/{channel_id}"), move |this, found, window, cx| {
            let Some((channel, guild_id)) = found.as_ref().and_then(linked_channel).filter(|(_, g)| g.as_ref().is_none_or(|g| this.guilds.iter().any(|x| &x.id == g))) else { return this.no_access(cx) };
            if let Some(guild) = guild_id.as_ref().and_then(|g| this.guilds.iter_mut().find(|x| &x.id == g)).filter(|_| channel.thread.is_some())
                && !guild.threads.iter().any(|t| t.id == channel.id)
            {
                guild.threads.push(channel.clone());
            }
            if this.guild_id != guild_id {
                this.open_guild(guild_id, window, cx);
            }
            this.open_channel(channel, window, cx);
            if let Some(message_id) = message_id {
                this.jump_to(message_id, cx);
            }
        }, window, cx);
    }

    pub(crate) fn open_event_link(&mut self, guild: String, event: String, cx: &mut Context<Self>) {
        if !self.guilds.iter().any(|g| g.id == guild) {
            return self.no_access(cx);
        }
        self.open_events(guild.clone(), cx);
        self.open_event_details(guild, event, cx);
    }

    pub(super) fn open_app_link(&mut self, app_id: &str, cx: &mut Context<Self>) {
        self.open_add_app(crate::add_app::Request::app(app_id), cx);
    }
}

// The channel in a reply and its server; None for one that isn't a place to read (a category).
fn linked_channel(found: &Value) -> Option<(Channel, Option<String>)> {
    match found["guild_id"].as_str() {
        Some(guild) => Some((discord::parse_thread(found, guild).filter(|c| !matches!(c.kind, discord::ChannelKind::Category | discord::ChannelKind::Other))?, Some(guild.to_owned()))),
        None => Some((discord::parse_dm(found, &Value::Null)?, None)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::link_preview::parse;

    #[test]
    fn places_in_discord_open_here() {
        let server = |page| Some(DiscordLink::Place(Place::Server { guild: "1".into(), page }));
        for (url, link) in [
            ("https://discord.com/channels/@me", Some(DiscordLink::Place(Place::Friends))),
            ("https://discord.com/channels/1", server(None)),
            ("https://canary.discord.com/channels/1/@home", server(Some(ServerPage::Guide))),
            ("https://discord.com/channels/1/customize-community", server(Some(ServerPage::ChannelsRoles))),
            ("https://discord.com/channels/1/channel-browser", server(Some(ServerPage::ChannelsRoles))),
            ("https://discord.com/users/42", Some(DiscordLink::Place(Place::User("42".into())))),
            ("https://discord.com/settings/voice", Some(DiscordLink::Place(Place::Settings(Page::VoiceVideo)))),
            ("https://discord.com/events/1/2", Some(DiscordLink::Event { guild: "1".into(), event: "2".into() })),
            ("https://discord.com/events/1/2/3", Some(DiscordLink::Event { guild: "1".into(), event: "2".into() })),
            ("https://discord.new/abcDEF", Some(DiscordLink::Template("abcDEF".into()))),
            ("https://discord.com/template/abcDEF", Some(DiscordLink::Template("abcDEF".into()))),
            ("https://discord.com/application-directory/7", Some(DiscordLink::App("7".into()))),
            ("https://discord.com/discovery/applications/7", Some(DiscordLink::App("7".into()))),
            ("https://discord.com/oauth2/authorize?scope=bot&client_id=7", Some(DiscordLink::App("7".into()))),
            ("https://discord.com/activities/7", Some(DiscordLink::App("7".into()))),
            ("https://discord.com/oauth2/authorize?scope=bot", None),
            ("https://discord.com/users/me", None),
            ("https://discord.com/nitro", None),
            ("https://notdiscord.com/users/42", None),
        ] {
            assert_eq!(parse(url), link, "{url}");
        }
    }

    #[test]
    fn leaving_asks_by_domain_and_refuses_what_runs_things() {
        assert_eq!(outside("https://Example.com/a"), Outside::Site("example.com".into()));
        assert_eq!(outside("https://exa mple.com"), Outside::Malformed);
        assert_eq!(outside("https:///"), Outside::Malformed);
        assert_eq!(outside("spotify:track:1"), Outside::App("spotify".into()));
        for url in ["file:///Applications/Utilities/Terminal.app", "smb://host/share", "javascript:alert(1)", "steam", ""] {
            assert_eq!(outside(url), Outside::Refused, "{url}");
        }
    }

    #[test]
    fn a_fetched_thread_opens_and_a_category_does_not() {
        let (thread, guild) = linked_channel(&json!({ "id": "9", "type": 11, "name": "old", "parent_id": "2", "guild_id": "1", "thread_metadata": { "archived": true } })).unwrap();
        assert_eq!((thread.id.as_str(), guild.as_deref()), ("9", Some("1")));
        assert!(linked_channel(&json!({ "id": "9", "type": 4, "name": "cat", "guild_id": "1" })).is_none());
    }
}
