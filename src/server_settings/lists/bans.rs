// The Bans page: the loaded list, filtered as you type, and Enter to ask Discord for bans past what's loaded.
use std::collections::HashSet;

use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    component::input::{InputEvent, InputState},
};

use super::super::{
    api::Call,
    view::{failed, loading_rows},
};
use super::{Person, list, parse_ban};
use crate::{Waffle, channel_settings::Load, ui};

// Discord's own search asks for ten.
const SEARCH_LIMIT: u32 = 10;

// How many bans show at first, and how many more each time.
pub(super) const SHOWN: usize = 100;
// How many Discord sends at a time.
const PAGE: usize = 1000;

/// How much of the ban list shows, and where the next thousand starts.
pub struct Pages {
    pub shown: usize,
    pub after: Option<String>,
    pub loading: bool,
}

impl Default for Pages {
    fn default() -> Self {
        Pages { shown: SHOWN, after: None, loading: false }
    }
}

impl super::Lists {
    // Another page of Discord's list, which runs by user id. A short one is the last.
    pub(super) fn add_bans(&mut self, body: &serde_json::Value) {
        let page: Vec<Person> = body.as_array().into_iter().flatten().filter_map(parse_ban).collect();
        self.ban_pages.after = next_page(&page);
        let Load::Ready(bans) = &mut self.bans else { return };
        let have: HashSet<String> = bans.iter().map(|b| b.id.clone()).collect();
        bans.extend(page.into_iter().filter(|b| !have.contains(&b.id)));
    }
}

/// What the last Enter found: the bans Discord's search returned for `query`.
#[derive(Default)]
pub struct Hits {
    query: String,
    pub found: Vec<Person>,
    pub loading: bool,
}

pub(super) fn watch(input: &Entity<InputState>, cx: &mut Context<Waffle>) {
    cx.subscribe(input, |this, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::PressEnter { .. }) {
            this.search_bans(cx);
        }
    })
    .detach(); // lint-allow(detached-task): the subscription ends when the input entity it watches is dropped with the settings state
}

impl Waffle {
    pub(super) fn ss_bans_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let bans = match &view.lists.bans {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(e) => return vec![failed("Couldn't load bans", e, cx)],
            Load::Ready(bans) => bans.clone(),
        };
        let query = view.lists.ban_search.read(cx).value();
        let search = ui::InputGroup::search("ss-ban-search", &view.lists.ban_search, cx);
        let shown = visible(&bans, &view.lists.ban_hits, &query);
        let rows: Vec<AnyElement> = shown
            .iter()
            .take(view.lists.ban_pages.shown)
            .enumerate()
            .map(|(i, b)| {
                let avatar: AnyElement = match &b.avatar {
                    Some(url) => ui::Avatar::new(url.clone(), 32.).flex_none().into_any_element(),
                    None => ui::AvatarFallback::new(&b.name, 32.).flex_none().into_any_element(),
                };
                let ban = b.clone();
                let row = ui::Item::setting(SharedString::from(format!("ss-ban-{}", b.id)), i > 0, cx).child(avatar).child(ui::settings_text(b.name.clone(), Some(b.note.clone().unwrap_or_else(|| "No reason given".into())), cx)).child(ui::Icon::new(crate::icons::Glyph::ChevronRight).size(ui::ICON_MD));
                ui::settings_choice(row, cx).on_click(cx.listener(move |this, _, _, cx| this.open_ban_card(ban.clone(), cx))).into_any_element()
            })
            .collect();
        let none = if view.lists.ban_hits.loading {
            "Searching…"
        } else if !query.trim().is_empty() && view.lists.ban_hits.query == query.trim() {
            "We looked as hard as we could, but no banned users were found matching that search."
        } else {
            "No bans match. Press Enter to search the whole list."
        };
        if bans.is_empty() {
            return vec![ui::Empty::new("ss-bans-none", crate::mascot::Mood::Idle, "No Bans", "You haven't banned anybody... but if and when you must, do not hesitate!", cx).into_any_element()];
        }
        let pages = &view.lists.ban_pages;
        let more = (shown.len() > pages.shown || (query.trim().is_empty() && pages.after.is_some())).then(|| ui::row().child(ui::Button::new("ss-bans-more").variant(ui::ButtonVariant::Secondary).loading(pages.loading.then_some("Loading")).child("Show more").on_click(cx.listener(|this, _, _, cx| this.more_bans(cx)))));
        let intro = "Bans by default are by account and IP. A user can circumvent an IP ban by using a proxy. Ban circumvention can be made very hard by enabling phone verification in Safety Setup.";
        let total = format!("{}{}", bans.len(), if pages.after.is_some() { "+" } else { "" });
        let empty = rows.is_empty().then(|| ui::settings_caption(none, cx));
        vec![ui::settings_caption(intro, cx).into_any_element(), search.into_any_element(), ui::settings_group(format!("Server Ban List ({total})"), cx).child(ui::Card::new(cx).id("ss-bans").children(rows)).children(empty).children(more).into_any_element()]
    }

    fn search_bans(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &mut self.server_settings else { return };
        let query = view.lists.ban_search.read(cx).value().trim().to_owned();
        let (name, ids) = split_query(&query);
        if name.is_none() && ids.is_empty() {
            view.lists.ban_hits = Hits::default();
            return;
        }
        view.lists.ban_hits = Hits { query: query.clone(), found: Vec::new(), loading: true };
        let call = search_call(&view.guild_id, name.as_deref(), &ids);
        self.settings_call(call, move |this, r, cx| {
            let Some(l) = this.lists().filter(|l| l.ban_hits.query == query) else { return };
            l.ban_hits.loading = false;
            match list(r, parse_ban) {
                Load::Ready(found) => l.ban_hits.found = found,
                Load::Failed(e) => this.show_toast(e, cx),
                Load::Loading => {}
            }
        }, cx);
    }
}

// Where the next page starts, when this one came full.
fn next_page(page: &[Person]) -> Option<String> {
    page.last().filter(|_| page.len() >= PAGE).map(|b| b.id.clone())
}

// Discord reads the box as comma-separated terms: snowflakes search by id, the first of the rest by name.
fn split_query(input: &str) -> (Option<String>, Vec<String>) {
    let (ids, names): (Vec<&str>, Vec<&str>) = input.split(',').map(str::trim).filter(|t| !t.is_empty()).partition(|t| (17..=20).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()));
    (names.first().map(|n| (*n).to_owned()), ids.into_iter().map(str::to_owned).collect())
}

// Not verified: that `user_ids` goes as a repeated key (Discord's client sends an array; its encoding wasn't read).
fn search_call(guild_id: &str, name: Option<&str>, ids: &[String]) -> Call {
    let mut url = reqwest::Url::parse("https://x/").expect("static URL");
    url.set_path(&format!("guilds/{guild_id}/bans/search"));
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("limit", &SEARCH_LIMIT.to_string());
        if let Some(name) = name {
            q.append_pair("query", name);
        }
        for id in ids {
            q.append_pair("user_ids", id);
        }
    }
    let path = format!("{}?{}", url.path(), url.query().unwrap_or_default());
    Call::new(reqwest::Method::GET, path, None)
}

// Loaded bans matching the box by name or id, then whatever Discord's search found for exactly this text.
fn visible(bans: &[Person], hits: &Hits, query: &str) -> Vec<Person> {
    let needle = query.trim().to_lowercase();
    let mut shown: Vec<Person> = bans.iter().filter(|b| needle.is_empty() || b.name.to_lowercase().contains(&needle) || b.id.contains(&needle)).cloned().collect();
    if hits.query == query.trim() {
        let have: HashSet<String> = shown.iter().map(|b| b.id.clone()).collect();
        shown.extend(hits.found.iter().filter(|b| !have.contains(&b.id)).cloned());
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, name: &str) -> Person {
        Person { id: id.into(), name: name.into(), avatar: None, note: None }
    }

    #[test]
    fn query_splits_ids_from_the_name() {
        let (name, ids) = split_query("mira, 123456789012345678 ,theo");
        assert_eq!((name.as_deref(), ids), (Some("mira"), vec!["123456789012345678".to_owned()]));
        assert_eq!(split_query(" , "), (None, vec![]));
    }

    #[test]
    fn a_full_page_says_where_the_next_starts() {
        let ban = |n: usize| serde_json::json!({ "user": { "id": n.to_string(), "username": "x" } });
        let full: serde_json::Value = (0..PAGE).map(ban).collect();
        let ids: Vec<Person> = full.as_array().unwrap().iter().filter_map(parse_ban).collect();
        assert_eq!(next_page(&ids).as_deref(), Some("999"));
        assert_eq!(next_page(&ids[..10]), None);
    }

    #[test]
    fn search_path_is_encoded() {
        assert_eq!(search_call("9", Some("a b&c"), &["1".into()]).path, "/guilds/9/bans/search?limit=10&query=a+b%26c&user_ids=1");
    }

    #[test]
    fn search_hits_join_the_loaded_matches_once() {
        let bans = [person("1", "mira"), person("2", "theo")];
        let hits = Hits { query: "zed".into(), found: vec![person("3", "zed"), person("2", "theo")], loading: false };
        assert_eq!(visible(&bans, &hits, "zed").iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["3", "2"]);
        assert_eq!(visible(&bans, &hits, "the").len(), 1, "hits belong to the text they were searched for");
        assert_eq!(visible(&bans, &hits, "").len(), 2);
    }
}
