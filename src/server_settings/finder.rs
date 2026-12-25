// The searched lists of server settings: whose audit entries and which action, and the roles members are
// filtered by. One search box serves them all, since one list is open at a time.
use std::time::Duration;

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    component::input::{InputEvent, InputState},
    div,
};

use super::{audit, lists::AuditView};
use crate::{Waffle, discord::User, icons::Glyph, ui::{self, Icon}};

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);
// How long after asking Discord its answer is given to land before the list is drawn again.
const ANSWER_WAIT: Duration = Duration::from_millis(700);
const ASK: u32 = 25;
const SHOWN: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    AuditUser,
    AuditAction,
}

pub struct Finder {
    pub open: Option<Find>,
    pub search: Entity<InputState>,
    // Bumped by every keystroke, so only the last one asks Discord.
    typed: u64,
}

impl Finder {
    pub fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.found_typing(cx);
            }
        })
        .detach(); // lint-allow(detached-task): the subscription ends with the input entity it watches
        Finder { open: None, search, typed: 0 }
    }
}

pub(super) fn named(name: &str, query: &str) -> bool {
    name.to_lowercase().contains(&query.trim().trim_start_matches('@').to_lowercase())
}

// Members to pick from, by name, each once; ids match too.
fn people<'a>(known: impl Iterator<Item = (&'a str, &'a str)>, query: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = known.filter(|(id, name)| named(name, query) || *id == query.trim()).map(|(id, name)| (id.to_owned(), name.to_owned())).collect();
    found.sort_by_cached_key(|(id, name)| (name.to_lowercase(), id.clone()));
    found.dedup_by(|a, b| a.0 == b.0);
    found.truncate(SHOWN);
    found
}

// What an action is about.
fn action_glyph(action: u16) -> Glyph {
    match action {
        1 => Glyph::Settings,
        10..=12 => Glyph::Hashtag,
        13..=15 | 30..=32 | 121 => Glyph::Shield,
        20 => Glyph::DoorExit,
        21 | 27 => Glyph::UserMinus,
        22 | 23 => Glyph::Gavel,
        26 => Glyph::MoveTo,
        24 | 25 => Glyph::User,
        28 | 80..=82 => Glyph::Apps,
        40..=42 => Glyph::Link,
        50..=52 => Glyph::AppWindow,
        60..=62 => Glyph::Emoji,
        72 | 73 => Glyph::Trash,
        74 => Glyph::Pin,
        75 => Glyph::PinSlash,
        83..=85 => Glyph::Stage,
        90..=92 => Glyph::Sticker,
        100..=102 => Glyph::Calendar,
        110..=112 => Glyph::Thread,
        130..=132 => Glyph::Soundboard,
        140..=146 => Glyph::Bolt,
        163..=167 => Glyph::HandWaving,
        190 | 191 => Glyph::BookOpen,
        192 | 193 => Glyph::VolumeHigh,
        _ => Glyph::Info,
    }
}

impl Waffle {
    // Empties and focuses the box as a list opens.
    pub(super) fn ready_finder(&mut self, hint: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.lists().map(|l| l.finder.search.clone()) else { return };
        search.update(cx, |s, cx| {
            s.set_placeholder(hint, window, cx);
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
    }

    fn found_typing(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.lists() else { return };
        l.finder.typed += 1;
        let (typed, asks) = (l.finder.typed, l.finder.open == Some(Find::AuditUser));
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        if !asks {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| this.ask_for_members(typed, cx)).ok();
            cx.background_executor().timer(ANSWER_WAIT).await;
            this.update(cx, |_, cx| cx.notify()).ok(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
        })
        .detach(); // lint-allow(detached-task): two timers that end on their own, holding only a WeakEntity
    }

    fn ask_for_members(&self, typed: u64, cx: &App) {
        let (Some(client), Some(view)) = (&self.client, &self.server_settings) else { return };
        let query = view.lists.finder.search.read(cx).value().trim().to_owned();
        if view.lists.finder.typed == typed && !query.is_empty() {
            client.search_members(&view.guild_id, &query, ASK);
        }
    }

    fn open_find(&mut self, find: Option<Find>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.lists() else { return };
        l.finder.open = if l.finder.open == find { None } else { find };
        match l.finder.open {
            Some(Find::AuditUser) => self.ready_finder("Search Members", window, cx),
            Some(Find::AuditAction) => self.ready_finder("Search Actions", window, cx),
            None => {}
        }
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn found(&mut self, find: Find, id: Option<String>, name: String, cx: &mut Context<Self>) {
        let Some(l) = self.lists() else { return };
        l.finder.open = None;
        let mut query = std::mem::take(&mut l.audit.query);
        let mut names = std::mem::take(&mut l.audit.names);
        match find {
            Find::AuditUser => {
                if let Some(id) = &id {
                    names.users.insert(id.clone(), name);
                }
                query.user_id = id;
            }
            Find::AuditAction => query.action_type = id.and_then(|id| id.parse().ok()),
        }
        query.before = None;
        l.audit = AuditView { query, loading: true, names, ..Default::default() };
        self.load_audit(cx);
        cx.notify(); // lint-allow(global-notify): the server settings window is built by the root render over the columns, so every column's draw reads it
    }

    fn find_row(&self, find: Find, id: Option<String>, mark: AnyElement, name: String, chosen: bool, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(format!("ss-find-{}", id.as_deref().unwrap_or("all")));
        let check = chosen.then(|| Icon::new(Glyph::Checkmark).size(ui::ICON_MD).flex_none());
        ui::DropdownMenuItem::new(key, cx)
            .child(mark)
            .child(ui::line(name.clone()).flex_1())
            .children(check)
            .on_click(cx.listener(move |this, _, _, cx| this.found(find, id.clone(), name.clone(), cx)))
            .into_any_element()
    }

    pub(super) fn audit_finder(&self, find: Find, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = self.server_settings.as_ref() else { return div().into_any_element() };
        let (finder, a) = (&view.lists.finder, &view.lists.audit);
        let open = finder.open == Some(find);
        let (id, value) = match find {
            Find::AuditUser => ("ss-audit-user", a.query.user_id.as_ref().map_or_else(|| "All Users".to_owned(), |id| a.names.users.get(id).cloned().unwrap_or_else(|| "Unknown user".into()))),
            Find::AuditAction => ("ss-audit-action", a.query.action_type.and_then(|n| audit::ACTIONS.iter().find(|(a, _)| *a == n)).map_or("All Actions", |(_, l)| l).to_owned()),
        };
        let trigger = ui::Select::new(id, None, value, open, cx).on_click(cx.listener(move |this, _, window, cx| this.open_find(Some(find), window, cx)));
        let list = open.then(|| {
            let query = finder.search.read(cx).value().to_string();
            let glyph = |g: Glyph| Icon::new(g).size(ui::ICON_MD).flex_none().into_any_element();
            let mut rows = Vec::new();
            match find {
                Find::AuditUser => {
                    if named("All Users", &query) {
                        rows.push(self.find_row(find, None, glyph(Glyph::Users), "All Users".into(), a.query.user_id.is_none(), cx));
                    }
                    let faces: Vec<(String, String, Option<String>)> = {
                        let known = self.members.read(cx).by_guild.get(&view.guild_id);
                        let members = known.into_iter().flat_map(|m| m.values()).map(|u: &User| (u.id.as_str(), u.name.as_str()));
                        let entries = a.names.users.iter().map(|(id, name)| (id.as_str(), name.as_str()));
                        let face = |id: &str| known.and_then(|m| m.get(id)).map(|u| u.avatar.clone()).or_else(|| a.names.faces.get(id).cloned());
                        people(members.chain(entries), &query).into_iter().map(|(id, name)| { let face = face(&id); (id, name, face) }).collect()
                    };
                    for (id, name, face) in faces {
                        let mark = face.map_or_else(|| glyph(Glyph::User), |face| ui::Avatar::new(face, ui::AVATAR_XS).flex_none().into_any_element());
                        let chosen = a.query.user_id.as_deref() == Some(id.as_str());
                        rows.push(self.find_row(find, Some(id), mark, name, chosen, cx));
                    }
                }
                Find::AuditAction => {
                    if named("All Actions", &query) {
                        rows.push(self.find_row(find, None, glyph(Glyph::Rows), "All Actions".into(), a.query.action_type.is_none(), cx));
                    }
                    for (n, label) in audit::ACTIONS.iter().filter(|(_, label)| named(label, &query)) {
                        rows.push(self.find_row(find, Some(n.to_string()), glyph(action_glyph(*n)), (*label).to_owned(), a.query.action_type == Some(*n), cx));
                    }
                }
            }
            let this = cx.entity();
            let close = move |window: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.open_find(None, window, cx));
            let empty = if find == Find::AuditUser { "No members found" } else { "No actions found" };
            ui::Combobox::list(SharedString::from(format!("{id}-list")), &finder.search, rows, empty, ui::CONTROL_MD, close)
        });
        div().relative().w_full().child(trigger).children(list).into_any_element()
    }
}

#[cfg(debug_assertions)]
impl Waffle {
    pub(super) fn demo_find_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(Some(Find::AuditAction), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_found_once_by_name_or_id() {
        let known = [("1", "Wren"), ("2", "Bran"), ("1", "Wren"), ("3", "wrenna")];
        let ids = |q: &str| people(known.into_iter(), q).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids("wren"), ["1", "3"]);
        assert_eq!(ids("@bran"), ["2"]);
        assert_eq!(ids("3"), ["3"]);
        assert_eq!(ids(""), ["2", "1", "3"]);
    }

    #[test]
    fn every_action_has_its_own_kind_of_mark() {
        assert!(audit::ACTIONS.iter().all(|(n, _)| action_glyph(*n) != Glyph::Info));
    }
}
