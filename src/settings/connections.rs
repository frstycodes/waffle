// Connections: the accounts on other services linked to yours, what each shows on your profile, and linking or
// unlinking one. Linking happens on the service's own page in the browser; Discord then says the list changed.
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use serde_json::{Value, json};

use super::{
    Page, Section,
    access::{Fetched, failed, loading},
};
use crate::{
    Waffle,
    discord::Method,
    icons::Glyph,
    profile::connections::{brand_tile, encode_component, platform},
    ui,
};

const GROUP: &str = "Connections";
const INTRO: &str = "Connect your accounts to unlock special Discord integrations";
// The services Discord links from its settings, most used first; the rest wait behind View more.
const SERVICES: [&str; 22] = [
    "spotify", "steam", "youtube", "twitch", "xbox", "playstation", "epicgames", "riotgames", "github", "reddit", "twitter", "battlenet", "roblox", "leagueoflegends", "bungie", "crunchyroll", "bluesky", "letterboxd", "ebay",
    "paypal", "amazon-music", "domain",
];
const FIRST_SERVICES: usize = 8;
// What you play or hear there can be your status.
const SHOWS_ACTIVITY: [&str; 5] = ["spotify", "xbox", "playstation", "playstation-stg", "crunchyroll"];
const SYNCS_FRIENDS: [&str; 2] = ["facebook", "contacts"];
const HAS_DETAILS: [&str; 10] = ["bluesky", "steam", "reddit", "twitter_legacy", "twitter", "paypal", "ebay", "tiktok", "letterboxd", "mastodon"];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Linked {
    kind: String,
    id: String,
    name: String,
    revoked: bool,
    shown: bool,
    details_shown: bool,
    friend_sync: bool,
    show_activity: bool,
    // What the service says about it: "Member since Mar 2, 2014", "312 Games".
    facts: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Switch {
    Shown,
    Details,
    Friends,
    Activity,
}

pub(super) fn parse_linked(body: &Value) -> Vec<Linked> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    body.as_array()
        .into_iter()
        .flatten()
        // Phone contacts are kept in the same list, and are no account.
        .filter(|c| c["type"] != "contacts")
        .filter_map(|c| {
            Some(Linked {
                kind: c["type"].as_str()?.to_owned(),
                id: c["id"].as_str()?.to_owned(),
                name: text(&c["name"]),
                revoked: c["revoked"] == true,
                shown: c["visibility"].as_u64() == Some(1),
                details_shown: c["metadata_visibility"].as_u64() == Some(1),
                friend_sync: c["friend_sync"] == true,
                show_activity: c["show_activity"] == true,
                facts: crate::discord::Connection::parse(c).map(|c| crate::profile::facts::account_facts(&c)).unwrap_or_default(),
            })
        })
        .collect()
}

impl Linked {
    fn has(&self, switch: Switch) -> bool {
        let kind = self.kind.as_str();
        match switch {
            Switch::Shown => true,
            Switch::Details => HAS_DETAILS.contains(&kind),
            Switch::Friends => SYNCS_FRIENDS.contains(&kind),
            Switch::Activity => SHOWS_ACTIVITY.contains(&kind),
        }
    }

    fn on(&mut self, switch: Switch) -> &mut bool {
        match switch {
            Switch::Shown => &mut self.shown,
            Switch::Details => &mut self.details_shown,
            Switch::Friends => &mut self.friend_sync,
            Switch::Activity => &mut self.show_activity,
        }
    }

    // Flips it and says what to send. Hiding an account hides its details with it.
    fn flip(&mut self, switch: Switch) -> Value {
        let on = self.on(switch);
        *on = !*on;
        let on = *on;
        match switch {
            Switch::Shown => {
                self.details_shown &= on;
                json!({ "visibility": u8::from(on) })
            }
            Switch::Details => json!({ "metadata_visibility": u8::from(on) }),
            Switch::Friends => json!({ "friend_sync": on }),
            Switch::Activity => json!({ "show_activity": on }),
        }
    }

    fn path(&self) -> String {
        format!("/users/@me/connections/{}/{}", self.kind, encode_component(&self.id))
    }
}

impl Waffle {
    pub(super) fn connections_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let Some(view) = &self.settings else { return Vec::new() };
        let accounts = match &view.access.connections {
            Fetched::Loading => loading("connections", cx),
            Fetched::Failed(error) => failed("connections", "your connections", error, Page::Connections, cx),
            Fetched::Ready(list) if list.is_empty() => ui::Empty::new("connections-empty", crate::illustration::Illustration::InboxEmpty, "No Connections", INTRO, cx).into_any_element(),
            Fetched::Ready(list) => ui::col().gap_4().children(list.iter().map(|linked| self.linked_card(linked, cx))).into_any_element(),
        };
        let services = if view.all_services { &SERVICES[..] } else { &SERVICES[..FIRST_SERVICES] };
        let add = ui::row().flex_wrap().gap_2().children(services.iter().map(|kind| {
            let (name, color) = platform(kind);
            ui::Button::new(SharedString::from(format!("link-{kind}"))).variant(ui::ButtonVariant::Secondary).child(brand_tile(kind, name, color)).child(name).on_click(cx.listener(move |this, _, window, cx| this.link_account(kind, window, cx)))
        }));
        let more = (!view.all_services).then(|| {
            ui::Button::new("link-more").variant(ui::ButtonVariant::Ghost).child("View more").on_click(cx.listener(|this, _, _, cx| {
                if let Some(view) = &mut this.settings {
                    view.all_services = true;
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            }))
        });
        vec![Section::keyed(GROUP, ui::col().gap_4().child(ui::settings_caption(INTRO, cx)).child(add.children(more))), Section::new(accounts)]
    }

    fn linked_card(&self, linked: &Linked, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (service, color) = platform(&linked.kind);
        let key = format!("linked-{}-{}", linked.kind, linked.id);
        let unlink = {
            let linked = linked.clone();
            ui::Button::new(SharedString::from(format!("{key}-unlink"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Unlink").on_click(cx.listener(move |this, _, _, cx| this.ask_unlink(linked.clone(), cx)))
        };
        let head = ui::Item::setting(SharedString::from(key.clone()), false, cx).child(brand_tile(&linked.kind, service, color)).child(ui::settings_text(if linked.name.is_empty() { service.to_owned() } else { linked.name.clone() }, Some(service.to_owned()), cx)).child(unlink);
        let card = ui::Card::new(cx).child(head);
        if linked.revoked {
            let kind = linked.kind.clone();
            let reconnect = ui::Button::new(SharedString::from(format!("{key}-reconnect"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Reconnect").on_click(cx.listener(move |this, _, window, cx| this.link_account(&kind, window, cx)));
            return card.child(ui::Item::setting(SharedString::from(format!("{key}-revoked")), true, cx).child(ui::settings_text("This account has been revoked. Would you like to reconnect it?", None::<&str>, cx)).child(reconnect));
        }
        let card = card.children(self.facts_row(linked, &key, cx));
        let rows = [
            (Switch::Shown, "Display on profile".to_owned()),
            (Switch::Details, "Display details on profile".to_owned()),
            (Switch::Friends, "Sync friends to Discord".to_owned()),
            (Switch::Activity, format!("Display {service} as your status")),
        ];
        card.children(rows.into_iter().filter(|(switch, _)| linked.has(*switch)).map(|(switch, title)| {
            let usable = switch != Switch::Details || linked.shown;
            let row = ui::Item::setting(SharedString::from(format!("{key}-{switch:?}")), true, cx).child(ui::settings_text(title, None::<&str>, cx));
            let toggle = ui::Switch::new(SharedString::from(format!("{key}-{switch:?}-switch"))).checked(*linked.clone().on(switch));
            if !usable {
                return row.child(toggle.opacity(0.45));
            }
            let (kind, id) = (linked.kind.clone(), linked.id.clone());
            ui::settings_choice(row, cx).child(toggle).on_click(cx.listener(move |this, _, _, cx| this.flip_linked(&kind, &id, switch, cx)))
        }))
    }

    // What the account says of itself, and asking its service for it again, once a visit.
    fn facts_row(&self, linked: &Linked, key: &str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let details = HAS_DETAILS.contains(&linked.kind.as_str());
        if linked.facts.is_empty() && !details {
            return None;
        }
        let done = self.settings.as_ref().is_some_and(|view| view.refreshed.contains(&linked.path()));
        let (label, title) = match (linked.facts.is_empty(), done) {
            (_, true) => ("Done", None),
            (true, false) => ("Add details", Some("Add connection details to your profile!")),
            (false, false) => ("Refresh", None),
        };
        let title = title.map_or_else(|| linked.facts.join(" \u{b7} "), str::to_owned);
        let asked = linked.clone();
        let refresh = ui::Button::new(SharedString::from(format!("{key}-refresh"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).disabled(done).child(label);
        let refresh = refresh.on_click(cx.listener(move |this, _, _, cx| this.refresh_linked(&asked, cx)));
        Some(ui::Item::setting(SharedString::from(format!("{key}-facts")), true, cx).child(ui::settings_text(title, None::<&str>, cx)).child(refresh))
    }

    fn refresh_linked(&mut self, linked: &Linked, cx: &mut Context<Self>) {
        let path = linked.path();
        if !self.settings.as_mut().is_some_and(|view| view.refreshed.insert(path.clone())) {
            return;
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let asked = client.call(Method::POST, format!("{path}/refresh"), None).await;
            this.update(cx, |this, cx| match asked {
                Ok(_) => this.load_page(Page::Connections, cx),
                Err(error) => {
                    if let Some(view) = &mut this.settings {
                        view.refreshed.remove(&path);
                    }
                    this.show_failure(error, cx);
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                }
            })
            .ok();
        })
        // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
        .detach();
    }

    fn linked_mut(&mut self, kind: &str, id: &str) -> Option<&mut Linked> {
        match self.settings.as_mut().map(|v| &mut v.access.connections) {
            Some(Fetched::Ready(list)) => list.iter_mut().find(|l| l.kind == kind && l.id == id),
            _ => None,
        }
    }

    fn flip_linked(&mut self, kind: &str, id: &str, switch: Switch, cx: &mut Context<Self>) {
        let Some(linked) = self.linked_mut(kind, id) else { return };
        let before = linked.clone();
        let body = linked.flip(switch);
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = client.call(Method::PATCH, before.path(), Some(body)).await {
                this.update(cx, |this, cx| {
                    if let Some(linked) = this.linked_mut(&before.kind, &before.id) {
                        *linked = before;
                    }
                    this.show_failure(error, cx);
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                })
                .ok();
            }
        })
        // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
        .detach();
    }

    fn ask_unlink(&mut self, linked: Linked, cx: &mut Context<Self>) {
        let (service, _) = platform(&linked.kind);
        let name = if linked.name.is_empty() { service.to_owned() } else { linked.name.clone() };
        let body = format!("You will no longer be able to access features of the \"{service}\" connection on your Discord account. You will also be removed from servers that require it.");
        self.confirm(format!("Unlink {name}"), body, "Unlink", move |this, _, cx| {
            let gone = linked.clone();
            this.rest(
                Method::DELETE,
                linked.path(),
                None,
                move |this, _| {
                    if let Some(Fetched::Ready(list)) = this.settings.as_mut().map(|v| &mut v.access.connections) {
                        list.retain(|l| (&l.kind, &l.id) != (&gone.kind, &gone.id));
                    }
                },
                cx,
            );
        }, cx);
    }

    // Bluesky has no one address to sign in at, so it asks which account first.
    pub(crate) fn link_account(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        let kind = kind.to_owned();
        match kind.as_str() {
            "bluesky" => self.prompt("Connect Bluesky", "Your handle, like name.bsky.social", "", "Continue", move |this, handle, _, cx| this.authorize_link(&kind, Some(handle), cx), window, cx),
            // GAP: proving a domain is yours takes its DNS records or a file, which only Discord's own page walks through.
            "domain" => cx.open_url(ON_DISCORD),
            _ => self.authorize_link(&kind, None, cx),
        }
    }

    fn authorize_link(&mut self, kind: &str, handle: Option<String>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let handle = handle.map(|h| format!("?handle={}", encode_component(h.trim().trim_start_matches('@')))).unwrap_or_default();
        let path = format!("/connections/{kind}/authorize{handle}");
        cx.spawn(async move |this, cx| {
            let reply = client.call(Method::GET, path, None).await;
            this.update(cx, |this, cx| match reply.as_ref().map(|body| sign_in_page(body)) {
                Ok(Some(url)) => crate::link_preview::open_web(url, cx),
                Ok(None) => this.show_failure("That service can't be connected right now", cx),
                Err(error) => this.show_failure(error.clone(), cx),
            })
            .ok();
        })
        // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
        .detach();
    }
}

const ON_DISCORD: &str = "https://discord.com/settings/connections";

fn sign_in_page(body: &Value) -> Option<&str> {
    body["url"].as_str().filter(|url| url.starts_with("https://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steam() -> Linked {
        parse_linked(&json!([{ "type": "steam", "id": "76/1", "name": "juno", "visibility": 1, "metadata_visibility": 1, "friend_sync": false, "show_activity": true, "metadata": { "created_at": "2014-03-02T10:00:00+00:00", "game_count": 312 } }, { "type": "contacts", "id": "@me" }])).remove(0)
    }

    #[test]
    fn hiding_an_account_hides_its_details() {
        let mut linked = steam();
        assert_eq!(linked.facts, ["Member since Mar 2, 2014", "312 Games"]);
        assert_eq!(linked.flip(Switch::Shown), json!({ "visibility": 0 }));
        assert!(!linked.shown && !linked.details_shown);
        assert_eq!(linked.flip(Switch::Shown), json!({ "visibility": 1 }));
        assert!(!linked.details_shown, "details come back only by hand");
    }

    #[test]
    fn a_service_has_only_the_switches_it_honours() {
        let of = |kind: &str| [Switch::Shown, Switch::Details, Switch::Friends, Switch::Activity].map(|s| Linked { kind: kind.into(), ..steam() }.has(s));
        assert_eq!(of("steam"), [true, true, false, false]);
        assert_eq!(of("spotify"), [true, false, false, true]);
        assert_eq!(of("github"), [true, false, false, false]);
    }

    #[test]
    fn an_id_is_safe_in_a_path() {
        assert_eq!(steam().path(), "/users/@me/connections/steam/76%2F1");
        assert_eq!(sign_in_page(&json!({ "url": "javascript:1" })), None);
    }
}
