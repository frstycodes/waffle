// Devices: what is signed in to the account, with the way to log it out. Also what every page whose list comes
// from Discord shares: asking as the page opens, and showing it load or fail.
use chrono::{DateTime, Utc};
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div};
use serde_json::json;

use super::{Page, Section};
use crate::ui::Icon;
use crate::{
    Waffle,
    discord::{AccountList, AuthSession, AuthorizedApp, Method, parse_auth_sessions, parse_authorized_apps},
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
    pub(super) apps: Fetched<Vec<AuthorizedApp>>,
    pub(super) connections: Fetched<Vec<super::connections::Linked>>,
    // Each kind of email or data use, and whether it's on.
    pub(super) emails: Fetched<Vec<(String, bool)>>,
    pub(super) consents: Fetched<Vec<(String, bool)>>,
    // One standing, once it's here.
    pub(super) standing: Fetched<Vec<super::standing::Standing>>,
}

const DEVICES_INTRO: &str = "Here are all the devices that are currently logged in with your Discord account. You can log out of each one individually or all other devices. If you see an entry you don't recognize, log out of that device and change your Discord account password immediately.";

impl Waffle {
    // The page opening is what asks Discord: the lists are never kept between visits.
    pub(super) fn load_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == Page::Advanced {
            self.load_crash_logs(cx);
        }
        if page == Page::Clips {
            self.load_clips(cx);
        }
        // The first look at the devices is what a later login is new against.
        if page == Page::Devices && !self.prefs.extras.known_sessions.contains_key(self.my_id()) {
            self.sessions_changed(cx);
        }
        let Some(client) = self.client.clone() else { return };
        match page {
            Page::Devices => self.fetch_list(client, "/auth/sessions", |a| &mut a.sessions, parse_auth_sessions, cx),
            Page::AuthorizedApps => self.fetch_list(client, "/oauth2/tokens", |a| &mut a.apps, parse_authorized_apps, cx),
            Page::Connections => self.fetch_list(client, "/users/@me/connections", |a| &mut a.connections, super::connections::parse_linked, cx),
            Page::Account => self.fetch_list(client, "/safety-hub/@me", |a| &mut a.standing, super::standing::parse_standing, cx),
            Page::Notifications => self.fetch_list(client, "/users/@me/email-settings", |a| &mut a.emails, super::emails::parse_emails, cx),
            Page::ContentSocial => self.fetch_list(client, "/users/@me/consent", |a| &mut a.consents, super::privacy::parse_consents, cx),
            // The entrance sound's choices are the soundboard's: servers' sounds come once asked for.
            Page::VoiceVideo => self.fetch_soundboard(cx),
            Page::CloudStorage => self.refresh_cloud(cx),
            _ => {}
        }
    }

    // Discord says only that a list changed: the page showing it asks again.
    pub(crate) fn account_list_changed(&mut self, list: AccountList, cx: &mut Context<Self>) {
        if matches!(list, AccountList::Devices) {
            self.sessions_changed(cx);
        }
        let page = match list {
            AccountList::Devices => Page::Devices,
            AccountList::Apps => Page::AuthorizedApps,
            AccountList::Connections => {
                let mine = format!("{}-", self.my_id());
                self.profiles.changed(|key| key.starts_with(&mine));
                self.recheck_linked_roles(cx);
                Page::Connections
            }
        };
        if self.settings.as_ref().is_some_and(|s| s.page == page) {
            self.load_page(page, cx);
        }
    }

    // What Discord would answer, for the scenes: an account with something on every list.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_account_lists(&mut self) {
        let Some(view) = &mut self.settings else { return };
        let day = |days: i64| (Utc::now() + chrono::Duration::days(days)).to_rfc3339();
        let link = |kind: &str, name: &str, revoked: bool| json!({ "type": kind, "id": name, "name": name, "revoked": revoked, "visibility": 1, "metadata_visibility": 0, "show_activity": true, "metadata": match kind {
            "steam" => json!({ "created_at": day(-900), "game_count": 312 }),
            "bluesky" => json!({}),
            _ => json!({ "created_at": day(-900) }),
        } });
        let app = |id: u64, name: &str, scopes: serde_json::Value| json!({ "id": id.to_string(), "scopes": scopes, "disclosures": [1, 2], "application": { "id": id.to_string(), "name": name, "flags": 1u64 << 27, "bot": { "id": id.to_string(), "username": name, "bot": true }, "description": "Keeps the kettle on.", "terms_of_service_url": "https://example.com/terms", "privacy_policy_url": "https://example.com/privacy" } });
        let standing = json!({ "account_standing": { "state": 200 }, "classifications": [{ "id": "1", "description": "Spam", "max_expiration_time": day(40) }, { "id": "2", "description": "Harassment", "max_expiration_time": day(-200) }] });
        view.access = Access {
            connections: Fetched::Ready(super::connections::parse_linked(&json!([link("spotify", "kiwi", false), link("steam", "a very long account name that has to be cut before the button", false), link("bluesky", "kiwi.bsky.social", false), link("github", "kiwi-dev", true)]))),
            standing: Fetched::Ready(super::standing::parse_standing(&standing)),
            emails: Fetched::Ready(super::emails::parse_emails(&json!({ "categories": { "communication": true, "social": true, "tips": false } }))),
            consents: Fetched::Ready(super::privacy::parse_consents(&json!({ "usage_statistics": { "consented": true }, "personalization": { "consented": false } }))),
            apps: Fetched::Ready(parse_authorized_apps(&json!([app(1_400_000_000_000_000_001, "Night Bot", json!(["identify", "email", "guilds", "bot"])), app(1_300_000_000_000_000_002, "Kettle", json!(["identify", "sdk.social_layer"]))]))),
            ..Default::default()
        };
        view.open_apps.insert("1400000000000000001".to_owned());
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
            // Without knowing which one is this computer, none is "other" and logging out all would take it too.
            if current.is_empty() {
                return out.child(ui::settings_group("Devices", cx).child(card)).into_any_element();
            }
            out = out.child(ui::settings_group(format!("Other Devices \u{b7} {}", others.len()), cx).child(card));
            out = out.child(self.log_out_all(&others, cx));
        }
        out.child(ui::settings_caption("Some older devices may not be shown here. To log them out, please change your password.", cx)).into_any_element()
    }

    fn log_out_button(&self, session: &AuthSession, cx: &mut Context<Self>) -> ui::Button {
        let hash = session.id_hash.clone();
        ui::Button::new(SharedString::from(format!("log-out-{hash}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Log out").on_click(cx.listener(move |this, _, _, cx| this.log_out_sessions(vec![hash.clone()], cx)))
    }

    // The same call as one device's, with every other hash in it.
    fn log_out_all(&self, others: &[&AuthSession], cx: &mut Context<Self>) -> gpui_kit::Div {
        let hashes: Vec<String> = others.iter().map(|s| s.id_hash.clone()).collect();
        let button = ui::Button::new("log-out-all").variant(ui::ButtonVariant::Destructive).size(ui::ButtonSize::Sm).child("Log Out All Known Devices").on_click(cx.listener(move |this, _, _, cx| {
            let hashes = hashes.clone();
            this.confirm("Log out of all known devices", "You'll have to log back in on all logged out devices.", "Log Out", move |this, _, cx| this.log_out_sessions(hashes.clone(), cx), cx);
        }));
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
}

pub(super) fn loading(id: &'static str, _cx: &mut Context<Waffle>) -> gpui_kit::AnyElement {
    ui::Skeleton::rows(id, 3, true).into_any_element()
}

pub(super) fn failed(id: &'static str, what: &str, error: &str, page: Page, cx: &mut Context<Waffle>) -> gpui_kit::AnyElement {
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

// Moment's "from now", which Discord shows: under an hour is its own line, then hours, days, months, years.
fn last_active(now: DateTime<Utc>, at: DateTime<Utc>) -> String {
    let hours = (now - at).num_hours().max(0);
    let ago = |n: i64, unit: &str| if n == 1 { format!("a {unit} ago") } else { format!("{n} {unit}s ago") };
    match hours {
        0 => "less than an hour ago".to_owned(),
        1..22 => if hours == 1 { "an hour ago".to_owned() } else { format!("{hours} hours ago") },
        22..624 => ago(((hours + 12) / 24).max(1), "day"),
        624..8000 => ago((hours / 730).max(1), "month"),
        _ => ago((hours / 8766).max(1), "year"),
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
        assert_eq!((said(700), said(8100)), ("a month ago".to_owned(), "a year ago".to_owned()));
        assert_eq!(said(24 * 800), "2 years ago");
    }
}
