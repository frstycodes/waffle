// Discord's threads browser: the channel's joined threads, its other active ones, then the older (archived) ones
// loaded a page at a time, with a name search over all of them.
use std::collections::HashMap;

use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window,
    component::{
        ActiveTheme,
        input::{InputEvent, InputState},
    },
    div,
    prelude::*,
};

use crate::ui::Icon;
use crate::{
    RightPanel, Waffle,
    discord::{Channel, Message, Method, parse_message, parse_thread},
    icons::Glyph,
    illustration::Illustration,
    palette,
    part::Column,
    ui::{self, RowHeight},
};

// Discord asks for older threads 25 at a time.
const PAGE: usize = 25;
// Faces beside a thread before a "+N".
const FACES: usize = 4;

// How far past its edges the server's list lays out rows.
const OVERDRAW: f32 = 300.;

pub(crate) struct ThreadsBrowser {
    // The channel whose threads these are, or the server's id when `whole_server`.
    channel_id: String,
    // "All Active Threads": every channel's active threads in one list, with no older ones and no search.
    whole_server: bool,
    pub(super) list: gpui_kit::ListState,
    // Made the first time the panel draws, which has the window the input needs.
    search: Option<(Entity<InputState>, Subscription)>,
    // lint-allow(unbounded-growth): a page of 25 per press of Show more, and the whole browser drops when the panel shows anything else.
    archived: Vec<Channel>,
    has_more: bool,
    loading: bool,
    failed: bool,
    // The threads whose names match what was searched for: Some from the moment a search is sent.
    found: Option<Found>,
    // The newest message of threads we hold no feed for, as the lists answer them.
    // lint-allow(unbounded-growth): one message per listed thread, dropped with the browser.
    latest: HashMap<String, Message>,
}

struct Found {
    query: String,
    threads: Vec<Channel>,
    loading: bool,
    failed: bool,
}

impl ThreadsBrowser {
    pub(crate) fn new(channel_id: String) -> Self {
        Self { channel_id, whole_server: false, list: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, gpui_kit::px(OVERDRAW)), search: None, archived: Vec::new(), has_more: false, loading: false, failed: false, found: None, latest: HashMap::new() }
    }

    pub(super) fn of_server(guild_id: String) -> Self {
        Self { whole_server: true, ..Self::new(guild_id) }
    }

    // The server whose every active thread this lists.
    pub(crate) fn server(&self) -> Option<&str> {
        self.whole_server.then_some(self.channel_id.as_str())
    }

    // The open channel is another one: the lists are for the channel it was opened on.
    pub(crate) fn follows_other(&self, channel_id: &str) -> bool {
        self.channel_id != channel_id
    }

    fn remember(&mut self, body: &serde_json::Value) {
        for message in body["most_recent_messages"].as_array().into_iter().flatten().filter_map(parse_message) {
            self.latest.insert(message.channel_id.clone(), message);
        }
    }
}

impl Waffle {
    pub(crate) fn threads_browser(&self) -> Option<&ThreadsBrowser> {
        match &self.right_panel {
            RightPanel::Threads(browser) => Some(browser),
            _ => None,
        }
    }

    fn threads_browser_mut(&mut self) -> Option<&mut ThreadsBrowser> {
        match &mut self.right_panel {
            RightPanel::Threads(browser) => Some(browser),
            _ => None,
        }
    }

    // The browser opened on the open channel, its older threads on their way.
    pub(crate) fn open_threads_browser(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.as_ref().map(|c| c.id.clone()) else { return };
        self.show_panel(RightPanel::Threads(Box::new(ThreadsBrowser::new(channel))), cx);
        self.load_older_threads(cx);
    }

    // The search box, made on the panel's first draw: the input needs a window, which opening the panel from a
    // notice link doesn't have.
    pub(crate) fn ensure_threads_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.threads_browser().is_some_and(|b| b.search.is_none() && !b.whole_server) {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search for Thread Name"));
        let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
            InputEvent::Change if input.read(cx).value().trim().is_empty() => this.clear_thread_search(cx),
            InputEvent::PressEnter { .. } => this.search_threads(input.read(cx).value().trim().to_owned(), cx),
            _ => {}
        });
        input.update(cx, |state, cx| state.focus(window, cx));
        if let Some(browser) = self.threads_browser_mut() {
            browser.search = Some((input, subscription));
        }
    }

    fn clear_thread_search(&mut self, cx: &mut Context<Self>) {
        let Some(browser) = self.threads_browser_mut().filter(|b| b.found.is_some()) else { return };
        browser.found = None;
        self.redraw(Column::Panel, cx);
    }

    // Discord's `threads/search?name=`, sent on Enter.
    fn search_threads(&mut self, query: String, cx: &mut Context<Self>) {
        let (Some(client), Some(browser)) = (self.client.clone(), self.threads_browser_mut()) else { return };
        if query.is_empty() || browser.found.as_ref().is_some_and(|f| f.query == query && f.loading) {
            return;
        }
        let channel_id = browser.channel_id.clone();
        browser.found = Some(Found { query: query.clone(), threads: Vec::new(), loading: true, failed: false });
        let guild_id = self.guild_id.clone().unwrap_or_default();
        self.redraw(Column::Panel, cx);
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, search_path(&channel_id, &query), None).await;
            this.update(cx, |this, cx| {
                let Some(browser) = this.threads_browser_mut().filter(|b| b.channel_id == channel_id) else { return };
                let Some(found) = browser.found.as_mut().filter(|f| f.query == query) else { return };
                found.loading = false;
                match result {
                    Ok(body) => {
                        found.threads = body["threads"].as_array().into_iter().flatten().filter_map(|t| parse_thread(t, &guild_id)).collect();
                        browser.remember(&body);
                    }
                    Err(_) => found.failed = true,
                }
                this.redraw(Column::Panel, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends when Discord answers the one request, and holds only a weak handle
    }

    // The next page of archived threads, newest activity first.
    pub(crate) fn load_older_threads(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(browser) = self.threads_browser_mut().filter(|b| !b.loading) else { return };
        browser.loading = true;
        browser.failed = false;
        let (channel_id, offset) = (browser.channel_id.clone(), browser.archived.len());
        let guild_id = self.guild_id.clone().unwrap_or_default();
        self.redraw(Column::Panel, cx);
        cx.spawn(async move |this, cx| {
            let result = client.call(Method::GET, older_path(&channel_id, offset), None).await;
            this.update(cx, |this, cx| {
                let Some(browser) = this.threads_browser_mut().filter(|b| b.channel_id == channel_id) else { return };
                browser.loading = false;
                match result {
                    Ok(body) => {
                        let known: Vec<String> = browser.archived.iter().map(|t| t.id.clone()).collect();
                        let fresh = body["threads"].as_array().into_iter().flatten().filter_map(|t| parse_thread(t, &guild_id)).filter(|t| !known.contains(&t.id));
                        browser.archived.extend(fresh);
                        browser.has_more = body["has_more"].as_bool().unwrap_or(false);
                        browser.remember(&body);
                    }
                    Err(_) => browser.failed = true,
                }
                this.redraw(Column::Panel, cx);
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): ends when Discord answers the one request, and holds only a weak handle
    }

    // Create, in the browser's head and its empty state: a thread of the open channel.
    pub(crate) fn can_create_thread(&self, channel: &Channel) -> bool {
        let (public, private) = self.new_thread_kinds(channel);
        public || private
    }

    pub(crate) fn threads_body(&self, browser: &ThreadsBrowser, cx: &mut Context<Self>) -> AnyElement {
        if browser.whole_server {
            return self.server_threads_body(browser, cx);
        }
        let (Some(channel), Some(guild)) = (self.channel.as_ref(), self.guild()) else { return self.threads_empty(None, cx) };
        let search = browser.search.as_ref().map(|(input, _)| ui::InputGroup::search("threads-search", input, cx));
        let now = chrono::Utc::now().timestamp_millis();
        let lists = match &browser.found {
            Some(found) => self.found_threads(browser, found, now, cx),
            None => {
                let in_channel = |t: &&Channel| t.parent_id.as_ref() == Some(&channel.id);
                let active = guild.threads.iter().filter(in_channel).filter(|t| !t.thread.as_ref().is_some_and(|m| m.archived));
                let mut active: Vec<&Channel> = active.collect();
                active.sort_by_key(|t| std::cmp::Reverse(last_active(t))); // lint-allow(render-work): one channel's active threads, few of the thousand a server may hold; their order changes with every message in them
                let (joined, other): (Vec<&Channel>, Vec<&Channel>) = active.into_iter().partition(|t| t.thread.as_ref().is_some_and(|m| m.joined));
                let older: Vec<&Channel> = browser.archived.iter().filter(|t| !joined.iter().chain(&other).any(|a| a.id == t.id)).collect();
                self.thread_sections(browser, channel, [("joined threads", joined), ("other active threads", other), ("older threads", older)], now, cx)
            }
        };
        ui::col().gap_0p5().children(search.map(|s| div().pb_2().child(s))).child(lists).into_any_element()
    }

    fn found_threads(&self, browser: &ThreadsBrowser, found: &Found, now: i64, cx: &mut Context<Self>) -> AnyElement {
        if found.loading {
            return ui::row().h_12().justify_center().text_color(palette::faint(cx)).child("Searching").into_any_element();
        }
        if found.failed {
            let query = found.query.clone();
            let retry = ui::Button::retry("threads-search-retry").on_click(cx.listener(move |this, _, _, cx| this.search_threads(query.clone(), cx)));
            return ui::Alert::load_failed("Couldn't search the threads", "Check your connection and try again.", cx).child(retry).into_any_element();
        }
        if found.threads.is_empty() {
            return ui::Empty::new("threads-no-match", Illustration::ForumEmpty, "There are no threads.", format!("Nothing is named like \"{}\".", found.query), cx).into_any_element();
        }
        let people = self.people_known(cx);
        // lint-allow(unvirtualized-list): a name search's hits, which Discord answers a page at a time, a few dozen at most.
        ui::col().gap_0p5().children(found.threads.iter().map(|t| self.thread_row(t, browser.latest.get(&t.id), None, &people, now, cx))).into_any_element()
    }

    fn thread_sections(&self, browser: &ThreadsBrowser, channel: &Channel, sections: [(&str, Vec<&Channel>); 3], now: i64, cx: &mut Context<Self>) -> AnyElement {
        let none = sections.iter().all(|(_, threads)| threads.is_empty());
        if none && browser.loading {
            return ui::row().h_12().justify_center().text_color(palette::faint(cx)).child("Loading").into_any_element();
        }
        let retry = |cx: &mut Context<Self>| ui::Button::retry("threads-retry").on_click(cx.listener(|this, _, _, cx| this.load_older_threads(cx)));
        if none && browser.failed {
            let retry = retry(cx);
            return ui::Alert::load_failed("Couldn't load the threads", "Check your connection and try again.", cx).child(retry).into_any_element();
        }
        if none {
            return self.threads_empty(Some(channel), cx);
        }
        let people = self.people_known(cx);
        let mut out = ui::col().gap_0p5();
        for (label, threads) in sections {
            if threads.is_empty() {
                continue;
            }
            let label = match label {
                "older threads" => label.to_owned(),
                _ => format!("{} {label}", threads.len()),
            };
            // lint-allow(unvirtualized-list): one channel's threads: its active ones (Discord caps a server at a thousand, few channels near it) and the archived pages loaded so far, a few hundred at most.
            out = out.child(crate::panel::group_label(label, cx)).children(threads.into_iter().map(|t| self.thread_row(t, browser.latest.get(&t.id), None, &people, now, cx)));
        }
        let more = (browser.has_more && !browser.failed).then(|| {
            ui::Button::new("threads-more")
                .variant(ui::ButtonVariant::Secondary)
                .child(if browser.loading { "Loading" } else { "Show More" })
                .disabled(browser.loading)
                .on_click(cx.listener(|this, _, _, cx| this.load_older_threads(cx)))
        });
        let failed = browser.failed.then(|| {
            let retry = retry(cx);
            ui::Alert::load_failed("Couldn't load older threads", "Check your connection and try again.", cx).child(retry)
        });
        out.children(failed).children(more.map(|b| ui::row().justify_center().py_2().child(b))).into_any_element()
    }

    fn threads_empty(&self, channel: Option<&Channel>, cx: &mut Context<Self>) -> AnyElement {
        let create = channel.filter(|c| self.can_create_thread(c)).cloned().map(|channel| {
            ui::Button::new("threads-empty-create").variant(ui::ButtonVariant::Default).child("Create Thread").on_click(cx.listener(move |this, _, window, cx| this.open_create_thread(channel.clone(), window, cx)))
        });
        ui::Empty::new("threads-empty", Illustration::ForumEmpty, "There are no threads.", "Stay focused on a conversation with a thread - a temporary text channel.", cx).children(create).into_any_element()
    }

    pub(crate) fn threads_head(&self, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let server = self.threads_browser().is_some_and(|b| b.whole_server);
        let create = self.channel.clone().filter(|c| !server && self.can_create_thread(c)).map(|channel| {
            ui::Button::new("threads-create").variant(ui::ButtonVariant::Default).size(ui::ButtonSize::Sm).child("Create").on_click(cx.listener(move |this, _, window, cx| this.open_create_thread(channel.clone(), window, cx)))
        });
        let close = ui::Button::new("close-side-list").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).child(super::thread::pane_glyph(Glyph::X)).tooltip_text("Close").occlude().on_click(cx.listener(|this, _, _, cx| this.close_panel(cx)));
        Some(
            self.panel_frame(cx)
                .child(Icon::new(Glyph::Thread).size(ui::ICON_LG).flex_none().text_color(palette::muted(cx)))
                .child(ui::line(if server { "All Active Threads" } else { "Threads" }).flex_1().text_size(ui::TEXT_MD).font_weight(FontWeight::SEMIBOLD))
                .children(create)
                .child(close),
        )
    }

    // A thread's name over its latest message, when this app has it, or who started it and how long ago it was last
    // active, with a few of its members at the end. `place` names its channel, in a list that spans several.
    pub(super) fn thread_row(&self, thread: &Channel, latest: Option<&Message>, place: Option<&str>, people: &People, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let meta = thread.thread.clone().unwrap_or_default();
        let last = self.feeds.get(&thread.id).and_then(|f| f.messages.last()).or(latest);
        let since = |id: &str| ui::ago_within_month(now - crate::system_message::snowflake_ms(id) as i64);
        let dark = cx.theme().is_dark();
        let ink = |user: &str| self.role_color(self.guild_id.as_ref(), user, None, dark, cx).unwrap_or(palette::strong(cx));
        let place = place.map(|name| ui::line(format!("#{name} •")).flex_none().max_w(gpui_kit::relative(0.4)));
        let line = match last {
            Some(message) => ui::row()
                .gap_1()
                .children(place)
                .child(ui::Avatar::new(message.author.avatar.clone(), ui::AVATAR_XS).flex_none())
                .child(ui::line(format!("{}:", people.name(&message.author))).flex_none().max_w(gpui_kit::relative(0.4)).font_weight(FontWeight::MEDIUM).text_color(ink(&message.author.id)))
                .child(ui::line(message.content.clone()).flex_1())
                .child(div().flex_none().child(format!("• {}", since(&message.id)))),
            None => {
                let ago = since(thread.last_message_id.as_deref().unwrap_or(&thread.id));
                let active = if meta.archived { format!("Last active {ago}") } else { ago.clone() };
                let starter = meta.owner_id.as_deref().and_then(|id| people.0.get(id));
                let text = match starter {
                    Some(user) => ui::row().gap_1().child(div().flex_none().child("Started by")).child(ui::line(user.name.clone()).flex_none().max_w(gpui_kit::relative(0.5)).font_weight(FontWeight::MEDIUM).text_color(ink(&user.id))).child(ui::line(format!("• {active}")).flex_1()),
                    None => ui::row().child(ui::line(format!("No recent messages • {ago}"))),
                };
                ui::row().gap_1().children(place).child(text.flex_1())
            }
        };
        let faces: Vec<ui::Entry> = meta.member_ids.iter().filter_map(|id| people.0.get(id)).map(|u| ui::Entry::person(u.avatar.clone(), u.name.clone())).collect();
        let surface = palette::surface(palette::Level::Sidebar, cx);
        let faces = (!faces.is_empty()).then(|| ui::AvatarGroup::listed(SharedString::from(format!("thread-faces-{}", thread.id)), "Members", faces, FACES, ui::AVATAR_XS, surface, palette::selected(cx), palette::strong(cx)));
        let glyph = if thread.raw_type == crate::thread_state::PRIVATE_THREAD { Glyph::HashtagLock } else { Glyph::Thread };
        let open = thread.clone();
        let (menu, guild_id) = (thread.clone(), self.guild_id.clone().unwrap_or_default());
        ui::Item::new(SharedString::from(format!("thread-row-{}", thread.id)), thread.name.clone(), cx)
            .lead(Icon::new(glyph).size(ui::ICON_LG).text_color(palette::muted(cx)))
            .subtitle(line.text_color(palette::muted(cx)))
            .height(RowHeight::Tall)
            .when_some(faces, |row, faces| row.trailing(faces))
            .on_click(cx.listener(move |this, _, window, cx| this.open_listed_thread(open.clone(), window, cx)))
            .on_mouse_down(gpui_kit::MouseButton::Right, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_thread_menu(menu.clone(), guild_id.clone(), e.position, cx)))
            .into_any_element()
    }

    // Beside its channel; from the server's list that channel opens first.
    fn open_listed_thread(&mut self, thread: Channel, window: &mut Window, cx: &mut Context<Self>) {
        // A post opens over its forum, as from the forum's own list.
        if self.is_post(&thread) {
            return self.follow_thread_full(thread, window, cx);
        }
        if self.threads_beside() != window.modifiers().shift
            && let Some(parent) = self.thread_home(&thread).filter(|p| self.channel.as_ref().is_none_or(|c| c.id != p.id)).cloned()
        {
            self.open_channel(parent, window, cx);
        }
        self.follow_thread(thread, window, cx);
    }

    // Everyone the lists may name, looked up once for all their rows.
    pub(super) fn people_known(&self, cx: &gpui_kit::App) -> People {
        People(self.known_users(cx).into_iter().map(|u| (u.id.clone(), u)).collect())
    }
}

pub(super) struct People(HashMap<String, crate::discord::User>);

impl People {
    // As this server calls them, where we know it.
    fn name(&self, user: &crate::discord::User) -> String {
        self.0.get(&user.id).unwrap_or(user).name.clone()
    }
}

// When a thread was last written in, for putting the newest first.
pub(super) fn last_active(thread: &Channel) -> u64 {
    let id = thread.last_message_id.as_deref().unwrap_or(&thread.id);
    id.parse().unwrap_or(0)
}

// Discord's archived pages: newest message first, 25 at a time from `offset`.
fn older_path(channel_id: &str, offset: usize) -> String {
    format!("/channels/{channel_id}/threads/search?archived=true&sort_by=last_message_time&sort_order=desc&limit={PAGE}&offset={offset}")
}

fn search_path(channel_id: &str, query: &str) -> String {
    let mut url = reqwest::Url::parse("https://x/").expect("static URL");
    url.query_pairs_mut().append_pair("name", query).append_pair("tag_setting", "match_some");
    format!("/channels/{channel_id}/threads/search?{}", url.query().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_pages_walk_by_offset() {
        assert_eq!(older_path("7", 50), "/channels/7/threads/search?archived=true&sort_by=last_message_time&sort_order=desc&limit=25&offset=50");
    }

    #[test]
    fn the_name_is_encoded() {
        assert_eq!(search_path("7", "movie night&co"), "/channels/7/threads/search?name=movie+night%26co&tag_setting=match_some");
    }
}
