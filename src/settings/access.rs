// Devices and Authorized Apps: what is signed in to the account and which apps it authorised, each with the
// way to take that access away. Both lists come from Discord when the page opens.
use chrono::{DateTime, Utc};
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div};
use serde_json::json;

use super::{Page, Section};
use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{AuthSession, AuthorizedApp, Method, parse_auth_sessions, parse_authorized_apps},
    icons::Glyph,
    palette, ui,
};

// What a page's list is doing: a refresh keeps showing the list it had.
#[derive(Default)]
pub(super) enum Fetched<T> {
    #[default]
    Loading,
    Failed(String),
    Ready(T),
}

#[derive(Default)]
pub(super) struct Access {
    sessions: Fetched<Vec<AuthSession>>,
    apps: Fetched<Vec<AuthorizedApp>>,
}

const DEVICES_INTRO: &str = "Here are all the devices that are currently logged in with your Discord account. You can log out of each one individually or all other devices. If you see an entry you don't recognize, log out of that device and change your Discord account password immediately.";
const APPS_INTRO: &str = "Enhance your Discord experience by authorizing and integrating third-party services";
// More scopes than this read as a count, since a bot can hold dozens.
const SCOPES_LISTED: usize = 3;

impl Waffle {
    // The page opening is what asks Discord: the lists are never kept between visits.
    pub(super) fn load_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        match page {
            Page::Devices => self.fetch_list(client, "/auth/sessions", |a| &mut a.sessions, parse_auth_sessions, cx),
            Page::AuthorizedApps => self.fetch_list(client, "/oauth2/tokens", |a| &mut a.apps, parse_authorized_apps, cx),
            // The entrance sound's choices are the soundboard's: servers' sounds come once asked for.
            Page::VoiceVideo => self.fetch_soundboard(cx),
            _ => {}
        }
    }

    fn fetch_list<T: 'static>(&mut self, client: crate::discord::Client, path: &'static str, slot: fn(&mut Access) -> &mut Fetched<Vec<T>>, parse: fn(&serde_json::Value) -> Vec<T>, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.settings
            && !matches!(slot(&mut view.access), Fetched::Ready(_))
        {
            *slot(&mut view.access) = Fetched::Loading;
        }
        cx.spawn(async move |this, cx| {
            let reply = client.call(Method::GET, path.to_owned(), None).await;
            this.update(cx, |this, cx| {
                if let Some(view) = &mut this.settings {
                    *slot(&mut view.access) = reply.map(|body| Fetched::Ready(parse(&body))).unwrap_or_else(Fetched::Failed);
                }
                cx.notify(); // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one fetch: ends when the request returns, or when Waffle is dropped (update fails)
    }

    pub(super) fn devices_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(view) = &self.settings else { return Vec::new() };
        let body = match &view.access.sessions {
            Fetched::Loading => loading("devices", cx),
            Fetched::Failed(error) => failed("devices", "your devices", error, Page::Devices, cx),
            Fetched::Ready(sessions) => self.sessions_list(sessions, cx),
        };
        vec![Section::keyed("Devices", ui::col().gap_4().child(ui::settings_caption(DEVICES_INTRO, cx)).child(body))]
    }

    fn sessions_list(&self, sessions: &[AuthSession], cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let (current, mut others): (Vec<&AuthSession>, Vec<&AuthSession>) = sessions.iter().partition(|s| s.id_hash == self.auth_session_hash);
        // lint-allow(render-work): a person's signed-in devices, a few dozen at most
        others.sort_by_key(|s| std::cmp::Reverse(s.last_used));
        let now = Utc::now();
        let mut out = ui::col().gap_4();
        if let Some(session) = current.first() {
            let card = ui::Card::new(cx).child(session_row(session, true, now, cx));
            out = out.child(ui::settings_group("Current Device", cx).child(card));
        }
        if !others.is_empty() {
            let mut card = ui::Card::new(cx);
            for (i, session) in others.iter().enumerate() {
                card = card.child(session_row(session, i > 0, now, cx).child(self.log_out_button(session, cx)));
            }
            out = out.child(ui::settings_group("Other Devices", cx).child(card));
            out = out.child(self.log_out_all(&others, cx));
        }
        out.into_any_element()
    }

    fn log_out_button(&self, session: &AuthSession, cx: &mut Context<Self>) -> ui::Button {
        let hash = session.id_hash.clone();
        ui::Button::new(SharedString::from(format!("log-out-{hash}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Log out").on_click(cx.listener(move |this, _, _, cx| this.log_out_sessions(vec![hash.clone()], cx)))
    }

    // The same call as one device's, with every other hash in it.
    fn log_out_all(&self, others: &[&AuthSession], cx: &mut Context<Self>) -> gpui_kit::Div {
        let hashes: Vec<String> = others.iter().map(|s| s.id_hash.clone()).collect();
        let button = ui::Button::new("log-out-all").variant(ui::ButtonVariant::Destructive).size(ui::ButtonSize::Sm).child("Log Out All Known Devices").on_click(cx.listener(move |this, _, _, cx| this.log_out_sessions(hashes.clone(), cx)));
        ui::Card::new(cx).child(ui::Item::setting("log-out-all-row", false, cx).child(ui::settings_text("Log out of all known devices", Some("You'll have to log back in on all logged out devices."), cx)).child(button))
    }

    fn log_out_sessions(&mut self, hashes: Vec<String>, cx: &mut Context<Self>) {
        let gone = hashes.clone();
        self.rest(
            Method::POST,
            "/auth/sessions/logout".to_owned(),
            Some(json!({ "session_id_hashes": hashes })),
            move |this, _| {
                if let Some(Fetched::Ready(list)) = this.settings.as_mut().map(|v| &mut v.access.sessions) {
                    list.retain(|s| !gone.contains(&s.id_hash));
                }
            },
            cx,
        );
    }

    pub(super) fn authorized_apps_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(view) = &self.settings else { return Vec::new() };
        let is_empty = matches!(&view.access.apps, Fetched::Ready(apps) if apps.is_empty());
        let body = match &view.access.apps {
            Fetched::Loading => loading("apps", cx),
            Fetched::Failed(error) => failed("apps", "your authorized apps", error, Page::AuthorizedApps, cx),
            Fetched::Ready(_) if is_empty => ui::Empty::new("authorized-apps-empty", crate::illustration::Illustration::InboxEmpty, "No Authorized Apps", APPS_INTRO, cx).into_any_element(),
            Fetched::Ready(apps) => self.apps_list(apps, cx),
        };
        vec![Section::keyed("Authorized Apps", ui::col().gap_4().children((!is_empty).then(|| ui::settings_caption(APPS_INTRO, cx))).child(body))]
    }

    fn apps_list(&self, apps: &[AuthorizedApp], cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut newest: Vec<&AuthorizedApp> = apps.iter().collect();
        // lint-allow(render-work): a person's authorized apps, a few dozen at most
        newest.sort_by_key(|a| std::cmp::Reverse(a.token_id.parse::<u64>().unwrap_or(0)));
        let mut card = ui::Card::new(cx);
        for (i, app) in newest.into_iter().enumerate() {
            let (token, name) = (app.token_id.clone(), app.name.clone());
            let deauthorize = ui::Button::new(SharedString::from(format!("deauthorize-{token}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Deauthorize").on_click(cx.listener(move |this, _, _, cx| this.ask_deauthorize(token.clone(), name.clone(), cx)));
            let icon = app.icon.as_deref().map(|hash| crate::discord::app_icon_url(&app.app_id, hash));
            let row = ui::Item::setting(SharedString::from(format!("app-{}", app.token_id)), i > 0, cx)
                .child(div().flex_none().child(ui::app_tile(icon.as_deref(), &app.name, &app.app_id, ui::AVATAR_LG, cx)))
                .child(ui::settings_text(app.name.clone(), Some(app_detail(app)), cx))
                .child(deauthorize);
            card = card.child(row);
        }
        card.into_any_element()
    }

    fn ask_deauthorize(&mut self, token_id: String, name: String, cx: &mut Context<Self>) {
        let body = format!("This action will remove the link between your Discord account and {name}");
        self.confirm("Deauthorize Application", body, "Deauthorize", move |this, _, cx| {
            let gone = token_id.clone();
            this.rest(
                Method::DELETE,
                format!("/oauth2/tokens/{token_id}"),
                None,
                move |this, _| {
                    if let Some(Fetched::Ready(list)) = this.settings.as_mut().map(|v| &mut v.access.apps) {
                        list.retain(|a| a.token_id != gone);
                    }
                },
                cx,
            );
        }, cx);
    }
}

fn loading(id: &'static str, _cx: &mut Context<Waffle>) -> gpui_kit::AnyElement {
    ui::Skeleton::rows(id, 3, true).into_any_element()
}

fn failed(id: &'static str, what: &str, error: &str, page: Page, cx: &mut Context<Waffle>) -> gpui_kit::AnyElement {
    let retry = ui::Button::new(SharedString::from(format!("{id}-retry"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Try again").on_click(cx.listener(move |this, _, _, cx| this.load_page(page, cx)));
    ui::Card::new(cx).child(ui::Item::setting(SharedString::from(format!("{id}-failed")), false, cx).child(ui::settings_text(format!("Couldn't load {what}"), Some(error.to_owned()), cx)).child(retry)).into_any_element()
}

// An OS and the app on it, then where and when: the current device is "now", so it names no time.
fn session_row(session: &AuthSession, line: bool, now: DateTime<Utc>, cx: &mut Context<Waffle>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let os = session.os.as_deref().unwrap_or("Unknown");
    let glyph = if matches!(os.to_lowercase().as_str(), "ios" | "android") { Glyph::DeviceMobile } else { Glyph::Screen };
    let title = match &session.platform {
        Some(platform) => format!("{os} · {platform}"),
        None => os.to_owned(),
    };
    let when = session.last_used.filter(|_| !session.id_hash.is_empty()).map(|at| last_active(now, at));
    let detail: Vec<String> = session.location.iter().cloned().chain(when).collect();
    let lead = div().flex_none().text_color(palette::muted(cx)).child(Icon::new(glyph).size(ui::ICON_LG));
    ui::Item::setting(SharedString::from(format!("session-{}", session.id_hash)), line, cx).child(lead).child(ui::settings_text(title, (!detail.is_empty()).then(|| detail.join(" · ")), cx))
}

fn app_detail(app: &AuthorizedApp) -> String {
    let labels: Vec<&str> = app.scopes.iter().map(|s| scope_label(s)).collect();
    let permissions = match labels.len() {
        0 => None,
        n if n > SCOPES_LISTED => Some(format!("{n} permissions enabled")),
        _ => Some(labels.join(" · ")),
    };
    let date = app.authorized_at().map(|at| format!("Authorized on {}", at.format("%b %-d, %Y")));
    permissions.into_iter().chain(date).collect::<Vec<_>>().join(" · ")
}

// Discord's wording for the OAuth scopes apps ask for; one it hasn't a line for shows as its own name.
fn scope_label(scope: &str) -> &str {
    match scope {
        "identify" => "Access your username, avatar, and banner",
        "identify.premium" => "Access your Nitro status",
        "openid" => "Access your profile information",
        "email" => "Access your email address",
        "bot" => "Add a bot to a server",
        "connections" => "Access your third-party connections",
        "messages.read" => "Read all messages",
        "guilds" => "Know what servers you're in",
        "guilds.join" => "Join servers for you",
        "guilds.members.read" => "Read your member info (nickname, avatar, roles, etc...) for servers you belong to",
        "guilds.channels.read" => "Read the channel list for servers you belong to and some channel info (name, type, sort order, etc...)",
        "gdm.join" => "Join group DMs for you",
        "rpc" => "Interface with your Discord client",
        "rpc.notifications.read" => "Listen to notifications over your Discord client",
        "rpc.voice.read" => "Read your voice settings and listen for voice events",
        "rpc.voice.write" => "Alter your voice settings and use soundboard",
        "rpc.video.read" => "Read your video state",
        "rpc.video.write" => "Alter your video settings and start video",
        "rpc.screenshare.read" => "Read your screenshare state",
        "rpc.screenshare.write" => "Alter your screenshare settings and start screenshare",
        "rpc.activities.write" => "Set your current activity",
        "applications.commands" => "Create commands",
        "applications.commands.update" => "Update commands",
        "applications.builds.upload" => "Upload and manage builds",
        "applications.builds.read" => "Read build information",
        "applications.entitlements" => "Manage entitlements",
        "activities.read" => "Access your Active Now activities",
        "activities.write" => "Update your current activity",
        "activities.invites.write" => "Send activity invites",
        "relationships.read" => "See your friends, pending friend requests, and blocked users",
        "voice" => "Connect to voice on your behalf and see others who are in any voice channel or call",
        "dm_channels.read" => "See information about the DMs and GDMs you are in",
        "role_connections.write" => "Update your connection and metadata for this application",
        "presences.read" => "See who is online",
        "presences.write" => "Set your online status and current activity",
        other => other,
    }
}

// Moment's "from now", which Discord shows: under an hour is its own line, then hours, days, months, years.
fn last_active(now: DateTime<Utc>, at: DateTime<Utc>) -> String {
    let hours = (now - at).num_hours().max(0);
    let ago = |n: i64, unit: &str| if n == 1 { format!("a {unit} ago") } else { format!("{n} {unit}s ago") };
    match hours {
        0 => "less than an hour ago".to_owned(),
        1..22 => if hours == 1 { "an hour ago".to_owned() } else { format!("{hours} hours ago") },
        22..624 => ago(((hours + 12) / 24).max(1), "day"),
        624..8000 => ago(hours / 730, "month"),
        _ => ago(hours / 8766, "year"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64) -> (DateTime<Utc>, DateTime<Utc>) {
        let now = Utc::now();
        (now, now - chrono::Duration::hours(hours))
    }

    #[test]
    fn last_active_steps_up_by_unit() {
        let said = |hours| {
            let (now, then) = at(hours);
            last_active(now, then)
        };
        assert_eq!(said(0), "less than an hour ago");
        assert_eq!(said(5), "5 hours ago");
        assert_eq!(said(30), "a day ago");
        assert_eq!(said(72), "3 days ago");
        assert_eq!(said(24 * 40), "a month ago");
        assert_eq!(said(24 * 800), "2 years ago");
    }

    #[test]
    fn many_permissions_read_as_a_count() {
        let app = |scopes: &[&str]| AuthorizedApp { token_id: "1".into(), app_id: "2".into(), name: "A".into(), icon: None, description: None, terms_url: None, privacy_url: None, scopes: scopes.iter().map(|s| s.to_string()).collect() };
        assert!(app_detail(&app(&["identify", "email"])).starts_with("Access your username, avatar, and banner · Access your email address"));
        assert!(app_detail(&app(&["identify", "email", "guilds", "bot"])).starts_with("4 permissions enabled"));
        assert!(app_detail(&app(&["made.up"])).starts_with("made.up"));
    }
}
