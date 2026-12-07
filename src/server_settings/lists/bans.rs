// The Bans page: the loaded list, filtered as you type, and Enter to ask Discord for bans past what's loaded.
use std::collections::HashSet;

use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    component::input::{InputEvent, InputState},
};

use super::super::{
    api::Call,
    view::{failed, loading_line, plural},
};
use super::{Person, api, list, parse_ban};
use crate::{Waffle, channel_settings::Load, ui};

// Discord's own search asks for ten.
const SEARCH_LIMIT: u32 = 10;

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
        let guild_id = view.guild_id.clone();
        let bans = match &view.lists.bans {
            Load::Loading => return vec![loading_line("Loading bans…", cx)],
            Load::Failed(e) => return vec![failed("Couldn't load bans", e, cx)],
            Load::Ready(bans) => bans.clone(),
        };
        let query = view.lists.ban_search.read(cx).value();
        let search = ui::InputGroup::search("ss-ban-search", &view.lists.ban_search, cx);
        let shown = visible(&bans, &view.lists.ban_hits, &query);
        let rows: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let avatar: AnyElement = match &b.avatar {
                    Some(url) => ui::Avatar::new(url.clone(), 32.).flex_none().into_any_element(),
                    None => ui::AvatarFallback::new(&b.name, 32.).flex_none().into_any_element(),
                };
                let (g, id, label) = (guild_id.clone(), b.id.clone(), format!("Unbanned {}", b.name));
                let unban = ui::Button::new(SharedString::from(format!("ss-unban-{}", b.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Unban").on_click(cx.listener(move |this, _, _, cx| {
                    let (g2, id2, label) = (g.clone(), id.clone(), label.clone());
                    if let Some(l) = this.lists() {
                        if let Load::Ready(bans) = &mut l.bans {
                            bans.retain(|b| b.id != id2);
                        }
                        l.ban_hits.found.retain(|b| b.id != id2);
                    }
                    this.server_call(api::unban(&g, &id), move |this, r, cx| match r {
                        Ok(_) => this.offer_undo(label, api::ban(&g2, &id2, 0), cx),
                        Err(e) => {
                            this.show_toast(e, cx);
                            this.reload_server_page(super::Page::Bans, cx);
                        }
                    }, cx);
                    cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
                }));
                ui::Item::setting(SharedString::from(format!("ss-ban-{}", b.id)), i > 0, cx).child(avatar).child(ui::settings_text(b.name.clone(), Some(b.note.clone().unwrap_or_else(|| "No reason given".into())), cx)).child(unban).into_any_element()
            })
            .collect();
        let none = if bans.is_empty() {
            "Nobody is banned."
        } else if view.lists.ban_hits.loading {
            "Searching…"
        } else {
            "No bans match. Press Enter to search the whole list."
        };
        let empty = rows.is_empty().then(|| ui::settings_caption(none, cx));
        vec![search.into_any_element(), ui::settings_group(plural(bans.len() as u64, "ban", "bans"), cx).child(ui::Card::new(cx).id("ss-bans").children(rows)).children(empty).into_any_element()]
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
        self.server_call(call, move |this, r, cx| {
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
