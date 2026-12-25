// Content and social: who may message you (everywhere or per server), what flagged media does, the people you
// blocked or ignored, and what Discord may use your data for.
use gpui_kit::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div};
use serde_json::{Value, json};

use super::{
    Page, Section, Select,
    access::{Fetched, failed, loading},
    proto::picks,
};
use crate::{
    Waffle,
    discord::{Method, Relation, User},
    ui,
};

const DM_GROUP: &str = "DM Permissions";
const MEDIA_GROUP: &str = "Sensitive content filters";
const DATA_GROUP: &str = "How Discord uses your data";
const BLOCKED: &str = "Blocked accounts";
const IGNORED: &str = "Ignored accounts";
const TRUSTED: &str = "Trusted links";
const ALL_SERVERS: &str = "All Servers";
const FIELD_WIDTH: f32 = 220.;
const SELECT_HEIGHT: f32 = 36.;
// Blocked and ignored people show this many at a time.
const PEOPLE_STEP: usize = 5;
const SHOW: u8 = 1;
const BLUR: u8 = 2;
const BLOCK: u8 = 3;

// (title, detail) of each kind of media, as `picks::media_filter` numbers them.
const MEDIA_KINDS: [(&str, &str); 2] = [
    ("Mature Sexual Media", "Helps detect image-based media that may contain sexually explicit or suggestive material involving adults."),
    ("Graphic Media", "Helps detect image-based media that may contain violent or potentially disturbing visual content."),
];
// (the filter's field, title), in Discord's order.
const MEDIA_PLACES: [(u64, &str); 3] = [(2, "Direct messages from friends"), (3, "Direct messages from others"), (1, "Messages in server channels")];
const OTHERS_DMS: u64 = 3;
const SERVERS: u64 = 1;

// (Discord's name for it, title, detail, what turning it off asks, what it says).
const DATA_USES: [(&str, &str, &str, &str, &str); 2] = [
    (
        "usage_statistics",
        "Use data to improve Discord",
        "Allow Discord to use and process my information to understand and improve Discord\u{2019}s services.",
        "Turn off use data to improve Discord?",
        "Discord won\u{2019}t use your information to understand and improve its services.",
    ),
    (
        "personalization",
        "Use data to personalize my Discord experience",
        "Allows Discord to use information, such as who you talk to and what games you play, to personalize Discord for you.",
        "Turn off personalization?",
        "By turning this off you lose access to things like personalized recommendations and suggestions. You won\u{2019}t be able to recover them in the future!",
    ),
];

#[derive(Default)]
pub(super) struct State {
    // The server DM Permissions is about; None is every server.
    server: Option<String>,
    media_kind: usize,
    // How many more steps of blocked and ignored people were asked for.
    more: [usize; 2],
}

pub(super) fn parse_consents(body: &Value) -> Vec<(String, bool)> {
    body.as_object().into_iter().flatten().filter_map(|(kind, v)| Some((kind.clone(), v["consented"].as_bool()?))).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Allow {
    Dms,
    Requests,
}

// Takes `guild` off the list (`allow`) or puts it on it.
fn allow_in(list: &mut Vec<String>, guild: &str, allow: bool) {
    list.retain(|g| g != guild);
    if !allow {
        list.push(guild.to_owned());
    }
}

// How many of your servers go against the choice for all of them.
fn differing<'a>(servers: impl Iterator<Item = &'a String>, default: (bool, bool), dms_off: &[String], requests_off: &[String]) -> usize {
    servers.filter(|id| (!dms_off.contains(id), !requests_off.contains(id)) != default).count()
}

impl Waffle {
    pub(super) fn social_page(&self, cx: &mut Context<Self>) -> Vec<Section> {
        let mut sections = vec![self.dm_permissions(cx), self.media_filters(cx), self.data_uses(cx)];
        let blocked: Vec<&User> = self.relationships.iter().filter(|r| r.kind == Relation::Blocked).map(|r| &r.user).collect();
        let known = if self.ignored.is_empty() { Vec::new() } else { self.known_users(cx) };
        let mut ignored: Vec<User> = self.ignored.iter().filter(|id| !blocked.iter().any(|b| b.id == **id)).map(|id| known.iter().find(|u| u.id == *id).cloned().unwrap_or_else(|| self.voice_user(id, cx))).collect();
        // lint-allow(render-work): the people you ignore, a few dozen at most
        ignored.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        let ignored: Vec<&User> = ignored.iter().collect();
        sections.extend([(BLOCKED, blocked), (IGNORED, ignored)].into_iter().enumerate().filter(|(_, (_, people))| !people.is_empty()).map(|(i, (group, people))| self.hidden_people(i, group, &people, cx)));
        sections.extend((!self.prefs.trusted_link_domains.is_empty()).then(|| self.trusted_links(cx)));
        sections
    }

    fn dm_permissions(&self, cx: &mut Context<Self>) -> Section {
        let account = &self.account_settings;
        let server = self.settings.as_ref().and_then(|v| v.privacy.server.clone()).filter(|id| self.guilds.iter().any(|g| g.id == *id));
        let default = (!account.default_guilds_restricted, account.message_requests);
        let (dms, requests) = match &server {
            Some(id) => (!account.restricted_guilds.contains(id), !account.requests_restricted_guilds.contains(id)),
            None => default,
        };
        let options: Vec<(String, String)> = std::iter::once((String::new(), ALL_SERVERS.to_owned())).chain(self.guilds.iter().map(|g| (g.id.clone(), g.name.clone()))).collect();
        let name = options.iter().find(|(id, _)| Some(id) == server.as_ref()).map_or(ALL_SERVERS, |(_, name)| name).to_owned();
        let differ = differing(self.guilds.iter().map(|g| &g.id), default, &account.restricted_guilds, &account.requests_restricted_guilds);
        let detail = match (&server, differ) {
            (Some(_), _) => Some("Applies to this server alone".to_owned()),
            (None, 0) => Some("Applies to servers you join from now on".to_owned()),
            (None, 1) => Some("Applies to servers you join from now on \u{b7} 1 server differs".to_owned()),
            (None, n) => Some(format!("Applies to servers you join from now on \u{b7} {n} servers differ")),
        };
        let chosen = server.clone().unwrap_or_default();
        let picker = div().w(gpui_kit::px(FIELD_WIDTH)).flex_none().child(self.select_field(Select::DmServer, None, &options, &chosen, name.into(), SELECT_HEIGHT, cx));
        let card = ui::Card::new(cx)
            .child(ui::Item::setting("dm-server", false, cx).child(ui::settings_text("Server", detail, cx)).child(picker))
            .child(self.allow_row("dm-server-members", "Allow DMs from other server members", "People who share a server with you can message you", dms, None, Allow::Dms, server.clone(), cx))
            .child(self.allow_row("message-requests", "Message requests", "Filter messages from server members you may not know.", requests, (!dms).then_some("Turn on DMs from other server members first"), Allow::Requests, server, cx));
        Section::keyed(DM_GROUP, ui::settings_group(DM_GROUP, cx).child(card))
    }

    #[allow(clippy::too_many_arguments)]
    fn allow_row(&self, id: &'static str, title: &'static str, detail: &'static str, on: bool, blocked: Option<&'static str>, what: Allow, server: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let row = ui::Item::setting(id, true, cx).child(ui::settings_text(title, Some(blocked.unwrap_or(detail)), cx));
        let switch = ui::Switch::new(SharedString::from(format!("{id}-switch"))).checked(on);
        if blocked.is_some() {
            return row.child(switch.opacity(0.45)).into_any_element();
        }
        ui::settings_choice(row, cx)
            .child(switch)
            .on_click(cx.listener(move |this, _, _, cx| match &server {
                Some(guild) => this.allow_from_server(what, guild, !on, cx),
                None => this.allow_by_default(what, !on, cx),
            }))
            .into_any_element()
    }

    /// Whether first messages from a server's members wait in Message Requests, turned the other way.
    pub(crate) fn toggle_server_requests(&mut self, guild: &str, cx: &mut Context<Self>) {
        let filtered = !self.account_settings.requests_restricted_guilds.iter().any(|g| g == guild);
        self.allow_from_server(Allow::Requests, guild, !filtered, cx);
    }

    /// Whether a server's members may join your activity, turned the other way.
    pub(crate) fn toggle_server_joining(&mut self, guild: &str, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let list = &mut self.account_settings.joining_restricted_guilds;
        let allow = list.iter().any(|g| g == guild);
        allow_in(list, guild, allow);
        let edit = picks::joining_restricted(list);
        self.save_settings_proto(before, edit, cx);
    }

    fn allow_from_server(&mut self, what: Allow, guild: &str, allow: bool, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let account = &mut self.account_settings;
        match what {
            Allow::Dms => {
                allow_in(&mut account.restricted_guilds, guild, allow);
                let patch = json!({ "restricted_guilds": account.restricted_guilds });
                self.save_account_settings(before, patch, cx);
            }
            Allow::Requests => {
                allow_in(&mut account.requests_restricted_guilds, guild, allow);
                let edit = picks::requests_restricted(&account.requests_restricted_guilds, None);
                self.save_settings_proto(before, edit, cx);
            }
        }
    }

    // The default covers only servers joined later, so the ones you're in are asked about.
    fn allow_by_default(&mut self, what: Allow, allow: bool, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let (title, body) = match what {
            Allow::Dms => {
                self.account_settings.default_guilds_restricted = !allow;
                self.save_account_settings(before, json!({ "default_guilds_restricted": !allow }), cx);
                ("Server Privacy", "Do you want to also apply this change to all your existing servers? You can also disable direct messages on individual servers by visiting that server's settings page.")
            }
            Allow::Requests => {
                self.account_settings.message_requests = allow;
                self.save_settings_proto(before, super::proto::message_requests(allow), cx);
                ("Message Requests", "Do you want to also apply this change to all your existing servers? You can also disable message requests on individual servers by visiting that server's settings page.")
            }
        };
        if self.guilds.is_empty() {
            return;
        }
        self.confirm(title, body, "Yes", move |this, _, cx| {
            let before = this.account_settings.clone();
            let list: Vec<String> = if allow { Vec::new() } else { this.guilds.iter().map(|g| g.id.clone()).collect() };
            match what {
                Allow::Dms => {
                    this.account_settings.restricted_guilds = list.clone();
                    this.save_account_settings(before, json!({ "restricted_guilds": list }), cx);
                }
                Allow::Requests => {
                    let edit = picks::requests_restricted(&list, None);
                    this.account_settings.requests_restricted_guilds = list;
                    this.save_settings_proto(before, edit, cx);
                }
            }
        }, cx);
        self.set_dialog_cancel("No");
    }

    pub(super) fn choose_dm_server(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.settings {
            view.privacy.server = (!id.is_empty()).then(|| id.to_owned());
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    fn media_choice(&self, kind: usize, place: u64) -> u8 {
        let filters = &self.account_settings.sensitive;
        let filter = if kind == 0 { filters.sexual } else { filters.graphic };
        let set = match place {
            SERVERS => filter.guilds,
            OTHERS_DMS => filter.others,
            _ => filter.friends,
        };
        match set {
            0 if place == OTHERS_DMS || self.my_account.nsfw_allowed == Some(false) => BLUR,
            0 => SHOW,
            set => set,
        }
    }

    fn media_filters(&self, cx: &mut Context<Self>) -> Section {
        let kind = self.settings.as_ref().map_or(0, |v| v.privacy.media_kind);
        let this = cx.weak_entity();
        let tabs = ui::Tabs::new("media-kinds").labels(&MEDIA_KINDS.map(|(title, _)| title)).value(kind).on_value_change(move |kind, _, cx| {
            this.update(cx, |this, cx| {
                if let Some(view) = &mut this.settings {
                    view.privacy.media_kind = kind;
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            })
            .ok();
        });
        let minor = self.my_account.nsfw_allowed == Some(false);
        let mut card = ui::Card::new(cx);
        for (i, (place, title)) in MEDIA_PLACES.into_iter().enumerate() {
            let choices = [(SHOW, "Show"), (BLUR, "Blur"), (BLOCK, "Block")].into_iter().filter(|(value, _)| (*value != SHOW || !minor) && (*value != BLOCK || place != SERVERS));
            let options: Vec<(String, String)> = choices.map(|(value, label)| (value.to_string(), label.to_owned())).collect();
            let chosen = self.media_choice(kind, place).to_string();
            let label = options.iter().find(|(value, _)| *value == chosen).map_or("Blur", |(_, label)| label).to_owned();
            let field = div().w(gpui_kit::px(FIELD_WIDTH)).flex_none().child(self.select_field(Select::Media(kind, place), None, &options, &chosen, label.into(), SELECT_HEIGHT, cx));
            card = card.child(ui::Item::setting(SharedString::from(format!("media-{place}")), i > 0, cx).child(ui::settings_text(title, None::<&str>, cx)).child(field));
        }
        Section::keyed(MEDIA_GROUP, ui::settings_group(MEDIA_GROUP, cx).child(ui::row().child(tabs)).child(card).child(ui::settings_caption(MEDIA_KINDS[kind.min(1)].1, cx)))
    }

    pub(super) fn choose_media_filter(&mut self, kind: usize, place: u64, value: u8, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let filters = &mut self.account_settings.sensitive;
        let filter = if kind == 0 { &mut filters.sexual } else { &mut filters.graphic };
        match place {
            SERVERS => filter.guilds = value,
            OTHERS_DMS => filter.others = value,
            _ => filter.friends = value,
        }
        self.save_settings_proto(before, picks::media_filter(kind, place, value), cx);
    }

    fn data_uses(&self, cx: &mut Context<Self>) -> Section {
        let consents = match self.settings.as_ref().map(|v| &v.access.consents) {
            Some(Fetched::Ready(consents)) => consents,
            Some(Fetched::Failed(error)) => return Section::keyed(DATA_GROUP, ui::settings_group(DATA_GROUP, cx).child(failed("consents", "your data settings", error, Page::ContentSocial, cx))),
            None | Some(Fetched::Loading) => return Section::keyed(DATA_GROUP, ui::settings_group(DATA_GROUP, cx).child(loading("consents", cx))),
        };
        let rows = DATA_USES.into_iter().enumerate().map(|(i, (kind, title, detail, ask, lose))| {
            let on = consents.iter().any(|(k, on)| k == kind && *on);
            let row = ui::Item::setting(SharedString::from(format!("data-{kind}")), i > 0, cx).child(ui::settings_text(title, Some(detail), cx)).child(ui::Switch::new(SharedString::from(format!("data-{kind}-switch"))).checked(on));
            ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| {
                if !on {
                    return this.consent(kind, true, cx);
                }
                this.confirm(ask, lose, "Yes, I'm sure", move |this, _, cx| this.consent(kind, false, cx), cx);
                this.set_dialog_cancel("No, take me back!");
            }))
        });
        let rows = rows.collect::<Vec<_>>();
        let card = ui::Card::new(cx).children(rows);
        Section::keyed(DATA_GROUP, ui::settings_group(DATA_GROUP, cx).child(card))
    }

    fn set_consent(&mut self, kind: &str, on: bool) {
        if let Some(Fetched::Ready(consents)) = self.settings.as_mut().map(|v| &mut v.access.consents) {
            match consents.iter_mut().find(|(k, _)| k == kind) {
                Some((_, was)) => *was = on,
                None => consents.push((kind.to_owned(), on)),
            }
        }
    }

    fn consent(&mut self, kind: &'static str, on: bool, cx: &mut Context<Self>) {
        self.set_consent(kind, on);
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
        let Some(client) = self.client.clone() else { return };
        let body = if on { json!({ "grant": [kind], "revoke": [] }) } else { json!({ "grant": [], "revoke": [kind] }) };
        cx.spawn(async move |this, cx| {
            if client.call(Method::POST, "/users/@me/consent".into(), Some(body)).await.is_err() {
                this.update(cx, |this, cx| {
                    this.set_consent(kind, !on);
                    this.show_failure("We couldn't update your data usage preferences right now. Please try again later", cx);
                    // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                    cx.notify();
                })
                .ok();
            }
        })
        // lint-allow(detached-task): one request, ended by its answer, holding a WeakEntity
        .detach();
    }

    // The sites and apps ticked "Trust … links from now on".
    fn trusted_links(&self, cx: &mut Context<Self>) -> Section {
        let rows: Vec<_> = self.prefs.trusted_link_domains.iter().enumerate().map(|(i, domain)| {
            let gone = domain.clone();
            let remove = ui::Button::new(SharedString::from(format!("untrust-{domain}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Remove").on_click(cx.listener(move |this, _, _, cx| {
                this.prefs.trusted_link_domains.retain(|d| *d != gone);
                this.prefs.save();
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            }));
            ui::Item::setting(SharedString::from(format!("trusted-{domain}")), i > 0, cx).child(ui::settings_text(domain.clone(), None::<&str>, cx)).child(remove)
        }).collect();
        let card = ui::Card::new(cx).children(rows);
        Section::keyed(TRUSTED, ui::settings_group(TRUSTED, cx).child(card).child(ui::settings_caption("These open without asking first.", cx)))
    }

    fn hidden_people(&self, which: usize, group: &'static str, people: &[&User], cx: &mut Context<Self>) -> Section {
        let blocked = which == 0;
        let steps = self.settings.as_ref().map_or(0, |v| v.privacy.more[which]);
        let shown = (steps + 1) * PEOPLE_STEP;
        let mut card = ui::Card::new(cx);
        for (i, user) in people.iter().take(shown).enumerate() {
            let id = user.id.clone();
            let button = ui::Button::new(SharedString::from(format!("unhide-{which}-{id}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child(if blocked { "Unblock" } else { "Unignore" }).on_click(cx.listener(move |this, _, _, cx| match blocked {
                true => this.drop_relation(&id, cx),
                false => this.set_ignored(id.clone(), false, cx),
            }));
            let username = Some(crate::streamer_mode::username(&user.username).into_owned()).filter(|u| !u.is_empty());
            card = card.child(
                ui::Item::setting(SharedString::from(format!("hidden-{which}-{}", user.id)), i > 0, cx)
                    .child(ui::Avatar::new(user.avatar.clone(), ui::AVATAR_LG))
                    .child(ui::settings_text(user.name.clone(), username, cx))
                    .child(button),
            );
        }
        let left = people.len().saturating_sub(shown);
        if left > 0 {
            let more = ui::Button::new(SharedString::from(format!("hidden-more-{which}"))).variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(format!("See {} more", left.min(PEOPLE_STEP))).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(view) = &mut this.settings {
                    view.privacy.more[which] += 1;
                }
                // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
                cx.notify();
            }));
            card = card.child(ui::Item::setting(SharedString::from(format!("hidden-more-row-{which}")), true, cx).child(more));
        }
        let title = format!("{group} \u{b7} {}", people.len());
        Section::keyed(group, ui::settings_group(title, cx).child(card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_counts_as_different_once() {
        let ids = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let servers = ids(&["1", "2", "3"]);
        assert_eq!(differing(servers.iter(), (true, true), &ids(&["1", "9"]), &ids(&["1", "2"])), 2);
        assert_eq!(differing(servers.iter(), (false, true), &servers, &[]), 0);
    }

    #[test]
    fn allowing_a_server_touches_only_it() {
        let mut list = vec!["1".to_owned(), "2".to_owned()];
        allow_in(&mut list, "1", true);
        allow_in(&mut list, "3", false);
        allow_in(&mut list, "3", false);
        assert_eq!(list, ["2", "3"]);
    }

    #[test]
    fn consent_is_read_by_its_own_flag() {
        assert_eq!(parse_consents(&json!({ "usage_statistics": { "consented": true }, "personalization": { "consented": false }, "x": 1 })), [("usage_statistics".to_owned(), true), ("personalization".to_owned(), false)]);
    }
}
