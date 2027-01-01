// Discord's Friends page: the filter tabs, a search over the open one, and the people in it.
use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::{AnyElement, App, Context, Div, Entity, FontWeight, Hsla, SharedString, Subscription, WeakEntity, Window, WindowControlArea, div, prelude::*, px, uniform_list, ScrollStrategy, UniformListScrollHandle};
use serde_json::json;

use super::FriendsTab;
use crate::{
    SearchState, Waffle,
    discord::{Method, Relation, Relationship, Status, User},
    icons::Glyph,
    illustration::Illustration,
    layout::avatar_with_status,
    palette,
    part::Column,
    ui::{self, Icon, Squircle},
};

const FACE: f32 = 32.;
// Discord offers to clear the requests you've received from this many up.
const CLEAR_ALL_FROM: usize = 5;
const OTHER_REQUESTS_HEIGHT: f32 = 320.;

pub(crate) struct FriendsUi {
    pub(crate) search: Entity<SearchState>,
    // Requests whose note you asked to read.
    // lint-allow(unbounded-growth): one id per request note opened by hand this session
    notes_shown: HashSet<String>,
    pub(super) suggestions: Vec<super::suggestions::Suggestion>,
    pub(super) scroll: UniformListScrollHandle,
    pending_scroll: gpui_kit::ScrollHandle,
    pub(crate) games: crate::user_menu::game_friends::GameFriends,
    _searching: Subscription,
}

impl FriendsUi {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Waffle>) -> Self {
        let search = cx.new(|cx| SearchState::new(window, cx).placeholder("Search"));
        let _searching = cx.observe(&search, |this, _, cx| this.redraw(Column::Main, cx));
        Self { search, notes_shown: HashSet::new(), suggestions: Vec::new(), scroll: UniformListScrollHandle::new(), pending_scroll: Default::default(), games: Default::default(), _searching }
    }
}

// The name, nickname or username holds what's typed.
fn matches(r: &Relationship, query: &str) -> bool {
    let named = |name: &str| name.to_lowercase().contains(query);
    query.is_empty() || named(&r.user.name) || named(&r.user.username) || r.nickname.as_deref().is_some_and(named)
}

fn shown_name(r: &Relationship) -> &str {
    r.nickname.as_deref().filter(|_| r.kind == Relation::Friend).unwrap_or(&r.user.name)
}

// The tab Friends lands on: Online means nothing without a friend, so then it's the requests waiting on you, or
// adding someone.
fn landing(tab: FriendsTab, friends: bool, requests: bool) -> FriendsTab {
    match tab {
        FriendsTab::Online if !friends && requests => FriendsTab::Pending,
        FriendsTab::Online if !friends => FriendsTab::AddFriend,
        _ => tab,
    }
}

// By name; requests you've received newest first.
fn sort(people: &mut [Relationship]) {
    people.sort_by(|a, b| match (a.kind, b.kind) {
        (Relation::Incoming, Relation::Incoming) => b.since.cmp(&a.since),
        _ => shown_name(a).to_lowercase().cmp(&shown_name(b).to_lowercase()),
    });
}

impl Waffle {
    fn people_in(&self, tab: FriendsTab, cx: &App) -> Vec<Relationship> {
        let online = |id: &str| self.presences.read(cx).get(id).is_some_and(|p| p.status != Status::Offline);
        let shown = |r: &&Relationship| match tab {
            FriendsTab::Online => r.kind == Relation::Friend && online(&r.user.id),
            FriendsTab::All => r.kind == Relation::Friend,
            FriendsTab::Pending => matches!(r.kind, Relation::Incoming | Relation::Outgoing) && !self.filtered_request(r),
            FriendsTab::Blocked => r.kind == Relation::Blocked,
            FriendsTab::Suggestions | FriendsTab::AddFriend => false,
        };
        let mut people: Vec<Relationship> = self.relationships.iter().filter(shown).cloned().collect();
        sort(&mut people);
        people
    }

    pub(crate) fn friends_tab_shown(&self) -> FriendsTab {
        // Nothing is known about your friends until Discord answers.
        let friends = self.gateway_session.is_empty() || self.relationships.iter().any(|r| r.kind == Relation::Friend);
        landing(self.friends_tab, friends, self.incoming_requests().next().is_some())
    }

    fn show_friends_tab(&mut self, tab: FriendsTab, cx: &mut Context<Self>) {
        self.friends_tab = tab;
        self.add_friend_result = None;
        self.redraw(Column::Main, cx);
        self.redraw(Column::Panel, cx);
    }

    pub(crate) fn render_home(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.friends_tab_shown();
        let pending = self.incoming_requests().count() as u32;
        let has = |kinds: &[Relation]| self.relationships.iter().any(|r| kinds.contains(&r.kind));
        let mut tabs = Vec::new();
        if tab == FriendsTab::Online || has(&[Relation::Friend]) {
            tabs.push((FriendsTab::Online, ui::Tab::new("Online")));
        }
        tabs.push((FriendsTab::All, ui::Tab::new("All")));
        if tab == FriendsTab::Pending || has(&[Relation::Incoming, Relation::Outgoing]) {
            tabs.push((FriendsTab::Pending, ui::Tab::new("Pending").count((pending > 0).then_some(pending))));
        }
        // There only while Discord has someone to suggest.
        let suggested = self.friends.suggestions.len() as u32;
        if suggested > 0 || tab == FriendsTab::Suggestions {
            tabs.push((FriendsTab::Suggestions, ui::Tab::new("Suggestions").count((suggested > 0).then_some(suggested))));
        }
        tabs.extend([(FriendsTab::Blocked, ui::Tab::new("Blocked")), (FriendsTab::AddFriend, ui::Tab::new("Add friend").accent())]);
        let (order, items): (Vec<FriendsTab>, Vec<ui::Tab>) = tabs.into_iter().unzip();
        let selected = order.iter().position(|t| *t == tab).unwrap_or_default();
        let this = cx.entity().downgrade();
        let tabs = ui::ToggleGroup::new("friends-tabs").items(&items).value(selected).on_value_change(move |i, window, cx| {
            this.update(cx, |this, cx| {
                this.friends.search.update(cx, |state, cx| state.set_value("", window, cx));
                this.show_friends_tab(order[i], cx);
            })
            .ok();
        });
        let new_group = ui::Button::new("new-group-dm").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::IconSm).icon(Glyph::ThreadNew).tooltip_text("New Group DM").occlude().on_click(cx.listener(|this, _, window, cx| this.open_group_picker(None, window, cx)));
        let header = ui::row()
            .occlude()
            .h(px(crate::layout::HEADER_HEIGHT))
            .pl_4()
            .pr_3()
            .gap_3()
            .window_control_area(WindowControlArea::Drag)
            .child(
                ui::row()
                    .gap_2()
                    .pr_3()
                    .border_r_1()
                    .border_color(palette::line_strong(cx))
                    .whitespace_nowrap()
                    .text_size(ui::TEXT_MD)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette::strong(cx))
                    .child(Icon::new(Glyph::Users).size(ui::ICON_XL).text_color(palette::faint(cx)))
                    .child("Friends"),
            )
            .child(div().min_w_0().overflow_hidden().occlude().child(tabs))
            .child(ui::row().flex_1().justify_end().child(new_group).child(self.caption_clearance(true)))
            .map(|bar| ui::drag_through(bar, None));
        let body = match tab {
            FriendsTab::AddFriend => ui::ScrollArea::fading("add-friend-page", div().size_full().pt_4().px_4().pb_6().child(self.add_friend_page(cx))).flex_1().into_any_element(),
            FriendsTab::Suggestions if suggested > 0 => self.suggestions_body(window, cx),
            _ => self.friends_body(tab, window, cx),
        };
        // The main view's header never takes a hairline.
        ui::col()
            .min_h_0()
            .relative()
            .flex_1()
            .h_full()
            .bg(crate::material::sidebar_fill(cx))
            .text_color(palette::text(cx))
            .text_size(ui::TEXT_SM)
            .child(ui::list_header().child(header))
            .children(self.notice_bar(cx))
            .child(ui::SidebarInset::beside(ui::SidebarInset::new(cx).child(body), self.active_now_column(window, cx).map(IntoElement::into_any_element)))
            .into_any_element()
    }

    // The search field over the tab's people, or what the tab says when it has none.
    fn friends_body(&self, tab: FriendsTab, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let everyone = self.people_in(tab, cx);
        let others = match tab {
            FriendsTab::Pending => self.other_requests_link(cx),
            FriendsTab::Blocked => self.ignored_link(cx),
            _ => None,
        };
        let page = ui::col().flex_1().min_h_0().pt_4().px_4();
        if everyone.is_empty() {
            return page.gap_4().pb_6().child(self.friends_empty(tab, cx)).children(others).into_any_element();
        }
        let query = self.friends.search.read(cx).value().trim().to_lowercase();
        let people: Vec<Relationship> = everyone.into_iter().filter(|r| matches(r, &query)).collect();
        let search = ui::InputGroup::search("friends-search", &self.friends.search, cx);
        let list = match tab {
            _ if people.is_empty() => nobody_found(cx),
            FriendsTab::Pending => self.pending_list(people, others, window, cx),
            _ => {
                let heading = match tab {
                    FriendsTab::Online => "Online",
                    FriendsTab::Blocked => "Blocked",
                    _ => "All friends",
                };
                let label = heading_line(heading, people.len(), cx);
                let keys = self.people_keys("friends-keys", people.iter().map(|r| r.user.clone()).collect(), tab != FriendsTab::Blocked, window, cx);
                let ring = keys.clone();
                let rows = uniform_list("friends-list", people.len(), cx.processor(move |this: &mut Waffle, range: Range<usize>, _, cx| range.map(|i| ringed(&ring, i, this.friend_row(&people[i], cx))).collect::<Vec<_>>())).track_scroll(&self.friends.scroll).scroll_fade(ui::SCROLL_FADE);
                keys.list(ui::col().id("friends-list-keys").min_h_0().flex_1()).child(label).child(rows.flex_1().min_h_0().pb_6()).children(others.map(|link| div().flex_none().pb_4().child(link))).into_any_element()
            }
        };
        page.gap_1().child(search).child(list).into_any_element()
    }

    // The arrows, Enter and Shift+F10 over a list of people. Enter opens what a click on the row does.
    pub(super) fn people_keys(&self, id: &'static str, people: Vec<User>, friends: bool, window: &mut Window, cx: &mut Context<Self>) -> ui::Roving {
        let people = std::rc::Rc::new(people);
        let (this, menu, listed) = (cx.weak_entity(), cx.weak_entity(), people.clone());
        let scroll = self.friends.scroll.clone();
        ui::Roving::new(id, people.iter().map(|u| u.id.clone().into()).collect(), window, cx)
            .on_reveal(move |i, _, _| scroll.scroll_to_item(i, ScrollStrategy::Nearest))
            .on_open(move |i, window, cx| {
                let user = people[i].clone();
                this.update(cx, |this, cx| this.open_person(user, friends, window, cx)).ok();
            })
            .on_menu(move |i, at, _, cx| {
                let user = listed[i].clone();
                menu.update(cx, |this, cx| this.open_user_menu(user, None, crate::user_menu::Surface::Generic, at, cx)).ok();
            })
    }

    // A friend's row opens your DM; anyone else's, their profile.
    fn open_person(&mut self, user: User, friend: bool, window: &mut Window, cx: &mut Context<Self>) {
        match friend {
            true => self.message_user(user.id, window, cx),
            false => self.open_full_profile(user, crate::profile::FullTab::Activity, cx),
        }
    }

    // Received over sent, each under its count.
    fn pending_list(&self, people: Vec<Relationship>, others: Option<AnyElement>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (received, sent): (Vec<_>, Vec<_>) = people.into_iter().partition(|r| r.kind == Relation::Incoming);
        let clear = (received.len() >= CLEAR_ALL_FROM).then(|| {
            ui::Button::new("requests-received-clear").variant(ui::ButtonVariant::Link).text_size(ui::TEXT_XS).child("Clear All").on_click(cx.listener(|this, _, _, cx| {
                this.confirm("Clear all friend requests?", "This will ignore every friend request you've received.", "Clear All", |this, _, cx| this.clear_requests_received(false, cx), cx);
            }))
        });
        // Each heading and row is a child of its own, so the arrows can scroll to a row by its place.
        let listed: Vec<User> = received.iter().chain(&sent).map(|r| r.user.clone()).collect();
        let received_count = received.len();
        let scroll = self.friends.pending_scroll.clone();
        let keys = self.people_keys("friends-pending-keys", listed, false, window, cx).on_reveal(move |i, _, _| scroll.scroll_to_item(pending_child(i, received_count)));
        let mut list: Vec<AnyElement> = Vec::new();
        let mut row = 0;
        for (title, people, clear) in [("Received", received, clear), ("Sent", sent, None)] {
            if people.is_empty() {
                continue;
            }
            let label = ui::row().justify_between().when(!list.is_empty(), |l| l.pt_4()).child(heading_line(title, people.len(), cx)).children(clear);
            list.push(label.into_any_element());
            for person in &people {
                list.push(ringed(&keys, row, self.friend_row(person, cx)).into_any_element());
                row += 1;
            }
        }
        list.extend(others.map(|link| div().pt_4().child(link).into_any_element()));
        // lint-allow(unvirtualized-list): requests waiting on an answer, a few dozen at most.
        let list = ui::ScrollArea::new(div().id("friends-pending").children(list).pb_6(), &self.friends.pending_scroll);
        keys.list(ui::col().id("friends-pending-list").flex_1().min_h_0()).child(list.flex_1().min_h_0()).into_any_element()
    }

    fn friends_empty(&self, tab: FriendsTab, cx: &mut Context<Self>) -> AnyElement {
        let (art, title, line) = match tab {
            FriendsTab::Online => (Illustration::FriendsOnline, "No one's around to play with Waffle.", "There are no friends online at this time. Check back later!"),
            FriendsTab::All => (Illustration::FriendsAll, "Waffle is waiting on friends. You don't have to though!", "There are no current friends. Click “Add friend” to send friend requests."),
            FriendsTab::Pending => (Illustration::FriendsPending, "There are no pending friend requests. Here's Waffle for now.", "Click “Add friend” to send friend requests."),
            FriendsTab::Suggestions => (Illustration::FriendsPending, "There are no pending friend suggestions.", "Click “Add friend” to send friend requests."),
            FriendsTab::Blocked | FriendsTab::AddFriend => (Illustration::FriendsBlocked, "You can't unblock Waffle.", "People you block show up here."),
        };
        let way_out = match tab {
            FriendsTab::Online => Some(ui::Button::new("show-all-friends").variant(ui::ButtonVariant::Secondary).child("Show all friends").on_click(cx.listener(|this, _, _, cx| this.show_friends_tab(FriendsTab::All, cx)))),
            FriendsTab::All | FriendsTab::Pending => Some(ui::Button::new("empty-add-friend").child("Add friend").on_click(cx.listener(|this, _, _, cx| this.show_friends_tab(FriendsTab::AddFriend, cx)))),
            _ => None,
        };
        ui::Empty::new("friends-empty", art, title, line, cx).children(way_out.map(|b| div().pt_2().child(b))).into_any_element()
    }

    // The requests kept off the list: from people you ignore, or that look like spam.
    fn other_requests(&self) -> Vec<Relationship> {
        let mut people: Vec<Relationship> = self.relationships.iter().filter(|r| self.filtered_request(r)).cloned().collect();
        sort(&mut people);
        people
    }

    // The people you ignore have no tab here; Settings lists them.
    fn ignored_link(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.ignored.is_empty() {
            return None;
        }
        let link = ui::Button::new("friends-ignored").variant(ui::ButtonVariant::Link).child("Go to settings").on_click(cx.listener(|this, _, window, cx| this.open_settings(crate::settings::Page::ContentSocial, window, cx)));
        Some(ui::row().justify_center().gap_1p5().child(div().text_color(palette::muted(cx)).child("Looking for accounts you've ignored?")).child(link).into_any_element())
    }

    fn other_requests_link(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = match self.other_requests().iter().map(|r| self.ignored.contains(&r.user.id)).max()? {
            true => "View other requests",
            false => "View spam requests",
        };
        let link = ui::Button::new("friends-other-requests").variant(ui::ButtonVariant::Link).child(label).on_click(cx.listener(|this, _, _, cx| this.open_other_requests(cx)));
        Some(ui::row().justify_center().child(link).into_any_element())
    }

    pub(crate) fn open_other_requests(&mut self, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let this = cx.entity();
        // lint-allow(global-notify): notifies this dialog's own view, not Waffle
        let view = cx.new(|cx| OtherRequests {
            waffle,
            _changes: cx.observe(&this, |_, this, cx| {
                // Answering the last one closes it.
                if this.read(cx).other_requests().is_empty() {
                    this.update(cx, |this, cx| {
                        if this.dialog.take().is_some() {
                            this.redraw_overlays(cx);
                        }
                    });
                }
                cx.notify(); // lint-allow(global-notify): notifies this dialog's own view, not Waffle
            }),
        });
        self.notice("Other requests", "These requests are from accounts you've ignored, or that appear to be spam", "Close", cx);
        self.set_dialog_view(view.into());
    }

    // Ignores every request you've received: the ones on the list, or with `filtered` the ones kept off it.
    fn clear_requests_received(&mut self, filtered: bool, cx: &mut Context<Self>) {
        let gone: Vec<Relationship> = self.relationships.iter().filter(|r| r.kind == Relation::Incoming && self.filtered_request(r) == filtered).cloned().collect();
        let ids: HashSet<String> = gone.iter().map(|r| r.user.id.clone()).collect();
        let body = filtered.then(|| json!({ "filters": ["SPAM", "IGNORED"] }));
        self.rest_optimistic(
            Method::DELETE,
            "/users/@me/relationships?relationship_type=3".into(),
            body,
            move |this, _| this.relationships.retain(|r| !ids.contains(&r.user.id)),
            move |this, _| {
                for r in gone {
                    if this.relation(&r.user.id).is_none() {
                        this.relationships.push(r);
                    }
                }
            },
            cx,
        );
    }

    // A person in the list: who they are, what they're up to, and the actions that fit.
    pub(super) fn friend_row(&self, relation: &Relationship, cx: &mut Context<Self>) -> AnyElement {
        let user = &relation.user;
        let presence = self.presences.read(cx).get(&user.id).cloned().unwrap_or_default();
        let handle = Some(crate::streamer_mode::username(&user.username).into_owned()).filter(|u| !u.is_empty());
        let note = relation.note.clone();
        let note_shown = relation.kind == Relation::Outgoing || self.friends.notes_shown.contains(&user.id);
        let subtitle: String = match relation.kind {
            Relation::Incoming | Relation::Outgoing => note.clone().filter(|_| note_shown).or_else(|| handle.clone()).unwrap_or_else(|| match relation.kind {
                Relation::Incoming => "Incoming friend request".into(),
                _ => "Outgoing friend request".into(),
            }),
            Relation::Blocked => "Blocked".into(),
            Relation::Friend => presence.custom.clone().or_else(|| presence.custom_emoji.as_ref().map(|_| String::new())).or_else(|| presence.activity.as_ref().map(|a| a.text.clone())).unwrap_or_else(|| if presence.status == Status::Offline { "Offline".into() } else { presence.status.label().into() }),
        };
        let status_emoji = presence.custom_emoji.as_ref().filter(|_| relation.kind == Relation::Friend);
        let page = crate::material::behind_frame(cx);
        let status = (relation.kind == Relation::Friend).then_some(presence.mark());
        let read_note = (relation.kind == Relation::Incoming && note.is_some() && !note_shown).then(|| {
            let id = user.id.clone();
            friend_action(("view", &user.id), Glyph::Eye, "View Request", None, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.friends.notes_shown.insert(id.clone());
                this.redraw(Column::Main, cx);
            }))
        });
        let name = crate::streamer_mode::display_name(shown_name(relation), &user.username).into_owned();
        let group: SharedString = format!("friend-group-{}", user.id).into();
        let shows_handle = relation.kind == Relation::Friend || note_shown;
        let name_style = user.name_style.as_ref().filter(|_| self.prefs.display_name_styles);
        let title = ui::row()
            .gap_1p5()
            .child(crate::profile::styled_name(&name, name_style, page, crate::profile::NameShow::Plain))
            .children(handle.filter(|h| shows_handle && *h != name).map(|h| ui::line(h).font_weight(FontWeight::NORMAL).text_color(palette::muted(cx)).opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))));
        let row = ui::Item::new(SharedString::from(format!("friend-{}", user.id)), name, cx)
            .height(ui::RowHeight::Tall)
            .title_element(title)
            .lead(avatar_with_status(&user.avatar, FACE, status, page))
            .subtitle(crate::profile::status_words(status_emoji, subtitle))
            // The buttons keep their press to themselves, so the row's own click (open the DM) never fires with them.
            .trailing(ui::row().items_stretch().flex_none().gap_2().on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation()).children(read_note).children(self.friend_actions(relation, cx)))
            .on_click({
                let (user, friend) = (user.clone(), relation.kind == Relation::Friend);
                cx.listener(move |this, _, window, cx| this.open_person(user.clone(), friend, window, cx))
            })
            .on_mouse_down(gpui_kit::MouseButton::Right, {
                let user = user.clone();
                cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_user_menu(user.clone(), None, crate::user_menu::Surface::Generic, e.position, cx))
            });
        div().group(group).pb_0p5().child(row).into_any_element()
    }

    fn friend_actions(&self, relation: &Relationship, cx: &mut Context<Self>) -> Vec<ui::Button> {
        let user = relation.user.clone();
        let id = user.id.clone();
        let drop = |key: &'static str, glyph: Glyph, label: &'static str, ink: Option<Hsla>, cx: &mut Context<Self>| {
            let gone = id.clone();
            friend_action((key, &id), glyph, label, ink, cx).on_click(cx.listener(move |this, _, _, cx| this.drop_relation(&gone, cx)))
        };
        let refuse = Some(palette::danger_ink(cx));
        match relation.kind {
            Relation::Friend => {
                let (dm, menu) = (id.clone(), user.clone());
                vec![
                    friend_action(("message", &id), Glyph::ChatRound, "Message", None, cx).on_click(cx.listener(move |this, _, window, cx| this.message_user(dm.clone(), window, cx))),
                    friend_action(("more", &id), Glyph::MoreVertical, "More", None, cx).on_mouse_down(gpui_kit::MouseButton::Left, cx.listener(move |this, e: &gpui_kit::MouseDownEvent, _, cx| this.open_friend_row_menu(menu.clone(), e.position, cx))),
                ]
            }
            Relation::Incoming => {
                let accept = friend_action(("accept", &id), Glyph::Checkmark, "Accept", Some(palette::positive_ink(cx)), cx).on_click(cx.listener(move |this, _, _, cx| this.befriend(user.clone(), cx)));
                vec![accept, drop("ignore", Glyph::X, "Ignore", refuse, cx)]
            }
            Relation::Outgoing => vec![drop("cancel", Glyph::X, "Cancel request", refuse, cx)],
            Relation::Blocked => vec![drop("unblock", Glyph::X, "Unblock", None, cx)],
        }
    }
}

// The dialog of requests kept off the Pending tab; it follows the list as you answer them.
struct OtherRequests {
    waffle: WeakEntity<Waffle>,
    _changes: Subscription,
}

impl Render for OtherRequests {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("OtherRequests");
        let Some(waffle) = self.waffle.upgrade() else { return div() };
        let (people, ignored) = {
            let this = waffle.read(cx);
            (this.other_requests(), this.ignored.clone())
        };
        let clear = (people.len() > 1).then(|| {
            let waffle = self.waffle.clone();
            ui::Button::new("other-requests-clear").variant(ui::ButtonVariant::Link).child("Clear All").on_click(move |_, _, cx| {
                waffle.update(cx, |this, cx| this.clear_requests_received(true, cx)).ok();
            })
        });
        let act = |key: &'static str, label: &'static str, user: &User, variant: ui::ButtonVariant, run: fn(&mut Waffle, User, &mut Context<Waffle>)| {
            let (waffle, user) = (self.waffle.clone(), user.clone());
            ui::Button::new(SharedString::from(format!("other-{key}-{}", user.id))).variant(variant).child(label).on_click(move |_, _, cx| {
                waffle.update(cx, |this, cx| run(this, user.clone(), cx)).ok();
            })
        };
        let rows: Vec<AnyElement> = people
            .iter()
            .map(|r| {
                let (waffle, user) = (self.waffle.clone(), r.user.clone());
                let why = if ignored.contains(&r.user.id) { "Ignored" } else { "Potential spam" };
                let ignore = act("ignore", "Ignore", &r.user, ui::ButtonVariant::Secondary, |this, user, cx| this.drop_relation(&user.id, cx));
                let accept = act("accept", "Accept", &r.user, ui::ButtonVariant::Default, |this, user, cx| this.befriend(user, cx));
                ui::Item::new(SharedString::from(format!("other-request-{}", r.user.id)), r.user.name.clone(), cx)
                    .height(ui::RowHeight::Tall)
                    .lead(ui::Avatar::new(r.user.avatar.clone(), FACE))
                    .subtitle(ui::line(why))
                    .trailing(ui::row().gap_2().flex_none().on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(ignore).child(accept))
                    .on_click(move |_, _, cx| {
                        let user = user.clone();
                        waffle
                            .update(cx, |this, cx| {
                                this.dialog = None;
                                this.open_full_profile(user, crate::profile::FullTab::Activity, cx);
                            })
                            .ok();
                    })
                    .into_any_element()
            })
            .collect();
        // lint-allow(unvirtualized-list): requests Discord filtered and you haven't answered, a few dozen at most.
        let list = ui::ScrollArea::fading("other-requests", ui::col().gap_0p5().max_h(px(OTHER_REQUESTS_HEIGHT)).children(rows));
        ui::col().gap_2().child(ui::row().justify_end().children(clear)).child(list)
    }
}

// Where request `i` stands among the Pending list's children: its rows, each group under a heading.
fn pending_child(i: usize, received: usize) -> usize {
    let headings = if received == 0 || i < received { 1 } else { 2 };
    i + headings
}

// A row with the keyboard's ring on it while the arrows are there.
pub(super) fn ringed(keys: &ui::Roving, i: usize, row: AnyElement) -> Div {
    keys.row(i, div().relative().squircle(ui::RADIUS_SM).child(row))
}

pub(super) fn nobody_found(cx: &App) -> AnyElement {
    div().px_2().py_4().text_color(palette::muted(cx)).child("No one with that name could be found.").into_any_element()
}

pub(super) fn heading_line(heading: &str, count: usize, cx: &App) -> Div {
    div().pt_2().px_2().pb_1().text_size(ui::TEXT_XS).font_weight(FontWeight::MEDIUM).text_color(palette::faint(cx)).child(format!("{heading} \u{b7} {count}"))
}

// A friend row's action: a raised tile with a hairline; `tone` is the ink it hovers to (accept green, ignore coral).
fn friend_action(id: (&'static str, &str), glyph: Glyph, tooltip: &'static str, tone: Option<Hsla>, cx: &App) -> ui::Button {
    let ink = tone.unwrap_or(palette::strong(cx));
    ui::Button::new(SharedString::from(format!("{}-{}", id.0, id.1))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(glyph).tooltip_text(tooltip).hover(move |s| s.text_color(ink))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, kind: Relation) -> Relationship {
        Relationship { user: User { id: name.into(), name: name.into(), username: format!("{name}_"), ..Default::default() }, kind, ..Default::default() }
    }

    #[test]
    fn friends_are_found_by_any_of_their_names() {
        let friend = Relationship { nickname: Some("Birdie".into()), ..person("Rosa", Relation::Friend) };
        for hit in ["", "ros", "rosa_", "bird"] {
            assert!(matches(&friend, hit), "{hit}");
        }
        assert!(!matches(&friend, "owl"));
    }

    #[test]
    fn the_arrows_count_the_headings() {
        assert_eq!([0, 1, 2, 3].map(|i| pending_child(i, 2)), [1, 2, 4, 5]);
        assert_eq!(pending_child(0, 0), 1);
    }

    #[test]
    fn friends_lands_where_there_is_something_to_see() {
        assert!(landing(FriendsTab::Online, true, true) == FriendsTab::Online);
        assert!(landing(FriendsTab::Online, false, true) == FriendsTab::Pending);
        assert!(landing(FriendsTab::Online, false, false) == FriendsTab::AddFriend);
        assert!(landing(FriendsTab::All, false, true) == FriendsTab::All);
    }

    #[test]
    fn friends_sort_by_shown_name_and_requests_by_age() {
        let mut people = vec![person("mo", Relation::Friend), Relationship { nickname: Some("Zed".into()), ..person("ana", Relation::Friend) }, person("Bo", Relation::Friend)];
        sort(&mut people);
        assert_eq!(people.iter().map(|r| r.user.id.as_str()).collect::<Vec<_>>(), ["Bo", "mo", "ana"]);
        let request = |name: &str, since: &str| Relationship { since: Some(since.into()), ..person(name, Relation::Incoming) };
        let mut people = vec![request("a", "2026-01-01"), request("b", "2026-02-01")];
        sort(&mut people);
        assert_eq!(people[0].user.id, "b");
    }
}
