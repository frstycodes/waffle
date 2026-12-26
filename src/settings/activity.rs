// Where I share activity (Discord's Activity Privacy, second category): the default for servers you join,
// then a switch per server bound to `activity_restricted_guild_ids` (on = not in the list).
// Presence goes out once per session (gateway op 3, no guild in it), so Waffle can't withhold your game
// from one server; Discord applies the list when it fans your presence out to each server.
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px};
use serde_json::{Value, json};

use super::{Page, Section, Select, proto::picks::Pick};
use crate::{Waffle, discord::AccountSettings, palette, ui};

const GROUP: &str = "Where I share activity";

// (stored value, label, what it means), in Discord's order.
const JOIN_DEFAULTS: [(u8, &str, &str); 3] = [
    (SHARE_ALL, "Friends & All Servers", "Your activity is shared with friends and any server you join."),
    (SHARE_SMALL, "Friends & Small Servers Only", "Your activity is shared with friends and any server you join with 200 or fewer members."),
    (SHARE_NONE, "Friends Only", "Your activity is always shared with your friends."),
];
const SHARE_ALL: u8 = 1;
const SHARE_SMALL: u8 = 2;
const SHARE_NONE: u8 = 3;
// A server over this many members is a large one.
const SMALL_SERVER: u32 = 200;
// The width of the "Automatically share my activity with" dropdown.
const JOIN_FIELD_WIDTH: f32 = 260.;
const SORT_FIELD_WIDTH: f32 = 190.;

// The order the servers are listed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Sort {
    #[default]
    Server,
    Newest,
    On,
    Off,
}

const SORTS: [(Sort, &str); 4] = [(Sort::Server, "Server Order"), (Sort::Newest, "Newest"), (Sort::On, "Activity Sharing On"), (Sort::Off, "Activity Sharing Off")];

struct Shown {
    // Its place in the rail.
    at: usize,
    name: String,
    joined: Option<i64>,
    on: bool,
}

// Which servers to list, as places in the rail.
fn listed(mut servers: Vec<Shown>, query: &str, sort: Sort) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    servers.retain(|s| query.is_empty() || s.name.to_lowercase().contains(&query));
    match sort {
        Sort::Server => {}
        Sort::Newest => servers.sort_by_key(|s| std::cmp::Reverse(s.joined)),
        Sort::On => servers.sort_by_key(|s| !s.on),
        Sort::Off => servers.sort_by_key(|s| s.on),
    }
    servers.into_iter().map(|s| s.at).collect()
}

impl Waffle {
    // The search box a page's list has, made as the page first draws.
    pub(super) fn ensure_find_field(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let hint = match page {
            Page::AuthorizedApps => "Search apps",
            Page::ActivityPrivacy => "Search my servers",
            _ => return,
        };
        let Some(view) = &mut self.settings else { return };
        if view.find.contains_key(&page) {
            return;
        }
        let state = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder(hint));
        cx.subscribe(&state, |_, _, _: &gpui_kit::component::input::InputEvent, cx| {
            // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
            cx.notify();
        })
        // lint-allow(detached-task): the subscription ends with the field it watches
        .detach();
        view.find.insert(page, state);
    }

    pub(super) fn find_field(&self, page: Page, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let state = self.settings.as_ref()?.find.get(&page)?;
        Some(ui::InputGroup::search(SharedString::from(format!("find-{page:?}")), state, cx).into_any_element())
    }

    pub(super) fn found_in(&self, page: Page, cx: &gpui_kit::App) -> String {
        self.settings.as_ref().and_then(|v| v.find.get(&page)).map(|s| s.read(cx).value().to_string()).unwrap_or_default()
    }

    pub(super) fn sort_activity_servers(&mut self, id: &str, cx: &mut Context<Self>) {
        if let (Some(view), Some((sort, _))) = (&mut self.settings, SORTS.iter().find(|(_, label)| *label == id)) {
            view.server_sort = *sort;
        }
        // lint-allow(global-notify): the settings window is built in Waffle's own render_root, not in a column, so only an app redraw shows this change
        cx.notify();
    }

    // Every server at once, listed or not, as Discord's button does.
    fn share_everywhere(&mut self, share: bool, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        self.account_settings.activity_restricted_guilds = if share { Vec::new() } else { self.guilds.iter().map(|g| g.id.clone()).collect() };
        let patch = json!({ "activity_restricted_guild_ids": self.account_settings.activity_restricted_guilds });
        self.save_account_settings(before, patch, cx);
    }

    // The bar over the servers: search, order, how many, and all of them at once.
    fn activity_servers_bar(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let sort = self.settings.as_ref().map_or(Sort::Server, |v| v.server_sort);
        let label = SORTS.iter().find(|(s, _)| *s == sort).map_or(SORTS[0].1, |(_, label)| label);
        let options: Vec<(String, String)> = SORTS.iter().map(|(_, label)| ((*label).to_owned(), (*label).to_owned())).collect();
        let order = div().w(px(SORT_FIELD_WIDTH)).flex_none().child(self.select_field(Select::ActivitySort, None, &options, label, label.into(), 36., cx));
        // lint-allow(render-scan): one pass over your servers per redraw of the settings window, for the button's wording
        let any_on = self.guilds.iter().any(|g| !self.account_settings.activity_restricted_guilds.contains(&g.id));
        let all = ui::Button::new("activity-toggle-all").variant(ui::ButtonVariant::Secondary).child(if any_on { "Toggle All Off" } else { "Toggle All On" }).on_click(cx.listener(move |this, _, _, cx| this.share_everywhere(!any_on, cx)));
        ui::row().gap_2().children(self.find_field(Page::ActivityPrivacy, cx).map(|field| div().flex_1().min_w_0().child(field))).child(order).child(all)
    }

    // Your profile's audience changed: your activity can follow it.
    pub(super) fn choose_profile_visibility(&mut self, value: u8, cx: &mut Context<Self>) {
        let old = self.account_settings.pick(Pick::ProfileVisibility) as u8;
        if old == value {
            return;
        }
        self.save_pick(Pick::ProfileVisibility, value.into(), cx);
        let sharing = self.account_settings.default_guilds_activity_restricted.max(SHARE_ALL);
        let Some(to) = activity_to_match(old, value, sharing) else { return };
        let servers: Vec<(String, u32)> = self.guilds.iter().map(|g| (g.id.clone(), g.member_count)).collect();
        let Some((share, affected)) = servers_to_match(sharing, to, &servers, &self.account_settings.activity_restricted_guilds) else { return };
        let label = JOIN_DEFAULTS.iter().find(|(v, ..)| *v == to).map_or("", |(_, label, _)| label);
        let turn = if share { "on" } else { "off" };
        let body = format!("Your profile visibility is set to {label}. Update your activity sharing setting to {label} too? This will turn {turn} activity in these servers.");
        let (title, button) = if share { ("Share activity too?", "Share") } else { ("Stop sharing activity too?", "Stop sharing") };
        self.confirm(title, body, button, move |this, _, cx| {
            let before = this.account_settings.clone();
            this.account_settings.default_guilds_activity_restricted = to;
            this.save_settings_proto(before, super::proto::guild_activity_default(to), cx);
            this.match_servers(share, &affected, cx);
        }, cx);
    }

    fn match_servers(&mut self, share: bool, affected: &[String], cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let list = &mut self.account_settings.activity_restricted_guilds;
        list.retain(|g| !affected.contains(g));
        if !share {
            list.extend(affected.iter().cloned());
        }
        let patch = json!({ "activity_restricted_guild_ids": list });
        self.save_account_settings(before, patch, cx);
        self.show_toast(if share { "Activity turned on" } else { "Servers synced" }, cx);
    }

    pub(super) fn activity_sharing_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let account = &self.account_settings;
        // Unset reads as sharing everywhere.
        let (chosen, label, detail) = JOIN_DEFAULTS.into_iter().find(|(v, ..)| *v == account.default_guilds_activity_restricted).unwrap_or(JOIN_DEFAULTS[0]);
        let options: Vec<(String, String)> = JOIN_DEFAULTS.iter().map(|(value, label, _)| (value.to_string(), (*label).to_owned())).collect();
        let field = div().w(px(JOIN_FIELD_WIDTH)).flex_none().child(self.select_field(Select::JoinActivity, None, &options, &chosen.to_string(), label.into(), 36., cx));
        let join = ui::Item::setting("activity-join-default", false, cx).child(ui::settings_text("Automatically share my activity with", Some(detail), cx)).child(field);
        let sharing = account.show_current_game;
        let mut card = ui::Card::new(cx).child(join);
        let joined = |g: &crate::discord::Guild| g.me.joined_at.as_deref().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp());
        let sort = self.settings.as_ref().map_or(Sort::Server, |v| v.server_sort);
        // lint-allow(render-scan): this page lists every server, once per redraw of the settings window
        let servers = self.guilds.iter().enumerate().map(|(at, g)| Shown { at, name: g.name.clone(), joined: joined(g), on: !account.activity_restricted_guilds.contains(&g.id) }).collect();
        let shown = listed(servers, &self.found_in(Page::ActivityPrivacy, cx), sort);
        let count = if shown.len() == 1 { "1 server".to_owned() } else { format!("{} servers", shown.len()) };
        for guild in shown.into_iter().filter_map(|at| self.guilds.get(at)) {
            let shared = !account.activity_restricted_guilds.contains(&guild.id);
            card = card.child(self.guild_activity_row(&guild.id, guild.icon.as_deref(), &guild.name, shared, sharing, window, cx));
        }
        let warning = (!sharing).then(|| ui::settings_warning("Server settings ignored when not sharing", cx));
        vec![Section::keyed(GROUP, ui::settings_group(GROUP, cx).child(self.activity_servers_bar(cx)).child(card).child(ui::settings_caption(count, cx)).children(warning))]
    }

    // With sharing off the rows dim but stay switchable, as in Discord: the list still saves for later.
    #[allow(clippy::too_many_arguments)]
    fn guild_activity_row(&self, id: &str, icon: Option<&str>, name: &str, shared: bool, sharing: bool, _window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let key = format!("activity-guild-{id}");
        let label = div().flex_1().min_w_0().text_color(palette::strong(cx)).child(ui::truncating(format!("{key}-name"), name.to_owned()));
        let switch = ui::Switch::new(SharedString::from(format!("{key}-switch"))).checked(shared);
        let guild_id = id.to_owned();
        ui::settings_choice(ui::Item::setting(key, true, cx), cx)
            .when(!sharing, |row| row.opacity(0.6))
            .child(ui::server_tile(icon, name, 24., cx))
            .child(label)
            .child(switch)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_guild_activity(&guild_id, cx)))
    }

    pub(crate) fn toggle_guild_activity(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let share = before.activity_restricted_guilds.iter().any(|g| g == guild_id);
        let patch = share_in_guild(&mut self.account_settings, guild_id, share);
        self.save_account_settings(before, patch, cx);
    }

    pub(super) fn set_join_activity_default(&mut self, value: u8, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let old = before.default_guilds_activity_restricted;
        self.account_settings.default_guilds_activity_restricted = value;
        self.save_settings_proto(before, super::proto::guild_activity_default(value), cx);
        self.ask_to_match_servers(old, value, cx);
    }

    // The default covers only servers joined later, so the ones you're in are asked about.
    fn ask_to_match_servers(&mut self, old: u8, new: u8, cx: &mut Context<Self>) {
        let servers: Vec<(String, u32)> = self.guilds.iter().map(|g| (g.id.clone(), g.member_count)).collect();
        let Some((share, affected)) = servers_to_match(old, new, &servers, &self.account_settings.activity_restricted_guilds) else { return };
        let label = JOIN_DEFAULTS.iter().find(|(v, ..)| *v == new).map_or("", |(_, label, _)| label);
        let (title, button) = if share { ("Turn On Activity In Your Servers?", "Turn On") } else { ("Turn Off Activity In Your Servers?", "Turn Off") };
        self.confirm(title, format!("You changed your default sharing settings to {label}. Update your servers to match?"), button, move |this, _, cx| {
            this.match_servers(share, &affected, cx);
        }, cx);
    }
}

// The activity default that shares with the same people as the profile's `new` audience (3 every server, 2 small
// ones, 1 friends), when the change moves past what activity is shared with now.
fn activity_to_match(old: u8, new: u8, sharing: u8) -> Option<u8> {
    let to = |visibility: u8| 4 - visibility.clamp(1, 3);
    (sharing != to(new) && (to(old) > to(new)) == (sharing > to(new))).then_some(to(new))
}

// The servers a new default would have set the other way, and whether it turns sharing on for them. Only the size
// of server the change is about: between all and small it's the large ones, between small and none the small ones.
// A server whose size isn't known goes along when sharing narrows, not when it widens.
fn servers_to_match(old: u8, new: u8, servers: &[(String, u32)], restricted: &[String]) -> Option<(bool, Vec<String>)> {
    let old = old.max(SHARE_ALL);
    if old == new {
        return None;
    }
    let share = new < old;
    let affected: Vec<String> = servers
        .iter()
        .filter(|(id, _)| restricted.contains(id) == share)
        .filter(|(_, members)| match (old.min(new), old.max(new)) {
            (SHARE_ALL, SHARE_NONE) => true,
            _ if *members == 0 => !share,
            (SHARE_ALL, _) => *members > SMALL_SERVER,
            _ => *members <= SMALL_SERVER,
        })
        .map(|(id, _)| id.clone())
        .collect();
    (!affected.is_empty()).then_some((share, affected))
}

// Takes `guild_id` off the activity list (`share`) or puts it on, and returns the settings patch.
fn share_in_guild(account: &mut AccountSettings, guild_id: &str, share: bool) -> Value {
    let list = &mut account.activity_restricted_guilds;
    list.retain(|g| g != guild_id);
    if !share {
        list.push(guild_id.to_owned());
    }
    json!({ "activity_restricted_guild_ids": list })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_default_asks_about_the_servers_it_would_change() {
        let servers = [("big".to_owned(), 5000), ("small".to_owned(), 12), ("unknown".to_owned(), 0)];
        let ask = |old, new, off: &[&str]| servers_to_match(old, new, &servers, &off.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let ids = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(ask(0, SHARE_ALL, &["big"]), None, "unset is the same as all");
        assert_eq!(ask(SHARE_ALL, SHARE_SMALL, &[]), Some((false, ids(&["big", "unknown"]))));
        assert_eq!(ask(SHARE_SMALL, SHARE_NONE, &["big"]), Some((false, ids(&["small", "unknown"]))));
        assert_eq!(ask(SHARE_NONE, SHARE_ALL, &["big", "small"]), Some((true, ids(&["big", "small"]))));
        assert_eq!(ask(SHARE_SMALL, SHARE_ALL, &["small"]), None, "only large servers change");
    }

    #[test]
    fn activity_follows_the_profile_only_past_where_it_is() {
        assert_eq!(activity_to_match(3, 1, SHARE_ALL), Some(SHARE_NONE), "hiding the profile offers to hide activity");
        assert_eq!(activity_to_match(3, 1, SHARE_NONE), None, "already hidden");
        assert_eq!(activity_to_match(3, 2, SHARE_NONE), None, "activity is narrower already");
        assert_eq!(activity_to_match(1, 3, SHARE_SMALL), Some(SHARE_ALL));
    }

    #[test]
    fn servers_are_searched_and_ordered() {
        let server = |at, name: &str, joined, on| Shown { at, name: name.to_owned(), joined, on };
        let all = || vec![server(0, "Night Owls", Some(1), true), server(1, "Rust", Some(9), false), server(2, "Owl fans", None, true)];
        assert_eq!(listed(all(), "owl", Sort::Server), [0, 2]);
        assert_eq!(listed(all(), "", Sort::Newest), [1, 0, 2]);
        assert_eq!(listed(all(), "", Sort::On), [0, 2, 1]);
        assert_eq!(listed(all(), "", Sort::Off), [1, 0, 2]);
    }

    #[test]
    fn a_guild_switch_adds_or_removes_only_that_guild() {
        let mut account = AccountSettings { activity_restricted_guilds: vec!["1".into(), "2".into()], ..Default::default() };
        assert_eq!(share_in_guild(&mut account, "1", true), json!({ "activity_restricted_guild_ids": ["2"] }));
        assert_eq!(share_in_guild(&mut account, "3", false), json!({ "activity_restricted_guild_ids": ["2", "3"] }));
        assert_eq!(share_in_guild(&mut account, "3", false), json!({ "activity_restricted_guild_ids": ["2", "3"] }), "no duplicate");
        assert_eq!(share_in_guild(&mut account, "9", true), json!({ "activity_restricted_guild_ids": ["2", "3"] }), "absent stays absent");
        assert_eq!(account.activity_restricted_guilds, ["2", "3"]);
    }
}
